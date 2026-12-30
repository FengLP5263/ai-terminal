#![cfg(windows)]
use ai_terminal::{
    discovery::CliSearch,
    git::{self, GitClient, GitError, Snapshot},
};
use std::{
    path::{Path, PathBuf},
    process::Command,
    sync::Arc,
    time::{Duration, Instant},
};

struct Repo {
    root: tempfile::TempDir,
    git: PathBuf,
}
impl Repo {
    fn new() -> Self {
        let repo = Self {
            root: tempfile::tempdir().unwrap(),
            git: CliSearch::current()
                .git()
                .expect("Git for Windows is required for repository regressions"),
        };
        repo.run(&["init", "-b", "main"]);
        repo
    }
    fn dir(&self) -> &Path {
        self.root.path()
    }
    fn run(&self, args: &[&str]) -> String {
        use std::os::windows::process::CommandExt;
        let result = Command::new(&self.git)
            .args([
                "-c",
                "user.name=Fixture",
                "-c",
                "user.email=fixture@example.invalid",
                "-c",
                "commit.gpgsign=false",
                "-c",
                "core.autocrlf=false",
                "-c",
                "core.hooksPath=",
            ])
            .args(args)
            .current_dir(self.dir())
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "NUL")
            .creation_flags(0x08000000)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&result.stderr)
        );
        String::from_utf8_lossy(&result.stdout).trim().into()
    }
    fn write(&self, path: &str, text: impl AsRef<[u8]>) {
        let p = self.dir().join(path);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }
    fn commit(&self, message: &str) {
        self.run(&["add", "--all"]);
        self.run(&["commit", "-m", message]);
    }
    fn snapshot(&self) -> Snapshot {
        git::read(self.dir(), 50).unwrap().unwrap()
    }
}

#[test]
fn net_totals_follow_git_and_exclude_untracked_files() {
    let repo = Repo::new();
    repo.write("文件 space &.txt", "one\ntwo\nthree\n");
    repo.write(".gitignore", "ignored/\n");
    repo.commit("first");
    repo.write("文件 space &.txt", "one\nreplaced\nthree\nadded\n");
    repo.run(&["add", "--all"]);
    repo.write("文件 space &.txt", "one\nfinal\n");
    repo.write("new.txt", "new\nline");
    repo.write("image.bin", [0, 255, 1]);
    repo.write("ignored/cache.txt", "ignore me\n");
    let sub = repo.dir().join("nested");
    std::fs::create_dir(&sub).unwrap();
    let snapshot = git::read(&sub, 50).unwrap().unwrap();
    assert_eq!(snapshot.branch, "main");
    assert_eq!((snapshot.added, snapshot.deleted), (1, 2));
    assert_eq!(snapshot.total_files, 3);
    let tracked = snapshot
        .files
        .iter()
        .find(|f| f.path == "文件 space &.txt")
        .unwrap();
    assert_eq!((tracked.index, tracked.worktree), ('M', 'M'));
    assert_eq!((tracked.added, tracked.deleted), (1, 2));
    assert!(
        snapshot
            .files
            .iter()
            .filter(|f| f.index == '?')
            .all(|f| f.added == 0 && f.deleted == 0 && !f.omitted)
    );
    assert_eq!(snapshot.commits.len(), 1);
}

#[test]
fn unborn_detached_and_branch_history_are_distinct_and_paged() {
    let repo = Repo::new();
    repo.write("new.txt", "initial\n");
    repo.run(&["add", "new.txt"]);
    repo.write("new.txt", "final\nextra\n");
    let unborn = repo.snapshot();
    assert!(unborn.unborn);
    assert_eq!(unborn.branch, "main");
    assert_eq!(unborn.added, 1);
    assert!(unborn.commits.is_empty());
    repo.commit("base");
    let base = repo.run(&["rev-parse", "HEAD"]);
    repo.run(&["switch", "-c", "topic"]);
    repo.write("topic.txt", "topic\n");
    repo.commit("only topic");
    repo.run(&["switch", "main"]);
    repo.write("main.txt", "main\n");
    repo.commit("only main");
    let main = repo.snapshot();
    assert!(!main.commits.iter().any(|c| c.subject == "only topic"));
    let one = git::read(repo.dir(), 1).unwrap().unwrap();
    assert!(one.more);
    assert_eq!(one.commits.len(), 1);
    repo.run(&["merge", "--no-ff", "topic", "-m", "merge topic"]);
    let merged = repo.snapshot();
    assert_eq!(merged.commits[0].parents.len(), 2);
    assert!(merged.commits.iter().any(|c| c.subject == "only topic"));
    repo.run(&["switch", "--detach", &base]);
    let detached = repo.snapshot();
    assert!(detached.detached);
    assert!(!detached.unborn);
    assert!(base.starts_with(&detached.branch));
}

#[test]
fn git_file_metadata_and_non_repository_have_explicit_results() {
    let repo = Repo::new();
    repo.write("file.txt", "line\n");
    repo.commit("initial");
    let external = tempfile::tempdir().unwrap();
    let metadata = external.path().join("metadata");
    repo.run(&["init", "--separate-git-dir", metadata.to_str().unwrap()]);
    assert!(repo.dir().join(".git").is_file());
    assert_eq!(
        repo.snapshot().git_dir.canonicalize().unwrap(),
        metadata.canonicalize().unwrap()
    );
    let not_repo = tempfile::tempdir().unwrap();
    assert!(git::read(not_repo.path(), 50).unwrap().is_none());
}

#[test]
fn untracked_content_size_and_exclusive_locks_do_not_affect_git_totals() {
    use std::os::windows::fs::OpenOptionsExt;
    let repo = Repo::new();
    repo.write("base.txt", "base\n");
    repo.commit("base");
    repo.write("base.txt", "base\nadded\n");
    let large = std::fs::File::create(repo.dir().join("large.txt")).unwrap();
    large.set_len(128 * 1024 * 1024).unwrap();
    drop(large);
    repo.write("locked.txt", "line\n");
    let locked = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(repo.dir().join("locked.txt"))
        .unwrap();
    let snapshot = repo.snapshot();
    assert_eq!(
        (snapshot.added, snapshot.deleted, snapshot.total_files),
        (1, 0, 3)
    );
    assert!(!snapshot.partial);
    assert!(
        snapshot
            .files
            .iter()
            .filter(|f| f.index == '?')
            .all(|f| f.added == 0 && f.deleted == 0 && !f.omitted)
    );
    drop(locked);
}

