//! A WebView2 child window for the visible HTML document. Static preview and source editing stay native.
use super::View;
use crate::{chrome, i18n, project_media::html::Page};
use egui::{Context, Rect, Ui};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

#[cfg(windows)]
mod native;
#[cfg(windows)]
pub use native::finish_webview_cleanup;
mod resources;
pub(crate) mod web;

#[derive(Default)]
pub(super) struct Preview {
    mode: Mode,
    area: Option<Rect>,
}

#[derive(Default)]
enum Mode {
    #[default]
    Auto,
    Stopped,
    Starting {
        root: PathBuf,
        path: PathBuf,
        source: Arc<str>,
        anchor: Option<String>,
    },
    #[cfg(windows)]
    Live(native::Host),
    Failed,
}

fn unobstructed(ctx: &Context, area: Rect) -> bool {
    !egui::Popup::is_any_open(ctx)
        && !ctx.memory(|memory| {
            memory.top_modal_layer().is_some()
                || memory.areas().visible_layer_ids().iter().any(|layer| {
                    matches!(layer.order, egui::Order::Middle | egui::Order::Foreground)
                        && memory
                            .area_rect(layer.id)
                            .is_some_and(|window| window.intersects(area))
                })
        })
}

impl View {
    /// An explicit CLI request to show preview may also retry a stopped page.
    pub fn resume_html_preview(&mut self) {
        if matches!(self.interactive.mode, Mode::Stopped | Mode::Failed) {
            self.stop_interactive();
        }
    }

    /// Stop the current HTML tab without closing it or switching to source.
    pub fn stop_html_preview(&mut self) -> bool {
        if self.source || !self.document.as_ref().is_some_and(|doc| doc.html.is_some()) {
            return false;
        }
        self.interactive.stop();
        true
    }

    pub fn html_preview_status(&self) -> &'static str {
        if self.source {
            return "source";
        }
        match &self.interactive.mode {
            Mode::Auto => "pending",
            Mode::Stopped => "stopped",
            Mode::Failed => "unavailable",
            #[cfg(windows)]
            Mode::Live(host) if host.ready() => "interactive",
            _ => "starting",
        }
    }

    pub fn stop_interactive(&mut self) {
        self.interactive = Preview::default();
    }

    /// Call after egui has laid out all panels and dialogs. A child HWND paints
    /// above the GPU surface, so it must yield to overlapping egui windows.
    /// Returns true while the page is visible over the native surface.
    pub fn finish_interactive(&mut self, ctx: &Context, window: &impl HasWindowHandle) -> bool {
        let preview = &mut self.interactive;
        if !preview.active() {
            return false;
        }
        let area = preview.area.take().filter(|area| area.is_positive());
        let Some(area) = area else {
            self.stop_interactive();
            return false;
        };
        let visible = unobstructed(ctx, area);
        #[cfg(windows)]
        if let Mode::Starting {
            root,
            path,
            source,
            anchor,
        } = &preview.mode
        {
            let hwnd = window
                .window_handle()
                .ok()
                .and_then(|handle| match handle.as_raw() {
                    RawWindowHandle::Win32(win) => Some(win.hwnd),
                    _ => None,
                });
            preview.mode = hwnd
                .and_then(|hwnd| {
                    native::Host::start(ctx, hwnd, root, path, source.clone(), anchor.as_deref())
                        .ok()
                })
                .map_or(Mode::Failed, Mode::Live);
            ctx.request_repaint();
        }
        #[cfg(windows)]
        if let Mode::Live(host) = &preview.mode {
            if host.update(ctx, area, visible).is_ok() {
                return visible && host.ready();
            }
            preview.mode = Mode::Failed;
            ctx.request_repaint();
        }
        #[cfg(not(windows))]
        {
            let _ = (visible, window);
            preview.mode = Mode::Failed;
            ctx.request_repaint();
        }
        false
    }
}

impl Preview {
    // Only visible previews reach this point. Neither parsing a document on the
    // worker nor querying its state via the CLI may start a browser.
    pub(super) fn begin(
        &mut self,
        page: &Page,
        root: Option<&Path>,
        path: &Path,
        anchor: Option<&str>,
    ) {
        if matches!(self.mode, Mode::Auto) {
            self.mode = root.map_or(Mode::Failed, |root| Mode::Starting {
                root: root.to_owned(),
                path: path.to_owned(),
                source: page.source.clone(),
                anchor: anchor.map(str::to_owned),
            });
        }
    }

    pub(super) fn stopped(&self) -> bool {
        matches!(self.mode, Mode::Stopped)
    }

    pub(super) fn stop(&mut self) {
        self.mode = Mode::Stopped;
        self.area = None;
    }

