use super::package;
use std::{
    fs,
    io::{self, Cursor, Write},
};
use zip::write::SimpleFileOptions;

fn fixture(version: &str, payload: &[u8], checksum: &[u8]) -> Vec<u8> {
    let mut archive = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let mut records = serde_json::Map::new();
    let licenses = "licenses/two-face-0.5.2+bat-0.26.1/LICENSE-MIT";
    for name in package::RUNTIME.into_iter().chain([licenses]) {
        archive
            .start_file(name, SimpleFileOptions::default())
            .unwrap();
        archive.write_all(payload).unwrap();
        records.insert(
            name.into(),
            serde_json::json!({
                "bytes": payload.len(), "sha256": package::digest(checksum).unwrap()
            }),
        );
    }
    archive
        .start_file("manifest.json", SimpleFileOptions::default())
        .unwrap();
    serde_json::to_writer(
        &mut archive,
        &serde_json::json!({
            "version": version, "platform": "windows-x64", "format_version": 2,
            "dirty": false, "files": records,
        }),
    )
    .unwrap();
    archive.finish().unwrap().into_inner()
}

#[test]
fn verifies_package_before_activation_and_detects_later_runtime_damage() {
    let version = semver::Version::new(0, 17, 0);
    let root = tempfile::tempdir().unwrap();
    let stage = root.path().join("candidate");
    fs::create_dir(&stage).unwrap();
    let current = root.path().join("ai-terminal.exe");
    fs::write(&current, b"existing launcher").unwrap();

    let bad = fixture("0.17.0", b"bad", b"good");
    assert!(package::extract(bad, &version, &stage, false).is_err());
    assert!(!stage.join("manifest.json").exists());
    assert_eq!(fs::read(&current).unwrap(), b"existing launcher");

    let valid = fixture("0.17.0", b"new", b"new");
    package::extract(valid, &version, &stage, false).unwrap();
    assert!(
        stage
            .join("licenses/two-face-0.5.2+bat-0.26.1/LICENSE-MIT")
            .is_file()
    );
    assert!(package::verify_runtime(&stage, &version, false).is_ok());
    assert!(package::verify_runtime(&stage, &semver::Version::new(0, 18, 0), false).is_err());
    fs::write(stage.join("OpenConsole.exe"), b"old").unwrap();
    assert!(package::verify_runtime(&stage, &version, false).is_err());
    assert_eq!(fs::read(&current).unwrap(), b"existing launcher");
}

fn check_result(updater: &mut super::Updater, result: io::Result<Option<super::Offer>>) {
    let (sender, receiver) = super::mpsc::sync_channel(1);
    assert!(sender.send(result).is_ok());
    updater.task = Some(super::Task::Check(receiver));
}

fn update_offer(version: &str, current: &super::Version, incomplete: bool) -> super::Offer {
    let manifest = serde_json::json!({
        "schema_version": 1, "version": version, "dirty": false,
        "notes": {"zh_cn": "", "en": ""},
        "name": format!("ai-terminal-v{version}-windows-x64-sample.zip"),
        "size": 1024, "sha256": "a".repeat(64)
    });
    let mut release = super::release::select(&serde_json::to_vec(&manifest).unwrap(), current)
        .unwrap()
        .unwrap();
    release.incomplete = incomplete;
    super::Offer {
        version: release.version.clone(),
        notes: release.notes.clone(),
        payload: super::Payload::Remote(release),
    }
}

fn updater_at(root: &std::path::Path, now: super::Instant) -> super::Updater {
    let install = super::Install::resolve(root, &[], false).unwrap();
    let (restart, _) = super::mpsc::sync_channel(1);
    let mut updater = super::Updater::new(
        install,
        super::Source::Remote,
        super::Version::new(0, 17, 1),
        false,
        restart,
    );
    updater.next_check = now;
    updater
}

fn discover_mock(_: super::Source, current: &super::Version) -> io::Result<Option<super::Offer>> {
    Ok(Some(update_offer("0.18.0", current, false)))
}

#[test]
fn incomplete_mirror_discovery_keeps_a_newer_pending_offer() {
    let root = tempfile::tempdir().unwrap();
    let now = super::Instant::now();
    let ctx = egui::Context::default();
    let mut updater = updater_at(root.path(), now);
    updater.offer = Some(update_offer("0.18.2", &updater.current, false));
    let older = update_offer("0.18.1", &updater.current, true);
    check_result(&mut updater, Ok(Some(older)));
    updater.poll_at(&ctx, now, discover_mock);
    assert_eq!(
        updater.offer.as_ref().unwrap().version,
        super::Version::new(0, 18, 2)
    );
    assert_eq!(updater.next_check, now + super::CHECK_RETRIES[0]);
}

