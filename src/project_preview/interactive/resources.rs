//! Local resources use a unique virtual origin, with no directory mapping or file URLs.
use crate::{project_files, project_media};
use std::{
    fs::File,
    io::Read,
    path::{Path, PathBuf},
    sync::{
        Arc,
        mpsc::{self, Receiver, SyncSender},
    },
};

const MAX_BYTES: u64 = 8 * 1024 * 1024;
pub(super) const MAX_PENDING: usize = 24;
pub(super) const CONTENT_POLICY: &str = "default-src 'self' http: https:; script-src 'self' 'unsafe-inline' http: https:; style-src 'self' 'unsafe-inline' http: https:; img-src 'self' data: blob: http: https:; font-src 'self' data: http: https:; connect-src 'self' http: https: ws: wss:; media-src 'self' data: blob: http: https:; object-src 'none'; frame-src 'none'; worker-src 'none'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";
pub(super) const HTML: &str = "text/html; charset=utf-8";

pub(super) struct Resource {
    pub mime: &'static str,
    pub bytes: Arc<[u8]>,
}
pub(super) struct Resources {
    origin: String,
    pub start: String,
    file: PathBuf,
    saved: Arc<str>,
    requests: SyncSender<PathBuf>,
    pub results: Receiver<Option<Resource>>,
}

impl Resources {
    pub fn new(
        ctx: egui::Context,
        root: &Path,
        document: &Path,
        saved: Arc<str>,
        anchor: Option<&str>,
    ) -> std::io::Result<Self> {
        let origin = format!("https://{}.invalid/", uuid::Uuid::new_v4().simple());
        let file = PathBuf::from(
            document
                .file_name()
                .ok_or(std::io::ErrorKind::InvalidInput)?,
        );
        // Give a selected dotfile a virtual entry name. Only the in-memory
        // document gets this alias; hidden sibling paths stay inaccessible.
        let file = if file.to_string_lossy().starts_with('.') {
            PathBuf::from(format!("{}.html", uuid::Uuid::new_v4().simple()))
        } else {
            file
        };
        let mut start = url::Url::parse(&origin).expect("fixed preview origin");
        start
            .path_segments_mut()
            .unwrap()
            .push(&file.to_string_lossy());
        // Document links have already been percent-decoded once.
        start.set_fragment(anchor.map(|text| text.replace('%', "%25")).as_deref());
        let base = document.parent().unwrap_or(Path::new("")).to_owned();
        let root = root.to_owned();
        let (requests, inbox) = mpsc::sync_channel::<PathBuf>(MAX_PENDING);
        let (out, results) = mpsc::sync_channel(2);
        std::thread::Builder::new()
            .name("html-resources".into())
            .spawn(move || {
                // Exactly one reply per request in FIFO order. No COM handles cross threads.
                while let Ok(path) = inbox.recv() {
                    if out.send(read(&root, &base, &path)).is_err() {
                        break;
                    }
                    ctx.request_repaint_of(egui::ViewportId::ROOT);
                }
            })?;
        Ok(Self {
            origin,
            start: start.into(),
            file,
            saved,
            requests,
            results,
        })
    }

    // Leave external web requests to WebView2. A rejected local asset must
    // never fall through to the network.
    pub fn use_network(&self, uri: &str) -> bool {
        !uri.starts_with(&self.origin)
            && url::Url::parse(uri).is_ok_and(|url| {
                matches!(url.scheme(), "https" | "http" | "ws" | "wss")
                    && url
                        .host_str()
                        .is_some_and(|host| !host.trim_end_matches('.').ends_with(".invalid"))
            })
    }

    pub fn route(&self, url: &str) -> Option<PathBuf> {
        let tail = url.strip_prefix(&self.origin)?;
        let tail = tail.split(['?', '#']).next()?;
        if tail.is_empty() {
            return Some(self.file.clone());
        }
        let path = project_media::local_target(Path::new("index.html"), tail).ok()?;
        // Also reject Windows aliases for hidden or device paths.
        if !safe_path(&path) || mime(&path).is_none() {
            return None;
        }
        Some(path)
    }

    pub fn saved(&self, path: &Path) -> Option<&[u8]> {
        (path == self.file).then(|| self.saved.as_bytes())
    }
    pub fn request(&self, path: PathBuf) -> bool {
        self.requests.try_send(path).is_ok()
    }
}

