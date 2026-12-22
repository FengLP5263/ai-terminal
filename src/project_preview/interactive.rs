//! An opt-in WebView2 child window. Static preview and source editing stay native.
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

#[derive(Default)]
pub(super) struct Preview {
    mode: Mode,
    area: Option<Rect>,
    network: bool,
}

#[derive(Default)]
enum Mode {
    #[default]
    Static,
    Prompt,
    Starting {
        root: PathBuf,
        path: PathBuf,
        source: Arc<str>,
    },
    #[cfg(windows)]
    Live(native::Host),
    Failed,
}

impl View {
    /// A running page must never gain network access in the background or
    /// retain open connections after the user turns access off.
    pub fn set_html_network_access(&mut self, allow: bool) {
        let preview = &mut self.interactive;
        if preview.network != allow {
            preview.network = allow;
            if preview.active() {
                preview.mode = Mode::Prompt;
                preview.area = None;
            }
        }
    }

    pub fn stop_interactive(&mut self) {
        self.interactive.reset();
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
        let visible = !egui::Popup::is_any_open(ctx)
            && !ctx.memory(|memory| {
                memory.top_modal_layer().is_some()
                    || memory.areas().visible_layer_ids().iter().any(|layer| {
                        matches!(layer.order, egui::Order::Middle | egui::Order::Foreground)
                            && memory
                                .area_rect(layer.id)
                                .is_some_and(|window| window.intersects(area))
                    })
            });
        #[cfg(windows)]
        if let Mode::Starting { root, path, source } = &preview.mode {
            let hwnd = window
                .window_handle()
                .ok()
                .and_then(|handle| match handle.as_raw() {
                    RawWindowHandle::Win32(win) => Some(win.hwnd),
                    _ => None,
                });
            preview.mode = hwnd
                .and_then(|hwnd| {
                    native::Host::start(ctx, hwnd, root, path, source.clone(), preview.network).ok()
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
    fn reset(&mut self) {
        self.mode = Mode::Static;
        self.area = None;
    }

    pub(super) fn allows_network(&self) -> bool {
        self.network
    }

    pub(super) fn engaged(&self) -> bool {
        !matches!(self.mode, Mode::Static)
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
        let mut browser = false;
        if self.active() || !self.engaged() && !page.needs_script && !page.empty {
            browser = tool(
                bar,
                "html-browser",
                "\u{eb14}",
                locale.text("在默认浏览器中打开", "Open in default browser"),
                true,
            );
        }
        if self.engaged() {
            let exit = if self.active() {
                stop_button(bar, locale.text("退出交互预览", "Exit interactive preview"))
            } else {
                !page.needs_script
                    && !page.empty
                    && tool(
                        bar,
                        "html-static",
                        "\u{ea9b}",
                        locale.text("返回静态预览", "Return to static preview"),
                        true,
                    )
            };
            if exit {
                self.reset();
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
                locale.text("交互预览选项", "Interactive preview options"),
                true,
            )
        {
            self.mode = Mode::Prompt;
        }
        browser
    }

    pub(super) fn show(
        &mut self,
        ui: &mut Ui,
        page: &Page,
        root: Option<&Path>,
        path: &Path,
    ) -> bool {
        let locale = i18n::locale(ui.ctx());
        let area = ui.available_rect_before_wrap().intersect(ui.clip_rect());
        if self.active() {
            self.area = Some(area);
            #[cfg(windows)]
            if let Mode::Live(host) = &self.mode
                && host.ready()
            {
                ui.allocate_rect(area, egui::Sense::hover());
                return false;
            }
            if chrome::document_placeholder(
                ui,
                locale.text("正在启动交互预览…", "Starting interactive preview…"),
                chrome::SECONDARY,
                Some(locale.text("取消", "Cancel")),
            )
            .clicked()
            {
                self.reset();
                ui.ctx().request_repaint();
            }
            return false;
        }
        let failed = matches!(self.mode, Mode::Failed);
        let (status, hint) = if failed {
            (
                locale.text("无法启动交互预览", "Interactive preview unavailable"),
                locale.text(
                    "请检查系统 WebView2 运行时，或使用默认浏览器。",
                    "Check your WebView2 Runtime or open the file in your browser.",
                ),
            )
        } else if self.network {
            (
                locale.text(
                    "联网已开启 · 仅打开可信文件",
                    "Network on · Open trusted files only",
                ),
                locale.text(
                    "页面可向外部发送数据。可在「设置 → HTML 交互预览」中关闭联网。",
                    "Pages can send data to servers. Disable access in Settings → Interactive HTML preview.",
                ),
            )
        } else {
            (
                locale.text("联网已关闭", "Network off"),
                locale.text(
                    "预览仅加载本地资源。可在「设置 → HTML 交互预览」中允许联网。",
                    "Preview loads local resources only. Enable access in Settings → Interactive HTML preview.",
                ),
            )
        };
        let size = egui::vec2(
            (area.width() - 16.).clamp(1., 360.),
            area.height().clamp(1., 84.),
        );
        let rect = Rect::from_center_size(area.center(), size);
        let mut browser = false;
        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(rect)
                .layout(egui::Layout::top_down(egui::Align::Center)),
            |ui| {
                ui.shrink_clip_rect(area);
                ui.style_mut().override_font_id = Some(egui::FontId::proportional(13.));
                ui.spacing_mut().item_spacing.y = 6.;
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(status)
                            .size(12.)
                            .color(chrome::SECONDARY),
                    )
                    .selectable(false),
                )
                .on_hover_text(hint);

                // egui subtracts the themed stroke from padding before applying a
                // button's stroke override. Keep borderless hit areas stable in this scope.
                let widgets = &mut ui.visuals_mut().widgets;
                widgets.hovered.bg_stroke = egui::Stroke::NONE;
                widgets.active.bg_stroke = egui::Stroke::NONE;
                let width = rect.width().min(156.);
                let launch = if failed {
                    locale.text("重试", "Retry")
                } else {
                    locale.text("开启交互预览", "Start interactive preview")
                };
                if ui
                    .add(
                        egui::Button::new(egui::RichText::new(launch).color(egui::Color32::WHITE))
                            .fill(egui::Color32::from_rgb(24, 92, 156))
                            .corner_radius(4)
                            .min_size(egui::vec2(width, 28.)),
                    )
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    self.mode = root.map_or(Mode::Failed, |root| Mode::Starting {
                        root: root.to_owned(),
                        path: path.to_owned(),
                        source: page.source.clone(),
                    });
                    self.area = Some(area);
                    ui.ctx().request_repaint();
                }
                browser = ui
                    .add(
                        chrome::document_button(
                            locale.text("在默认浏览器中打开", "Open in default browser"),
                        )
                        .min_size(egui::vec2(width, 24.)),
                    )
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked();
            },
        );
        browser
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
    chrome::action_button(
        bar,
        rect,
        egui::Id::new("html-stop"),
        hint,
        false,
        |p, color| {
            let center = rect.center();
            p.circle_stroke(center, 6.5, egui::Stroke::new(1.25, color));
            p.rect_filled(
                Rect::from_center_size(center, egui::Vec2::splat(6.0)),
                1,
                chrome::FAILED,
            );
        },
    )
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
    chrome::action_button(bar, rect, id, hint, false, |p, color| {
        chrome::codicon(p, rect.center(), glyph, color)
    })
    .clicked()
}
