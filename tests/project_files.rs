use ai_terminal::project_files::{self as files, EntryKind, FileClient, FileError, SearchMatch};
use std::{
    fs,
    path::Path,
    time::{Duration, Instant},
};

fn wait(client: &mut FileClient, ready: impl Fn(&FileClient) -> bool) {
    let until = Instant::now() + Duration::from_secs(8);
    loop {
        client.poll();
        if ready(client) {
            return;
        }
        assert!(Instant::now() < until, "file worker did not finish");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn search(client: &mut FileClient, query: &str) -> files::SearchResults {
    client.set_search(query);
    wait(client, |c| {
        c.search_state().is_some_and(|s| s.result.is_some())
    });
    client
        .search_state()
        .unwrap()
        .result
        .as_ref()
        .unwrap()
        .as_ref()
        .unwrap()
        .clone()
}

#[test]
#[ignore = "measures local filesystem and search latency on a generated project"]
fn measures_file_search_latency() {
    let root = tempfile::tempdir().unwrap();
    for directory in 0..80 {
        let path = root.path().join(format!("folder-{directory:02}"));
        fs::create_dir(&path).unwrap();
        for file in 0..80 {
            fs::write(path.join(format!("document-{file:02}.txt")), []).unwrap();
        }
    }
    let mut client = FileClient::new(egui::Context::default());
    client.set_root(Some(root.path()));
    let mut first = Vec::new();
    let mut completed = Vec::new();
    for query in [
        "document-13",
        "document-42",
        "document-69",
        "folder-31",
        "document-01",
    ] {
        let began = Instant::now();
        client.set_search(query);
        wait(&mut client, |c| {
            c.search_state()
                .is_some_and(|s| s.initial.is_some() || s.result.is_some())
        });
        first.push(began.elapsed().as_secs_f64() * 1000.0);
        let found = search(&mut client, query);
        completed.push(began.elapsed().as_secs_f64() * 1000.0);
        assert!(!found.entries.is_empty());
    }
    println!("First visible result in ms (cold, then subsequent queries): {first:?}");
    println!("Completed result in ms: {completed:?}");
}

#[test]
fn search_finds_unloaded_ignored_paths_and_ranks_exact_names_with_a_result_limit() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    fs::create_dir_all(root.join("output/预览")).unwrap();
    fs::write(root.join(".gitignore"), "output/\n").unwrap();
    fs::write(root.join("output/预览/Preview.exe"), []).unwrap();
    fs::write(root.join("output/预览/Preview"), []).unwrap();
    for index in 0..205 {
        fs::write(root.join(format!("output/preview-{index:03}.txt")), []).unwrap();
    }
    let mut client = FileClient::new(egui::Context::default());
    client.set_root(Some(root));
    let results = search(&mut client, "PREVIEW");
    assert!(results.partial);
    assert_eq!(results.entries.len(), 200);
    assert_eq!(results.entries[0].path, Path::new("output/预览/Preview"));
    let exact = search(&mut client, "PREVIEW.EXE");
    assert_eq!(
        exact.entries,
        [SearchMatch {
            path: "output/预览/Preview.exe".into(),
            is_directory: false
        }]
    );
    let query = search(&mut client, r"OUTPUT\预览\preview.exe");
    assert_eq!(query.entries, exact.entries);
    assert!(client.directories.is_empty());
}

#[test]
fn search_returns_folders_including_empty_and_ignored_directories() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    fs::create_dir_all(root.join("Docs/说明")).unwrap();
    repo_git(root, &["init", "-q"]);
    fs::write(root.join(".gitignore"), "Docs/\n").unwrap();
    fs::write(root.join("Docs/说明.txt"), []).unwrap();
    let mut client = FileClient::new(egui::Context::default());
    client.set_root(Some(root));

    let folder = SearchMatch {
        path: "Docs/说明".into(),
        is_directory: true,
    };
    let file = SearchMatch {
        path: "Docs/说明.txt".into(),
        is_directory: false,
    };
    assert_eq!(
        search(&mut client, "说明").entries,
        [folder.clone(), file.clone()]
    );
    assert_eq!(search(&mut client, r".\DOCS\说明\").entries, [folder, file]);
    assert!(client.directories.is_empty());
}

#[test]
fn search_discards_old_queries_and_refreshes_the_current_results() {
    let temp = tempfile::tempdir().unwrap();
    let other = tempfile::tempdir().unwrap();
    fs::write(temp.path().join("old.txt"), []).unwrap();
    fs::write(other.path().join("new.txt"), []).unwrap();
    let mut client = FileClient::new(egui::Context::default());
    client.set_root(Some(temp.path()));
    client.set_search("old");
    client.set_root(Some(other.path()));
    assert!(client.search_state().is_none());
    client.set_search("old");
    let results = search(&mut client, "new");
    assert_eq!(
        results.entries,
        [SearchMatch {
            path: "new.txt".into(),
            is_directory: false
        }]
    );
    fs::write(other.path().join("newer.txt"), []).unwrap();
    client.refresh();
    assert_eq!(search(&mut client, "new").entries.len(), 2);
    fs::remove_file(other.path().join("new.txt")).unwrap();
    client.refresh_on_focus(false);
    assert_eq!(search(&mut client, "new").entries.len(), 2);
    client.refresh_on_focus(true);
    assert_eq!(
        search(&mut client, "new").entries,
        [SearchMatch {
            path: "newer.txt".into(),
            is_directory: false
        }]
    );
    client.set_search("");
    client.poll();
    assert!(client.search_state().is_none());
}
#[test]
fn lazy_directory_listing_orders_folders_and_preserves_unicode_and_hidden_files() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    fs::create_dir(root.join("src")).unwrap();
    fs::write(root.join("src/hidden.rs"), "nested").unwrap();
    for name in ["z.txt", ".env.example", "你好 ❤️.md", "Alpha.json"] {
        fs::write(root.join(name), "fixture").unwrap();
    }
    let listing = files::read_directory(root, Path::new(""), || false).unwrap();
    assert_eq!(listing.entries.len(), 5);
    assert_eq!(listing.entries[0].name, "src");
    assert_eq!(listing.entries[0].kind, EntryKind::Directory);
    assert!(listing.entries.iter().any(|e| e.name == "你好 ❤️.md"));
    assert!(
        listing
            .entries
            .iter()
            .all(|e| e.path.components().count() == 1)
    );
    assert!(!listing.partial);
    assert_eq!(
        files::read_directory(root, Path::new("src"), || false)
            .unwrap()
            .entries[0]
            .path,
        Path::new("src/hidden.rs")
    );
}
#[test]
fn utf8_bom_and_utf16_content_keep_first_last_lines_emoji_and_syntax() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let text = "# 中文 👩🏽‍💻 ❤️\r\n最后一行\n";
    let mut utf8 = vec![0xef, 0xbb, 0xbf];
    utf8.extend_from_slice(text.as_bytes());
    fs::write(root.join("readme.md"), utf8).unwrap();
    for le in [true, false] {
        let mut bytes = if le {
            vec![0xff, 0xfe]
        } else {
            vec![0xfe, 0xff]
        };
        for c in text.encode_utf16() {
            bytes.extend_from_slice(&if le { c.to_le_bytes() } else { c.to_be_bytes() });
        }
        fs::write(root.join("legacy.ps1"), bytes).unwrap();
        let doc = files::read_file(root, Path::new("legacy.ps1"), || false).unwrap();
        assert_eq!(doc.content.lines[0].text, "# 中文 👩🏽‍💻 ❤️");
        assert_eq!(doc.content.lines[1].text, "最后一行");
        assert_eq!(doc.content.lines[2].text, "");
        assert_eq!(doc.content.lines[2].new, Some(3));
    }
    let doc = files::read_file(root, Path::new("readme.md"), || false).unwrap();
    assert_eq!(doc.encoding, "UTF-8");
    assert_eq!(doc.content.lines.len(), 3);
    fs::write(
        root.join("package.json"),
        "{\n  \"name\": \"demo\",\n  \"count\": 42\n}",
    )
    .unwrap();
    let doc = files::read_file(root, Path::new("package.json"), || false).unwrap();
    assert!(
        doc.content
            .presentation
            .rows
            .iter()
            .flat_map(|r| &r.tokens)
            .any(|token| token.literal_or_comment && token.color == [130, 210, 206])
    );
    fs::write(root.join("empty"), "").unwrap();
    assert!(
        files::read_file(root, Path::new("empty"), || false)
            .unwrap()
            .content
            .lines
            .is_empty()
    );
}
#[test]
fn limits_errors_and_cancellation_are_explicit_and_never_rewrite_files() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    for (name, bytes, error) in [
        ("binary", vec![0, 1, 2], FileError::Binary),
        ("invalid", vec![0xff], FileError::Encoding),
        ("odd-utf16", vec![0xff, 0xfe, 0x20], FileError::Encoding),
    ] {
        fs::write(root.join(name), &bytes).unwrap();
        assert_eq!(
            files::read_file(root, Path::new(name), || false).unwrap_err(),
            error
        );
        assert_eq!(fs::read(root.join(name)).unwrap(), bytes);
    }
    let big = fs::File::create(root.join("large")).unwrap();
    big.set_len(files::MAX_BYTES + 1).unwrap();
    assert_eq!(
        files::read_file(root, Path::new("large"), || false).unwrap_err(),
        FileError::Binary
    );
    fs::write(
        root.join("lines.txt"),
        "line\n".repeat(files::MAX_LINES + 1),
    )
    .unwrap();
    let doc = files::read_file(root, Path::new("lines.txt"), || false).unwrap();
    assert!(doc.content.partial);
    assert_eq!(doc.content.lines.len(), files::MAX_LINES);
    fs::write(root.join("wide.txt"), "中".repeat(files::MAX_CHARS + 1)).unwrap();
    let doc = files::read_file(root, Path::new("wide.txt"), || false).unwrap();
    assert!(!doc.content.partial);
    assert_eq!(doc.content.lines.len(), 2);
    assert_eq!(doc.content.lines[1].text, "中");
    assert_eq!(doc.content.lines[0].text.chars().count(), files::MAX_CHARS);
    assert_eq!(
        files::read_file(root, Path::new("missing"), || true).unwrap_err(),
        FileError::Cancelled
    );
    assert!(matches!(
        files::read_directory(root, Path::new(""), || true),
        Err(FileError::Cancelled)
    ));
    assert_eq!(
        files::read_file(root, Path::new("../outside"), || false).unwrap_err(),
        FileError::OutsideProject
    );
    assert_eq!(
        files::read_file(root, &root.join("wide.txt"), || false).unwrap_err(),
        FileError::OutsideProject
    );
}
#[test]
fn cached_directories_refresh_on_demand_and_old_project_or_file_results_are_discarded() {
    let a = tempfile::tempdir().unwrap();
    let b = tempfile::tempdir().unwrap();
    fs::write(a.path().join("old.txt"), "old").unwrap();
    fs::write(b.path().join("one.txt"), "one").unwrap();
    fs::write(b.path().join("two.txt"), "two").unwrap();
    let mut client = FileClient::new(egui::Context::default());
    client.set_root(Some(a.path()));
    client.ensure_directory(Path::new(""));
    client.open_file(Path::new("old.txt"));
    client.set_root(Some(b.path()));
    client.ensure_directory(Path::new(""));
    client.open_file(Path::new("one.txt"));
    client.open_file(Path::new("two.txt"));
    wait(&mut client, |c| {
        c.directories
            .get(Path::new(""))
            .is_some_and(|s| s.data.is_some())
            && c.file.as_ref().is_some_and(|s| s.data.is_some())
    });
    assert_eq!(client.file.as_ref().unwrap().path, Path::new("two.txt"));
    assert_eq!(
        client
            .file
            .as_ref()
            .unwrap()
            .data
            .as_ref()
            .unwrap()
            .content
            .lines[0]
            .text,
        "two"
    );
    fs::write(b.path().join("new.txt"), "new").unwrap();
    client.ensure_directory(Path::new(""));
    assert_eq!(
        client.directories[Path::new("")]
            .data
            .as_ref()
            .unwrap()
            .entries
            .len(),
        2
    );
    client.refresh();
    assert!(
        client.directories[Path::new("")].data.is_some(),
        "refresh must retain the tree while reading"
    );
    wait(&mut client, |c| !c.directories[Path::new("")].loading);
    assert_eq!(
        client.directories[Path::new("")]
            .data
            .as_ref()
            .unwrap()
            .entries
            .len(),
        3
    );
    client.close_file();
    client.poll();
    assert!(client.file.is_none());
}
#[test]
fn directory_cache_is_bounded_and_collapsing_releases_capacity() {
    let root = tempfile::tempdir().unwrap();
    let mut client = FileClient::new(egui::Context::default());
    client.set_root(Some(root.path()));
    for i in 0..files::MAX_DIRECTORIES + 1 {
        let name = format!("dir{i}");
        fs::create_dir(root.path().join(&name)).unwrap();
        client.ensure_directory(Path::new(&name));
    }
    assert_eq!(client.directories.len(), files::MAX_DIRECTORIES);
    assert!(client.limit_reached);
    client.collapse(Path::new("dir0"));
    client.ensure_directory(Path::new("dir64"));
    assert_eq!(client.directories.len(), files::MAX_DIRECTORIES);
    assert!(!client.limit_reached);
}
#[test]
fn links_outside_the_project_are_visible_but_never_traversed() {
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path().join("project");
    let target = temp.path().join("outside");
    fs::create_dir(&project).unwrap();
    fs::create_dir(&target).unwrap();
    fs::write(target.join("private.txt"), "outside fixture").unwrap();
    let link = project.join("link");
    #[cfg(windows)]
    {
        for path in [&link, &target] {
            assert!(!path.to_string_lossy().contains(['"', '&', '|', '^', '%']));
        }
        let command = format!("mklink /J \"{}\" \"{}\"", link.display(), target.display());
        use std::os::windows::process::CommandExt;
        let result = std::process::Command::new("cmd.exe")
            .args(["/D", "/C"])
            .raw_arg(command)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "junction fixture: {}",
            String::from_utf8_lossy(&result.stderr)
        );
    }
    #[cfg(unix)]
    std::os::unix::fs::symlink(&target, &link).unwrap();
    let entries = files::read_directory(&project, Path::new(""), || false).unwrap();
    assert_eq!(entries.entries[0].kind, EntryKind::Link);
    assert_eq!(
        files::read_file(&project, Path::new("link/private.txt"), || false).unwrap_err(),
        FileError::Link
    );
    assert!(matches!(
        files::read_directory(&project, Path::new("link"), || false),
        Err(FileError::Link)
    ));
    let mut client = FileClient::new(egui::Context::default());
    client.set_root(Some(&project));
    assert!(search(&mut client, "link").entries.is_empty());
    assert!(search(&mut client, "private").entries.is_empty());
    assert!(search(&mut client, "link/private.txt").entries.is_empty());
}

