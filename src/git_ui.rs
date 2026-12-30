//! Native read-only repository panel, shared by the app and acceptance probes.
use crate::{
    chrome,
    git::{GitClient, GitError, MAX_COMMITS, Snapshot},
    i18n,
};
use egui::{Color32, RichText};
pub mod diff;
mod files;
mod history;

#[derive(Default)]
pub struct GitView {
    history: bool,
    selected: Option<String>,
    open_file: Option<(crate::git::PatchSource, String)>,
    inspection: Option<crate::git::Inspection>,
    expanded_details: Option<std::sync::Arc<crate::git::CommitDetails>>,
    copied: Option<String>,
}
#[derive(Default)]
pub struct Actions {
    pub refresh: bool,
    pub more: bool,
    pub close: bool,
    pub inspect: Option<String>,
    pub file: Option<(crate::git::PatchSource, String)>,
}

/// Header text uses the font selected in ai-terminal, at the inherited UI size.
fn header_font(ui: &egui::Ui) -> egui::FontId {
    let mut font = egui::TextStyle::Body.resolve(ui.style());
    font.family = egui::FontFamily::Monospace;
    font
}
fn text_width(ui: &egui::Ui, text: &str) -> f32 {
    ui.painter()
        .layout_no_wrap(text.into(), header_font(ui), chrome::TEXT)
        .size()
        .x
}
fn branch_label(ui: &egui::Ui, client: Option<&GitClient>) -> String {
    if let Some(snapshot) = client.and_then(|c| c.snapshot.as_deref()) {
        format!(
            "{}{}{}",
            snapshot.branch,
            if snapshot.detached { " (HEAD)" } else { "" },
            if snapshot.total_files > 0 { " *" } else { "" }
        )
    } else {
        i18n::tr(ui.ctx(), "Git 仓库", "Git repository").into()
    }
}
fn branch_icon(ui: &mut egui::Ui) {
    let font = header_font(ui);
    ui.add(
        egui::Label::new(
            RichText::new("\u{ec6f}")
                .font(egui::FontId::new(
                    font.size,
                    egui::FontFamily::Name("codicons".into()),
                ))
                .color(chrome::SECONDARY),
        )
        .selectable(false),
    );
}
fn summary_width(ui: &egui::Ui, client: Option<&GitClient>) -> f32 {
    if client.and_then(|c| c.snapshot.as_ref()).is_none() {
        return 0.0;
    }
    let counts = client.and_then(|c| c.snapshot.as_ref()).map_or(0.0, |s| {
        text_width(ui, &format!("+{} −{}", s.added, s.deleted)) + 8.0
    });
    header_font(ui).size + text_width(ui, &branch_label(ui, client)) + counts + 20.0
}
pub fn summary(ui: &mut egui::Ui, client: Option<&GitClient>, open: &mut bool) -> egui::Response {
    if client.and_then(|c| c.snapshot.as_ref()).is_none() {
        return ui.allocate_response(egui::Vec2::ZERO, egui::Sense::hover());
    }
    ui.scope(|ui| {
        let font = header_font(ui);
        ui.style_mut().override_font_id = Some(font.clone());
        ui.spacing_mut().item_spacing = egui::vec2(4.0, 0.0);
        ui.spacing_mut().button_padding = egui::vec2(2.0, 0.0);
        ui.horizontal(|ui| {
            let locale = i18n::locale(ui.ctx());
            branch_icon(ui);
            let label = branch_label(ui, client);
            let snapshot = client.and_then(|c| c.snapshot.as_ref());
            let counts = snapshot.map(|s| (format!("+{}", s.added), format!("−{}", s.deleted)));
            let count_width = counts
                .as_ref()
                .map_or(0.0, |(a, d)| text_width(ui, a) + text_width(ui, d) + 8.0);
            let show_counts = counts.is_some() && ui.available_width() >= count_width + 40.0;
            let reserve = if show_counts { count_width } else { 0.0 }
                + if client.is_some_and(|c| {
                    c.loading || c.error.is_some() || c.snapshot.as_ref().is_some_and(|s| s.partial)
                }) {
                    font.size + 4.0
                } else {
                    0.0
                };
            let width = text_width(ui, &label).min((ui.available_width() - reserve - 4.0).max(8.0));
            if ui
                .add_sized(
                    [width, ui.text_style_height(&egui::TextStyle::Body)],
                    egui::Button::new(RichText::new(&label).font(font))
                        .truncate()
                        .selected(*open)
                        .frame(false),
                )
                .on_hover_text(format!(
                    "{}\n{}",
                    label,
                    locale.text("查看更改与提交历史", "View changes and commit history")
                ))
                .clicked()
            {
                *open = !*open;
            }
            if show_counts && let Some((added, deleted)) = counts {
                ui.colored_label(chrome::COMPLETED, added);
                ui.colored_label(chrome::FAILED, deleted);
            }
            if let Some(client) = client {
                if client.loading {
                    ui.label("…")
                        .on_hover_text(locale.text("刷新中…", "Refreshing…"));
                } else if client.error.is_some() {
                    ui.colored_label(chrome::WAITING, "!")
                        .on_hover_text(locale.text(
                            "Git 刷新失败，点击面板查看",
                            "Git refresh failed; open the panel for details",
                        ));
                } else if let Some(snapshot) = snapshot.filter(|s| s.partial) {
                    ui.label("≈")
                        .on_hover_text(statistics_hint(snapshot, locale));
                }
            }
        })
        .response
    })
    .inner
}