#[test]
fn more_than_ten_thousand_untracked_files_stay_listed_without_synthetic_line_counts() {
    let repo = Repo::new();
    for index in 0..=git::MAX_WORKTREE_FILES {
        repo.write(&format!("files/{index:05}.txt"), "x\n");
    }
    let snapshot = repo.snapshot();
    assert_eq!(snapshot.total_files, git::MAX_WORKTREE_FILES + 1);
    assert_eq!(snapshot.files.len(), git::MAX_WORKTREE_FILES);
    assert_eq!((snapshot.added, snapshot.deleted), (0, 0));
    assert!(!snapshot.partial);
    assert!(
        snapshot
            .files
            .iter()
            .all(|f| f.index == '?' && f.added == 0 && !f.omitted)
    );
}

#[test]
fn unborn_totals_use_the_git_index_and_untracked_filter_attributes_do_not_warn() {
    let repo = Repo::new();
    repo.write("staged.txt", "index\n");
    repo.run(&["add", "staged.txt"]);
    repo.write("staged.txt", "working\nextra\n");
    repo.write("untracked.txt", "not counted\n");
    repo.write(".gitattributes", "untracked.txt filter=fixture\n");
    repo.run(&[
        "config",
        "filter.fixture.clean",
        "echo invoked > filter-ran; cat",
    ]);
    let s = repo.snapshot();
    assert!(s.unborn && !s.partial);
    assert_eq!((s.added, s.deleted), (1, 0));
    assert!(!repo.dir().join("filter-ran").exists());
}