fn safe_path(path: &Path) -> bool {
    path.iter().all(|part| {
        let part = part.to_string_lossy();
        let stem = part
            .split('.')
            .next()
            .unwrap_or_default()
            .trim_end()
            .to_ascii_uppercase();
        !part.starts_with('.')
            && !part.ends_with([' ', '.'])
            && !matches!(
                stem.as_str(),
                "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
            )
            && !stem
                .strip_prefix("COM")
                .or_else(|| stem.strip_prefix("LPT"))
                .is_some_and(|n| {
                    matches!(
                        n,
                        "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                    )
                })
    })
}

fn mime(path: &Path) -> Option<&'static str> {
    Some(
        match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
            "html" | "htm" | "xhtml" => HTML,
            "js" | "mjs" => "text/javascript",
            "css" => "text/css",
            "png" => "image/png",
            "jpg" | "jpeg" => "image/jpeg",
            "gif" => "image/gif",
            "webp" => "image/webp",
            "svg" => "image/svg+xml",
            "ico" => "image/x-icon",
            "woff" => "font/woff",
            "woff2" => "font/woff2",
            _ => return None,
        },
    )
}

fn read(root: &Path, base: &Path, path: &Path) -> Option<Resource> {
    let mime = mime(path)?;
    let full = project_files::resolve(root, &base.join(path)).ok()?;
    let file = File::open(full).ok()?;
    let metadata = file.metadata().ok()?;
    if !metadata.is_file() || metadata.len() > MAX_BYTES {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(MAX_BYTES + 1).read_to_end(&mut bytes).ok()?;
    (bytes.len() <= MAX_BYTES as usize).then(|| Resource {
        mime,
        bytes: bytes.into(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn external_requests_preserve_local_resource_boundaries() {
        let root = tempfile::tempdir().unwrap();
        let resources = Resources::new(
            egui::Context::default(),
            root.path(),
            Path::new("page.html"),
            Arc::from("saved"),
            Some("第二节 #1%20abc"),
        )
        .unwrap();
        for request in [
            "https://example.com/style.css",
            "http://127.0.0.1:8000/api",
            "wss://example.com/events",
            "ws://localhost:3000/",
        ] {
            assert!(resources.use_network(request));
            assert!(resources.route(request).is_none());
        }
        for request in [
            "file:///C:/private",
            "javascript:document",
            "ftp://example.com/a",
            "https://other.invalid/file.js",
            &resources.start,
            &format!("{}secret.env", resources.origin),
            &format!("{}%2egit/secret.js", resources.origin),
        ] {
            assert!(!resources.use_network(request));
        }
        assert!(
            resources
                .start
                .ends_with("#%E7%AC%AC%E4%BA%8C%E8%8A%82%20#1%2520abc")
        );
        assert_eq!(
            resources.route(&resources.start).unwrap(),
            Path::new("page.html")
        );
    }

    #[test]
    fn selected_hidden_entry_only_exposes_its_saved_document() {
        let root = tempfile::tempdir().unwrap();
        let page = Resources::new(
            egui::Context::default(),
            root.path(),
            Path::new(".preview.html"),
            Arc::from("saved"),
            None,
        )
        .unwrap();
        let entry = page.route(&page.start).unwrap();
        assert_eq!(page.saved(&entry), Some(&b"saved"[..]));
        assert!(page.route(&format!("{}.other.html", page.origin)).is_none());
        assert!(
            page.route(&format!("{}%2eprivate.js", page.origin))
                .is_none()
        );
    }

    #[test]
    fn virtual_origin_keeps_saved_html_and_only_serves_scoped_web_assets() {
        let root = tempfile::tempdir().unwrap();
        std::fs::create_dir(root.path().join("docs")).unwrap();
        std::fs::write(root.path().join("docs/样例 #.js"), "local").unwrap();
        std::fs::write(root.path().join("outside.js"), "outside").unwrap();
        let page = Resources::new(
            egui::Context::default(),
            root.path(),
            Path::new("docs/首页 #.html"),
            Arc::from("saved"),
            None,
        )
        .unwrap();
        assert!(page.route(&format!("{}comb.js", page.origin)).is_some());
        let main = page.route(&format!("{}?a=1#next", page.start)).unwrap();
        assert_eq!(page.saved(&main), Some(&b"saved"[..]));
        for bad in [
            "file:///index.html",
            "https://example.org/a.js",
            "data:text/html,test",
            "javascript:void(0)",
        ] {
            assert!(page.route(bad).is_none());
        }
        for bad in [
            "../outside.js",
            "%2e%2e%5coutside.js",
            "%2froot.js",
            "secret.env",
            "%2egit/x.js",
            "NUL.js",
            "COM1.js",
            "LPT².png",
            "a.js%3Asecret",
        ] {
            assert!(
                page.route(&format!("{}{bad}", page.origin)).is_none(),
                "{bad}"
            );
        }
        let path = page
            .route(&format!("{}样例%20%23.js?v=1", page.origin))
            .unwrap();
        assert!(page.request(path));
        let js = page
            .results
            .recv_timeout(std::time::Duration::from_secs(3))
            .unwrap()
            .unwrap();
        assert_eq!(&*js.bytes, b"local");
        assert_eq!(js.mime, "text/javascript");
    }
}