fn repo_git(root: &Path, args: &[&str]) {
    let git = ai_terminal::discovery::CliSearch::current()
        .git()
        .expect("Git required for ignore regression");
    let out = std::process::Command::new(git)
        .current_dir(root)
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}
#[test]
fn ignore_annotations_follow_git_rules_negation_index_and_exclude_sources() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("项目 with space");
    fs::create_dir(&root).unwrap();
    repo_git(&root, &["init", "-q"]);
    for dir in ["build", "nested", "private", "cache/nested"] {
        fs::create_dir_all(root.join(dir)).unwrap();
    }
    for name in [
        "drop.log",
        "keep.log",
        "tracked.log",
        "你好.cache",
        "nested/drop.tmp",
        "nested/keep.tmp",
        "build/generated.txt",
        "build/tracked.txt",
        "cache/index.json",
        "cache/nested/report.md",
    ] {
        fs::write(root.join(name), "fixture").unwrap();
    }
    repo_git(&root, &["add", "tracked.log", "build/tracked.txt"]);
    fs::write(
        root.join(".gitignore"),
        "*.log\n!keep.log\nbuild/\ncache/\n",
    )
    .unwrap();
    fs::write(root.join("nested/.gitignore"), "*.tmp\n!keep.tmp\n").unwrap();
    fs::write(root.join(".git/info/exclude"), "private/\n").unwrap();
    let global = temp.path().join("global-ignore");
    fs::write(&global, "*.cache\n").unwrap();
    repo_git(
        &root,
        &["config", "core.excludesFile", global.to_str().unwrap()],
    );
    let check = |dir: &str, expected: &[(&str, bool)]| {
        let listing = files::read_directory(&root, Path::new(dir), || false).unwrap();
        for (name, ignored) in expected {
            assert_eq!(
                listing
                    .entries
                    .iter()
                    .find(|e| e.name == *name)
                    .unwrap()
                    .ignored,
                *ignored,
                "{dir}/{name}"
            );
        }
    };
    check(
        "",
        &[
            ("drop.log", true),
            ("keep.log", false),
            ("tracked.log", false),
            ("你好.cache", true),
            // Git preserves a directory that already contains tracked entries.
            ("build", false),
            ("cache", true),
            ("private", true),
            ("nested", false),
            (".gitignore", false),
        ],
    );
    check("nested", &[("drop.tmp", true), ("keep.tmp", false)]);
    check("build", &[("generated.txt", true), ("tracked.txt", false)]);
    check("cache", &[("index.json", true), ("nested", true)]);
    check("cache/nested", &[("report.md", true)]);
}
#[test]
fn ignore_annotations_refresh_lazily_and_plain_directories_stay_browsable() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    fs::write(root.join("item.txt"), "fixture").unwrap();
    fs::write(root.join(".gitignore"), "item.txt\n").unwrap();
    assert!(
        !files::read_directory(root, Path::new(""), || false)
            .unwrap()
            .entries
            .iter()
            .any(|e| e.ignored)
    );
    repo_git(root, &["init", "-q"]);
    let mut client = FileClient::new(egui::Context::default());
    client.set_root(Some(root));
    client.ensure_directory(Path::new(""));
    wait(&mut client, |c| c.directories[Path::new("")].data.is_some());
    assert!(
        client.directories[Path::new("")]
            .data
            .as_ref()
            .unwrap()
            .entries
            .iter()
            .find(|e| e.name == "item.txt")
            .unwrap()
            .ignored
    );
    fs::write(root.join(".gitignore"), "other.txt\n").unwrap();
    client.refresh();
    wait(&mut client, |c| !c.directories[Path::new("")].loading);
    assert!(
        !client.directories[Path::new("")]
            .data
            .as_ref()
            .unwrap()
            .entries
            .iter()
            .find(|e| e.name == "item.txt")
            .unwrap()
            .ignored
    );
}

