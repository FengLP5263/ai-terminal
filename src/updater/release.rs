use super::package;
use crate::https::{self as http, ResponseLimits};
use semver::Version;
use serde::Deserialize;
use std::{
    io,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mirror {
    GitHub,
    Gitee,
}

impl Mirror {
    fn host(self) -> &'static str {
        match self {
            Self::GitHub => "github.com",
            Self::Gitee => "gitee.com",
        }
    }

    fn repository(self) -> &'static str {
        match self {
            Self::GitHub => "FengLP5263/ai-terminal",
            Self::Gitee => "fenglp5263/ai-terminal",
        }
    }

    fn attachment(self, tag: &str, name: &str) -> String {
        format!("/{}/releases/download/{tag}/{name}", self.repository())
    }

    fn other(self) -> Self {
        match self {
            Self::GitHub => Self::Gitee,
            Self::Gitee => Self::GitHub,
        }
    }
}

const DOWNLOAD_BUDGET: Duration = Duration::from_secs(20 * 60);
const UPDATE_MANIFEST: &str = "ai-terminal-windows-x64-update.json";
const RELEASE_LIMIT: usize = 64 * 1024;

#[derive(Clone, Default, Deserialize)]
pub(super) struct Notes {
    pub zh_cn: String,
    pub en: String,
}

#[derive(Clone)]
pub(super) struct Release {
    pub version: Version,
    pub notes: Notes,
    name: String,
    size: usize,
    sha256: String,
    primary: Mirror,
    fallback: bool,
    pub(super) incomplete: bool,
}

#[derive(Deserialize)]
struct Manifest {
    schema_version: u32,
    version: String,
    name: String,
    size: usize,
    sha256: String,
    dirty: bool,
    notes: Notes,
}

#[derive(Deserialize)]
struct GiteeRelease {
    tag_name: String,
    prerelease: bool,
    assets: Vec<GiteeAsset>,
}

#[derive(Deserialize)]
struct GiteeAsset {
    name: String,
}

pub(super) fn check(current: &Version) -> io::Result<Option<Release>> {
    check_with(current, |mirror, path| {
        http::get(
            mirror.host(),
            path,
            ResponseLimits::manifest(RELEASE_LIMIT),
            |_| {},
        )
    })
}

fn check_with(
    current: &Version,
    fetch: impl Fn(Mirror, &str) -> io::Result<Vec<u8>> + Sync,
) -> io::Result<Option<Release>> {
    // Independent background requests: a slow source does not delay starting the other.
    let (github, gitee) = std::thread::scope(|scope| {
        let github = scope.spawn(|| {
            let mirror = Mirror::GitHub;
            let path = format!(
                "/{}/releases/latest/download/{UPDATE_MANIFEST}",
                mirror.repository()
            );
            select(&fetch(mirror, &path)?, current)
        });
        let gitee = check_gitee(current, &fetch);
        let github = github
            .join()
            .unwrap_or_else(|_| Err(io::Error::other("GitHub check worker stopped")));
        (github, gitee)
    });
    choose(github, gitee)
}

fn check_gitee(
    current: &Version,
    fetch: &impl Fn(Mirror, &str) -> io::Result<Vec<u8>>,
) -> io::Result<Option<Release>> {
    let mirror = Mirror::Gitee;
    let path = format!("/api/v5/repos/{}/releases/latest", mirror.repository());
    let data = match fetch(mirror, &path) {
        Ok(data) => data,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let info: GiteeRelease = serde_json::from_slice(&data)?;
    let Some(version) = info
        .tag_name
        .strip_prefix("app-v")
        .and_then(|tag| Version::parse(tag).ok())
    else {
        return Ok(None);
    };
    let tag = format!("app-v{version}");
    if info.prerelease
        || !version.pre.is_empty()
        || !version.build.is_empty()
        || version <= *current
        || tag != info.tag_name
        || !info
            .assets
            .iter()
            .any(|asset| asset.name == UPDATE_MANIFEST)
    {
        return Ok(None);
    }
    let Some(mut release) = select(
        &fetch(mirror, &mirror.attachment(&tag, UPDATE_MANIFEST))?,
        current,
    )?
    else {
        return Ok(None);
    };
    if release.version != version || !info.assets.iter().any(|asset| asset.name == release.name) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Gitee release attachments do not match the update manifest",
        ));
    }
    release.primary = mirror;
    Ok(Some(release))
}