#[test]
fn pending_update_is_refreshed_and_preserved_during_a_failed_check() {
    let root = tempfile::tempdir().unwrap();
    let now = super::Instant::now();
    let ctx = egui::Context::default();
    let mut updater = updater_at(root.path(), now);
    let old_offer = update_offer("0.17.2", &updater.current, false);
    check_result(&mut updater, Ok(Some(old_offer)));
    updater.poll_at(&ctx, now, discover_mock);

    let due = now + super::CHECK_INTERVAL;
    updater.poll_at(&ctx, due - super::Duration::from_secs(1), discover_mock);
    assert!(updater.task.is_none());
    updater.poll_at(&ctx, due, discover_mock);
    let Some(super::Task::Check(receiver)) = updater.task.take() else {
        panic!("an existing offer prevented the next discovery");
    };
    let newer = receiver
        .recv_timeout(super::Duration::from_secs(2))
        .unwrap();
    check_result(
        &mut updater,
        Err(io::Error::from(io::ErrorKind::ConnectionReset)),
    );
    updater.poll_at(&ctx, due, discover_mock);
    assert_eq!(
        updater.offer.as_ref().unwrap().version.to_string(),
        "0.17.2"
    );
    check_result(&mut updater, newer);
    updater.poll_at(&ctx, due + super::CHECK_RETRIES[0], discover_mock);
    assert_eq!(updater.offer.unwrap().version.to_string(), "0.18.0");
}

#[test]
fn failed_startup_checks_retry_quickly_then_back_off_and_reset_on_success() {
    let root = tempfile::tempdir().unwrap();
    let mut now = super::Instant::now();
    let ctx = egui::Context::default();
    let mut updater = updater_at(root.path(), now);
    for delay in [10, 60, 900, 900] {
        check_result(&mut updater, Err(io::Error::from(io::ErrorKind::NotFound)));
        updater.poll_at(&ctx, now, discover_mock);
        now += super::Duration::from_secs(delay);
        assert_eq!(updater.next_check, now);
    }
    check_result(&mut updater, Ok(None));
    updater.poll_at(&ctx, now, discover_mock);
    assert_eq!(updater.next_check, now + super::CHECK_INTERVAL);
    check_result(&mut updater, Err(io::Error::from(io::ErrorKind::TimedOut)));
    updater.poll_at(&ctx, now, discover_mock);
    assert_eq!(updater.next_check, now + super::Duration::from_secs(10));
}

#[test]
fn a_verified_update_allows_periodic_and_on_demand_discovery_of_a_newer_release() {
    let root = tempfile::tempdir().unwrap();
    let now = super::Instant::now();
    let ctx = egui::Context::default();
    let mut updater = updater_at(root.path(), now);
    let old = update_offer("0.17.2", &updater.current, false);
    let staged = updater
        .install
        .stage(old.version.clone(), fixture("0.17.2", b"old", b"old"))
        .unwrap();
    updater.offer = Some(old.clone());
    updater.staged = Some((old, staged));
    updater.next_check = now + super::CHECK_INTERVAL;

    let scheduled = updater.next_check;
    assert!(!updater.poll_at(&ctx, scheduled, discover_mock));
    assert!(matches!(updater.task, Some(super::Task::Check(_))));
    updater.task = None;

    updater.check_now(&ctx);
    assert!(updater.next_check < scheduled);
    assert!(!updater.poll_at(&ctx, super::Instant::now(), discover_mock));
    let Some(super::Task::Check(receiver)) = updater.task.take() else {
        panic!("the ready update blocked on-demand discovery");
    };
    let newer = receiver
        .recv_timeout(super::Duration::from_secs(2))
        .unwrap();
    check_result(&mut updater, newer);
    assert!(!updater.poll_at(&ctx, now, discover_mock));
    assert_eq!(
        updater.offer.as_ref().unwrap().version.to_string(),
        "0.18.0"
    );
    assert!(
        !updater.ready(),
        "the old package must not be presented as the new one"
    );
    updater.request_restart(&ctx);
    assert!(!updater.restart_requested);
    assert!(updater.staged.is_some());

    check_result(&mut updater, Ok(None));
    assert!(!updater.poll_at(&ctx, now, discover_mock));
    assert!(updater.ready());
    assert_eq!(updater.offer.unwrap().version.to_string(), "0.17.2");
}

#[test]
fn verified_download_waits_for_explicit_restart_and_retry_preserves_stage() {
    let root = tempfile::tempdir().unwrap();
    let now = super::Instant::now();
    let ctx = egui::Context::default();
    let mut updater = updater_at(root.path(), now);
    let (restart, restarted) = super::mpsc::sync_channel(1);
    updater.restart = restart;
    updater.offer = Some(update_offer("0.18.0", &updater.current, false));
    let staged = updater
        .install
        .stage(
            super::Version::new(0, 18, 0),
            fixture("0.18.0", b"new", b"new"),
        )
        .unwrap();
    let (tx, rx) = super::mpsc::sync_channel(1);
    tx.send(Ok(staged)).unwrap();
    updater.task = Some(super::Task::Prepare(rx, Default::default()));
    assert!(!updater.poll_at(&ctx, now, discover_mock));
    assert!(updater.ready());
    assert!(!updater.poll_at(&ctx, now + super::Duration::from_secs(7200), discover_mock));
    // Ordinary Quit must never implicitly apply a prepared update.
    updater.complete_shutdown();
    assert!(restarted.try_recv().is_err());
    assert!(updater.ready());
    updater.request_restart(&ctx);
    assert!(updater.poll_at(&ctx, now, discover_mock));
    assert!(updater.cancel_shutdown());
    assert!(updater.ready());
    assert!(!updater.poll_at(&ctx, now, discover_mock));
    updater.request_restart(&ctx);
    assert!(updater.poll_at(&ctx, now, discover_mock));
    updater.complete_shutdown();
    assert!(restarted.try_recv().is_ok());
    assert!(!updater.ready());
}