    pub(super) fn failed(&self) -> bool {
        matches!(self.mode, Mode::Failed)
    }

    pub(super) fn active(&self) -> bool {
        match self.mode {
            Mode::Starting { .. } => true,
            #[cfg(windows)]
            Mode::Live(_) => true,
            _ => false,
        }
    }

    pub(super) fn toolbar(&mut self, bar: &mut Ui, page: &Page) -> bool {
        let locale = i18n::locale(bar.ctx());
        let browser = tool(
            bar,
            "html-browser",
            "\u{eb14}",
            locale.text("在默认浏览器中打开", "Open in default browser"),
            true,
        );
        if self.active() {
            if stop_button(bar, locale.text("退出交互预览", "Exit interactive preview")) {
                self.stop();
                bar.ctx().request_repaint();
                return browser;
            }
            #[cfg(windows)]
            if let Mode::Live(host) = &self.mode
                && host.ready()
            {
                if tool(
                    bar,
                    "html-reload",
                    "\u{eb37}",
                    locale.text("重新加载", "Reload"),
                    true,
                ) {
                    host.reload();
                }
                if tool(
                    bar,
                    "html-forward",
                    "\u{ea9c}",
                    locale.text("前进", "Forward"),
                    host.can_go_forward(),
                ) {
                    host.forward();
                }
                if tool(
                    bar,
                    "html-back",
                    "\u{ea9b}",
                    locale.text("后退", "Back"),
                    host.can_go_back(),
                ) {
                    host.back();
                }
            }
        } else if !page.needs_script
            && !page.empty
            && tool(
                bar,
                "html-interactive",
                "\u{eb2c}",
                locale.text("开启交互预览", "Start interactive preview"),
                true,
            )
        {
            self.mode = Mode::Auto;
            bar.ctx().request_repaint();
        }
        browser
    }

    pub(super) fn show(&mut self, ui: &mut Ui) {
        let locale = i18n::locale(ui.ctx());
        let area = ui.available_rect_before_wrap().intersect(ui.clip_rect());
        if self.active() {
            self.area = Some(area);
            #[cfg(windows)]
            if let Mode::Live(host) = &self.mode
                && host.ready()
            {
                ui.allocate_rect(area, egui::Sense::hover());
                return;
            }
            if chrome::document_placeholder(
                ui,
                locale.text("正在启动交互预览…", "Starting interactive preview…"),
                chrome::SECONDARY,
                Some(locale.text("取消", "Cancel")),
            )
            .clicked()
            {
                self.stop();
                ui.ctx().request_repaint();
            }
            return;
        }
        let (message, action) = if self.failed() {
            (
                locale.text(
                    "无法启动交互预览，请检查 WebView2 或在浏览器中打开。",
                    "Interactive preview unavailable. Check WebView2 or open in your browser.",
                ),
                locale.text("重试", "Retry"),
            )
        } else {
            (
                locale.text("交互预览已停止", "Interactive preview stopped"),
                locale.text("开启交互预览", "Start interactive preview"),
            )
        };
        if chrome::document_placeholder(ui, message, chrome::SECONDARY, Some(action)).clicked() {
            self.mode = Mode::Auto;
            ui.ctx().request_repaint();
        }
    }
}

fn tool_slot(bar: &mut Ui) -> Option<Rect> {
    let size = bar.max_rect().height();
    if bar.available_width() < size {
        return None;
    }
    let (rect, _) = bar.allocate_exact_size(egui::Vec2::splat(size), egui::Sense::hover());
    Some(rect)
}

fn stop_button(bar: &mut Ui, hint: &str) -> bool {
    let Some(rect) = tool_slot(bar) else {
        return false;
    };
    chrome::navigation_action(bar, rect, egui::Id::new("html-stop"), hint, |p, color| {
        // Rectangles snap to device pixels, circles do not. Use the center
        // of the final square for both, including odd pixel widths at 150%.
        let square = chrome::pixel_aligned_square(rect.center(), 6.0, p.pixels_per_point());
        p.circle_stroke(square.center(), 6.5, egui::Stroke::new(1.25, color));
        p.rect_filled(square, 1, chrome::FAILED);
    })
    .clicked()
}

fn tool(bar: &mut Ui, name: &'static str, glyph: &str, hint: &str, enabled: bool) -> bool {
    let Some(rect) = tool_slot(bar) else {
        return false;
    };
    let id = egui::Id::new(name);
    if !enabled {
        chrome::codicon(
            bar.painter(),
            rect.center(),
            glyph,
            egui::Color32::from_gray(94),
        );
        return false;
    }
    chrome::navigation_action(bar, rect, id, hint, |p, color| {
        chrome::codicon(p, rect.center(), glyph, color)
    })
    .clicked()
}
