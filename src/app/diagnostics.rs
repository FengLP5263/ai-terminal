//! Opt-in snapshot of the manager itself; never enumerate processes or read terminal contents.
use super::{Activity, App, Duration, Instant};
use ai_terminal::{dialogs, i18n::tr};
use serde::Serialize;

#[derive(Clone, Copy, Default, Serialize)]
pub(super) struct Process {
    working_set_bytes: u64,
    private_bytes: u64,
    cpu_seconds: f64,
}

pub(super) fn process_sample() -> Option<Process> {
    use windows_sys::Win32::{
        Foundation::FILETIME,
        System::{
            ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX},
            Threading::{GetCurrentProcess, GetProcessTimes},
        },
    };
    // SAFETY: a pseudo handle to this process requires no close. All out buffers
    // are initialized, sized for the documented structures and only read on success.
    unsafe {
        let process = GetCurrentProcess();
        let mut mem: PROCESS_MEMORY_COUNTERS_EX = std::mem::zeroed();
        mem.cb = std::mem::size_of_val(&mem) as u32;
        let mut created: FILETIME = std::mem::zeroed();
        let mut exited = created;
        let mut kernel = created;
        let mut user = created;
        if GetProcessMemoryInfo(
            process,
            (&mut mem as *mut PROCESS_MEMORY_COUNTERS_EX).cast(),
            mem.cb,
        ) == 0
            || GetProcessTimes(process, &mut created, &mut exited, &mut kernel, &mut user) == 0
        {
            return None;
        }
        let ticks =
            |ft: FILETIME| (u64::from(ft.dwHighDateTime) << 32) | u64::from(ft.dwLowDateTime);
        Some(Process {
            working_set_bytes: mem.WorkingSetSize as u64,
            private_bytes: mem.PrivateUsage as u64,
            cpu_seconds: (ticks(kernel) + ticks(user)) as f64 / 10_000_000.0,
        })
    }
}

#[derive(Serialize)]
struct Report {
    schema: u32,
    version: &'static str,
    renderer: &'static str,
    uptime_seconds: u64,
    sessions: usize,
    terminals: usize,
    working: usize,
    waiting: usize,
    unread: usize,
    retained_previews: usize,
    pending_previews: usize,
    frames: u64,
    manager: Option<Process>,
    cpu_percent_one_core: Option<f64>,
    update: &'static str,
    download_source: Option<&'static str>,
    save_error: bool,
}

const COPY_NOTICE: Duration = Duration::from_secs(3);

#[derive(Clone, Copy)]
pub(super) struct CopyFeedback {
    success: bool,
    expires: Instant,
}

pub(super) fn copy_report(
    report: &impl Serialize,
    write: impl FnOnce(String) -> bool,
    now: Instant,
) -> CopyFeedback {
    CopyFeedback {
        success: serde_json::to_string_pretty(report).is_ok_and(write),
        expires: now + COPY_NOTICE,
    }
}

#[derive(Default)]
pub(super) struct Panel {
    pub open: bool,
    sample: Option<(Instant, Process)>,
    cpu_percent: Option<f64>,
    pub(super) copy_feedback: Option<CopyFeedback>,
}

impl Panel {
    fn sample(&mut self) {
        let now = Instant::now();
        if self
            .sample
            .is_some_and(|(at, _)| now.duration_since(at) < Duration::from_secs(1))
        {
            return;
        }
        let next = process_sample();
        self.cpu_percent = match (self.sample, next) {
            (Some((at, prev)), Some(next)) if now.duration_since(at) < Duration::from_secs(3) => {
                Some(
                    (next.cpu_seconds - prev.cpu_seconds).max(0.0)
                        / now.duration_since(at).as_secs_f64()
                        * 100.0,
                )
            }
            _ => None,
        };
        self.sample = next.map(|p| (now, p));
    }
}

