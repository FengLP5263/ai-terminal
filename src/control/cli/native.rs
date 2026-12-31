use super::{Args, invalid, number};
use crate::control::{ApiResult, actions::*};
use std::{io::Read, path::PathBuf};

pub const HELP: &str = r#"
Native controls (require a manager with native_controls capability):
  instance capabilities                    Discover supported native domains
  web open [ADDRESS] | navigate ADDRESS   Open a new tab or navigate the current one (web_tabs)
                                          HTTP(S) or absolute local HTML path / file URL (web_local_html)
  web list | show | select ID | close [ID]  Web tabs in the current session
  web clear-address                        Clear and focus the address field without navigating
  web zoom PERCENT                         Set page zoom 25..500, reset with 100 (web_zoom)
  web back | forward | reload              Navigate the selected web tab
  settings show | fonts | reset
  settings set [--language system|zh_cn|en] [--font FONT_ID] [--scale 50..250]
      [--sidebar-collapsed true|false] [--sidebar-hidden true|false] [--sidebar-width 190..420]
      [--git-diff-layout side_by_side|inline]   Requires git_diff_layout
      [--pasted-image-preview true|false]
      [--floating-enabled true|false] [--floating-border true|false]
      [--floating-scale 50..250] [--floating-transparency 0..100]
      [--file SETTINGS_PATCH.json]
  floating show | hide | status | center
      status reports saved settings. The manager checks and restores window order.
  floating set [--enabled true|false] [--transparency 0..100] [--border true|false]
      [--scale 50..250] [--x PIXELS --y PIXELS]
  sidebar show | hide | set --width POINTS
  window show | focus | minimize | maximize | restore
  window set [--width POINTS --height POINTS] [--x POINTS --y POINTS]
  window capture --output IMAGE.png         Capture this manager's main viewport
  window capture-status                    Result of the last requested capture
  app quit [--force]                        Stop only this manager and its sessions
  panel open files|git|history|changes|settings
  panel close files|git|settings
  project show
  file list [--path RELATIVE] [--offset N --limit N]
  file expand --path RELATIVE | collapse --path RELATIVE | collapse-all | refresh
  file open --path RELATIVE | close | show | read [--offset N --limit N]
      Animated GIF, WebP and APNG play on open. Check document.animation with file show (animated_images).
  file pin | git pin                        Keep the active preview tab. Edit supported files.
      File and Git opens share one preview tab. Check preview_tab in file show or git diff.
      Requires preview_tabs. file show also reports editing.
  file next | previous | first | reload | source | preview
  file stop-preview                        Keep HTML stopped on this tab (html_preview_stop)
      file preview restarts it. Check document.html_preview with file show.
  file wrap --enabled true|false           Alt+Z on the active text view (word_wrap)
  file formatted | folds [--offset N --limit N]     JSON preview lines or fold ranges
  file fold --line N | unfold --line N      One-based formatted header (json_preview)
      file show reports document.kind, source and word_wrap. file read stays on source.
  image fit | original | zoom --percent 5..800
  media status | play | pause | seek --seconds N | volume --percent 0..100
  git status | files | history | commit | diff [--offset N --limit N]
      Loaded historical diffs report base_commit (null for root) and source.Commit
      when git_diff_base is available. On older versions, check git commit after inspect.
  git refresh | more | inspect --commit FULL_SHA
  git open-diff --path RELATIVE [--commit FULL_SHA] | close-diff
  git blocks [--offset N --limit N]         Read block IDs, revision and last operation
  git stage-block --block N --revision TOKEN
  git unstage-block --block N --revision TOKEN
  git restore-block --block N --revision TOKEN --force   Replace this block from HEAD
  Block edits require git_blocks. Query git blocks until block_result.pending is false.
  terminal read ID [--offset N --limit N]    Explicit current-viewport text only
  terminal write ID --text TEXT|--file PATH|- [--submit]
  terminal key ID --key enter|escape|tab|backspace|up|down|left|right|home|end|
      page_up|page_down|ctrl_c|ctrl_d|ctrl_l|ctrl_z
  terminal scroll ID --lines N|--offset N    Local history; never sends mouse/key input
  session recover ID (--default | --directory PATH)    Reopen a session with a missing directory
  session stop ID [--force] | restart ID [--force] | acknowledge ID