fn choose(
    github: io::Result<Option<Release>>,
    gitee: io::Result<Option<Release>>,
) -> io::Result<Option<Release>> {
    match (github, gitee) {
        (Ok(Some(mut github)), Ok(Some(gitee))) if github.version == gitee.version => {
            // GitHub is authoritative if the same version has inconsistent identities.
            if github.name == gitee.name
                && github.size == gitee.size
                && github.sha256 == gitee.sha256
            {
                github.primary = Mirror::Gitee;
                github.fallback = true;
            }
            Ok(Some(github))
        }
        (Ok(Some(github)), Ok(Some(gitee))) => Ok(Some(if github.version > gitee.version {
            github
        } else {
            gitee
        })),
        (Ok(Some(mut release)), Err(_)) | (Err(_), Ok(Some(mut release))) => {
            // The other endpoint may recover between discovery and download. The
            // selected manifest's digest still governs the exact version on either host.
            release.fallback = true;
            release.incomplete = true;
            Ok(Some(release))
        }
        (Ok(Some(release)), Ok(None)) | (Ok(None), Ok(Some(release))) => Ok(Some(release)),
        (Ok(None), Ok(None)) => Ok(None),
        (Err(error), _) | (_, Err(error)) => Err(error),
    }
}

impl Release {
    pub(super) fn size(&self) -> usize {
        self.size
    }

    pub(super) fn download(
        &self,
        report: impl FnMut(&'static str, usize, usize),
    ) -> io::Result<Vec<u8>> {
        self.download_with(report, |mirror, path, limits, progress| {
            http::get(mirror.host(), path, limits, progress)
        })
    }

    fn download_with(
        &self,
        mut report: impl FnMut(&'static str, usize, usize),
        mut fetch: impl FnMut(
            Mirror,
            &str,
            ResponseLimits,
            &mut dyn FnMut(usize),
        ) -> io::Result<Vec<u8>>,
    ) -> io::Result<Vec<u8>> {
        let began = Instant::now();
        let tag = format!("app-v{}", self.version);
        let mut last_error = None;
        let sources = [
            Some(self.primary),
            self.fallback.then(|| self.primary.other()),
        ];
        for (index, mirror) in sources.into_iter().flatten().enumerate() {
            let remaining = DOWNLOAD_BUDGET.saturating_sub(began.elapsed());
            if remaining.is_zero() {
                break;
            }
            report(mirror.host(), 0, self.size);
            // Switch on the first failed transfer when an identical mirror was verified.
            // The last source keeps the existing bounded range-resume behavior.
            let retries = if self.fallback && index == 0 {
                usize::from(self.incomplete)
            } else {
                3
            };
            let result = fetch(
                mirror,
                &mirror.attachment(&tag, &self.name),
                ResponseLimits::archive(self.size).with_budget(remaining, retries),
                &mut |received| report(mirror.host(), received.min(self.size), self.size),
            )
            .and_then(|bytes| {
                if bytes.len() != self.size || package::digest(&bytes)? != self.sha256 {
                    Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "ZIP size or SHA-256 mismatch",
                    ))
                } else {
                    Ok(bytes)
                }
            });
            match result {
                Ok(bytes) => return Ok(bytes),
                Err(error) => {
                    let message = format!("{}: {error}", mirror.host());
                    last_error = Some(match last_error {
                        Some(previous) => format!("{previous}; {message}"),
                        None => message,
                    });
                }
            }
        }
        Err(io::Error::other(
            last_error.unwrap_or_else(|| "Update download timed out".into()),
        ))
    }
}