pub struct Header<'a> {
    pub name: &'a str,
    pub directory: &'a std::path::Path,
    pub scale: f32,
    pub connection: Option<(crate::model::Agent, &'a crate::status::Status)>,
}
/// One bounded row; long names/paths yield space instead of growing another line.
pub fn header(
    ui: &mut egui::Ui,
    header: Header<'_>,
    client: Option<&GitClient>,
    open: &mut bool,
) -> bool {
    header_inner(ui, header, client, open, None, None).reset_scale
}
pub fn header_with_files(
    ui: &mut egui::Ui,
    header: Header<'_>,
    client: Option<&GitClient>,
    open: &mut bool,
    files: &mut bool,
    project: Option<&std::path::Path>,
) -> bool {
    header_inner(ui, header, client, open, Some((files, project)), None).reset_scale
}

pub struct HeaderActions {
    pub reset_scale: bool,
    pub new_terminal: Option<crate::model::Agent>,
    pub new_web: bool,
}

pub fn session_header(
    ui: &mut egui::Ui,
    header: Header<'_>,
    client: Option<&GitClient>,
    open: &mut bool,
    files: &mut bool,
    project: Option<&std::path::Path>,
    session_id: &str,
) -> HeaderActions {
    header_inner(
        ui,
        header,
        client,
        open,
        Some((files, project)),
        Some(session_id),
    )
}