#[test]
fn html_preview_accepts_only_complete_bounded_documents_and_keeps_source() {
    let dir = tempfile::tempdir().unwrap();
    for name in ["page.html", "page.Htm", "page.XHTML", "page.html.txt"] {
        let source = "<p>中文 &amp; English</p>";
        fs::write(dir.path().join(name), source).unwrap();
        let data = files::read_file(dir.path(), Path::new(name), || false).unwrap();
        assert_eq!(data.html.is_some(), !name.ends_with(".txt"));
        assert!(data.markdown.is_none());
        assert_eq!(data.content.lines[0].text, source);
    }
    let page = Path::new("long.html");
    for text in [
        "x".repeat(files::MARKDOWN_BYTES as usize + 1),
        "<div>".repeat(80),
        "<b></b>".repeat(5000),
    ] {
        fs::write(dir.path().join(page), text).unwrap();
        let data = files::read_file(dir.path(), page, || false).unwrap();
        assert!(data.html.is_none());
        assert!(!data.content.lines.is_empty());
    }
}

#[test]
fn json_presentation_preserves_lexemes_and_has_independent_source_and_folds() {
    let dir = tempfile::tempdir().unwrap();
    let path = Path::new("cache.JSON");
    let source =
        r#"{"z":[1.200,-0,1e+40,{},[]],"a":"\"[},\n\\\u4e2d","a":999999999999999999999999}"#;
    fs::write(dir.path().join(path), source).unwrap();
    let doc = files::read_file(dir.path(), path, || false).unwrap();
    assert_eq!(doc.content.lines.len(), 1);
    assert_eq!(doc.content.lines[0].text, source);
    let preview = doc.json.unwrap();
    let lines = preview
        .content
        .lines
        .iter()
        .map(|l| l.text.as_str())
        .collect::<Vec<_>>();
    assert_eq!(
        lines,
        [
            "{",
            r#"  "z": ["#,
            "    1.200,",
            "    -0,",
            "    1e+40,",
            "    {},",
            "    []",
            "  ],",
            r#"  "a": "\"[},\n\\\u4e2d","#,
            r#"  "a": 999999999999999999999999"#,
            "}"
        ]
    );
    assert_eq!(
        preview.folds.into_iter().collect::<Vec<_>>(),
        [(1, 11), (2, 8)]
    );
    assert_eq!(fs::read_to_string(dir.path().join(path)).unwrap(), source);
}

