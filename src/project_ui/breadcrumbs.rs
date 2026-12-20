//! Browse project siblings without changing the side panel's selection or expansion.
use super::{EntryKind, FileClient, FileTree, Row, chrome, file_icons, i18n, path_menu};
use crate::ui_text;
use egui::{Color32, FontId, Id, Popup, Rect, Sense, Ui, Vec2, pos2, vec2};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

const ROW_HEIGHT: f32 = 22.0;
const NAME_SIZE: f32 = 13.0;

#[derive(Default)]
pub(super) struct MenuState {
    anchor: Option<Id>,
    tree: FileTree,
    reveal: bool,
    temporary: HashSet<PathBuf>,
}

impl MenuState {
    // Keep the file tree's existing requests. Release only directories requested
    // by the popup so repeatedly browsing paths cannot fill the shared cache.
    pub(super) fn cleanup(
        &mut self,
        ctx: &egui::Context,
        client: &mut FileClient,
        expanded: &HashSet<PathBuf>,
    ) {
        if self.anchor.is_some_and(|id| !Popup::is_id_open(ctx, id)) {
            for path in self.temporary.drain() {
                if !expanded.contains(&path) {
                    client.collapse(&path);
                }
            }
            *self = Self::default();
        }
    }

    fn load(&mut self, client: &mut FileClient, path: &Path) {
        if !client.directories.contains_key(path) {
            client.ensure_directory(path);
            if !path.as_os_str().is_empty() && client.directories.contains_key(path) {
                self.temporary.insert(path.to_owned());
            }
        }
    }
}

pub(crate) struct PathPicker<'a> {
    client: &'a mut FileClient,
    menu: &'a mut MenuState,
    pub(super) selected: Option<PathBuf>,
}

impl<'a> PathPicker<'a> {
    pub(super) fn new(client: &'a mut FileClient, menu: &'a mut MenuState) -> Self {
        Self {
            client,
            menu,
            selected: None,
        }
    }

    pub(crate) fn show(
        &mut self,
        ui: &mut Ui,
        path: &Path,
        display: &str,
        binary: bool,
        width: f32,
        tooltip: impl Fn(&mut Ui),
    ) {
        // On narrow windows only the last few components fit. Resolve them
        // from the real path, never from a truncated or escaped label.
        let parts = chrome::file_breadcrumbs(ui, display, binary, width);
        for (button, current) in parts.into_iter().rev().zip(path.ancestors()) {
            let Some(parent) = current.parent() else {
                continue;
            };
            let id = button.id.with("siblings");
            if !Popup::is_any_open(ui.ctx()) {
                button.clone().on_hover_ui(&tooltip);
            }
            // Diff breadcrumbs describe a revision, not a file opened from disk.
            let live_file = current == path
                && self
                    .client
                    .file
                    .as_ref()
                    .is_some_and(|file| file.path == path);
            button.context_menu(|ui| path_menu(ui, self.client, current, live_file));
            Popup::menu(&button)
                .id(id)
                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                .frame(
                    crate::dialogs::popup_frame(ui.style())
                        .inner_margin(egui::Margin::symmetric(1, 3))
                        .fill(Color32::from_rgb(41, 40, 38)),
                )
                .show(|ui| {
                    if self.menu.anchor != Some(id) || button.clicked() {
                        self.menu.anchor = Some(id);
                        self.menu.tree = FileTree::default();
                        self.menu.reveal = true;
                    }
                    self.list(ui, current, parent);
                });
        }
    }