Pasted image previews require preview_settings. With html_interactive_default, opening a
previewable HTML file runs scripts and loads online resources in WebView2. Open trusted
pages only. file show reports document.html_preview (starting, interactive,
stopped, unavailable, source or pending).
Percentages are human percentages: --transparency 50 means 50% transparent.
Main/floating scale and position remain independent. Settings validate before save.
File/Git I/O is asynchronous: loading=true means queued; query again after it settles.
Terminal input is sent only when explicitly requested. --submit adds Enter; it can
execute Shell commands or submit a model prompt. No input/output is logged by the manager.
"#;

fn boolean(value: String) -> ApiResult<bool> {
    match value.as_str() {
        "true" | "on" | "1" => Ok(true),
        "false" | "off" | "0" => Ok(false),
        _ => Err(invalid("Use true or false")),
    }
}
fn float(value: String) -> ApiResult<f32> {
    value
        .trim_end_matches('%')
        .parse::<f32>()
        .ok()
        .filter(|v| v.is_finite())
        .ok_or_else(|| invalid("Expected a finite number"))
}
fn scalar(value: String) -> ApiResult<f64> {
    value
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
        .ok_or_else(|| invalid("Expected a finite number"))
}
fn flag_bool(args: &mut Args, name: &str) -> ApiResult<Option<bool>> {
    args.take(name).map(boolean).transpose()
}
fn flag_float(args: &mut Args, name: &str) -> ApiResult<Option<f32>> {
    args.take(name).map(float).transpose()
}
fn settings(args: &mut Args) -> ApiResult<SettingsPatch> {
    let mut p = if let Some(file) = args.take("file") {
        let mut bytes = Vec::new();
        std::fs::File::open(file)
            .map_err(|e| invalid(e.to_string()))?
            .take(16_385)
            .read_to_end(&mut bytes)
            .map_err(|e| invalid(e.to_string()))?;
        if bytes.len() > 16_384 {
            return Err(invalid("Settings patch exceeds 16 KiB"));
        }
        serde_json::from_slice(bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(&bytes))
            .map_err(|e| invalid(format!("Invalid settings patch: {e}")))?
    } else {
        SettingsPatch::default()
    };
    if let Some(v) = args.take("language") {
        p.language = Some(v);
    }
    if let Some(v) = args.take("font") {
        p.terminal_font = Some(v);
    }
    if let Some(v) = flag_float(args, "scale")? {
        p.ui_scale_percent = Some(v);
    }
    if let Some(v) = flag_bool(args, "sidebar-collapsed")? {
        p.sidebar_collapsed = Some(v);
    }
    if let Some(v) = flag_bool(args, "sidebar-hidden")? {
        p.sidebar_hidden = Some(v);
    }
    if let Some(v) = flag_float(args, "sidebar-width")? {
        p.sidebar_width = Some(v);
    }
    if let Some(v) = args.take("git-diff-layout") {
        use crate::model::GitDiffLayout;
        p.git_diff_layout = Some(match v.as_str() {
            "side_by_side" => GitDiffLayout::SideBySide,
            "inline" => GitDiffLayout::Inline,
            _ => return Err(invalid("Use side_by_side or inline for --git-diff-layout")),
        });
    }
    if let Some(v) = flag_bool(args, "pasted-image-preview")? {
        p.pasted_image_preview = Some(v);
    }
    if let Some(v) = flag_bool(args, "floating-enabled")? {
        p.floating_enabled = Some(v);
    }
    if let Some(v) = flag_bool(args, "floating-border")? {
        p.floating_border = Some(v);
    }
    if let Some(v) = flag_float(args, "floating-scale")? {
        p.floating_scale_percent = Some(v);
    }
    if let Some(v) = flag_float(args, "floating-transparency")? {
        p.floating_transparency_percent = Some(v);
    }
    Ok(p)
}
fn input(args: &mut Args) -> ApiResult<String> {
    match (args.take("text"), args.take("file")) {
        (Some(text), None) => Ok(text),
        (None, Some(path)) => {
            let mut bytes = Vec::new();
            let reader: Box<dyn Read> = if path == "-" {
                Box::new(std::io::stdin())
            } else {
                Box::new(std::fs::File::open(path).map_err(|e| invalid(e.to_string()))?)
            };
            reader
                .take(65_537)
                .read_to_end(&mut bytes)
                .map_err(|e| invalid(e.to_string()))?;
            if bytes.len() > 65_536 {
                return Err(invalid("Terminal input exceeds 64 KiB"));
            }
            String::from_utf8(bytes).map_err(|_| invalid("Terminal input must be UTF-8"))
        }
        _ => Err(invalid("Supply exactly one of --text or --file")),
    }
}