#[test]
fn invalid_partial_or_oversized_json_keeps_readable_source() {
    let dir = tempfile::tempdir().unwrap();
    for (name, source) in [
        ("text.txt", "[1,2]".to_owned()),
        ("invalid.json", r#"{"abc":[1,]}"#.to_owned()),
        ("multiple.json", "{} {}".to_owned()),
        (
            "deep.json",
            format!("{}0{}", "[".repeat(130), "]".repeat(130)),
        ),
        (
            "expanded.json",
            format!("[{}1]", "0,".repeat(files::MAX_LINES)),
        ),
        (
            "partial.json",
            format!("{{}}{}1", "\n".repeat(files::MAX_LINES)),
        ),
    ] {
        fs::write(dir.path().join(name), &source).unwrap();
        let doc = files::read_file(dir.path(), Path::new(name), || false).unwrap();
        assert!(doc.json.is_none(), "{name}");
        assert!(!doc.content.lines.is_empty());
    }
}

#[test]
fn crlf_at_display_boundaries_preserves_bytes_and_source_characters() {
    let dir = tempfile::tempdir().unwrap();
    let path = Path::new("edge.txt");
    for size in [
        files::MAX_CHARS - 2,
        files::MAX_CHARS - 1,
        files::MAX_CHARS,
        files::MAX_CHARS + 1,
        2 * files::MAX_CHARS - 1,
    ] {
        let line = "字".repeat(size);
        let text = format!("{line}\r\nnext\tvalue");
        fs::write(dir.path().join(path), &text).unwrap();
        let doc = files::read_file(dir.path(), path, || false).unwrap();
        assert_eq!(doc.bytes, text.len());
        let lines = &doc.content.lines;
        assert_eq!(lines.len(), size.div_ceil(files::MAX_CHARS) + 1);
        assert_eq!(
            lines[..lines.len() - 1]
                .iter()
                .map(|l| l.text.as_str())
                .collect::<String>(),
            line
        );
        assert_eq!(lines.last().unwrap().text, "next\tvalue");
        assert_eq!(lines.last().unwrap().new, Some(2));
    }
    let path = Path::new("control.json");
    fs::write(dir.path().join(path), "[\"a\u{85}b\"]").unwrap();
    let doc = files::read_file(dir.path(), path, || false).unwrap();
    assert_eq!(doc.json.unwrap().content.lines[1].text, "  \"a\u{85}b\"");
}

#[test]
fn focus_preserves_unchanged_html_but_disk_changes_and_reload_replace_it() {
    let dir = tempfile::tempdir().unwrap();
    let path = Path::new("page.html");
    let mut client = FileClient::new(egui::Context::default());
    client.set_root(Some(dir.path()));
    fs::write(dir.path().join(path), "<main>Hello</main>").unwrap();
    let loaded = |client: &mut FileClient| {
        wait(client, |c| c.file.as_ref().is_some_and(|f| !f.loading));
        client.file.as_ref().unwrap().data.clone().unwrap()
    };
    client.open_file(path);
    let initial = loaded(&mut client);
    client.refresh_on_focus(false);
    assert!(std::sync::Arc::ptr_eq(&initial, &loaded(&mut client)));
    client.reload_file();
    let reloaded = loaded(&mut client);
    assert!(!std::sync::Arc::ptr_eq(&initial, &reloaded));
    fs::write(dir.path().join(path), "<main>Changed</main>").unwrap();
    client.refresh_on_focus(true);
    let changed = loaded(&mut client);
    assert_eq!(changed.content.lines[0].text, "<main>Changed</main>");
}