impl App {
    pub(super) fn show_diagnostics(&mut self, ctx: &egui::Context) {
        self.diagnostics.sample();
        let report = Report {
            schema: 1,
            version: env!("CARGO_PKG_VERSION"),
            renderer: match self.gpu_info.get("backend").and_then(|b| b.as_str()) {
                Some("OpenGL") => "OpenGL",
                Some("DX12") => "DX12",
                Some("WGPU") => "WGPU",
                _ => "unknown",
            },
            uptime_seconds: self.started.elapsed().as_secs(),
            sessions: self.sessions.len(),
            terminals: self.sessions.iter().filter(|s| s.backend.is_some()).count(),
            working: self
                .sessions
                .iter()
                .filter(|s| s.status.activity == Activity::Working && s.backend.is_some())
                .count(),
            waiting: self
                .sessions
                .iter()
                .filter(|s| s.status.activity == Activity::Waiting && s.backend.is_some())
                .count(),
            unread: self
                .sessions
                .iter()
                .filter(|s| s.status.unread || s.status.question_unread)
                .count(),
            retained_previews: self.sessions.iter().map(|s| s.pasted_images.len()).sum(),
            pending_previews: self
                .sessions
                .iter()
                .map(|s| s.pasted_images.pending_count())
                .sum(),
            frames: self.frames,
            manager: self.diagnostics.sample.map(|(_, sample)| sample),
            cpu_percent_one_core: self.diagnostics.cpu_percent,
            update: self
                .updater
                .as_ref()
                .map_or("disabled", |u| u.diagnostic_state()),
            download_source: self
                .updater
                .as_ref()
                .and_then(|u| u.progress())
                .and_then(|p| match p.source {
                    "gitee.com" => Some("gitee.com"),
                    "github.com" => Some("github.com"),
                    _ => None,
                }),
            save_error: self.save_error.is_some(),
        };
        let width = (ctx.content_rect().width() - 68.0).clamp(200.0, 440.0);
        dialogs::window(ctx, egui::Id::new("runtime-diagnostics"), tr(ctx, "运行诊断", "Runtime diagnostics"), &mut self.diagnostics.open, width)
            .show(ctx, |ui| {
                dialogs::body(ui);
                ui.set_width(width);
                ui.label(format!("AI Terminal {} · {}", report.version, report.renderer));
                ui.label(tr(ctx, "仅统计管理器，不含 Agent 子进程", "Manager only, excluding Agent child processes"));
                ui.separator();
                let mib = |bytes: u64| format!("{:.1} MiB", bytes as f64 / 1048576.0);
                egui::Grid::new("diagnostics-grid").num_columns(2).spacing([16.0, 4.0]).show(ui, |ui| {
                    ui.spacing_mut().interact_size.y = 20.0;
                    let mut row = |label: &str, value: String| { ui.label(label); ui.label(value); ui.end_row(); };
                    row(tr(ctx, "运行时长", "Uptime"), format!("{} s", report.uptime_seconds));
                    row(tr(ctx, "工作集内存", "Working set"), report.manager.map_or("—".into(), |p| mib(p.working_set_bytes)));
                    row(tr(ctx, "私有内存", "Private bytes"), report.manager.map_or("—".into(), |p| mib(p.private_bytes)));
                    row(tr(ctx, "CPU（单逻辑核心）", "CPU (one logical core)"), report.cpu_percent_one_core.map_or("—".into(), |n| format!("{n:.1}%")));
                    row(tr(ctx, "会话 / 已启动", "Sessions / open terminals"), format!("{} / {}", report.sessions, report.terminals));
                    row(tr(ctx, "运行 / 等待 / 未读", "Working / waiting / unread"), format!("{} / {} / {}", report.working, report.waiting, report.unread));
                    row(tr(ctx, "图片预览 / 待匹配", "Previews / pending"), format!("{} / {}", report.retained_previews, report.pending_previews));
                    row(tr(ctx, "更新状态", "Update status"), match report.update {
                        "ready" => tr(ctx, "待重启", "Ready"), "downloading" => tr(ctx, "下载中", "Downloading"),
                        "error" => tr(ctx, "失败", "Failed"), "available" => tr(ctx, "有新版", "Available"),
                        "checking" => tr(ctx, "检查中", "Checking"), "disabled" => tr(ctx, "禁用", "Disabled"),
                        _ => tr(ctx, "空闲", "Idle"),
                    }.to_owned());
                    if let Some(source) = report.download_source { row(tr(ctx, "下载源", "Source"), source.into()); }
                    row(tr(ctx, "会话保存异常", "Session save error"), if report.save_error { tr(ctx, "有", "Yes") } else { tr(ctx, "无", "No") }.into());
                });
                ui.separator();
                ui.label(egui::RichText::new(tr(ctx, "报告不包含名称、项目路径、账号、终端输入或输出；只在明确复制时写入剪贴板。", "The report excludes names, paths, accounts and terminal input/output. It is copied only on request.")).small());
                ui.horizontal_wrapped(|ui| {
                    if ui.button(tr(ctx, "复制脱敏诊断报告", "Copy diagnostics report")).clicked() {
                        // Unlike Context::copy_text's queued command, arboard reports
                        // whether the native clipboard actually accepted the write.
                        self.diagnostics.copy_feedback = Some(copy_report(&report, |json| {
                            arboard::Clipboard::new().and_then(|mut clipboard| clipboard.set_text(json)).is_ok()
                        }, Instant::now()));
                    }
                    if let Some(feedback) = self.diagnostics.copy_feedback {
                        if let Some(remaining) = feedback.expires.checked_duration_since(Instant::now())
                            && !remaining.is_zero() {
                            let (text, color) = if feedback.success {
                                (tr(ctx, "✓ 已复制到剪贴板", "✓ Copied to clipboard"), ai_terminal::chrome::COMPLETED)
                            } else {
                                (tr(ctx, "复制失败，请重试", "Copy failed, try again"), ai_terminal::chrome::FAILED)
                            };
                            ui.colored_label(color, text);
                            ctx.request_repaint_after(remaining);
                        } else {
                            self.diagnostics.copy_feedback = None;
                        }
                    }
                });
            });
        if self.diagnostics.open {
            ctx.request_repaint_after(Duration::from_secs(1));
        } else {
            self.diagnostics.sample = None;
            self.diagnostics.cpu_percent = None;
            self.diagnostics.copy_feedback = None;
            self.terminal_focus_pending = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn copy_feedback_reflects_actual_write_and_has_a_bounded_lifetime() {
        let now = Instant::now();
        let report = serde_json::json!({"schema":1});
        let succeeded = copy_report(
            &report,
            |text| {
                assert_eq!(
                    serde_json::from_str::<serde_json::Value>(&text).unwrap(),
                    report
                );
                true
            },
            now,
        );
        let failed = copy_report(&report, |_| false, now);
        assert!(succeeded.success && !failed.success);
        assert_eq!(succeeded.expires, now + COPY_NOTICE);
        assert_eq!(failed.expires, now + COPY_NOTICE);
    }

    #[test]
    fn manager_sample_reports_own_memory_and_cpu() {
        let p = process_sample().unwrap();
        assert!(p.working_set_bytes > 0 && p.private_bytes > 0);
        assert!(p.cpu_seconds.is_finite() && p.cpu_seconds >= 0.0);
        let keys = serde_json::to_value(p).unwrap();
        assert_eq!(keys.as_object().unwrap().len(), 3);
    }
}