pub(super) fn select(bytes: &[u8], current: &Version) -> io::Result<Option<Release>> {
    let manifest: Manifest = serde_json::from_slice(bytes)?;
    let Ok(version) = Version::parse(&manifest.version) else {
        return Ok(None);
    };
    let prefix = format!("ai-terminal-v{version}-windows-x64-");
    let name_matches = manifest
        .name
        .strip_prefix(&prefix)
        .and_then(|suffix| suffix.strip_suffix(".zip"))
        .is_some_and(|stamp| {
            !stamp.is_empty()
                && stamp
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        });
    if manifest.schema_version != 1
        || manifest.dirty
        || !version.pre.is_empty()
        || !version.build.is_empty()
        || &version <= current
        || !name_matches
        || !(1..=package::MAX_ARCHIVE_BYTES).contains(&manifest.size)
        || manifest.sha256.len() != 64
        || !manifest.sha256.bytes().all(|byte| byte.is_ascii_hexdigit())
    {
        return Ok(None);
    }
    Ok(Some(Release {
        version,
        notes: Notes {
            zh_cn: manifest.notes.zh_cn.chars().take(480).collect(),
            en: manifest.notes.en.chars().take(480).collect(),
        },
        name: manifest.name,
        size: manifest.size,
        sha256: manifest.sha256.to_ascii_lowercase(),
        primary: Mirror::GitHub,
        fallback: false,
        incomplete: false,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    #[ignore = "uses the public update network"]
    fn verifies_a_published_windows_zip_over_https() {
        use crate::updater::{Install, Payload, Source, Updater};
        use std::{
            sync::mpsc,
            thread,
            time::{Duration, Instant},
        };

        let profile = tempfile::tempdir().unwrap();
        let install = Install::resolve(profile.path(), &[], false).unwrap();
        let (restart, _receiver) = mpsc::sync_channel(1);
        let mut updater = Updater::new(
            install,
            Source::Remote,
            Version::new(0, 17, 2),
            false,
            restart,
        );
        let ctx = egui::Context::default();
        let deadline = Instant::now() + Duration::from_secs(90);
        let release = loop {
            updater.poll(&ctx);
            if let Some(offer) = updater.offer.take() {
                match offer.payload {
                    Payload::Remote(release) => break release,
                    #[cfg(feature = "update-preview")]
                    Payload::Local(_) => unreachable!("the test uses published releases"),
                }
            }
            assert!(
                Instant::now() < deadline,
                "no offer after automatic retries"
            );
            thread::sleep(Duration::from_millis(100));
        };
        println!("Discovered published Windows package {}", release.version);
        let began = Instant::now();
        let mut progress = 0.0;
        let bytes = release
            .download(|_, received, total| progress = received as f32 / total as f32)
            .expect("download and verify update asset");
        assert_eq!(progress, 1.0);
        let stage = tempfile::tempdir().unwrap();
        package::extract(bytes, &release.version, stage.path(), false).unwrap();
        package::verify_runtime(stage.path(), &release.version, false).unwrap();
        println!(
            "Verified published Windows package {} in {:.1}s",
            release.version,
            began.elapsed().as_secs_f32()
        );
    }

    #[test]
    #[ignore = "uses the public Gitee release network"]
    fn verifies_gitee_public_mirror_over_https() {
        let release = check_gitee(&Version::new(0, 22, 0), &|mirror, path| {
            http::get(
                mirror.host(),
                path,
                ResponseLimits::manifest(RELEASE_LIMIT),
                |_| {},
            )
        })
        .expect("Gitee discovery")
        .expect("published Gitee update");
        assert_eq!(release.primary, Mirror::Gitee);
        let bytes = release
            .download(|_, _, _| {})
            .expect("download and verify Gitee ZIP");
        let stage = tempfile::tempdir().unwrap();
        package::extract(bytes, &release.version, stage.path(), false).unwrap();
        package::verify_runtime(stage.path(), &release.version, false).unwrap();
        println!("Verified public Gitee Windows package {}", release.version);
    }

    fn metadata(version: &str, zip: &[u8]) -> Vec<u8> {
        serde_json::to_vec(&json!({
            "schema_version": 1, "version": version, "dirty": false,
            "notes": {"zh_cn": "", "en": ""},
            "name": format!("ai-terminal-v{version}-windows-x64-test.zip"),
            "size": zip.len(), "sha256": package::digest(zip).unwrap()
        }))
        .unwrap()
    }

    fn gitee_info(version: &str, prerelease: bool, has_zip: bool) -> Vec<u8> {
        let mut assets = vec![json!({"name": UPDATE_MANIFEST})];
        if has_zip {
            assets.push(json!({"name": format!("ai-terminal-v{version}-windows-x64-test.zip")}));
        }
        serde_json::to_vec(&json!({
            "tag_name": format!("app-v{version}"), "prerelease": prerelease, "assets": assets
        }))
        .unwrap()
    }

    #[test]
    fn identical_mirrors_prefer_gitee_and_fall_back_to_github() {
        let current = Version::new(0, 22, 0);
        let zip = b"identical update";
        let manifest = metadata("0.22.1", zip);
        let release = check_with(&current, |mirror, path| {
            match (mirror, path) {
                (Mirror::GitHub, "/FengLP5263/ai-terminal/releases/latest/download/ai-terminal-windows-x64-update.json") => Ok(manifest.clone()),
                (Mirror::Gitee, "/api/v5/repos/fenglp5263/ai-terminal/releases/latest") => Ok(gitee_info("0.22.1", false, true)),
                (Mirror::Gitee, "/fenglp5263/ai-terminal/releases/download/app-v0.22.1/ai-terminal-windows-x64-update.json") => Ok(manifest.clone()),
                _ => panic!("unexpected request {mirror:?} {path}"),
            }
        }).unwrap().unwrap();
        assert_eq!(release.primary, Mirror::Gitee);
        assert!(release.fallback);
        // A timeout and a corrupt mirror both trigger a fresh, verified fallback.
        for bad_hash in [false, true] {
            let mut attempts = Vec::new();
            let mut progress = Vec::new();
            let result = release
                .download_with(
                    |source, received, total| progress.push((source, received, total)),
                    |mirror, path, _, report| {
                        attempts.push(mirror);
                        assert_eq!(path, mirror.attachment("app-v0.22.1", &release.name));
                        if mirror == Mirror::Gitee {
                            report(5);
                            if bad_hash {
                                Ok(vec![0; zip.len()])
                            } else {
                                Err(io::ErrorKind::TimedOut.into())
                            }
                        } else {
                            report(zip.len());
                            Ok(zip.to_vec())
                        }
                    },
                )
                .unwrap();
            assert_eq!(result, zip);
            assert_eq!(attempts, [Mirror::Gitee, Mirror::GitHub]);
            assert_eq!(
                progress,
                [
                    ("gitee.com", 0, zip.len()),
                    ("gitee.com", 5, zip.len()),
                    ("github.com", 0, zip.len()),
                    ("github.com", zip.len(), zip.len())
                ]
            );
        }
    }

    #[test]
    fn mirror_discovery_preserves_the_newest_valid_release_and_detects_conflicts() {
        let current = Version::new(0, 22, 0);
        let release = |version, data: &[u8], mirror| {
            let mut r = select(&metadata(version, data), &current).unwrap().unwrap();
            r.primary = mirror;
            Some(r)
        };
        let github = || release("0.22.2", b"github", Mirror::GitHub);
        let gitee = || release("0.22.1", b"gitee", Mirror::Gitee);
        let chosen = choose(Ok(github()), Ok(gitee())).unwrap().unwrap();
        assert_eq!(chosen.version, Version::new(0, 22, 2));
        assert_eq!(chosen.primary, Mirror::GitHub);
        let newer = release("0.22.3", b"gitee", Mirror::Gitee);
        assert_eq!(
            choose(Ok(github()), Ok(newer)).unwrap().unwrap().version,
            Version::new(0, 22, 3)
        );
        let conflicting = release("0.22.2", b"different", Mirror::Gitee);
        let chosen = choose(Ok(github()), Ok(conflicting)).unwrap().unwrap();
        assert_eq!(chosen.primary, Mirror::GitHub);
        assert!(!chosen.fallback);
        let chosen = choose(Err(io::ErrorKind::TimedOut.into()), Ok(gitee()))
            .unwrap()
            .unwrap();
        assert_eq!(chosen.primary, Mirror::Gitee);
        assert!(chosen.fallback);
        let chosen = choose(Ok(github()), Err(io::ErrorKind::TimedOut.into()))
            .unwrap()
            .unwrap();
        assert_eq!(chosen.primary, Mirror::GitHub);
        assert!(chosen.fallback);
        assert!(choose(Err(io::ErrorKind::TimedOut.into()), Ok(None)).is_err());
        assert!(choose(Ok(None), Ok(None)).unwrap().is_none());
        // A failed fallback cannot return bytes from either unverified source.
        assert!(
            chosen
                .download_with(|_, _, _| {}, |_, _, _, _| Ok(vec![0; chosen.size]))
                .is_err()
        );
    }

    #[test]
    fn gitee_requires_a_stable_release_with_matching_tag_and_both_attachments() {
        let current = Version::new(0, 22, 0);
        assert!(
            check_gitee(&current, &|_, _| Err(io::ErrorKind::NotFound.into()))
                .unwrap()
                .is_none()
        );
        for prerelease in [true, false] {
            let result = check_gitee(&current, &|_, path| {
                if path.starts_with("/api/") {
                    Ok(gitee_info("0.22.1", prerelease, false))
                } else {
                    Ok(metadata("0.22.1", b"zip"))
                }
            });
            if prerelease {
                assert!(result.unwrap().is_none());
            } else {
                assert!(result.is_err());
            }
        }
        assert!(
            check_gitee(&current, &|_, path| {
                if path.starts_with("/api/") {
                    Ok(gitee_info("0.22.1", false, true))
                } else {
                    Ok(metadata("0.22.2", b"zip"))
                }
            })
            .is_err()
        );
    }

    #[test]
    fn selects_only_new_clean_stable_windows_updates() {
        let version = Version::new(0, 16, 0);
        let metadata = json!({
            "schema_version": 1, "version": "0.17.0", "dirty": false,
            "notes": {"zh_cn":"文件搜索", "en":"File search"},
            "name": "ai-terminal-v0.17.0-windows-x64-20261127T040000Z-abcdef.zip",
            "size": 1024, "sha256": "a".repeat(64)
        });
        let evaluate = |data: &serde_json::Value, current: &Version| {
            select(&serde_json::to_vec(data).unwrap(), current).unwrap()
        };
        let selected = evaluate(&metadata, &version).unwrap();
        assert_eq!(selected.version, Version::new(0, 17, 0));
        assert_eq!(selected.notes.en, "File search");
        assert!(evaluate(&metadata, &selected.version).is_none());
        for (key, value) in [
            ("dirty", json!(true)),
            ("name", json!("../../outside.zip")),
            ("schema_version", json!(2)),
            ("sha256", json!("missing")),
            ("size", json!(package::MAX_ARCHIVE_BYTES + 1)),
            ("version", json!("0.17.1-preview.1")),
        ] {
            let mut invalid = metadata.clone();
            invalid[key] = value;
            assert!(
                evaluate(&invalid, &version).is_none(),
                "accepted invalid {key}"
            );
        }
    }
}