    fn list(&mut self, ui: &mut Ui, current: &Path, parent: &Path) {
        let locale = i18n::locale(ui.ctx());
        self.menu.load(self.client, parent);
        let refreshed = self.menu.tree.refresh(parent, self.client, locale);
        let screen = ui.ctx().content_rect();
        let height = (screen.height() - 110.0).clamp(ROW_HEIGHT, ROW_HEIGHT * 13.0);
        ui.set_width((screen.width() - 16.0).clamp(1.0, 408.0));
        // The popup remembers its last size. Let a short or still-loading
        // listing grow when more rows arrive, up to the scroll limit.
        ui.set_max_height(height);
        ui.spacing_mut().item_spacing.y = 0.0;
        if self.client.limit_reached {
            ui.weak(locale.text(
                "已达到目录上限，请先收起菜单或文件树中的目录。",
                "Collapse folders in the menu or file tree to browse more.",
            ));
        }
        let tree = &self.menu.tree;
        let mut scroll = egui::ScrollArea::vertical().max_height(height);
        if refreshed
            && self.menu.reveal
            && let Some(index) = tree
                .rows
                .iter()
                .position(|row| matches!(row, Row::Entry(entry, _) if entry.path == current))
        {
            scroll = scroll.vertical_scroll_offset(
                ((index as f32 + 0.5) * ROW_HEIGHT - height * 0.5).max(0.0),
            );
            self.menu.reveal = false;
        }
        let mut toggle = None;
        chrome::scroll_rows(ui, scroll, ROW_HEIGHT, tree.rows.len(), |ui, range| {
            for index in range {
                let (_, rect) = ui.allocate_space(vec2(ui.available_width(), ROW_HEIGHT));
                match &tree.rows[index] {
                    Row::Note(_, depth, note) => {
                        paint_name(ui, rect, *depth, note, chrome::SECONDARY);
                    }
                    Row::Entry(entry, depth) => {
                        let dir = entry.kind == EntryKind::Directory;
                        let enabled = dir || entry.kind == EntryKind::File;
                        let response = ui.interact(
                            rect,
                            ui.make_persistent_id(&entry.path),
                            if enabled {
                                Sense::click()
                            } else {
                                Sense::hover()
                            },
                        );
                        response.widget_info(|| {
                            egui::WidgetInfo::labeled(
                                egui::WidgetType::Button,
                                enabled,
                                &entry.name,
                            )
                        });
                        if entry.path == current {
                            ui.painter()
                                .rect_filled(rect, 0.0, Color32::from_rgb(75, 75, 73));
                        } else if enabled && (response.hovered() || response.has_focus()) {
                            ui.painter()
                                .rect_filled(rect, 0.0, Color32::from_rgb(56, 56, 54));
                        }
                        let center = rect.left_center() + vec2(18.0 + *depth as f32 * 14.0, 0.0);
                        if dir {
                            let glyph = if tree.expanded.contains(&entry.path) {
                                "\u{eab4}"
                            } else {
                                "\u{eab6}"
                            };
                            chrome::codicon(ui.painter(), center, glyph, chrome::SECONDARY);
                        } else {
                            file_icons::icon(&entry.path.to_string_lossy(), false)
                                .paint(ui, Rect::from_center_size(center, Vec2::splat(14.0)));
                        }
                        let color = if entry.ignored || !enabled {
                            chrome::SECONDARY
                        } else {
                            chrome::TEXT
                        };
                        paint_name(ui, rect, *depth, &entry.name, color);
                        if response.clicked() && enabled {
                            if dir {
                                toggle = Some(entry.path.clone());
                            } else {
                                self.selected = Some(entry.path.clone());
                                ui.close();
                            }
                        }
                    }
                }
            }
        });
        if let Some(path) = toggle {
            if self.menu.tree.expanded.remove(&path) {
                self.menu
                    .tree
                    .expanded
                    .retain(|dir| !dir.starts_with(&path));
                // The sidebar may already have this folder open. Only release
                // requests that originated here, including nested folders.
                self.menu.temporary.retain(|dir| {
                    if dir.starts_with(&path) {
                        self.client.collapse(dir);
                        false
                    } else {
                        true
                    }
                });
            } else {
                self.menu.load(self.client, &path);
                if self.client.directories.contains_key(&path) {
                    self.menu.tree.expanded.insert(path);
                }
            }
            self.menu.tree.revision = None;
            ui.ctx().request_repaint();
        }
    }
}

fn paint_name(ui: &Ui, rect: Rect, depth: usize, name: &str, color: Color32) {
    let left = rect.left() + 29.0 + depth as f32 * 14.0;
    let width = rect.right() - left - 6.0;
    if width <= 0.0 {
        return;
    }
    let mut galley = ui_text::layout_font_rows(
        ui.ctx(),
        name,
        FontId::proportional(NAME_SIZE),
        color,
        width,
        1,
    );
    let baseline = galley.size().y * 0.5
        + ui_text::baseline_from_center(ui.ctx(), FontId::proportional(NAME_SIZE));
    ui_text::align_baselines(&mut galley, baseline);
    let pos = pos2(left, rect.center().y - galley.size().y * 0.5);
    ui.painter().galley(pos, galley.clone(), color);
    ui_text::paint_emoji(ui.painter(), pos, &galley, NAME_SIZE, color);
}
