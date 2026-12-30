//! Opt-in snapshot of the manager itself; never enumerate processes or read terminal contents.
use super::{Activity, App, Duration, Instant};
use ai_terminal::{chrome, dialogs, i18n::tr};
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
    #[serde(skip_serializing_if = "Option::is_none")]
    floating_window: Option<serde_json::Value>,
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

fn segmented_meter(ui: &mut egui::Ui, fraction: f64, color: egui::Color32) {
    const SEGMENTS: usize = 10;
    const SEGMENT_WIDTH: f32 = 6.0;
    const GAP: f32 = 2.0;
    let size = egui::vec2(SEGMENTS as f32 * (SEGMENT_WIDTH + GAP) - GAP, 10.0);
    let (track, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let filled = (fraction.clamp(0.0, 1.0) * SEGMENTS as f64) as f32;
    for index in 0..SEGMENTS {
        let pos = track.min + egui::vec2(index as f32 * (SEGMENT_WIDTH + GAP), 0.0);
        let segment = egui::Rect::from_min_size(pos, egui::vec2(SEGMENT_WIDTH, track.height()));
        ui.painter().rect_filled(segment, 1, chrome::BORDER);
        let fill = (filled - index as f32).clamp(0.0, 1.0);
        if fill > 0.0 {
            let active =
                egui::Rect::from_min_size(pos, egui::vec2(SEGMENT_WIDTH * fill, track.height()));
            ui.painter().rect_filled(active, 1, color);
        }
    }
}

fn metric(ui: &mut egui::Ui, value: String, fraction: f64, color: egui::Color32, show_meter: bool) {
    if !show_meter {
        ui.colored_label(color, value);
        return;
    }

    ui.horizontal(|ui| {
        // Reserve the same value column for both meters on every sample.
        ui.spacing_mut().item_spacing.x = 4.0;
        // Two four-digit counts and their separator fit alongside the 78-point meter.
        let value_size = egui::vec2(84.0, ui.spacing().interact_size.y);
        let (value_rect, _) = ui.allocate_exact_size(value_size, egui::Sense::hover());
        let layout = egui::Layout::left_to_right(egui::Align::Center);
        ui.new_child(egui::UiBuilder::new().max_rect(value_rect).layout(layout))
            .add(egui::Label::new(egui::RichText::new(value).color(color)).truncate());
        segmented_meter(ui, fraction, color);
    });
}

fn counts(ui: &mut egui::Ui, values: &[(usize, egui::Color32)]) {
    ui.horizontal_wrapped(|ui| {
        if ui.available_width() < 120.0 {
            ui.spacing_mut().item_spacing.x = 3.0;
        }
        for (index, (value, color)) in values.iter().copied().enumerate() {
            if index > 0 {
                ui.colored_label(chrome::SECONDARY, "/");
            }
            ui.colored_label(
                if value == 0 { chrome::SECONDARY } else { color },
                value.to_string(),
            );
        }
    });
}

fn show_metrics(ui: &mut egui::Ui, report: &Report, width: f32) {
    let locale = ai_terminal::i18n::locale(ui.ctx());
    let text = |zh, en| locale.text(zh, en);
    let show_meters = width >= 360.0;
    let memory_color = egui::Color32::from_rgb(189, 171, 247);
    let mib = |bytes: u64| format!("{:.1} MiB", bytes as f64 / 1_048_576.0);
    let (update, update_color) = match report.update {
        "ready" => (text("待重启", "Ready to restart"), chrome::COMPLETED),
        "downloading" => (text("下载中", "Downloading"), chrome::WORKING),
        "error" => (text("失败", "Failed"), chrome::FAILED),
        "available" => (text("有新版", "Available"), chrome::WORKING),
        "checking" => (text("检查中", "Checking"), chrome::WORKING),
        "disabled" => (text("禁用", "Disabled"), chrome::SECONDARY),
        _ => (text("空闲", "Idle"), chrome::SECONDARY),
    };
    // Give the value column room even when a translated label needs multiple lines.
    let column_gap = 16.0;
    egui::Grid::new("diagnostics-grid")
        .num_columns(2)
        .max_col_width((width - column_gap) * 0.5)
        .spacing([column_gap, 6.0])
        .show(ui, |ui| {
            ui.spacing_mut().interact_size.y = 20.0;
            ui.label(text("运行时长", "Uptime"));
            ui.label(format!("{} s", report.uptime_seconds));
            ui.end_row();

            for (label, value) in [
                (
                    text("工作集内存", "Working set"),
                    report.manager.map(|p| p.working_set_bytes),
                ),
                (
                    text("私有内存", "Private bytes"),
                    report.manager.map(|p| p.private_bytes),
                ),
            ] {
                ui.label(label);
                if let Some(value) = value {
                    ui.colored_label(memory_color, mib(value));
                } else {
                    ui.colored_label(chrome::SECONDARY, "—");
                }
                ui.end_row();
            }

            ui.label(text("CPU（单逻辑核心）", "CPU (one logical core)"));
            let cpu = report.cpu_percent_one_core;
            metric(
                ui,
                cpu.map_or_else(|| "—".to_owned(), |percent| format!("{percent:.1}%")),
                cpu.unwrap_or(0.0) / 100.0,
                if cpu.is_some() {
                    chrome::WORKING
                } else {
                    chrome::SECONDARY
                },
                show_meters,
            );
            ui.end_row();

            ui.label(text("已启动 / 会话", "Open terminals / sessions"));
            metric(
                ui,
                format!("{} / {}", report.terminals, report.sessions),
                report.terminals as f64 / report.sessions.max(1) as f64,
                chrome::COMPLETED,
                show_meters,
            );
            ui.end_row();

            ui.label(text("运行 / 等待 / 未读", "Working / waiting / unread"));
            counts(
                ui,
                &[
                    (report.working, chrome::WORKING),
                    (report.waiting, chrome::WAITING),
                    (report.unread, chrome::COMPLETED),
                ],
            );
            ui.end_row();

            ui.label(text("图片预览 / 待匹配", "Previews / pending"));
            counts(
                ui,
                &[
                    (report.retained_previews, chrome::TEXT),
                    (report.pending_previews, chrome::WAITING),
                ],
            );
            ui.end_row();

            ui.label(text("更新状态", "Update status"));
            ui.colored_label(update_color, update);
            ui.end_row();

            if let Some(source) = report.download_source {
                ui.label(text("下载源", "Source"));
                ui.label(source);
                ui.end_row();
            }

            ui.label(text("会话保存异常", "Session save error"));
            if report.save_error {
                ui.colored_label(chrome::FAILED, text("有", "Yes"));
            } else {
                ui.colored_label(chrome::COMPLETED, text("无", "No"));
            }
            ui.end_row();
        });
}

impl App {
    pub(super) fn show_diagnostics(&mut self, ctx: &egui::Context) {
        self.diagnostics.sample();
        let mut report = Report {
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
            floating_window: None,
        };
        let width = (ctx.content_rect().width() - 68.0).clamp(200.0, 440.0);
        dialogs::window(
            egui::Id::new("runtime-diagnostics"),
            tr(ctx, "运行诊断", "Runtime diagnostics"),
            &mut self.diagnostics.open,
            width,
        )
        .show(ctx, |ui| {
            ui.label(format!(
                "AI Terminal {} · {}",
                report.version, report.renderer
            ));
            ui.label(tr(
                ctx,
                "仅统计管理器，不含 Agent 子进程",
                "Manager only, excluding Agent child processes",
            ));
            ui.separator();
            show_metrics(ui, &report, width);
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                if ui
                    .button(tr(ctx, "复制脱敏诊断报告", "Copy diagnostics report"))
                    .on_hover_text(tr(
                        ctx,
                        "不含名称、路径、账号和终端内容。",
                        "Excludes names, paths, accounts and terminal content.",
                    ))
                    .clicked()
                {
                    // Unlike Context::copy_text's queued command, arboard reports
                    // whether the native clipboard actually accepted the write.
                    report.floating_window =
                        ai_terminal::floating::diagnostics(ctx, self.preferences.floating_enabled);
                    self.diagnostics.copy_feedback = Some(copy_report(
                        &report,
                        |json| {
                            arboard::Clipboard::new()
                                .and_then(|mut clipboard| clipboard.set_text(json))
                                .is_ok()
                        },
                        Instant::now(),
                    ));
                }
                if let Some(feedback) = self.diagnostics.copy_feedback {
                    if let Some(remaining) = feedback.expires.checked_duration_since(Instant::now())
                        && !remaining.is_zero()
                    {
                        let (text, color) = if feedback.success {
                            (
                                tr(ctx, "已复制到剪贴板", "Copied to clipboard"),
                                chrome::COMPLETED,
                            )
                        } else {
                            (
                                tr(ctx, "复制失败，请重试", "Copy failed, try again"),
                                chrome::FAILED,
                            )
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
    fn diagnostics_fit_the_dialog_width() {
        use ai_terminal::i18n::{self, Language};
        let ctx = egui::Context::default();
        ai_terminal::appearance::setup(&ctx);
        let report = Report {
            schema: 1,
            version: "1",
            renderer: "OpenGL",
            uptime_seconds: 123456,
            sessions: 1024,
            terminals: 512,
            working: 125,
            waiting: 108,
            unread: 206,
            retained_previews: 123,
            pending_previews: 15,
            frames: 100,
            manager: Some(Process {
                working_set_bytes: 1 << 31,
                private_bytes: 1 << 32,
                cpu_seconds: 1.,
            }),
            cpu_percent_one_core: Some(123.4),
            update: "ready",
            download_source: Some("GitHub"),
            save_error: false,
            floating_window: None,
        };
        for language in [Language::ZhCn, Language::En] {
            i18n::apply(&ctx, language);
            for zoom in [1., 1.33] {
                ctx.set_zoom_factor(zoom);
                for width in [440., 360., 359., 280., 200.] {
                    let mut bounds = egui::Rect::NOTHING;
                    let mut full_count = false;
                    for _ in 0..3 {
                        let output = ctx.run_ui(egui::RawInput::default(), |ui| {
                            dialogs::body(ui);
                            ui.set_width(width);
                            show_metrics(ui, &report, width);
                            bounds = ui.min_rect();
                        });
                        full_count = output.shapes.iter().any(|s| matches!(&s.shape,
                            egui::Shape::Text(t) if t.galley.job.text == "512 / 1024" && !t.galley.elided
                        ));
                    }
                    assert!(full_count, "{language:?} {zoom} {width}");
                    assert!(
                        bounds.width() <= width + 1.,
                        "{language:?} {zoom} {width} {bounds:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn diagnostic_bars_stay_aligned_as_values_change() {
        let ctx = egui::Context::default();
        ai_terminal::appearance::setup(&ctx);
        ctx.set_zoom_factor(1.14);
        let mut baseline = None;
        for (cpu, sessions) in [
            ("—", "0 / 0"),
            ("9.9%", "1 / 10"),
            ("100.0%", "12 / 12"),
            ("1234.5%", "1000 / 10000"),
            ("1.0%", "18446744073709551615 / 18446744073709551615"),
        ] {
            let output = ctx.run_ui(egui::RawInput::default(), |ui| {
                dialogs::body(ui);
                ui.label("446 s");
                metric(ui, cpu.into(), 0.5, chrome::WORKING, true);
                metric(ui, sessions.into(), 0.5, chrome::COMPLETED, true);
            });
            let segments: Vec<_> = output
                .shapes
                .iter()
                .filter_map(|shape| match &shape.shape {
                    egui::Shape::Rect(rect) if rect.fill == chrome::BORDER => Some(rect.rect),
                    _ => None,
                })
                .collect();
            assert_eq!(segments.len(), 20);
            for (upper, lower) in segments[..10].iter().zip(&segments[10..]) {
                assert_eq!(
                    upper.x_range(),
                    lower.x_range(),
                    "values: {cpu}, {sessions}"
                );
            }
            let values: Vec<_> = output
                .shapes
                .iter()
                .filter_map(|shape| match &shape.shape {
                    egui::Shape::Text(text) => Some(text),
                    _ => None,
                })
                .collect();
            assert_eq!(values.len(), 3);
            let tolerance = 1.0 / ctx.pixels_per_point();
            for (value, segment) in values[1..].iter().zip([segments[0], segments[10]]) {
                assert!((value.pos.x - values[0].pos.x).abs() <= tolerance);
                let center_y = value.pos.y + value.galley.size().y / 2.0;
                assert!((center_y - segment.center().y).abs() <= tolerance);
            }
            if cpu == "100.0%" {
                for value in &values[1..] {
                    assert!(
                        !value.galley.elided,
                        "elided value: {}",
                        value.galley.text()
                    );
                }
            }
            let baseline = baseline.get_or_insert(segments.clone());
            assert_eq!(&segments, baseline, "values: {cpu}, {sessions}");
        }
    }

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