fn header_inner(
    ui: &mut egui::Ui,
    header: Header<'_>,
    client: Option<&GitClient>,
    open: &mut bool,
    files: Option<(&mut bool, Option<&std::path::Path>)>,
    session_id: Option<&str>,
) -> HeaderActions {
    let files = files.map(|(files, project)| {
        let root = project
            .or_else(|| {
                client
                    .and_then(|g| g.snapshot.as_ref())
                    .map(|s| s.root.as_path())
            })
            .unwrap_or(header.directory);
        (files, root)
    });
    let (rect, _) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), chrome::CONTROL),
        egui::Sense::hover(),
    );
    let font = header_font(ui);
    let gap = 8.0;
    let mut right = rect.right();
    let child = |ui: &mut egui::Ui, name: &str, left: f32, width: f32| {
        let bounds = egui::Rect::from_min_size(
            egui::pos2(left, rect.top()),
            egui::vec2(width.max(0.0), rect.height()),
        );
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .id_salt(name)
                .max_rect(bounds)
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        child.set_clip_rect(bounds.intersect(ui.clip_rect()));
        child.style_mut().override_font_id = Some(font.clone());
        child.spacing_mut().button_padding = egui::vec2(4.0, 2.0);
        child
    };
    let scale = format!("{:.0}%", header.scale * 100.0);
    let scale_width = (text_width(ui, &scale) + 8.0).min(rect.width() * 0.3);
    right -= scale_width;
    let mut scale_ui = child(ui, "terminal-header-scale", right, scale_width);
    let reset_scale = scale_ui
        .add_sized(
            [scale_width, chrome::CONTROL],
            egui::Button::new(scale).frame(false),
        )
        .on_hover_text(i18n::tr(
            ui.ctx(),
            "Ctrl＋滚轮缩放整个界面 · 点击恢复 100%",
            "Ctrl+wheel zooms the window · Click to reset to 100%",
        ))
        .clicked();
    right -= gap;
    let mut new_web = false;
    if let Some(id) = session_id
        && right - rect.left() >= chrome::CONTROL * 2. + gap
    {
        right -= chrome::CONTROL;
        let slot = egui::Rect::from_min_size(
            egui::pos2(right, rect.top()),
            egui::Vec2::splat(chrome::CONTROL),
        );
        new_web = chrome::action_button(
            ui,
            slot,
            egui::Id::new(("new-web-tab", id)),
            i18n::tr(ui.ctx(), "新建网页标签", "New web tab"),
            false,
            |p, c| chrome::codicon(p, slot.center(), "\u{eb01}", c),
        )
        .clicked();
        right -= gap;
    }
    let mut new_terminal = None;
    if let Some(id) = session_id
        && right - rect.left() >= chrome::CONTROL
    {
        right -= chrome::CONTROL;
        let trigger = chrome::icon_at(
            ui,
            egui::Rect::from_min_size(
                egui::pos2(right, rect.top()),
                egui::Vec2::splat(chrome::CONTROL),
            ),
            egui::Id::new(("new-terminal-tab", id)),
            chrome::ActionIcon::NewTerminal,
            i18n::tr(
                ui.ctx(),
                "在此会话中新建终端",
                "New terminal in this session",
            ),
        );
        new_terminal = crate::sidebar::shell_menu(&trigger);
        right -= gap;
    }
    if let Some((agent, status)) = header.connection
        && rect.width() > 540.0
    {
        let label = i18n::activity(i18n::locale(ui.ctx()), status.activity);
        let width = text_width(ui, label) + 20.0;
        right -= width;
        crate::connection_ui::show(
            &mut child(ui, "terminal-header-status", right, width),
            agent,
            status,
        );
        right -= gap;
    }
    let files_width = files.as_ref().map_or(0.0, |(_, root)| {
        let label = crate::project_ui::project_name(root);
        (text_width(ui, &label) + font.size + 24.0)
            .min(rect.width() * 0.28)
            .min(240.0)
    });
    let name_width = crate::ui_text::layout_font_rows(
        ui.ctx(),
        header.name,
        font.clone(),
        chrome::TEXT,
        f32::INFINITY,
        1,
    )
    .size()
    .x
    .min(rect.width() * 0.24)
    .min(220.0);
    let git_width = summary_width(ui, client)
        .min(
            (right
                - rect.left()
                - name_width
                - gap * 2.0
                - if files.is_some() {
                    files_width + gap
                } else {
                    0.0
                })
            .max(0.0),
        )
        .min(rect.width() * 0.45);
    if git_width > 0.0 {
        right -= git_width;
        summary(
            &mut child(ui, "terminal-header-git", right, git_width),
            client,
            open,
        );
        right -= gap;
    }
    if let Some((files, root)) = files {
        let width = files_width.min((right - rect.left()).max(0.0));
        right -= width;
        let mut button_ui = child(ui, "terminal-header-files", right, width);
        if crate::project_ui::project_button(&mut button_ui, root, width, *files).clicked() {
            *files = !*files;
            if *files {
                *open = false;
            }
        }
        right -= gap;
    }
    let name_width = name_width.min((right - rect.left()).max(0.0));
    crate::ui_text::label_with_font(
        &mut child(ui, "terminal-header-name", rect.left(), name_width),
        header.name,
        font.clone(),
        chrome::TEXT,
        name_width,
    )
    .on_hover_ui(|ui| {
        crate::ui_text::multiline_label(
            ui,
            &format!("{}\n{}", header.name, header.directory.display()),
        );
    });
    let left = rect.left() + name_width + gap;
    if right - left > 24.0 {
        let mut path_ui = child(ui, "terminal-header-directory", left, right - left);
        crate::ui_text::label_with_font(
            &mut path_ui,
            &header.directory.to_string_lossy(),
            font,
            chrome::SECONDARY,
            right - left,
        )
        .on_hover_ui(|ui| {
            crate::ui_text::multiline_label(ui, &header.directory.display().to_string());
        });
    }
    HeaderActions {
        reset_scale,
        new_terminal,
        new_web,
    }
}
impl GitView {
    pub fn select_commit(&mut self, id: &str) {
        self.history = true;
        self.selected = Some(id.into());
    }
    pub fn set_history(&mut self, history: bool) {
        self.history = history;
    }
    pub fn reset(&mut self) {
        self.selected = None;
        self.open_file = None;
        self.inspection = None;
        self.expanded_details = None;
    }
    pub fn panel(
        &mut self,
        ui: &mut egui::Ui,
        client: Option<&GitClient>,
        open: &mut bool,
    ) -> Actions {
        let open_file = client
            .and_then(|c| c.patch.as_ref())
            .map(|p| (&p.source, &p.path));
        if self.open_file.as_ref().map(|(id, path)| (id, path)) != open_file {
            self.open_file = open_file.map(|(id, path)| (id.clone(), path.clone()));
        }
        if !*open {
            return Actions::default();
        }
        self.inspection = client.and_then(|c| c.inspection.clone());
        if let Some(data) = self.inspection.as_ref().and_then(|i| i.data.as_ref())
            && self.selected.as_deref() == Some(data.id.as_str())
        {
            self.expanded_details = Some(data.clone());
        }
        let mut actions = Actions::default();
        let available = ui.available_width();
        let maximum = (available * 0.55).max(80.0);
        egui::Panel::right("repository-inspector")
            .resizable(true)
            .default_size(340.0)
            .min_size(240.0_f32.min(maximum))
            .max_size(maximum)
            .frame(egui::Frame::new().fill(chrome::PANEL_BG).inner_margin(12))
            .show(ui, |ui| {
                actions = self.client_contents(ui, client, true);
            });
        if actions.close {
            *open = false;
        }
        actions
    }
    /// Captures/tests use the same controls and immutable snapshot as production.
    pub fn contents(
        &mut self,
        ui: &mut egui::Ui,
        snapshot: Option<&Snapshot>,
        error: Option<&GitError>,
        loading: bool,
        not_repository: bool,
        limit: usize,
    ) -> Actions {
        self.contents_inner(
            ui,
            snapshot,
            error,
            loading,
            not_repository,
            limit,
            true,
            true,
        )
    }
    pub fn contents_without_header(
        &mut self,
        ui: &mut egui::Ui,
        client: Option<&GitClient>,
    ) -> Actions {
        self.inspection = client.and_then(|c| c.inspection.clone());
        let open_file = client
            .and_then(|c| c.patch.as_ref())
            .map(|p| (p.source.clone(), p.path.clone()));
        self.open_file = open_file;
        if let Some(data) = self.inspection.as_ref().and_then(|i| i.data.as_ref())
            && self.selected.as_deref() == Some(data.id.as_str())
        {
            self.expanded_details = Some(data.clone());
        }
        self.client_contents(ui, client, false)
    }
    fn client_contents(
        &mut self,
        ui: &mut egui::Ui,
        client: Option<&GitClient>,
        with_header: bool,
    ) -> Actions {
        self.contents_inner(
            ui,
            client.and_then(|c| c.snapshot.as_deref()),
            client.and_then(|c| c.error.as_ref()),
            client.is_some_and(|c| c.loading),
            client.is_some_and(|c| c.not_repository),
            client.map_or(50, |c| c.limit),
            with_header,
            client.is_none_or(|c| c.watching),
        )
    }
    fn view_tabs(&mut self, ui: &mut egui::Ui, count: usize) {
        let locale = i18n::locale(ui.ctx());
        let changes = locale.text("更改", "Changes");
        let history = locale.text("提交历史", "History");
        ui.add_space(chrome::TAB_GAP);
        let (row, _) = ui.allocate_exact_size(
            egui::vec2(ui.available_width(), chrome::TAB_HEIGHT),
            egui::Sense::hover(),
        );
        ui.painter()
            .hline(row.x_range(), row.bottom(), chrome::tab_divider(ui));
        let ui = &mut ui.new_child(
            egui::UiBuilder::new()
                .max_rect(row)
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        // Reserve five count digits even for a clean tree. Hover and selection
        // affect paint only, never the padding or the neighboring hit target.
        let font = files::list_font();
        let padding = 8.0;
        let width = |text: String| {
            ui.painter()
                .layout_no_wrap(text, font.clone(), chrome::TEXT)
                .size()
                .x
                .ceil()
                + 2.0 * padding
                + 1.0
        };
        let available = (ui.available_width() - ui.spacing().item_spacing.x).max(0.0);
        let right = width(history.into()).min(available / 2.0);
        let left = width(format!("{changes} (00000)")).min(available - right);
        let label = format!("{changes} ({count})");
        let tabs =
            [(false, label.as_str(), left), (true, history, right)].map(|(mode, text, w)| {
                let (rect, response) =
                    ui.allocate_exact_size(egui::vec2(w, 22.0), egui::Sense::click());
                if response.clicked() {
                    self.history = mode;
                }
                (mode, text, rect, response)
            });
        for (mode, text, rect, response) in tabs {
            let selected = self.history == mode;
            response.widget_info(|| {
                egui::WidgetInfo::selected(
                    egui::WidgetType::Button,
                    ui.is_enabled(),
                    selected,
                    text,
                )
            });
            let fill = if response.is_pointer_button_down_on() {
                Color32::from_gray(72)
            } else if selected {
                ui.visuals().selection.bg_fill
            } else if response.hovered() || response.has_focus() {
                Color32::from_gray(chrome::BUTTON_HOVER)
            } else {
                Color32::TRANSPARENT
            };
            ui.painter().rect_filled(rect, chrome::TOOL_RADIUS, fill);
            let pad = padding.min(rect.width() / 5.0);
            let galley = crate::ui_text::layout_font_rows(
                ui.ctx(),
                text,
                font.clone(),
                chrome::TEXT,
                rect.width() - 2.0 * pad,
                1,
            );
            if galley.elided {
                response.on_hover_text(text);
            }
            let pos = rect.left_center() + egui::vec2(pad, -galley.size().y / 2.0);
            ui.painter()
                .with_clip_rect(rect.intersect(ui.clip_rect()))
                .galley(pos, galley, chrome::TEXT);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn contents_inner(
        &mut self,
        ui: &mut egui::Ui,
        snapshot: Option<&Snapshot>,
        error: Option<&GitError>,
        loading: bool,
        not_repository: bool,
        limit: usize,
        with_header: bool,
        watching: bool,
    ) -> Actions {
        ui.style_mut().override_font_id = Some(header_font(ui));
        let locale = i18n::locale(ui.ctx());
        let mut actions = Actions::default();
        if with_header {
            ui.horizontal(|ui| {
                if let Some(snapshot) = snapshot {
                    let controls = text_width(ui, locale.text("读取中…", "Reading…"))
                        .max(text_width(ui, locale.text("刷新", "Refresh")))
                        + chrome::CONTROL
                        + 32.0;
                    let width = (ui.available_width() - controls).max(1.0);
                    ui.add_sized(
                        [width, chrome::CONTROL],
                        egui::Label::new(
                            RichText::new(
                                snapshot
                                    .root
                                    .file_name()
                                    .unwrap_or(snapshot.root.as_os_str())
                                    .to_string_lossy(),
                            )
                            .strong(),
                        )
                        .truncate(),
                    )
                    .on_hover_text(snapshot.root.display().to_string());
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    actions.close = chrome::icon_button(
                        ui,
                        egui::Id::new("git-close"),
                        chrome::ActionIcon::Close,
                        locale.text("收起 Git 面板", "Close Git panel"),
                    )
                    .clicked();
                    actions.refresh = ui
                        .add_enabled(
                            !loading,
                            chrome::document_button(if loading {
                                locale.text("读取中…", "Reading…")
                            } else {
                                locale.text("刷新", "Refresh")
                            }),
                        )
                        .on_hover_text(locale.text("读取本地仓库", "Read local repository"))
                        .clicked();
                });
            });
        }
        // Keep transient refresh errors and statistics below the navigation.
        if let Some(snapshot) = snapshot {
            if with_header {
                ui.separator();
            }
            self.view_tabs(ui, snapshot.total_files);
            if !watching {
                ui.weak(locale.text(
                    "目录监控不可用，可手动刷新。",
                    "Directory monitoring is unavailable; refresh manually.",
                ));
            }
        }
        if let Some(error) = error {
            let message = match error {
                GitError::Missing => locale
                    .text(
                        "未找到 Git，请安装 Git for Windows 后刷新。",
                        "Git was not found. Install Git for Windows, then refresh.",
                    )
                    .into(),
                GitError::Command(message) => {
                    format!(
                        "{}\n{}",
                        locale.text("读取失败", "Read failed"),
                        display_text(message, 700)
                    )
                }
                GitError::Cancelled => String::new(),
                GitError::InvalidUtf8 => locale
                    .text(
                        "文件内容不是有效 UTF-8，无法准确显示。",
                        "File content is not valid UTF-8 and cannot be displayed accurately.",
                    )
                    .into(),
            };
            ui.colored_label(chrome::WAITING, message);
        }
        let Some(snapshot) = snapshot else {
            if !loading && error.is_none() {
                chrome::list_message(
                    ui,
                    if not_repository {
                        locale.text(
                            "当前目录不在 Git 仓库中。",
                            "The current directory is not in a Git repository.",
                        )
                    } else {
                        locale.text(
                            "工作目录不可用，暂时无法查看仓库。",
                            "Git needs an available working directory.",
                        )
                    },
                );
            }
            return actions;
        };
        ui.style_mut().override_font_id = Some(files::list_font());
        if snapshot.unborn && !self.history {
            chrome::list_message(ui, locale.text("尚无提交", "No commits yet"));
        }
        if snapshot.partial {
            ui.weak(format!(
                "{} {}",
                snapshot.omitted_files,
                locale.text("个文件未计入行数", "files excluded from line counts")
            ))
            .on_hover_text(statistics_hint(snapshot, locale));
        }
        if !self.history && snapshot.files.len() < snapshot.total_files {
            ui.weak(format!(
                "{} {} / {}",
                locale.text("显示文件", "Files shown"),
                snapshot.files.len(),
                snapshot.total_files
            ));
        }
        ui.spacing_mut().item_spacing.y = 0.0;
        // Keep the last visible node and subject as legible as the rest of the graph.
        ui.spacing_mut().scroll.fade.strength = 0.0;
        let scroll = egui::ScrollArea::vertical()
            .id_salt(if self.history {
                "git-history-scroll"
            } else {
                "git-files-scroll"
            })
            .auto_shrink([false, false]);
        if self.history {
            chrome::scroll(ui, scroll, |ui| {
                if snapshot.commits.is_empty() {
                    chrome::list_message(
                        ui,
                        locale.text("当前分支尚无提交。", "This branch has no commits yet."),
                    );
                }
                history::show(ui, self, snapshot, &mut actions);
                if snapshot.more && limit < MAX_COMMITS {
                    actions.more = ui
                        .add(chrome::document_button(
                            locale.text("加载更多提交", "Load more commits"),
                        ))
                        .clicked();
                } else if snapshot.more {
                    ui.weak(locale.text(
                        "已显示最近 300 条提交。",
                        "Showing the most recent 300 commits.",
                    ));
                }
            });
        } else {
            if snapshot.files.is_empty() && !snapshot.unborn {
                chrome::list_message(ui, locale.text("工作区干净", "Working tree clean"));
            }
            chrome::scroll_rows(
                ui,
                scroll,
                files::row_height(ui),
                snapshot.files.len(),
                |ui, rows| {
                    for file in &snapshot.files[rows] {
                        let response = files::show(
                            ui,
                            files::FileRow {
                                path: &file.path,
                                status: &format!("{}{}", file.index, file.worktree),
                                added: file.added,
                                deleted: file.deleted,
                                binary: file.binary,
                                omitted: file.omitted,
                                selected: self.open_file.as_ref().is_some_and(|(source, path)| {
                                    source == &crate::git::PatchSource::WorkingTree
                                        && path == &file.path
                                }),
                            },
                            egui::Id::new(("git-working-file", &file.path)),
                        );
                        if response
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        {
                            actions.file =
                                Some((crate::git::PatchSource::WorkingTree, file.path.clone()));
                        }
                    }
                },
            );
        }
        actions
    }
}
fn statistics_hint(snapshot: &crate::git::Snapshot, locale: i18n::Locale) -> String {
    format!("{} {}", snapshot.omitted_files, locale.text(
        "个文件依赖内容过滤器，未执行外部程序，未计入行数。",
        "files require content filters; external code was not run and their line counts are excluded."
    ))
}

fn display_text(text: &str, limit: usize) -> String {
    let mut chars = text.chars();
    let mut result: String = chars
        .by_ref()
        .take(limit)
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    if chars.next().is_some() {
        result.push('…');
    }
    result
}
fn date(timestamp: i64) -> String {
    let days = timestamp.div_euclid(86400) + 719468;
    let era = days.div_euclid(146097);
    let doe = days - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = mp + if mp < 10 { 3 } else { -9 };
    let year = year + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

#[cfg(test)]
mod statistics_tests {
    use super::*;
    #[test]
    fn actual_omissions_have_localized_reasons_without_confusing_them_with_display_limits() {
        let mut snapshot = crate::git::Snapshot {
            root: Default::default(),
            git_dir: Default::default(),
            common_dir: Default::default(),
            branch: String::new(),
            detached: false,
            unborn: false,
            added: 0,
            deleted: 0,
            total_files: 10_001,
            files: vec![],
            partial: true,
            omitted_files: 0,
            commits: vec![],
            more: false,
        };
        snapshot.omitted_files = 2;
        let en = statistics_hint(&snapshot, i18n::Locale::En);
        assert!(en.contains("2 files require") && en.contains("content filter"));
        let zh = statistics_hint(&snapshot, i18n::Locale::ZhCn);
        assert!(zh.contains("内容过滤器") && zh.contains("未执行外部程序"));
        assert!(!en.contains("10001") && !en.contains("display limit"));
    }
}
