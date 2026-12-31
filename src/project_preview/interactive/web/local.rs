//! Only explicitly entered drive paths and file URLs may start local navigation.
use super::MAX_URL;
use crate::project_media::html_path;
use std::path::{Component, Path, PathBuf};
use url::Url;

fn unquote(s: &str) -> &str {
    s.strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .unwrap_or(s)
}

fn drive_path(s: &str) -> bool {
    matches!(s.as_bytes(), [letter, b':', b'/' | b'\\', ..] if letter.is_ascii_alphabetic())
}

pub(crate) fn local_input(input: &str) -> bool {
    let s = unquote(input.trim());
    drive_path(s)
        || s.get(..5)
            .is_some_and(|scheme| scheme.eq_ignore_ascii_case("file:"))
}

pub(super) fn address(input: &str) -> Option<String> {
    let s = unquote(input);
    let url = if drive_path(s) {
        // Explorer paths are literal. Browser copies with forward slashes
        // may already contain escaped UTF-8, a query, or a fragment.
        if s.as_bytes()[2] == b'\\' {
            Url::from_file_path(s).ok()?
        } else {
            let path = match s.split_once('#') {
                Some((before, _)) if !html_path(Path::new(before.split('?').next()?)) => {
                    s.replace('#', "%23")
                }
                _ => s.to_owned(),
            };
            Url::parse(&format!("file:///{path}")).ok()?
        }
    } else {
        if !s.get(5..)?.starts_with('/') {
            return None;
        }
        Url::parse(s).ok()?
    };
    let mut normalized = Url::from_file_path(checked_path(&url)?).ok()?;
    normalized.set_query(url.query());
    normalized.set_fragment(url.fragment());
    (normalized.as_str().len() <= MAX_URL).then(|| normalized.into())
}

fn checked_path(url: &Url) -> Option<PathBuf> {
    if url.scheme() != "file" || url.has_host() || !drive_path(url.path().strip_prefix('/')?) {
        return None;
    }
    let path = url.to_file_path().ok()?;
    if !html_path(&path)
        || !path.components().skip(2).all(|part| {
            let Component::Normal(name) = part else {
                return false;
            };
            name.to_str().is_some_and(|name| {
                !name.contains([':', '"', '*', '<', '>', '|', '?'])
                    && !name.chars().any(super::unsafe_character)
                    && super::super::resources::safe_filename(name)
            })
        })
    {
        return None;
    }
    Some(path)
}

pub(in crate::project_preview::interactive) fn local_path(s: &str) -> Option<PathBuf> {
    if s.len() > MAX_URL || !s.starts_with("file:") {
        return None;
    }
    checked_path(&Url::parse(s).ok()?)
}

// Local files are never redirect targets. Accept a reload or anchor within
// the chosen file and WebView2's own back/forward navigation.
pub(in crate::project_preview::interactive) fn allow_local(
    current: &str,
    target: &str,
    history: bool,
    redirected: bool,
) -> bool {
    !redirected
        && local_path(target)
            .is_some_and(|path| history || local_path(current).as_ref() == Some(&path))
}

#[cfg(test)]
mod tests {
    use super::super::{address, web_url};
    use super::*;

    #[test]
    fn normalizes_explicit_html_paths_once() {
        let expected = "file:///C:/demo/%E8%81%9A%E5%90%88%20App-3.1.7.html";
        for input in [
            r"C:\demo\聚合 App-3.1.7.html",
            r#""C:\demo\聚合 App-3.1.7.html""#,
            "C:/demo/聚合 App-3.1.7.html",
            "C:/demo/%E8%81%9A%E5%90%88%20App-3.1.7.html",
            expected,
        ] {
            assert_eq!(address(input).as_deref(), Some(expected), "{input}");
            assert!(!web_url(input));
        }
        for (input, expected) in [
            (r"D:\a #+%20.HTM", "file:///D:/a%20%23+%2520.HTM"),
            ("C:/demo/a#b.xhtml", "file:///C:/demo/a%23b.xhtml"),
            ("file:///C:/a.html?q=1#s", "file:///C:/a.html?q=1#s"),
            ("C:/a.html#s", "file:///C:/a.html#s"),
        ] {
            assert_eq!(address(input).as_deref(), Some(expected), "{input}");
            assert_eq!(address(expected).as_deref(), Some(expected));
        }
    }

    #[test]
    fn rejects_non_documents_and_implicit_local_navigation() {
        for input in [
            r"\\server\share\a.html",
            r"\\?\C:\a.html",
            "file://server/share/a.html",
            "file:relative.html",
            "file:///a.html",
            "file:///C:/a.png#x.html",
            "file:///C:/a%00.html",
            "file:///C:/a%E2%80%AE.html",
            "file:///C:/data%3Astream.html",
            "C:/dir/CON.html",
            "C:/a.html.exe",
            "C:/a.exe?name=a.html",
            "C:/a.txt",
            "C:relative.html",
        ] {
            assert_eq!(address(input), None, "{input}");
        }
        let file = "file:///C:/a.html";
        assert!(allow_local(file, "file:///C:/a.html#s", false, false));
        assert!(!allow_local(file, "file:///C:/b.html", false, false));
        assert!(!allow_local("https://example.com/", file, false, false));
        assert!(allow_local("https://example.com/", file, true, false));
        assert!(!allow_local(file, file, true, true));
        assert!(!allow_local("", "file:///C:/a.txt", true, false));
    }
}