#[test]
fn switching_repositories_during_large_file_refresh_never_publishes_old_counts() {
    let a = Repo::new();
    let b = Repo::new();
    a.write("large.txt", b"row\n".repeat(8 * 1024 * 1024));
    b.write("new.txt", "new\n");
    let mut client = GitClient::new(egui::Context::default());
    client.set_directory(Some(a.dir()));
    client.refresh();
    client.set_directory(Some(b.dir()));
    let expected = b.dir().canonicalize().unwrap();
    wait(&mut client, |s| {
        s.root.canonicalize().ok().as_ref() == Some(&expected) && s.added == 0
    });
    for _ in 0..10 {
        client.poll();
        assert_eq!(
            client
                .snapshot
                .as_ref()
                .unwrap()
                .root
                .canonicalize()
                .unwrap(),
            expected
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(!client.snapshot.as_ref().unwrap().partial);
}

fn wait(client: &mut GitClient, condition: impl Fn(&Snapshot) -> bool) {
    let until = Instant::now() + Duration::from_secs(15);
    while Instant::now() < until {
        client.poll();
        if let Some(snapshot) = &client.snapshot
            && condition(snapshot)
        {
            return;
        }
        if let Some(error) = &client.error {
            panic!("Git worker failed: {error:?}");
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    panic!("Git worker did not produce the expected snapshot");
}

#[test]
fn notifications_refresh_active_repo_ignore_build_files_and_reject_old_directory_results() {
    let first = Repo::new();
    first.write("one.txt", "first\n");
    first.write(".gitignore", "ignored/\n");
    first.commit("first repo");
    let second = Repo::new();
    second.write("two.txt", "second\n");
    second.commit("second repo");
    let mut client = GitClient::new(egui::Context::default());
    client.set_directory(Some(second.dir()));
    client.set_directory(Some(first.dir()));
    wait(&mut client, |s| s.commits[0].subject == "first repo");
    assert!(client.watching);
    std::thread::sleep(Duration::from_millis(700));
    client.poll();
    let before = client.snapshot.as_ref().unwrap().clone();
    first.write("ignored/cache.txt", "ignored\n");
    std::thread::sleep(Duration::from_millis(900));
    client.poll();
    assert!(
        Arc::ptr_eq(&before, client.snapshot.as_ref().unwrap()),
        "ignored changes must not rescan the repository snapshot"
    );
    // Repeated prompts/focus/panel opens are not repository modifications.
    for _ in 0..20 {
        assert!(!client.refresh_if_needed());
    }
    first.write(".git/logs/probe", "irrelevant reflog\n");
    first.write(".git/FETCH_HEAD", "download metadata\n");
    first.write(".git/index.lock", "temporary lock\n");
    std::thread::sleep(Duration::from_millis(900));
    client.poll();
    assert!(
        Arc::ptr_eq(&before, client.snapshot.as_ref().unwrap()),
        "Unrelated Git metadata triggered a full query"
    );
    std::fs::remove_file(first.dir().join(".git/index.lock")).unwrap();
    first.write("one.txt", "first\nnew line\n");
    wait(&mut client, |s| s.added == 1);
    first.run(&["switch", "-c", "active-branch"]);
    wait(&mut client, |s| s.branch == "active-branch");
    client.set_directory(Some(second.dir()));
    wait(&mut client, |s| s.commits[0].subject == "second repo");
    assert_eq!(client.snapshot.as_ref().unwrap().added, 0);
}

#[test]
fn automatic_refresh_is_coalesced_and_manual_refresh_remains_available() {
    let repo = Repo::new();
    repo.write("one.txt", "one\n");
    repo.commit("initial");
    let mut client = GitClient::new(egui::Context::default());
    client.set_directory(Some(repo.dir()));
    assert!(
        !client.refresh_if_needed(),
        "An in-flight read must not be cancelled by another prompt"
    );
    wait(&mut client, |s| s.commits[0].subject == "initial");
    let snapshot = client.snapshot.as_ref().unwrap().clone();
    for _ in 0..30 {
        assert!(!client.refresh_if_needed());
    }
    client.refresh();
    assert!(client.loading, "Explicit refresh must remain available");
    let until = Instant::now() + Duration::from_secs(10);
    while Instant::now() < until {
        client.poll();
        if !client.loading {
            break;
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    assert!(!Arc::ptr_eq(&snapshot, client.snapshot.as_ref().unwrap()));
    client.watching = false;
    assert!(
        !client.refresh_if_needed(),
        "Missing-watch fallback should be rate limited"
    );
    std::thread::sleep(Duration::from_millis(2100));
    assert!(
        client.refresh_if_needed(),
        "Unmonitored repositories need a fallback read"
    );
    assert!(!client.refresh_if_needed());
}

#[test]
fn oversized_history_fails_boundedly_without_blocking_or_changing_repository() {
    let repo = Repo::new();
    repo.write("one.txt", "one\n");
    repo.run(&["add", "--all"]);
    let message = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(message.path(), vec![b'x'; 2 * 1024 * 1024 + 1000]).unwrap();
    repo.run(&["commit", "-F", message.path().to_str().unwrap()]);
    let until = Instant::now();
    let result = git::read(repo.dir(), 50);
    assert!(until.elapsed() < Duration::from_secs(12));
    assert!(matches!(result,Err(GitError::Command(ref error)) if error.contains("2 MiB")));
    let id = repo.run(&["rev-parse", "HEAD"]);
    assert!(
        matches!(git::read_commit(repo.dir(), &id), Err(GitError::Command(ref error)) if error.contains("2 MiB"))
    );
    assert!(repo.run(&["status", "--porcelain"]).is_empty());
}

#[test]
fn commit_file_cap_is_separate_from_complete_worktree_totals() {
    let repo = Repo::new();
    for i in 0..501 {
        repo.write(&format!("files/{i:03}.txt"), "base\n");
    }
    repo.commit("many files");
    let id = repo.run(&["rev-parse", "HEAD"]);
    let details = git::read_commit(repo.dir(), &id).unwrap();
    assert_eq!(
        (details.files.len(), details.total_files, details.added),
        (500, 501, 501)
    );
    assert!(details.partial);
    for i in 0..501 {
        repo.write(&format!("files/{i:03}.txt"), "base\nadded\n");
    }
    let snapshot = repo.snapshot();
    assert_eq!(snapshot.files.len(), 501);
    assert_eq!(snapshot.total_files, 501);
    assert_eq!((snapshot.added, snapshot.deleted), (501, 0));
    assert!(!snapshot.partial);
}

#[test]
fn reading_status_and_diff_never_executes_configured_content_filters() {
    let repo = Repo::new();
    repo.write("one.txt", "base\n");
    repo.write(".gitattributes", "*.txt filter=fixture\n");
    repo.commit("filter fixture");
    repo.run(&[
        "config",
        "filter.fixture.clean",
        "echo invoked > filter-ran; cat",
    ]);
    repo.run(&[
        "config",
        "filter.fixture.process",
        "echo invoked > filter-ran; exit 1",
    ]);
    repo.run(&["config", "filter.fixture.required", "true"]);
    repo.write("one.txt", "changed\nsecond\n");
    let snapshot = repo.snapshot();
    assert!(!repo.dir().join("filter-ran").exists());
    let patch = git::read_worktree_patch(repo.dir(), "one.txt").unwrap();
    assert!(patch.lines.iter().any(|line| line.text == "changed"));
    assert!(!repo.dir().join("filter-ran").exists());
    assert!(snapshot.partial);
    assert!(
        snapshot
            .files
            .iter()
            .find(|f| f.path == "one.txt")
            .unwrap()
            .omitted
    );
    assert_eq!((snapshot.added, snapshot.deleted), (0, 0));
    assert_eq!(repo.run(&["config", "filter.fixture.required"]), "true");
    repo.run(&["config", "--unset", "filter.fixture.process"]);
    assert!(repo.snapshot().partial);
    assert!(
        !repo.dir().join("filter-ran").exists(),
        "A standalone clean filter must also remain disabled"
    );
}

#[test]
fn working_file_diff_combines_staged_and_unstaged_without_writing_index_or_files() {
    use git::{PatchKind::*, PatchSource};
    let repo = Repo::new();
    let path = "文件 [1].txt";
    repo.write(path, "first\nold second\nold third\nlast\n");
    repo.commit("base");
    repo.write(path, "first\nstaged second\nold third\nlast\n");
    repo.run(&["add", "--", path]);
    repo.write(path, "first\nstaged second\nunstaged third\nlast\n");
    let before = std::fs::read(repo.dir().join(".git/index")).unwrap();
    let contents = std::fs::read(repo.dir().join(path)).unwrap();
    let patch = git::read_worktree_patch(repo.dir(), path).unwrap();
    assert_eq!(patch.source, PatchSource::WorkingTree);
    for (text, kind) in [
        ("first", Context),
        ("old second", Deleted),
        ("staged second", Added),
        ("old third", Deleted),
        ("unstaged third", Added),
        ("last", Context),
    ] {
        assert!(
            patch
                .lines
                .iter()
                .any(|line| line.text == text && line.kind == kind),
            "Missing {kind:?}: {text}"
        );
    }
    assert_eq!(patch.lines.iter().filter(|l| l.kind == Added).count(), 2);
    assert_eq!(patch.lines.iter().filter(|l| l.kind == Deleted).count(), 2);
    assert_eq!(
        std::fs::read(repo.dir().join(".git/index")).unwrap(),
        before
    );
    assert_eq!(std::fs::read(repo.dir().join(path)).unwrap(), contents);
}

#[test]
fn working_files_cover_untracked_unborn_deleted_binary_encoding_and_limits() {
    use git::PatchKind::*;
    let repo = Repo::new();
    let path = "literal [1] 中文.md";
    repo.write(path, "\u{feff}# 中文 🔥\nlast\n");
    repo.write("literal 1 中文.md", "MUST NOT MATCH\n");
    for staged in [false, true] {
        if staged {
            repo.run(&["add", "--", path]);
        }
        let patch = git::read_worktree_patch(repo.dir(), path).unwrap();
        assert_eq!(patch.lines.len(), 2);
        assert_eq!(patch.lines[0].text, "# 中文 🔥");
        assert!(
            patch
                .lines
                .iter()
                .all(|l| l.kind == Added && l.old.is_none())
        );
        assert_eq!(patch.lines[1].new, Some(2));
    }
    repo.commit("root");
    std::fs::remove_file(repo.dir().join(path)).unwrap();
    for staged in [false, true] {
        if staged {
            repo.run(&["add", "--", path]);
        }
        let patch = git::read_worktree_patch(repo.dir(), path).unwrap();
        assert!(
            patch
                .lines
                .iter()
                .filter(|l| git::syntax::is_file_line(l))
                .all(|l| l.kind == Deleted && l.new.is_none())
        );
        assert!(patch.lines.iter().any(|l| l.text == "last"));
    }
    // Recreated after an indexed deletion: the index must not hide its new contents.
    repo.write(path, "replacement\n");
    let patch = git::read_worktree_patch(repo.dir(), path).unwrap();
    assert!(
        patch
            .lines
            .iter()
            .any(|l| l.kind == Deleted && l.text == "last")
    );
    assert!(
        patch
            .lines
            .iter()
            .any(|l| l.kind == Added && l.text == "replacement")
    );
    repo.write("raw.bin", [0, 0xff]);
    assert!(
        git::read_worktree_patch(repo.dir(), "raw.bin")
            .unwrap()
            .binary
    );
    repo.write("bad.txt", [0xff, 0xfe]);
    assert_eq!(
        git::read_worktree_patch(repo.dir(), "bad.txt").unwrap_err(),
        GitError::InvalidUtf8
    );
    repo.write("big.txt", vec![b'x'; 2 * 1024 * 1024 + 1]);
    assert!(
        matches!(git::read_worktree_patch(repo.dir(),"big.txt"),Err(GitError::Command(s)) if s.contains("2 MiB"))
    );
    repo.write("many.txt", "line\n".repeat(20_010));
    let patch = git::read_worktree_patch(repo.dir(), "many.txt").unwrap();
    assert!(patch.partial);
    assert_eq!(patch.lines.len(), 20_000);
    for path in ["../outside.txt", "C:/outside.txt", "bad\0.txt", ""] {
        assert!(git::read_worktree_patch(repo.dir(), path).is_err());
    }
}

#[test]
fn working_diff_worker_reuses_refreshes_and_cancels_with_its_repository() {
    use git::PatchSource;
    let repo = Repo::new();
    repo.write("live.txt", "base\n");
    repo.commit("base");
    repo.write("live.txt", "first view\n");
    let mut client = GitClient::new(egui::Context::default());
    client.set_directory(Some(repo.dir()));
    wait(&mut client, |s| {
        s.files.iter().any(|f| f.path == "live.txt")
    });
    client.open_file(PatchSource::WorkingTree, "missing.txt");
    assert!(
        client.patch.is_none(),
        "Only listed working files may be opened"
    );
    client.open_file(PatchSource::WorkingTree, "live.txt");
    let await_text = |client: &mut GitClient, text: &str| {
        let until = Instant::now() + Duration::from_secs(10);
        loop {
            client.poll();
            if let Some(patch) = &client.patch {
                assert!(patch.error.is_none(), "{:?}", patch.error);
                if !patch.loading
                    && patch
                        .data
                        .as_ref()
                        .is_some_and(|p| p.lines.iter().any(|l| l.text == text))
                {
                    break;
                }
            }
            assert!(Instant::now() < until, "Working file result timed out");
            std::thread::sleep(Duration::from_millis(20));
        }
    };
    await_text(&mut client, "first view");
    let first = client.patch.as_ref().unwrap().data.clone().unwrap();
    client.open_file(PatchSource::WorkingTree, "live.txt");
    assert!(Arc::ptr_eq(
        &first,
        client.patch.as_ref().unwrap().data.as_ref().unwrap()
    ));
    repo.write("live.txt", "second view\n");
    client.refresh();
    await_text(&mut client, "second view");
    // Only an event/manual query refreshes it; the UI is not a polling source.
    let second = client.patch.as_ref().unwrap().data.clone().unwrap();
    for _ in 0..20 {
        client.poll();
    }
    assert!(Arc::ptr_eq(
        &second,
        client.patch.as_ref().unwrap().data.as_ref().unwrap()
    ));
    repo.write("live.txt", "base\n");
    client.refresh();
    wait(&mut client, |s| s.files.is_empty());
    assert!(
        client.patch.is_none(),
        "Reverting the file clears the obsolete diff"
    );
    repo.write("live.txt", "pending\n");
    client.refresh();
    wait(&mut client, |s| !s.files.is_empty());
    client.open_file(PatchSource::WorkingTree, "live.txt");
    client.set_directory(None);
    client.poll();
    assert!(client.patch.is_none());
}

#[test]
fn commit_inspection_covers_root_binary_rename_empty_and_message_without_worktree_changes() {
    let repo = Repo::new();
    repo.write("原始文件.txt", "one\ntwo\n");
    repo.write("binary.bin", [0, 1, 2]);
    repo.commit("initial files");
    let root_id = repo.run(&["rev-parse", "HEAD"]);
    let initial = git::read_commit(repo.dir(), &root_id).unwrap();
    assert!(initial.parents.is_empty());
    assert_eq!(
        (initial.total_files, initial.added, initial.deleted),
        (2, 2, 0)
    );
    assert!(
        initial
            .files
            .iter()
            .any(|f| f.path == "binary.bin" && f.binary && f.status == 'A')
    );
    assert!(
        initial
            .files
            .iter()
            .any(|f| f.path == "原始文件.txt" && f.added == 2)
    );
    repo.run(&["mv", "原始文件.txt", "renamed.txt"]);
    repo.write("binary.bin", [0, 4, 5]);
    repo.run(&["add", "--all"]);
    repo.run(&[
        "commit",
        "-m",
        "rename and binary",
        "-m",
        "Detailed body for the hover card.",
    ]);
    let id = repo.run(&["rev-parse", "HEAD"]);
    // Repository programs must not run even when inspecting committed blobs.
    repo.run(&["config", "diff.external", "echo invoked > external-ran"]);
    repo.run(&[
        "config",
        "filter.fixture.clean",
        "echo invoked > filter-ran; cat",
    ]);
    repo.write(".gitattributes", "* filter=fixture\n");
    repo.write(
        "renamed.txt",
        "Uncommitted contents must not affect this query.\n",
    );
    let details = git::read_commit(repo.dir(), &id).unwrap();
    assert_eq!(details.parents, vec![root_id]);
    assert!(
        details
            .message
            .contains("Detailed body for the hover card.")
    );
    assert_eq!(
        (details.total_files, details.added, details.deleted),
        (3, 2, 2)
    );
    assert!(
        details
            .files
            .iter()
            .any(|f| f.path == "原始文件.txt" && f.status == 'D' && f.deleted == 2)
    );
    assert!(
        details
            .files
            .iter()
            .any(|f| f.path == "renamed.txt" && f.status == 'A' && f.added == 2)
    );
    assert!(!repo.dir().join("external-ran").exists());
    assert!(!repo.dir().join("filter-ran").exists());
    assert!(git::read_commit(repo.dir(), "--all").is_err());
    repo.run(&["config", "--unset", "filter.fixture.clean"]);
    repo.run(&["commit", "--allow-empty", "-m", "empty"]);
    let empty_id = repo.run(&["rev-parse", "HEAD"]);
    let empty = git::read_commit(repo.dir(), &empty_id).unwrap();
    assert_eq!((empty.total_files, empty.added, empty.deleted), (0, 0, 0));
    assert!(empty.files.is_empty());
}

#[test]
fn merge_inspection_is_against_first_parent_and_directory_switch_cancels_old_details() {
    let repo = Repo::new();
    repo.write("base.txt", "base\n");
    repo.commit("base");
    repo.run(&["switch", "-c", "topic"]);
    repo.write("topic.txt", "topic\n");
    repo.commit("topic change");
    repo.run(&["switch", "main"]);
    repo.write("main.txt", "main\n");
    repo.commit("main change");
    repo.run(&["merge", "--no-ff", "topic", "-m", "merge topic"]);
    let id = repo.run(&["rev-parse", "HEAD"]);
    let details = git::read_commit(repo.dir(), &id).unwrap();
    assert_eq!(details.parents.len(), 2);
    assert_eq!(
        (details.total_files, details.added, details.deleted),
        (1, 1, 0)
    );
    assert_eq!(details.files[0].path, "topic.txt");
    let second = Repo::new();
    second.write("second.txt", "second\n");
    second.commit("second repository");
    let mut client = GitClient::new(egui::Context::default());
    client.set_directory(Some(repo.dir()));
    wait(&mut client, |s| s.commits[0].id == id);
    client.inspect(&id);
    let until = Instant::now() + Duration::from_secs(10);
    while client.inspection.as_ref().is_none_or(|i| i.loading) && Instant::now() < until {
        client.poll();
        std::thread::sleep(Duration::from_millis(20));
    }
    let first = client
        .inspection
        .as_ref()
        .unwrap()
        .data
        .as_ref()
        .unwrap()
        .clone();
    client.inspect(&id);
    assert!(Arc::ptr_eq(
        &first,
        client.inspection.as_ref().unwrap().data.as_ref().unwrap()
    ));
    client.inspect(&client.snapshot.as_ref().unwrap().commits[1].id.clone());
    client.set_directory(Some(second.dir()));
    wait(&mut client, |s| s.commits[0].subject == "second repository");
    assert!(
        client.inspection.is_none(),
        "Old repository details leaked after switching"
    );
    client.inspect(&id);
    assert!(
        client.inspection.is_none(),
        "An unrelated commit must not be queried"
    );
}

#[test]
fn file_diffs_read_committed_content_with_literal_paths_and_correct_numbers() {
    use git::PatchKind;
    let repo = Repo::new();
    let file = "中文 [data].txt";
    repo.write(file, "old\nkeep\nlast");
    repo.write("binary.bin", b"\0old");
    repo.commit("base");
    let root = repo.run(&["rev-parse", "HEAD"]);
    let patch = git::read_patch(repo.dir(), &root, file).unwrap();
    assert!(patch.base_commit.is_none());
    assert!(patch.lines.iter().any(|l| l.kind == PatchKind::Added
        && l.new == Some(1)
        && l.old.is_none()
        && l.text == "old"));
    repo.write(file, "new\nkeep\nlast\nextra\n");
    repo.write("binary.bin", b"\0new");
    repo.commit("edit");
    let id = repo.run(&["rev-parse", "HEAD"]);
    repo.write(file, "UNCOMMITTED SECRET MUST NOT APPEAR\n");
    repo.run(&[
        "config",
        "diff.external",
        "cmd /c echo external > external-ran",
    ]);
    repo.run(&[
        "config",
        "diff.fixture.textconv",
        "cmd /c echo textconv > textconv-ran",
    ]);
    repo.write(".gitattributes", "* diff=fixture\n");
    let patch = git::read_patch(repo.dir(), &id, file).unwrap();
    assert!(!patch.binary && !patch.partial && !patch.first_parent);
    assert_eq!(patch.base_commit.as_deref(), Some(root.as_str()));
    assert!(patch.lines.iter().any(|l| l.kind == PatchKind::Deleted
        && l.old == Some(1)
        && l.new.is_none()
        && l.text == "old"));
    assert!(
        patch
            .lines
            .iter()
            .any(|l| l.kind == PatchKind::Added && l.new == Some(1) && l.text == "new")
    );
    assert!(patch.lines.iter().any(|l| l.kind == PatchKind::Context
        && l.old == Some(2)
        && l.new == Some(2)
        && l.text == "keep"));
    assert!(!patch.lines.iter().any(|l| l.text.contains("SECRET")));
    assert!(
        git::read_patch(repo.dir(), &id, "binary.bin")
            .unwrap()
            .binary
    );
    assert!(!repo.dir().join("external-ran").exists() && !repo.dir().join("textconv-ran").exists());
    assert!(git::read_patch(repo.dir(), "--all", file).is_err());
    assert!(git::read_patch(repo.dir(), &id, "invalid\0path").is_err());
    // A literal wildcard path must not accidentally include other files.
    assert!(
        git::read_patch(repo.dir(), &id, "*.bin")
            .unwrap()
            .lines
            .is_empty()
    );
}

#[test]
fn file_view_includes_unchanged_first_and_last_lines_around_a_middle_edit() {
    use git::PatchKind;
    let repo = Repo::new();
    let original: String = (1..=100).map(|n| format!("line {n}\n")).collect();
    repo.write("complete.txt", &original);
    repo.write("binary.bin", b"\0binary");
    repo.commit("complete original");
    repo.write(
        "complete.txt",
        original.replace("line 50\n", "edited line 50\n"),
    );
    repo.commit("edit middle");
    let patch = git::read_patch(
        repo.dir(),
        &repo.run(&["rev-parse", "HEAD"]),
        "complete.txt",
    )
    .unwrap();
    assert!(!patch.partial);
    assert!(patch.lines.iter().any(|l| l.kind == PatchKind::Context
        && l.old == Some(1)
        && l.new == Some(1)
        && l.text == "line 1"));
    assert!(
        patch
            .lines
            .iter()
            .any(|l| l.kind == PatchKind::Deleted && l.old == Some(50) && l.text == "line 50")
    );
    assert!(
        patch
            .lines
            .iter()
            .any(|l| l.kind == PatchKind::Added && l.new == Some(50) && l.text == "edited line 50")
    );
    assert!(patch.lines.iter().any(|l| l.kind == PatchKind::Context
        && l.old == Some(100)
        && l.new == Some(100)
        && l.text == "line 100"));
    let new_lines: Vec<_> = patch.lines.iter().filter_map(|l| l.new).collect();
    assert_eq!(new_lines, (1..=100).collect::<Vec<_>>());
    repo.run(&["update-index", "--chmod=+x", "complete.txt"]);
    repo.run(&["update-index", "--chmod=+x", "binary.bin"]);
    repo.run(&["commit", "-m", "mode only"]);
    let mode = git::read_patch(
        repo.dir(),
        &repo.run(&["rev-parse", "HEAD"]),
        "complete.txt",
    )
    .unwrap();
    assert!(
        mode.lines
            .iter()
            .any(|l| l.text == "line 1" && l.new == Some(1))
    );
    assert!(
        mode.lines
            .iter()
            .any(|l| l.text == "line 100" && l.new == Some(100))
    );
    assert!(
        !mode
            .lines
            .iter()
            .any(|l| matches!(l.kind, PatchKind::Added | PatchKind::Deleted))
    );
    let binary =
        git::read_patch(repo.dir(), &repo.run(&["rev-parse", "HEAD"]), "binary.bin").unwrap();
    assert!(binary.binary && !binary.lines.iter().any(|l| l.text.contains('\0')));
}

#[test]
fn file_view_preserves_utf8_and_reports_invalid_bytes_without_guessing_repairs() {
    let repo = Repo::new();
    let correct = "{\n  \"text\": \"中文、café 与 😀\"\n}\n";
    let mut bom = vec![0xef, 0xbb, 0xbf];
    bom.extend_from_slice(correct.as_bytes());
    repo.write("bom.json", bom);
    let historical = "{\"text\":\"ä¸\u{ad}æ–‡??\",\"escaped\":\"\\u0085\"}\n";
    repo.write("historical.json", historical);
    repo.write("legacy.txt", [0xd6, 0xd0, 0xce, 0xc4, b'\n']);
    repo.commit("encoding fixtures");
    let id = repo.run(&["rev-parse", "HEAD"]);
    let patch = git::read_patch(repo.dir(), &id, "bom.json").unwrap();
    let text = patch
        .lines
        .iter()
        .filter(|l| l.new.is_some())
        .map(|l| l.text.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    assert_eq!(text, correct.trim_end());
    assert!(!text.contains('\u{fffd}'));
    assert!(!text.contains('\u{feff}'));
    let patch = git::read_patch(repo.dir(), &id, "historical.json").unwrap();
    assert!(
        patch.lines.iter().any(|l| l.text == historical.trim_end()),
        "valid UTF-8 source must not be guessed or rewritten"
    );
    assert_eq!(
        git::read_patch(repo.dir(), &id, "legacy.txt").unwrap_err(),
        GitError::InvalidUtf8
    );
}

#[test]
fn file_diff_worker_handles_merge_limits_reuse_and_old_repository_cancellation() {
    let repo = Repo::new();
    repo.write("base.txt", "base\n");
    repo.commit("base");
    repo.run(&["switch", "-c", "topic"]);
    repo.write("topic.txt", "topic\n");
    repo.commit("topic");
    repo.run(&["switch", "main"]);
    repo.write("main.txt", "main\n");
    repo.commit("main");
    repo.run(&["merge", "--no-ff", "topic", "-m", "merge"]);
    let id = repo.run(&["rev-parse", "HEAD"]);
    let patch = git::read_patch(repo.dir(), &id, "topic.txt").unwrap();
    assert!(patch.first_parent && patch.lines.iter().any(|l| l.text == "topic"));
    assert_eq!(patch.base_commit, Some(repo.run(&["rev-parse", "HEAD^1"])));
    assert!(
        git::read_patch(repo.dir(), &id, "main.txt")
            .unwrap()
            .lines
            .is_empty()
    );
    let mut client = GitClient::new(egui::Context::default());
    client.set_directory(Some(repo.dir()));
    wait(&mut client, |s| s.commits[0].id == id);
    client.open_patch(&id, "topic.txt");
    let until = Instant::now() + Duration::from_secs(10);
    while client.patch.as_ref().is_none_or(|p| p.loading) && Instant::now() < until {
        client.poll();
        std::thread::sleep(Duration::from_millis(20));
    }
    let first = client
        .patch
        .as_ref()
        .unwrap()
        .data
        .as_ref()
        .unwrap()
        .clone();
    client.open_patch(&id, "topic.txt");
    assert!(Arc::ptr_eq(
        &first,
        client.patch.as_ref().unwrap().data.as_ref().unwrap()
    ));
    client.open_patch(&id, "base.txt");
    client.set_directory(None);
    client.poll();
    assert!(client.patch.is_none());
    repo.write("large.txt", "line\n".repeat(20_100));
    repo.commit("large");
    let large =
        git::read_patch(repo.dir(), &repo.run(&["rev-parse", "HEAD"]), "large.txt").unwrap();
    assert!(large.partial);
    assert_eq!(large.lines.len(), 20_000);
    repo.write("wide.txt", "x".repeat(5000));
    repo.commit("wide");
    let wide = git::read_patch(repo.dir(), &repo.run(&["rev-parse", "HEAD"]), "wide.txt").unwrap();
    assert!(wide.partial && wide.lines.iter().all(|l| l.text.chars().count() <= 4001));
}

#[test]
fn file_and_git_tabs_keep_distinct_revisions_and_restore_a_session() {
    use ai_terminal::{
        appearance, git::PatchSource, i18n, project_files::FileClient, project_ui::FileView,
    };
    let repo = Repo::new();
    let path = "src/demo.txt";
    repo.write(path, "first\n");
    repo.commit("First file revision");
    repo.write(path, "second\n");
    repo.commit("Second file revision");
    repo.write(path, "local working copy\n");

    let ctx = egui::Context::default();
    appearance::setup(&ctx);
    i18n::apply(&ctx, i18n::Language::En);
    let mut git = GitClient::new(ctx.clone());
    let snapshot = Arc::new(repo.snapshot());
    let first = snapshot.commits[1].id.clone();
    let second = snapshot.commits[0].id.clone();
    git.snapshot = Some(snapshot.clone());
    let mut files = FileClient::new(ctx.clone());
    files.set_root(Some(&snapshot.root));
    let mut view = FileView::default();

    // A pending file and a diff share one temporary slot in both directions.
    view.open_document(&ctx, &mut files, Some(&mut git), Path::new(path));
    view.open_diff(&ctx, &mut files, &mut git, PatchSource::WorkingTree, path);
    assert!(view.preview_tab());
    view.open_document(&ctx, &mut files, Some(&mut git), Path::new(path));
    assert!(git.patch.is_none());
    assert!(view.close_document(&ctx, &mut files, Some(&mut git), false));
    assert!(!view.has_documents());

    view.open_document(&ctx, &mut files, Some(&mut git), Path::new(path));
    assert!(view.pin_document(&ctx, &files));
    view.open_diff(
        &ctx,
        &mut files,
        &mut git,
        PatchSource::Commit(first.clone()),
        path,
    );
    assert!(view.pin_document(&ctx, &files));
    view.open_diff(
        &ctx,
        &mut files,
        &mut git,
        PatchSource::Commit(second.clone()),
        path,
    );
    assert!(view.pin_document(&ctx, &files));
    view.open_diff(&ctx, &mut files, &mut git, PatchSource::WorkingTree, path);
    assert!(files.file.is_none());
    assert_eq!(git.patch.as_ref().unwrap().source, PatchSource::WorkingTree);

    assert!(view.preview_tab());
    assert!(view.pin_document(&ctx, &files));
    // Reopening an existing revision selects it instead of adding another tab.
    view.open_diff(
        &ctx,
        &mut files,
        &mut git,
        PatchSource::Commit(first.clone()),
        path,
    );
    let deadline = Instant::now() + Duration::from_secs(8);
    while git.patch.as_ref().is_some_and(|p| p.loading) {
        git.poll();
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
    let patch = git.patch.as_ref().unwrap();
    assert_eq!(patch.source, PatchSource::Commit(first.clone()));
    assert!(
        patch
            .data
            .as_ref()
            .unwrap()
            .lines
            .iter()
            .any(|line| line.text == "first")
    );

    let output = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1100.0, 700.0),
            )),
            ..Default::default()
        },
        |ui| assert!(view.document(ui, &mut files, Some(&mut git))),
    );
    // The breadcrumb now paints the leaf separately from its parent folder.
    // Distinguish that label from the four revision tabs on the first row.
    let labels = output
        .shapes
        .iter()
        .filter_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.job.text == "demo.txt" => {
                Some(text.visual_bounding_rect().center().y)
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    let first_row = labels.iter().copied().reduce(f32::min).unwrap();
    let tabs = labels
        .iter()
        .filter(|&&y| (y - first_row).abs() < 1.0)
        .count();
    assert_eq!(tabs, 4, "ordinary, two revisions, and working tree");
    assert_eq!(labels.len() - tabs, 1, "one leaf in the diff breadcrumb");

    let saved = view
        .take_documents(&ctx, &mut files, Some(&mut git))
        .unwrap();
    git.close_patch();
    git.snapshot = None;
    git.loading = true;
    view.restore_documents(saved, &mut files, Some(&mut git));
    assert!(view.has_documents() && git.patch.is_none());
    // The older commit may no longer be in the first page when revisiting a session.
    let mut refreshed = (*snapshot).clone();
    refreshed.commits.retain(|commit| commit.id != first);
    git.snapshot = Some(Arc::new(refreshed));
    git.loading = false;
    view.update_documents(&mut files, Some(&mut git));
    assert_eq!(
        git.patch.as_ref().unwrap().source,
        PatchSource::Commit(first)
    );

    view.close_document(&ctx, &mut files, Some(&mut git), true);
    assert_eq!(
        git.patch.as_ref().unwrap().source,
        PatchSource::Commit(second)
    );
    view.close_document(&ctx, &mut files, Some(&mut git), true);
    assert_eq!(git.patch.as_ref().unwrap().source, PatchSource::WorkingTree);
    view.close_document(&ctx, &mut files, Some(&mut git), true);
    assert!(git.patch.is_none());
    assert_eq!(files.file.as_ref().unwrap().path, Path::new(path));
    view.close_document(&ctx, &mut files, Some(&mut git), false);
    assert!(!view.has_documents() && files.file.is_none());
}

#[test]
fn block_edits_preserve_staging_and_reject_stale_worktrees() {
    use git::BlockAction::*;
    let repo = Repo::new();
    repo.run(&["config", "core.autocrlf", "false"]);
    let name = "docs/中文 sample.txt";
    repo.write(name, "A\nsame\nold\nsame\nold\n");
    repo.commit("base");
    let work = "a\nextra\nsame\nold\nsame\nnew";
    repo.write(name, work);
    let changes = || {
        git::read_worktree_patch(repo.dir(), name)
            .unwrap()
            .changes
            .unwrap()
    };
    let edit = |id, op| git::apply_block(repo.dir(), name, &changes().revision, id, op).unwrap();
    let initial = changes();
    assert_eq!(initial.blocks.len(), 2);
    edit(1, Stage);
    assert_eq!(
        repo.run(&["show", &format!(":{name}")]),
        "a\nextra\nsame\nold\nsame\nold"
    );
    assert!(git::apply_block(repo.dir(), name, &initial.revision, 2, Stage).is_err());
    edit(2, Stage);
    assert_eq!(repo.run(&["show", &format!(":{name}")]), work);
    edit(1, Unstage);
    assert_eq!(
        repo.run(&["show", &format!(":{name}")]),
        "A\nsame\nold\nsame\nnew"
    );
    assert_eq!(
        std::fs::read_to_string(repo.dir().join(name)).unwrap(),
        work
    );
    edit(1, Restore);
    assert_eq!(
        std::fs::read_to_string(repo.dir().join(name)).unwrap(),
        "A\nsame\nold\nsame\nnew"
    );
    let stale = changes();
    repo.write(name, "edited elsewhere\n");
    assert!(git::apply_block(repo.dir(), name, &stale.revision, 1, Restore).is_err());
    assert_eq!(
        std::fs::read_to_string(repo.dir().join(name)).unwrap(),
        "edited elsewhere\n"
    );
}

#[test]
fn block_edits_handle_new_deleted_and_overlapping_changes() {
    use git::BlockAction::*;
    let repo = Repo::new();
    // An LF-only working file is valid even if --no-index emits a CRLF warning.
    repo.run(&["config", "core.autocrlf", "true"]);
    let name = "new file.txt";
    let changes = || {
        git::read_worktree_patch(repo.dir(), name)
            .unwrap()
            .changes
            .unwrap()
    };
    let edit = |op| git::apply_block(repo.dir(), name, &changes().revision, 1, op).unwrap();
    repo.write(name, "ü\ntext\n");
    edit(Stage);
    assert_eq!(repo.run(&["show", ":new file.txt"]), "ü\ntext");
    edit(Unstage);
    assert!(repo.run(&["ls-files"]).is_empty());
    repo.run(&["config", "core.autocrlf", "false"]);
    repo.commit("base");
    repo.write(name, "in index\ntext\n");
    repo.run(&["add", name]);
    repo.write(name, "other\ntext\n");
    assert_eq!(changes().blocks[0].index_action, None);
    assert!(git::apply_block(repo.dir(), name, &changes().revision, 1, Stage).is_err());
    edit(Restore);
    assert_eq!(repo.run(&["show", ":new file.txt"]), "in index\ntext");
    repo.run(&["add", name]);
    std::fs::remove_file(repo.dir().join(name)).unwrap();
    edit(Stage);
    assert!(repo.run(&["ls-files"]).is_empty());
    edit(Unstage);
    edit(Restore);
    assert_eq!(
        std::fs::read_to_string(repo.dir().join(name)).unwrap(),
        "ü\ntext\n"
    );
}

#[test]
fn split_block_tools_stay_aligned_and_apply_only_on_release() {
    use ai_terminal::{
        appearance,
        git_ui::diff,
        i18n::{self, Language},
    };
    use egui::{Event, Pos2, Rect, Shape, vec2};
    let repo = Repo::new();
    let name = "sample.txt";
    repo.run(&["config", "core.autocrlf", "false"]);
    repo.write(name, "before\nmiddle\nafter\n");
    repo.commit("original");
    let work = "before\nalpha\nbeta\ngamma\nmiddle\nafter\n";
    repo.write(name, work);
    let text = |out: &egui::FullOutput, label: &str| {
        out.shapes
            .iter()
            .find_map(|s| match &s.shape {
                Shape::Text(t) if t.galley.text() == label => {
                    Some(Rect::from_min_size(t.pos, t.galley.size()))
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("missing {label}"))
    };
    let icons = |out: &egui::FullOutput| {
        out.shapes
            .iter()
            .filter_map(|s| match &s.shape {
                Shape::Rect(r)
                    if (r.rect.width() - 20.).abs() < 0.01
                        && (r.rect.height() - 36.).abs() < 0.01 =>
                {
                    Some(r.rect)
                }
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let mut expected = git::BlockAction::Stage;
    for (zoom, language) in [(1.0, Language::En), (1.14, Language::ZhCn)] {
        let ctx = egui::Context::default();
        appearance::setup(&ctx);
        i18n::apply(&ctx, language);
        ctx.set_zoom_factor(zoom);
        let mut client = GitClient::new(ctx.clone());
        client.snapshot = Some(Arc::new(repo.snapshot()));
        let patch = git::read_worktree_patch(repo.dir(), name).unwrap();
        assert_eq!(
            patch.changes.as_ref().unwrap().blocks[0].index_action,
            Some(expected)
        );
        client.patch = Some(git::PatchResult {
            source: git::PatchSource::WorkingTree,
            path: name.into(),
            data: Some(Arc::new(patch)),
            loading: false,
            error: None,
        });
        let frame = |client: &mut GitClient, events| {
            ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1250., 520.))),
                    events,
                    ..Default::default()
                },
                |ui| {
                    diff::show_current(ui, client);
                },
            )
        };
        let click = |pos, pressed| {
            vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ]
        };
        frame(&mut client, vec![]);
        let start = frame(&mut client, vec![]);
        assert!(icons(&start).is_empty());
        let beta = text(&start, "beta");
        let stripes=start.shapes.iter().filter(|s|matches!(&s.shape,Shape::LineSegment{points:[a,b],..} if (a.y-b.y).abs()>10. && (a.x-b.x).abs()>10. && a.x<beta.left())).count();
        assert!(stripes > 10, "missing hatching");
        let hover = frame(&mut client, vec![Event::PointerMoved(beta.center())]);
        let tools = icons(&hover);
        assert_eq!(tools.len(), 1);
        let toolbar = tools[0];
        let buttons = [
            toolbar.with_max_y(toolbar.center().y),
            toolbar.with_min_y(toolbar.center().y),
        ];
        assert!((buttons[0].bottom() - beta.center().y).abs() < 4.);
        for rect in &buttons {
            let pos = rect.center();
            for events in [vec![Event::PointerMoved(pos)], vec![], click(pos, true)] {
                let out = frame(&mut client, events);
                assert_eq!(icons(&out), tools);
                assert_eq!(text(&out, "beta"), beta);
                assert!(client.block_result.is_none());
            }
            frame(&mut client, click(pos, false));
            if rect == &buttons[0] {
                assert!(client.block_result.is_none());
                let modal = frame(&mut client, vec![]);
                text(&modal, i18n::tr(&ctx, "还原此块？", "Restore this block?"));
                frame(
                    &mut client,
                    vec![Event::Key {
                        key: egui::Key::Escape,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: egui::Modifiers::NONE,
                    }],
                );
                let gone = frame(&mut client, vec![Event::PointerGone]);
                assert!(icons(&gone).is_empty());
                frame(&mut client, vec![Event::PointerMoved(beta.center())]);
            }
        }
        let result = client.block_result.as_ref().expect("index action queued");
        assert_eq!(result.action, expected);
        assert!(result.pending);
        let deadline = Instant::now() + Duration::from_secs(25);
        while client.block_result.as_ref().unwrap().pending {
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(15));
            client.poll();
        }
        assert_eq!(client.block_result.as_ref().unwrap().error, None);
        assert_eq!(
            std::fs::read_to_string(repo.dir().join(name)).unwrap(),
            work
        );
        expected = git::BlockAction::Unstage;
    }
    assert!(repo.run(&["diff", "--cached"]).is_empty());
}

#[test]
fn block_edits_keep_crlf_and_adjacent_context_for_insertions_and_deletions() {
    use git::BlockAction::*;
    let repo = Repo::new();
    repo.run(&["config", "core.autocrlf", "false"]);
    let name = "dir/changes.txt";
    let original = "\u{feff}one\r\nsame\r\nremoved\r\nsame\r\nlast";
    repo.write(name, original);
    repo.commit("base");
    repo.write(name, "\u{feff}one\r\nadded\r\nsame\r\nsame\r\nlast");
    let edit = |id, op| {
        let changes = git::read_worktree_patch(repo.dir(), name)
            .unwrap()
            .changes
            .unwrap();
        git::apply_block(&repo.dir().join("dir"), name, &changes.revision, id, op).unwrap()
    };
    edit(2, Stage);
    assert_eq!(
        repo.run(&["show", ":dir/changes.txt"]),
        "\u{feff}one\r\nsame\r\nsame\r\nlast"
    );
    edit(1, Stage);
    edit(2, Unstage);
    assert_eq!(
        repo.run(&["show", ":dir/changes.txt"]),
        "\u{feff}one\r\nadded\r\nsame\r\nremoved\r\nsame\r\nlast"
    );
    edit(2, Restore);
    edit(1, Restore);
    assert_eq!(
        std::fs::read_to_string(repo.dir().join(name)).unwrap(),
        original
    );
}