pub(super) fn parse(args: &mut Args) -> ApiResult<Option<(Action, usize)>> {
    let domain = args
        .words
        .first()
        .map(String::as_str)
        .unwrap_or("")
        .to_owned();
    let verb = args
        .words
        .get(1)
        .map(String::as_str)
        .unwrap_or("")
        .to_owned();
    let mut count = 2;
    let action = match (domain.as_str(), verb.as_str()) {
        ("web", op) => {
            let arg = args.words.get(2);
            let id = |s: &String| {
                s.parse::<uuid::Uuid>()
                    .map_err(|_| invalid("Expected a web tab ID"))
            };
            let command = match op {
                "open" => {
                    count += usize::from(arg.is_some());
                    WebAction::Open { url: arg.cloned() }
                }
                "navigate" => {
                    count = 3;
                    WebAction::Navigate {
                        url: arg
                            .ok_or_else(|| {
                                invalid("Expected a URL or an absolute local HTML path")
                            })?
                            .clone(),
                    }
                }
                "select" => {
                    count = 3;
                    WebAction::Select {
                        id: id(arg.ok_or_else(|| invalid("Expected a web tab ID"))?)?,
                    }
                }
                "close" => {
                    count += usize::from(arg.is_some());
                    WebAction::Close {
                        id: arg.map(id).transpose()?,
                    }
                }
                "zoom" => {
                    count = 3;
                    let percent = arg
                        .and_then(|s| s.parse().ok())
                        .filter(|p| WEB_ZOOM.contains(p))
                        .ok_or_else(|| invalid("Expected a web zoom percentage from 25 to 500"))?;
                    WebAction::Zoom { percent }
                }
                "clear-address" => WebAction::ClearAddress,
                "list" => WebAction::List,
                "show" => WebAction::Show,
                "back" => WebAction::Back,
                "forward" => WebAction::Forward,
                "reload" => WebAction::Reload,
                _ => return Err(invalid("Unknown web command")),
            };
            Action::Web { command }
        }
        ("settings", "show") | ("floating", "status") => Action::SettingsShow,
        ("settings", "fonts") => Action::Fonts,
        ("settings", "reset") => Action::SettingsReset,
        ("settings", "set") => Action::SettingsSet {
            patch: settings(args)?,
        },
        ("floating", "show" | "hide" | "center") => Action::SettingsSet {
            patch: SettingsPatch {
                floating_enabled: (verb != "center").then_some(verb == "show"),
                floating_center: (verb == "center").then_some(true),
                ..Default::default()
            },
        },
        ("floating", "set") => {
            let x = flag_float(args, "x")?;
            let y = flag_float(args, "y")?;
            let position = match (x, y) {
                (None, None) => None,
                (Some(x), Some(y)) => Some([x, y]),
                _ => return Err(invalid("Specify both --x and --y")),
            };
            Action::SettingsSet {
                patch: SettingsPatch {
                    floating_enabled: flag_bool(args, "enabled")?,
                    floating_border: flag_bool(args, "border")?,
                    floating_transparency_percent: flag_float(args, "transparency")?,
                    floating_scale_percent: flag_float(args, "scale")?,
                    floating_position_pixels: position,
                    ..Default::default()
                },
            }
        }
        ("sidebar", "show" | "hide" | "set") => Action::SettingsSet {
            patch: SettingsPatch {
                sidebar_collapsed: (verb != "set").then_some(verb == "hide"),
                sidebar_width: flag_float(args, "width")?,
                ..Default::default()
            },
        },
        ("window", "show") => Action::WindowShow,
        ("window", "set") => Action::WindowSet {
            width: flag_float(args, "width")?,
            height: flag_float(args, "height")?,
            x: flag_float(args, "x")?,
            y: flag_float(args, "y")?,
        },
        ("window", "focus" | "minimize" | "maximize" | "restore") => Action::WindowState {
            state: serde_json::from_value(serde_json::json!(verb)).unwrap(),
        },
        ("window", "capture") => Action::Capture {
            output: std::path::absolute(args.required("output")?)
                .map_err(|e| invalid(e.to_string()))?,
        },
        ("window", "capture-status") => Action::CaptureStatus,
        ("app", "quit") => Action::Quit {
            force: args.yes("force"),
        },
        ("panel", "open" | "close") => {
            count = 3;
            let panel = args.id()?;
            Action::Panel {
                panel: serde_json::from_value(serde_json::json!(panel))
                    .map_err(|_| invalid("Unknown panel"))?,
                open: verb == "open",
            }
        }
        ("project", "show") => Action::ProjectShow,
        ("file", "list") => Action::DirectoryList {
            path: PathBuf::from(args.take("path").unwrap_or_default()),
            offset: number(args.take("offset"), 0)?,
            limit: number(args.take("limit"), 100)?,
        },
        ("file", "expand" | "collapse") => Action::DirectoryExpand {
            path: args.required("path")?.into(),
            expand: verb == "expand",
        },
        ("file", "collapse-all") => Action::DirectoryCollapseAll,
        ("file", "refresh") => Action::FilesRefresh,
        ("file", "open") => Action::FileOpen {
            path: args.required("path")?.into(),
        },
        ("file" | "git", "pin") => Action::DocumentPin {
            diff: domain == "git",
        },
        ("file", "close") => Action::FileClose,
        ("file", "show" | "read") => Action::FileShow {
            content: verb == "read",
            offset: number(args.take("offset"), 0)?,
            limit: number(args.take("limit"), 200)?,
        },
        ("file", "next" | "previous" | "first" | "reload") => Action::FilePage {
            direction: serde_json::from_value(serde_json::json!(verb)).unwrap(),
        },
        ("file", "stop-preview") => Action::FileStopPreview,
        ("file", "wrap") => Action::FileWrap {
            enabled: boolean(args.required("enabled")?)?,
        },
        ("file", "folds" | "formatted") => Action::JsonView {
            folds: verb == "folds",
            offset: number(args.take("offset"), 0)?,
            limit: number(args.take("limit"), 200)?,
        },
        ("file", "fold" | "unfold") => Action::JsonFold {
            line: args
                .required("line")?
                .parse::<usize>()
                .ok()
                .filter(|line| *line > 0)
                .ok_or_else(|| invalid("Use a positive JSON line number"))?,
            collapsed: verb == "fold",
        },
        ("file", "source" | "preview") => Action::FileMode {
            source: verb == "source",
        },
        ("image", "fit" | "original" | "zoom") => Action::ImageZoom {
            percent: match verb.as_str() {
                "fit" => None,
                "original" => Some(100.),
                _ => Some(float(args.required("percent")?)?),
            },
        },
        ("media", "status" | "play" | "pause" | "seek" | "volume") => Action::Media {
            operation: serde_json::from_value(serde_json::json!(verb)).unwrap(),
            value: match verb.as_str() {
                "seek" => Some(scalar(args.required("seconds")?)?),
                "volume" => Some(scalar(args.required("percent")?)?),
                _ => None,
            },
        },
        ("git", "status" | "files" | "history" | "commit" | "diff" | "blocks") => Action::GitShow {
            section: serde_json::from_value(serde_json::json!(verb)).unwrap(),
            offset: number(args.take("offset"), 0)?,
            limit: number(args.take("limit"), 100)?,
        },
        ("git", "refresh") => Action::GitRefresh,
        ("git", "more") => Action::GitMore,
        ("git", "inspect") => Action::GitInspect {
            id: args.required("commit")?,
        },
        ("git", "open-diff") => Action::GitOpenDiff {
            path: args.required("path")?,
            commit: args.take("commit"),
        },
        ("git", "close-diff") => Action::GitCloseDiff,
        ("git", "stage-block" | "unstage-block" | "restore-block") => {
            use crate::git::BlockAction;
            let action = match verb.as_str() {
                "stage-block" => BlockAction::Stage,
                "unstage-block" => BlockAction::Unstage,
                _ => BlockAction::Restore,
            };
            let force = action == BlockAction::Restore && args.yes("force");
            let revision = args.required("revision")?;
            let block = number(args.take("block"), 0)?;
            if block == 0 || revision.is_empty() {
                return Err(invalid("Use a block ID and revision from git blocks"));
            }
            if action == BlockAction::Restore && !force {
                return Err(invalid("Restoring a block requires --force"));
            }
            Action::GitBlock {
                action,
                revision,
                block,
                force,
            }
        }
        ("terminal", "read") => {
            count = 3;
            Action::TerminalRead {
                id: args.id()?,
                offset: number(args.take("offset"), 0)?,
                limit: number(args.take("limit"), 200)?,
            }
        }
        ("terminal", "write") => {
            count = 3;
            Action::TerminalWrite {
                id: args.id()?,
                text: input(args)?,
                submit: args.yes("submit"),
            }
        }
        ("terminal", "key") => {
            count = 3;
            let key = args
                .required("key")?
                .to_ascii_lowercase()
                .replace(['+', '-'], "_");
            Action::TerminalKey {
                id: args.id()?,
                key: serde_json::from_value(serde_json::json!(key))
                    .map_err(|_| invalid("Unknown terminal key"))?,
            }
        }
        ("terminal", "scroll") => {
            count = 3;
            Action::TerminalScroll {
                id: args.id()?,
                lines: args
                    .take("lines")
                    .map(|v| v.parse::<i32>().map_err(|_| invalid("Invalid line count")))
                    .transpose()?,
                offset: args
                    .take("offset")
                    .map(|v| v.parse::<usize>().map_err(|_| invalid("Invalid offset")))
                    .transpose()?,
            }
        }
        ("session", "recover") => {
            count = 3;
            let directory = match (args.yes("default"), args.take("directory")) {
                (true, None) => None,
                (false, Some(path)) if !path.trim().is_empty() => {
                    Some(std::path::absolute(path).map_err(|e| invalid(e.to_string()))?)
                }
                _ => return Err(invalid("Choose either --default or --directory PATH")),
            };
            Action::SessionRecover {
                id: args.id()?,
                directory,
            }
        }
        ("session", "stop" | "restart") => {
            count = 3;
            Action::SessionStop {
                id: args.id()?,
                force: args.yes("force"),
                restart: verb == "restart",
            }
        }
        ("session", "acknowledge") => {
            count = 3;
            Action::SessionAcknowledge { id: args.id()? }
        }
        _ => return Ok(None),
    };
    Ok(Some((action, count)))
}
