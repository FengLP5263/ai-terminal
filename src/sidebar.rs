use crate::{
    appearance, chrome,
    model::{Agent, SessionAvatar, SessionColor, SessionGroup, session_group},
    status::Activity,
};
use egui::{Color32, Pos2, Rect, Sense, Stroke, Vec2};
use std::{
    collections::VecDeque,
    io::{BufReader, Cursor},
    sync::{Arc, Mutex},
    time::Duration,
};

mod companions;
mod remote_chat;
pub use remote_chat::RemoteChannel;

const RAIL_WIDTH: f32 = chrome::RAIL_ROW + 16.0;
const RESIZE_GRIP: &str = "sidebar-resize";
const RESIZE_DURATION: f64 = 0.16;

#[derive(Clone, Copy)]
struct WidthTransition {
    from: f32,
    to: f32,
    started: f64,
    rail: bool,
}

impl WidthTransition {
    fn width(self, now: f64) -> f32 {
        let progress = ((now - self.started) / RESIZE_DURATION).clamp(0.0, 1.0) as f32;
        egui::lerp(
            self.from..=self.to,
            egui::emath::easing::cubic_out(progress),
        )
    }
}

pub struct Entry<'a> {
    pub id: &'a str,
    pub name: &'a str,
    pub directory: &'a std::path::Path,
    pub agent: Agent,
    pub avatar: SessionAvatar,
    pub color: Option<SessionColor>,
    pub activity: Activity,
    pub unread: bool,
    pub question_unread: bool,
    pub remote: Vec<RemoteChannel>,
    pub hint: String,
}

#[derive(Default, Debug)]
pub struct Actions {
    pub create: Option<Agent>,
    pub settings: bool,
    pub search: bool,
    pub toggle: bool,
    pub hide: bool,
    pub select: Option<String>,
    pub rename: Option<String>,
    pub gateway: bool,
    pub remote_chat: Option<(String, RemoteChannel)>,
    pub avatar: Option<(String, SessionAvatar)>,
    pub upload_avatar: Option<String>,
    pub delete_avatar: Option<uuid::Uuid>,
    pub group: Option<GroupAction>,
    pub color: Option<(String, Option<SessionColor>)>,
    pub close: Option<String>,
    pub reorder: Option<(String, String, bool)>,
    pub width: f32,
    pub resize_width: Option<f32>,
}

#[derive(Debug)]
pub enum GroupAction {
    Create(String),
    Assign(String, Option<String>),
    Rename(String),
    Dissolve(String),
}

#[derive(Clone)]
struct DragSession {
    id: String,
    grab: Vec2,
}

#[derive(Clone)]
pub struct Icons {
    companions: companions::Portraits,
    custom: Option<Arc<Mutex<CustomIcons>>>,
    codex: Arc<Mutex<IconRaster>>,
    claude: Arc<Mutex<IconRaster>>,
    qoder: Arc<Mutex<IconRaster>>,
    kimi: Arc<Mutex<IconRaster>>,
    zcode: Arc<Mutex<IconRaster>>,
    trae: Arc<Mutex<IconRaster>>,
    antigravity: Arc<Mutex<IconRaster>>,
}
struct CustomIcons {
    directory: std::path::PathBuf,
    library: Arc<Vec<uuid::Uuid>>,
    entries: VecDeque<(uuid::Uuid, Option<IconRaster>)>,
}

impl CustomIcons {
    fn texture(
        &mut self,
        ctx: &egui::Context,
        id: uuid::Uuid,
        size: usize,
    ) -> Option<egui::TextureId> {
        let index = self.entries.iter().position(|(key, _)| *key == id);
        let mut entry = index
            .and_then(|index| self.entries.remove(index))
            .unwrap_or_else(|| {
                let image = crate::custom_avatar::load(&self.directory, id);
                (
                    id,
                    image.map(|source| IconRaster {
                        name: "session-custom-avatar",
                        source,
                        sizes: Default::default(),
                    }),
                )
            });
        let texture = entry.1.as_mut().map(|image| image.texture(ctx, size));
        self.entries.push_front(entry);
        self.entries.truncate(24);
        texture
    }
}

struct IconRaster {
    name: &'static str,
    source: egui::ColorImage,
    sizes: VecDeque<(usize, egui::TextureHandle)>,
}
impl IconRaster {
    fn load(name: &'static str, bytes: &[u8]) -> Self {
        let mut decoder = png::Decoder::new(BufReader::new(Cursor::new(bytes)));
        decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
        let mut reader = decoder.read_info().expect("embedded icon header");
        let mut pixels = vec![0; reader.output_buffer_size().expect("small icon")];
        let info = reader
            .next_frame(&mut pixels)
            .expect("embedded icon pixels");
        let size = [info.width as usize, info.height as usize];
        let pixels = &pixels[..info.buffer_size()];
        let image = match info.color_type {
            png::ColorType::Rgba => egui::ColorImage::from_rgba_unmultiplied(size, pixels),
            png::ColorType::Rgb => egui::ColorImage::from_rgb(size, pixels),
            _ => panic!("embedded icon must be RGB/RGBA"),
        };
        Self {
            name,
            source: image,
            sizes: VecDeque::new(),
        }
    }
    fn texture(&mut self, ctx: &egui::Context, pixels: usize) -> egui::TextureId {
        if let Some((_, texture)) = self.sizes.iter().find(|(size, _)| *size == pixels) {
            return texture.id();
        }
        let image = minify_icon(&self.source, pixels);
        let texture = ctx.load_texture(
            format!("{}-{pixels}", self.name),
            image,
            egui::TextureOptions::LINEAR,
        );
        let id = texture.id();
        if self.sizes.len() == 12 {
            self.sizes.pop_front();
        }
        self.sizes.push_back((pixels, texture));
        id
    }
}

/// Area filtering preserves thin strokes when a 640px source becomes a 20px avatar.
/// Run once per physical size, sharing a bounded cache across all viewports.
fn minify_icon(source: &egui::ColorImage, size: usize) -> egui::ColorImage {
    let mut output = egui::ColorImage::filled([size, size], Color32::TRANSPARENT);
    let ratio_x = source.width() as f32 / size as f32;
    let ratio_y = source.height() as f32 / size as f32;
    for y in 0..size {
        let top = y as f32 * ratio_y;
        let bottom = (y + 1) as f32 * ratio_y;
        for x in 0..size {
            let left = x as f32 * ratio_x;
            let right = (x + 1) as f32 * ratio_x;
            let mut rgba = [0.0_f32; 4];
            for sy in top.floor() as usize..(bottom.ceil() as usize).min(source.height()) {
                let wy = (bottom.min((sy + 1) as f32) - top.max(sy as f32)).max(0.0);
                for sx in left.floor() as usize..(right.ceil() as usize).min(source.width()) {
                    let weight = wy * (right.min((sx + 1) as f32) - left.max(sx as f32)).max(0.0);
                    for (sum, value) in rgba.iter_mut().zip(source[(sx, sy)].to_array()) {
                        *sum += value as f32 * weight;
                    }
                }
            }
            let rgba = rgba.map(|sum| (sum / (ratio_x * ratio_y)).round() as u8);
            output[(x, y)] = Color32::from_rgba_premultiplied(rgba[0], rgba[1], rgba[2], rgba[3]);
        }
    }
    output
}

impl Icons {
    pub fn new(ctx: &egui::Context) -> Self {
        let load = |name, bytes: &[u8]| Arc::new(Mutex::new(IconRaster::load(name, bytes)));
        let _ = ctx;
        Self {
            companions: Default::default(),
            custom: None,
            codex: load("agent-codex", include_bytes!("../assets/icons/openai.png")),
            claude: load(
                "agent-claude",
                include_bytes!("../assets/icons/claude-color.png"),
            ),
            qoder: load(
                "agent-qoder-cn",
                include_bytes!("../assets/icons/qoder.png"),
            ),
            kimi: load(
                "agent-kimi-code",
                include_bytes!("../assets/icons/kimi-color.png"),
            ),
            zcode: load(
                "agent-zcode",
                include_bytes!("../assets/icons/zcode-color.png"),
            ),
            antigravity: load(
                "agent-antigravity",
                include_bytes!("../assets/icons/antigravity-color.png"),
            ),
            trae: load(
                "agent-trae",
                include_bytes!("../assets/icons/trae-color.png"),
            ),
        }
    }
    pub fn with_custom_avatars(mut self, directory: std::path::PathBuf) -> Self {
        self.custom = Some(Arc::new(Mutex::new(CustomIcons {
            library: Arc::new(crate::custom_avatar::library(&directory)),
            directory,
            entries: VecDeque::new(),
        })));
        self
    }
    pub fn custom_avatar_ids(&self) -> Arc<Vec<uuid::Uuid>> {
        self.custom
            .as_ref()
            .map(|custom| custom.lock().unwrap().library.clone())
            .unwrap_or_default()
    }

    pub fn import_custom_avatar(&self, image: image::RgbaImage) -> std::io::Result<uuid::Uuid> {
        let custom = self.custom.as_ref().ok_or(std::io::ErrorKind::NotFound)?;
        let mut custom = custom.lock().unwrap();
        let key = crate::custom_avatar::save(&custom.directory, image)?;
        Arc::make_mut(&mut custom.library).insert(0, key);
        Ok(key)
    }

    pub fn remove_custom_avatar(&self, key: uuid::Uuid) -> std::io::Result<()> {
        let custom = self.custom.as_ref().ok_or(std::io::ErrorKind::NotFound)?;
        let mut custom = custom.lock().unwrap();
        crate::custom_avatar::remove(&custom.directory, key)?;
        Arc::make_mut(&mut custom.library).retain(|id| *id != key);
        custom.entries.retain(|(id, _)| *id != key);
        Ok(())
    }

    pub fn paint_avatar(
        &self,
        painter: &egui::Painter,
        rect: Rect,
        agent: Agent,
        avatar: SessionAvatar,
        id: egui::Id,
        hovered: bool,
    ) {
        if !self.paint_portrait(painter, rect, avatar, id, hovered) {
            self.paint(painter, rect, agent);
        }
    }

    /// Return false for the default icon or a missing custom portrait.
    pub(crate) fn paint_portrait(
        &self,
        painter: &egui::Painter,
        rect: Rect,
        avatar: SessionAvatar,
        id: egui::Id,
        hovered: bool,
    ) -> bool {
        if let SessionAvatar::Custom(key) = avatar
            && let Some(custom) = &self.custom
        {
            let size = (rect.width() * painter.pixels_per_point())
                .round()
                .clamp(1.0, 192.0) as usize;
            if let Some(texture) = custom.lock().unwrap().texture(painter.ctx(), key, size) {
                painter.circle_filled(rect.center(), rect.width() / 2.0, Color32::from_gray(29));
                painter.image(
                    texture,
                    rect,
                    Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                    Color32::WHITE,
                );
                return true;
            }
        }
        self.companions.paint(painter, rect, avatar, id, hovered)
    }

    pub fn paint(&self, painter: &egui::Painter, rect: Rect, agent: Agent) {
        let ppp = painter.pixels_per_point();
        let rect = chrome::pixel_aligned_square(rect.center(), rect.width(), ppp);
        painter.circle_filled(rect.center(), rect.width() / 2.0, Color32::from_gray(29));
        let avatar_pixels = (rect.width() * ppp).round();
        let icon_pixels = (avatar_pixels * chrome::AVATAR_ICON / chrome::AVATAR).round();
        let icon = chrome::pixel_aligned_square(rect.center(), icon_pixels / ppp, ppp);
        self.paint_agent_icon(painter, icon, agent);
    }

    pub(crate) fn paint_agent_icon(&self, painter: &egui::Painter, icon: Rect, agent: Agent) {
        match agent {
            Agent::Codex
            | Agent::Claude
            | Agent::QoderCn
            | Agent::Qoder
            | Agent::Kimi
            | Agent::ZCode
            | Agent::Trae
            | Agent::Antigravity => {
                let texture = match agent {
                    Agent::Codex => &self.codex,
                    Agent::QoderCn | Agent::Qoder => &self.qoder,
                    Agent::Kimi => &self.kimi,
                    Agent::ZCode => &self.zcode,
                    Agent::Trae => &self.trae,
                    Agent::Antigravity => &self.antigravity,
                    _ => &self.claude,
                };
                painter.image(
                    texture.lock().unwrap().texture(
                        painter.ctx(),
                        (icon.width() * painter.pixels_per_point())
                            .round()
                            .clamp(1.0, 256.0) as usize,
                    ),
                    icon,
                    Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                    Color32::WHITE,
                );
            }
            Agent::Shell | Agent::Cmd | Agent::Bash => chrome::paint_shell(painter, icon, agent),
        }
    }
}

/// Shared status indicator used by the sidebar and floating session rail.
pub fn paint_status(ui: &egui::Ui, avatar: Rect, activity: Activity, unread: bool, fill: Color32) {
    paint_status_with_attention(ui, avatar, activity, unread, false, fill);
}

pub fn paint_status_with_attention(
    ui: &egui::Ui,
    avatar: Rect,
    activity: Activity,
    unread: bool,
    question_unread: bool,
    fill: Color32,
) {
    paint_status_on(
        ui,
        ui.painter(),
        avatar,
        activity,
        unread,
        question_unread,
        fill,
    );
}

fn paint_status_on(
    ui: &egui::Ui,
    painter: &egui::Painter,
    avatar: Rect,
    activity: Activity,
    unread: bool,
    question_unread: bool,
    fill: Color32,
) {
    let scale = avatar.width() / chrome::AVATAR;
    let indicator = avatar.right_bottom() - egui::vec2(2.0, 2.0) * scale;
    let surface = fill;
    if activity == Activity::Working && !question_unread {
        painter.circle_filled(indicator, 5.5 * scale, surface);
        let time = ui.input(|i| i.time as f32);
        let points = (0..13)
            .map(|i| {
                let a = time * 4.0 + i as f32 / 12.0 * 4.6;
                indicator + egui::vec2(a.cos(), a.sin()) * (4.0 * scale)
            })
            .collect();
        painter.add(egui::Shape::line(
            points,
            Stroke::new(1.75 * scale, chrome::WORKING),
        ));
        ui.ctx().request_repaint_after(Duration::from_millis(80));
    } else if activity == Activity::Waiting || question_unread || unread {
        painter.circle_filled(indicator, 5.5 * scale, surface);
        painter.circle_filled(
            indicator,
            3.5 * scale,
            if activity == Activity::Failed && unread {
                chrome::FAILED
            } else if activity == Activity::Waiting || question_unread {
                chrome::WAITING
            } else {
                chrome::COMPLETED
            },
        );
    }
}

#[derive(Clone, Copy)]
struct GroupMark<'a> {
    group: &'a SessionGroup,
    first: bool,
}

fn group_mark<'a>(
    groups: &'a [SessionGroup],
    entries: &[Entry<'_>],
    id: &str,
) -> Option<GroupMark<'a>> {
    let group = session_group(groups, id)?;
    Some(GroupMark {
        group,
        first: entries
            .iter()
            .find(|entry| group.members.iter().any(|member| member == entry.id))
            .is_some_and(|entry| entry.id == id),
    })
}

#[derive(Clone, Copy)]
struct CardStyle<'a> {
    selected: bool,
    hovered: bool,
    raised: bool,
    group: Option<GroupMark<'a>>,
}

pub(crate) fn paint_group_mark(painter: &egui::Painter, avatar: Rect, name: &str, scale: f32) {
    let badge = Rect::from_center_size(
        Pos2::new(avatar.right() - 3.0 * scale, avatar.top() + 3.0 * scale),
        Vec2::splat(12.0 * scale),
    );
    painter.rect_filled(badge, (2.0 * scale) as u8, Color32::WHITE);
    painter.text(
        badge.center(),
        egui::Align2::CENTER_CENTER,
        name.chars()
            .next()
            .map(|c| c.to_string())
            .unwrap_or_default(),
        egui::FontId::proportional(9.0 * scale),
        Color32::BLACK,
    );
}

fn edit_session_button(ui: &egui::Ui, card: Rect, entry: &Entry<'_>, grouped: bool) -> bool {
    let above_badge = grouped || !entry.remote.is_empty();
    // Keep the full click target. The smaller highlight shares the badge's right inset.
    let hit = Rect::from_center_size(
        Pos2::new(
            card.right() - 18.0,
            if above_badge {
                card.top() + chrome::CONTROL / 2.0
            } else {
                card.center().y
            },
        ),
        Vec2::splat(chrome::CONTROL),
    );
    let anchor = if above_badge {
        egui::Align2::RIGHT_TOP
    } else {
        egui::Align2::RIGHT_CENTER
    };
    let highlight = anchor.align_size_within_rect(Vec2::splat(22.0), card.shrink(8.0));
    let response = ui.interact(
        hit,
        egui::Id::new(("edit-session", entry.id)),
        Sense::click(),
    );
    let label = crate::i18n::tr(ui.ctx(), "编辑会话名称", "Edit session name");
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), label)
    });
    let pressed = response.is_pointer_button_down_on();
    let highlighted = pressed || response.hovered() || response.has_focus();
    if highlighted {
        let fill = if entry.color.is_some() {
            Color32::from_black_alpha(if pressed { 86 } else { 56 })
        } else {
            Color32::from_white_alpha(if pressed { 42 } else { 24 })
        };
        ui.painter().rect_filled(highlight, 4, fill);
    }
    chrome::paint_action(
        ui.painter(),
        Rect::from_center_size(highlight.center(), Vec2::splat(chrome::ACTION_ICON)),
        chrome::ActionIcon::Edit,
        if highlighted {
            Color32::WHITE
        } else {
            Color32::from_gray(210)
        },
    );
    response.on_hover_text(label).clicked()
}

fn paint_card(
    ui: &egui::Ui,
    painter: &egui::Painter,
    entry: &Entry<'_>,
    rect: Rect,
    collapsed: bool,
    icons: &Icons,
    style: CardStyle<'_>,
) {
    let fill = chrome::session_fill(entry.color, style.selected, style.hovered);
    if style.raised {
        painter.rect_filled(
            rect.translate(egui::vec2(0.0, 3.0)).expand(2.0),
            8,
            Color32::from_black_alpha(100),
        );
    }
    painter.rect_filled(rect, 6, fill);
    let avatar_center = Pos2::new(
        if collapsed {
            rect.center().x
        } else {
            rect.left() + 24.0
        },
        rect.center().y,
    );
    let avatar = if collapsed {
        chrome::pixel_aligned_square(avatar_center, chrome::AVATAR, ui.pixels_per_point())
    } else {
        Rect::from_center_size(avatar_center, Vec2::splat(chrome::AVATAR))
    };
    icons.paint_avatar(
        painter,
        avatar,
        entry.agent,
        entry.avatar,
        egui::Id::new(("sidebar-companion", entry.id)),
        style.hovered && !style.raised,
    );
    paint_status_on(
        ui,
        painter,
        avatar,
        entry.activity,
        entry.unread,
        entry.question_unread,
        fill,
    );
    let paint_channel = |channel: RemoteChannel, center: Pos2| {
        let icon = chrome::pixel_aligned_square(center, 14., ui.pixels_per_point());
        painter.circle_filled(icon.center(), 9., Color32::from_gray(24));
        painter.circle_stroke(icon.center(), 9., egui::Stroke::new(1., fill));
        let (image, _) = channel.item(ui.ctx());
        if let egui::ImageSource::Texture(texture) = image.source(ui.ctx()) {
            painter.image(
                texture.id,
                icon,
                Rect::from_min_max(Pos2::ZERO, egui::pos2(1., 1.)),
                Color32::WHITE,
            );
        }
    };
    let paint_count = |center: Pos2, label: String| {
        painter.circle_filled(center, 9., Color32::from_gray(24));
        painter.circle_stroke(center, 9., Stroke::new(1., fill));
        painter.text(
            center,
            egui::Align2::CENTER_CENTER,
            label,
            egui::FontId::proportional(10.),
            Color32::WHITE,
        );
    };
    if collapsed && let Some(mark) = style.group {
        paint_group_mark(painter, avatar, &mark.group.name, 1.0);
    }
    if !collapsed {
        let left = rect.left() + 52.0;
        let metadata_y = rect.center().y + 12.0;
        let mut right = rect.right() - 8.0;
        if let Some(mark) = style.group {
            let max_width = (rect.width() * 0.38).clamp(52.0, 96.0);
            let galley = crate::ui_text::layout(
                ui,
                &mark.group.name,
                10.0,
                Color32::BLACK,
                max_width - 12.0,
            );
            let width = galley.size().x + 12.0;
            let badge = Rect::from_center_size(
                Pos2::new(right - width / 2.0, metadata_y),
                Vec2::new(width, 18.0),
            );
            painter.rect_filled(badge, 2, Color32::WHITE);
            let origin = Pos2::new(badge.left() + 6.0, badge.center().y - galley.size().y / 2.0);
            let badge_painter = painter.with_clip_rect(badge.shrink(2.0));
            badge_painter.galley(origin, galley.clone(), Color32::BLACK);
            crate::ui_text::paint_emoji(&badge_painter, origin, &galley, 10.0, Color32::BLACK);
            right = badge.left() - 6.0;
        }
        if !entry.remote.is_empty() {
            // A pair stays visible. Reserve one slot for the count on longer lists.
            let mut visible = entry.remote.as_slice();
            if visible.len() > 2 {
                let icons = if right - left >= 24. + 3. * 20. { 2 } else { 1 };
                let extra = visible.len() - icons;
                paint_count(Pos2::new(right - 9., metadata_y), format!("+{extra}"));
                right -= 20.;
                visible = &visible[..icons];
            }
            for &channel in visible.iter().rev() {
                paint_channel(channel, Pos2::new(right - 9., metadata_y));
                right -= 20.;
            }
            right -= 4.;
        }
        let text_rect = Rect::from_min_max(
            Pos2::new(left, rect.center().y - 18.0),
            Pos2::new(rect.right() - 40.0, rect.bottom()),
        );
        let painter = painter.with_clip_rect(text_rect.intersect(painter.clip_rect()));
        crate::ui_text::paint(
            ui,
            &painter,
            text_rect.left_top(),
            entry.name,
            14.0,
            if style.selected || style.hovered {
                Color32::from_gray(245)
            } else {
                chrome::TEXT
            },
            text_rect.width(),
        );
        let project = entry
            .directory
            .file_name()
            .unwrap_or(entry.directory.as_os_str())
            .to_string_lossy();
        crate::ui_text::paint(
            ui,
            &painter,
            Pos2::new(left, rect.center().y + 4.0),
            &project,
            12.0,
            if style.selected || style.hovered {
                Color32::from_gray(180)
            } else {
                chrome::SECONDARY
            },
            (right - left).min(text_rect.width()).max(0.0),
        );
    }
}

pub fn show(
    ui: &mut egui::Ui,
    entries: &[Entry<'_>],
    active: Option<&str>,
    collapsed: bool,
    width: f32,
    icons: &Icons,
) -> Actions {
    show_with_groups(ui, entries, active, collapsed, width, icons, &[])
}

pub fn show_with_groups(
    ui: &mut egui::Ui,
    entries: &[Entry<'_>],
    active: Option<&str>,
    collapsed: bool,
    width: f32,
    icons: &Icons,
    groups: &[SessionGroup],
) -> Actions {
    let mut actions = Actions::default();
    let resize_id = egui::Id::new(RESIZE_GRIP);
    let min_width = crate::model::UiSettings::MIN_SIDEBAR_WIDTH;
    let max_width = crate::model::UiSettings::MAX_SIDEBAR_WIDTH;
    let drag = sidebar_drag(ui, resize_id);
    let stay_collapsed = drag.map_or(collapsed, |(target, _)| {
        target < (RAIL_WIDTH + min_width) / 2.0
    });
    let open_width = drag
        .map_or(width, |(target, _)| target)
        .clamp(min_width, max_width);
    let target_width = if stay_collapsed {
        RAIL_WIDTH
    } else {
        open_width
    };
    let dragging = drag.is_some_and(|(_, released)| !released);
    let current_width = sidebar_width(ui, target_width, stay_collapsed, dragging);
    if drag.is_some_and(|(_, released)| released) {
        actions.toggle = stay_collapsed != collapsed;
        // From the rail, a second drag to the left edge hides the panel entirely.
        actions.hide = collapsed && drag.is_some_and(|(target, _)| target < RAIL_WIDTH / 2.0);
        actions.resize_width = (!stay_collapsed).then_some(open_width);
    }

    // Switch to the rail once there is no room for all four horizontal controls.
    let toolbar_width = 4.0 * (chrome::CONTROL + ui.spacing().item_spacing.x) + 9.0;
    let collapsed = current_width < toolbar_width;
    // Align the first row with the workspace header even with the larger rail buttons.
    let toolbar_top = chrome::WORKSPACE_INSET
        + ((chrome::CONTROL - chrome::sidebar_button_size(collapsed)) * 0.5) as i8;
    let panel = egui::Panel::left(if collapsed {
        "session-rail"
    } else {
        "sessions"
    })
    .exact_size(current_width)
    .resizable(false)
    .show_separator_line(false)
    .frame(
        egui::Frame::new()
            .fill(appearance::SIDEBAR_BG)
            .inner_margin(egui::Margin {
                left: 8,
                right: 1,
                top: toolbar_top,
                bottom: 8,
            }),
    );
    let response = panel.show(ui, |ui| {
        if collapsed {
            ui.spacing_mut().item_spacing.y = chrome::TOOL_GAP;
        }
        ui.horizontal(|ui| {
            if !collapsed {
                ui.spacing_mut().item_spacing.x = ui
                    .spacing()
                    .item_spacing
                    .x
                    .min(((ui.available_width() - 5. * chrome::CONTROL) / 5.).max(0.));
            }
            actions.settings = chrome::sidebar_button(
                ui,
                egui::Id::new("settings-button"),
                chrome::ActionIcon::Settings,
                crate::i18n::tr(ui.ctx(), "设置", "Settings"),
                collapsed,
            )
            .clicked();
            if !collapsed {
                actions.search = chrome::sidebar_button(
                    ui,
                    egui::Id::new("session-search"),
                    chrome::ActionIcon::Search,
                    crate::i18n::tr(
                        ui.ctx(),
                        "搜索会话 (Ctrl+Shift+K)",
                        "Search sessions (Ctrl+Shift+K)",
                    ),
                    false,
                )
                .clicked();
                actions.gateway = chrome::sidebar_button(
                    ui,
                    egui::Id::new("remote-chat"),
                    chrome::ActionIcon::Chat,
                    RemoteChannel::menu_title(ui.ctx()),
                    false,
                )
                .clicked();
                let space = (ui.available_width()
                    - 2.0 * chrome::CONTROL
                    - 2.0 * ui.spacing().item_spacing.x)
                    .max(0.0);
                ui.add_space(space);
                actions.create = new_session_menu(ui);
                actions.toggle |= chrome::sidebar_button(
                    ui,
                    egui::Id::new("sidebar-toggle"),
                    chrome::ActionIcon::Collapse,
                    crate::i18n::tr(ui.ctx(), "收起会话面板", "Collapse sidebar"),
                    false,
                )
                .clicked();
            }
        });
        if collapsed {
            actions.search = chrome::rail_button(
                ui,
                egui::Id::new("session-search"),
                chrome::ActionIcon::Search,
                crate::i18n::tr(
                    ui.ctx(),
                    "搜索会话 (Ctrl+Shift+K)",
                    "Search sessions (Ctrl+Shift+K)",
                ),
            )
            .clicked();
            actions.gateway = chrome::rail_button(
                ui,
                egui::Id::new("remote-chat"),
                chrome::ActionIcon::Chat,
                RemoteChannel::menu_title(ui.ctx()),
            )
            .clicked();
            actions.create =
                new_session_menu_inner(ui, egui::Id::new(chrome::NEW_TERMINAL_ID), true);
            actions.toggle |= chrome::rail_button(
                ui,
                egui::Id::new("sidebar-toggle"),
                chrome::ActionIcon::Expand,
                crate::i18n::tr(ui.ctx(), "展开会话面板", "Expand sidebar"),
            )
            .clicked();
        }
        // Keep the combined padding constant so the session list stays in place.
        ui.add_space(16.0 - f32::from(toolbar_top));
        // Keep a permanent gutter without painting a scrollbar outside the panel.
        let pointer_inside = ui.rect_contains_pointer(ui.max_rect());
        let scroll_style = &mut ui.style_mut().spacing.scroll;
        scroll_style.floating = true;
        scroll_style.bar_width = 3.0;
        scroll_style.floating_width = 3.0;
        scroll_style.floating_allocated_width = 7.0;
        scroll_style.bar_inner_margin = 0.0;
        scroll_style.bar_outer_margin = 0.0;
        scroll_style.dormant_background_opacity = 0.0;
        scroll_style.active_background_opacity = 0.0;
        scroll_style.dormant_handle_opacity = 0.0;
        scroll_style.active_handle_opacity = if pointer_inside { 0.55 } else { 0.0 };
        // Keep the card inset even when the floating scrollbar is hidden.
        // The scrollbar itself remains next to the divider in this gutter.
        let row_right = ui.max_rect().right() - 7.0;
        let panel_bottom = ui.max_rect().bottom().min(ui.clip_rect().bottom());
        let mut list_height = ui.available_height();
        if collapsed && list_height >= chrome::RAIL_ROW + chrome::CONTROL + 4.0 {
            // Keep the hide control reachable without scrolling through the sessions.
            list_height -= chrome::CONTROL + 4.0;
            let rect = Rect::from_min_size(
                Pos2::new(ui.cursor().left(), ui.max_rect().bottom() - chrome::CONTROL),
                Vec2::new(chrome::RAIL_ROW, chrome::CONTROL),
            );
            actions.hide |= chrome::icon_at(
                ui,
                rect,
                egui::Id::new("sidebar-hide"),
                chrome::ActionIcon::HideSidebar,
                crate::i18n::tr(ui.ctx(), "完全隐藏会话面板", "Hide sidebar completely"),
            )
            .clicked();
        }
        chrome::scroll(
            ui,
            egui::ScrollArea::vertical()
                .id_salt("session-list-scroll")
                .max_height(list_height)
                .auto_shrink([false, false]),
            |ui| {
                let drag = egui::DragAndDrop::payload::<DragSession>(ui.ctx());
                let pointer = ui.input(|i| i.pointer.interact_pos());
                let source = drag
                    .as_ref()
                    .and_then(|drag| entries.iter().position(|entry| entry.id == drag.id));
                let row_height = if collapsed {
                    chrome::RAIL_ROW
                } else {
                    chrome::ROW
                };
                let pitch =
                    row_height + ui.spacing().item_spacing.y + if collapsed { 0.0 } else { 4.0 };
                let list_top = ui.cursor().top();
                let viewport = ui.clip_rect().intersect(Rect::from_min_max(
                    Pos2::new(ui.cursor().left(), ui.clip_rect().top()),
                    Pos2::new(row_right, ui.clip_rect().bottom()),
                ));
                // Use fixed slots rather than moving card hitboxes to avoid reorder feedback.
                let destination = source.map(|source| {
                    match (drag.as_ref(), pointer.filter(|p| viewport.contains(*p))) {
                        (Some(drag), Some(pointer)) => {
                            (((pointer.y - drag.grab.y - list_top) / pitch)
                                .round()
                                .max(0.0) as usize)
                                .min(entries.len().saturating_sub(1))
                        }
                        _ => source,
                    }
                });
                for slot in 0..entries.len() {
                    let index = match (source, destination) {
                        (Some(source), Some(destination)) => {
                            chrome::drag_slot(slot, source, destination)
                        }
                        _ => slot,
                    };
                    let entry = &entries[index];
                    // A scrollbar can change available width from 51 to 44.
                    // Deriving square row height from it toggles overflow forever
                    // near the fit threshold. Keep the rail tile independent.
                    let size = if collapsed {
                        Vec2::splat(chrome::RAIL_ROW)
                    } else {
                        Vec2::new(
                            (row_right - ui.available_rect_before_wrap().left()).max(1.0),
                            chrome::ROW,
                        )
                    };
                    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
                    let response = ui.interact(
                        rect,
                        egui::Id::new(("session-row", entry.id)),
                        Sense::click_and_drag(),
                    );
                    let selected = active == Some(entry.id);
                    let hovered = ui.rect_contains_pointer(rect);
                    let is_source = source == Some(index);
                    if is_source {
                        // The gap takes the same space as a real card; all other rows move aside.
                        ui.painter()
                            .rect_filled(rect.shrink(1.0), 6, Color32::from_gray(22));
                        ui.painter().rect_stroke(
                            rect.shrink(1.0),
                            5,
                            Stroke::new(1.0, chrome::BORDER),
                            egui::StrokeKind::Inside,
                        );
                    } else {
                        paint_card(
                            ui,
                            ui.painter(),
                            entry,
                            rect,
                            collapsed,
                            icons,
                            CardStyle {
                                group: group_mark(groups, entries, entry.id),
                                selected,
                                hovered,
                                raised: false,
                            },
                        );
                    }
                    let edit = !collapsed
                        && drag.is_none()
                        && (hovered || selected)
                        && edit_session_button(
                            ui,
                            rect,
                            entry,
                            session_group(groups, entry.id).is_some(),
                        );
                    if edit {
                        actions.rename = Some(entry.id.into());
                    } else if response.clicked() {
                        actions.select = Some(entry.id.into());
                    }
                    if response.drag_started_by(egui::PointerButton::Primary) {
                        let press = ui
                            .input(|i| i.pointer.press_origin())
                            .unwrap_or(rect.center());
                        egui::DragAndDrop::set_payload(
                            ui.ctx(),
                            DragSession {
                                id: entry.id.into(),
                                grab: press - rect.min,
                            },
                        );
                        ui.ctx().request_repaint();
                    }
                    if drag.is_none() && !response.dragged() {
                        let tooltip = format!(
                            "{} · {}\n{}\n{}",
                            entry.name,
                            entry.agent.label(),
                            entry.directory.display(),
                            session_group(groups, entry.id).map_or_else(
                                || entry.hint.clone(),
                                |g| format!(
                                    "{} · {}\n{}",
                                    crate::i18n::tr(ui.ctx(), "分组", "Group"),
                                    g.name,
                                    entry.hint
                                )
                            )
                        );
                        response.clone().on_hover_ui(|ui| {
                            crate::ui_text::multiline_label(ui, &tooltip);
                            for channel in &entry.remote {
                                ui.label(format!(
                                    "{} · {}",
                                    channel.label(ui.ctx()),
                                    crate::i18n::tr(ui.ctx(), "正在转发", "Forwarding")
                                ));
                            }
                        });
                    }
                    crate::dialogs::context_menu(&response, |ui| {
                        ui.set_width(148.0);
                        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                        if ui
                            .button(crate::i18n::tr(ui.ctx(), "编辑名称", "Rename"))
                            .clicked()
                        {
                            actions.rename = Some(entry.id.into());
                            ui.close();
                        }
                        if !entry.agent.is_shell() && entry.activity != Activity::Exited {
                            ui.menu_button(RemoteChannel::menu_title(ui.ctx()), |ui| {
                                crate::dialogs::command_menu(ui);
                                ui.set_width(124.0);
                                for channel in RemoteChannel::ALL {
                                    if ui.add(egui::Button::new(channel.item(ui.ctx()))).clicked() {
                                        actions.remote_chat = Some((entry.id.into(), channel));
                                        ui.close();
                                    }
                                }
                            });
                        }
                        egui::containers::menu::SubMenuButton::new(crate::i18n::tr(
                            ui.ctx(),
                            "会话头像",
                            "Session avatar",
                        ))
                        .config(
                            egui::containers::menu::MenuConfig::default()
                                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside),
                        )
                        .ui(ui, |ui| companions::picker(ui, icons, entry, &mut actions));
                        ui.menu_button(
                            crate::i18n::tr(ui.ctx(), "会话颜色", "Session color"),
                            |ui| {
                                if let Some(color) = color_palette(ui, entry.id, entry.color) {
                                    actions.color = Some((entry.id.into(), color));
                                    ui.close();
                                }
                            },
                        );
                        ui.menu_button(crate::i18n::tr(ui.ctx(), "分组", "Group"), |ui| {
                            // Submenus start narrow; commands and group names share one row each.
                            crate::dialogs::command_menu(ui);
                            ui.set_width(200.0);
                            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                            let current = session_group(groups, entry.id);
                            if ui
                                .button(crate::i18n::tr(ui.ctx(), "新建分组…", "New group…"))
                                .clicked()
                            {
                                actions.group = Some(GroupAction::Create(entry.id.into()));
                                ui.close();
                            }
                            for group in groups {
                                if ui
                                    .selectable_label(
                                        current.is_some_and(|g| g.id == group.id),
                                        &group.name,
                                    )
                                    .on_hover_ui(|ui| {
                                        crate::ui_text::multiline_label(ui, &group.name);
                                    })
                                    .clicked()
                                {
                                    actions.group = Some(GroupAction::Assign(
                                        entry.id.into(),
                                        Some(group.id.clone()),
                                    ));
                                    ui.close();
                                }
                            }
                            if let Some(group) = current {
                                ui.separator();
                                if ui
                                    .button(crate::i18n::tr(
                                        ui.ctx(),
                                        "移出分组",
                                        "Remove from group",
                                    ))
                                    .clicked()
                                {
                                    actions.group =
                                        Some(GroupAction::Assign(entry.id.into(), None));
                                    ui.close();
                                }
                                if ui
                                    .button(crate::i18n::tr(
                                        ui.ctx(),
                                        "重命名分组…",
                                        "Rename group…",
                                    ))
                                    .clicked()
                                {
                                    actions.group = Some(GroupAction::Rename(group.id.clone()));
                                    ui.close();
                                }
                                if ui
                                    .button(crate::i18n::tr(
                                        ui.ctx(),
                                        "解散分组",
                                        "Ungroup sessions",
                                    ))
                                    .on_hover_text(crate::i18n::tr(
                                        ui.ctx(),
                                        "保留所有会话及其运行进程",
                                        "Keep all sessions and their running processes",
                                    ))
                                    .clicked()
                                {
                                    actions.group = Some(GroupAction::Dissolve(group.id.clone()));
                                    ui.close();
                                }
                            }
                        });
                        if ui
                            .button(crate::i18n::tr(ui.ctx(), "关闭会话", "Close session"))
                            .clicked()
                        {
                            actions.close = Some(entry.id.into());
                            ui.close();
                        }
                    });
                    if slot + 1 < entries.len() {
                        let first = group_mark(groups, entries, entry.id)
                            .filter(|mark| mark.first && mark.group.members.len() > 1);
                        ui.painter().hline(
                            rect.left() + 4.0..=rect.right() - 4.0,
                            rect.bottom() + if collapsed { 2.0 } else { 5.0 },
                            first.map_or_else(
                                || {
                                    Stroke::new(
                                        1.0 / ui.ctx().pixels_per_point(),
                                        Color32::from_gray(40),
                                    )
                                },
                                |_| Stroke::new(1.0, chrome::BORDER),
                            ),
                        );
                    }
                    if !collapsed {
                        ui.add_space(4.0);
                    }
                }
                // A non-interactive foreground copy follows the original grab point, even
                // outside the rail. Only metadata is painted; no terminal data is copied.
                if let Some(drag) = egui::DragAndDrop::payload::<DragSession>(ui.ctx())
                    && let Some(entry) = entries.iter().find(|entry| entry.id == drag.id)
                    && let Some(pointer) = pointer
                {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                    if ui.input(|i| i.pointer.button_released(egui::PointerButton::Primary)) {
                        if viewport.contains(pointer)
                            && let (Some(source), Some(destination)) = (source, destination)
                            && source != destination
                        {
                            actions.reorder = Some((
                                drag.id.clone(),
                                entries[destination].id.into(),
                                destination > source,
                            ));
                        }
                        egui::DragAndDrop::clear_payload(ui.ctx());
                    } else {
                        // A held card can scroll all the way to the bottom of the rail,
                        // including over the hide button. Drops still require the list.
                        if viewport.with_max_y(panel_bottom).contains(pointer) {
                            let edge = 24.0_f32.min(viewport.height() / 4.0);
                            let direction =
                                if pointer.y < viewport.top() + edge && list_top < viewport.top() {
                                    1.0
                                } else if pointer.y > viewport.bottom() - edge
                                    && ui.min_rect().bottom() > viewport.bottom()
                                {
                                    -1.0
                                } else {
                                    0.0
                                };
                            if direction != 0.0 {
                                let distance = ui.input(|i| i.stable_dt.min(0.05)) * 260.0;
                                ui.scroll_with_delta_animation(
                                    egui::vec2(0.0, direction * distance),
                                    egui::style::ScrollAnimation::none(),
                                );
                                ui.ctx().request_repaint();
                            }
                        }
                        let size = if collapsed {
                            Vec2::splat(chrome::RAIL_ROW)
                        } else {
                            Vec2::new((row_right - ui.max_rect().left()).max(1.0), chrome::ROW)
                        };
                        let rect = Rect::from_min_size(pointer - drag.grab, size);
                        let painter = ui.ctx().layer_painter(egui::LayerId::new(
                            egui::Order::Tooltip,
                            egui::Id::new("session-drag-preview"),
                        ));
                        paint_card(
                            ui,
                            &painter,
                            entry,
                            rect,
                            collapsed,
                            icons,
                            CardStyle {
                                group: group_mark(groups, entries, entry.id),
                                selected: active == Some(entry.id),
                                hovered: true,
                                raised: true,
                            },
                        );
                    }
                }
            },
        );
    });
    let panel = response.response.rect;
    actions.width = panel.width();
    // Both layouts share the same grip outside the scrollbar, including during a snap.
    let grip = Rect::from_min_max(
        Pos2::new(panel.right(), panel.top()),
        Pos2::new(panel.right() + 6.0, panel.bottom()),
    );
    let resize = ui.interact(grip, resize_id, Sense::drag());
    let stroke = chrome::resize_stroke(ui, &resize);
    ui.painter()
        .vline(panel.right() - stroke.width * 0.5, panel.y_range(), stroke);
    actions
}

fn sidebar_width(ui: &egui::Ui, target: f32, rail: bool, dragging: bool) -> f32 {
    let id = ui.make_persistent_id("sidebar-width-transition");
    let now = ui.input(|input| input.time);
    let transition = ui.ctx().data_mut(|data| {
        let previous = data.get_temp::<WidthTransition>(id);
        let transition = match previous {
            Some(previous) if previous.rail == rail && previous.to == target => previous,
            Some(previous)
                if dragging
                    && previous.rail == rail
                    && now - previous.started < RESIZE_DURATION
                    && previous.from != previous.to =>
            {
                WidthTransition {
                    to: target,
                    ..previous
                }
            }
            previous => WidthTransition {
                from: previous.map_or(target, |previous| {
                    if dragging && previous.rail == rail {
                        target
                    } else {
                        previous.width(now)
                    }
                }),
                to: target,
                started: now,
                rail,
            },
        };
        data.insert_temp(id, transition);
        transition
    });
    let width = transition.width(now);
    if now - transition.started < RESIZE_DURATION && width != transition.to {
        ui.ctx().request_repaint();
    }
    width
}

fn sidebar_drag(ui: &egui::Ui, id: egui::Id) -> Option<(f32, bool)> {
    let response = ui.ctx().read_response(id)?;
    let released = response.drag_stopped_by(egui::PointerButton::Primary);
    if !released && !response.dragged_by(egui::PointerButton::Primary) {
        return None;
    }
    let pointer = response.interact_pointer_pos()?;
    let offset_id = id.with("grab-offset");
    let offset = if response.drag_started() {
        let start = ui
            .input(|input| input.pointer.press_origin())
            .unwrap_or(pointer);
        let offset = start.x - response.rect.left();
        ui.ctx()
            .data_mut(|data| data.insert_temp(offset_id, offset));
        offset
    } else {
        ui.ctx().data_mut(|data| {
            let offset = data.get_temp(offset_id).unwrap_or(0.0);
            if released {
                data.remove::<f32>(offset_id);
            }
            offset
        })
    };
    let left = ui.available_rect_before_wrap().left();
    Some((pointer.x - offset - left, released))
}

/// A new terminal is one menu choice; project and Agent selection belong in the shell.
pub fn new_session_menu(ui: &mut egui::Ui) -> Option<Agent> {
    new_session_menu_with_id(ui, egui::Id::new(chrome::NEW_TERMINAL_ID))
}

pub fn new_session_menu_with_id(ui: &mut egui::Ui, id: egui::Id) -> Option<Agent> {
    new_session_menu_inner(ui, id, false)
}

fn new_session_menu_inner(ui: &mut egui::Ui, id: egui::Id, rail: bool) -> Option<Agent> {
    let trigger = chrome::sidebar_button(
        ui,
        id,
        chrome::ActionIcon::Add,
        crate::i18n::tr(
            ui.ctx(),
            "新建终端 · Ctrl+Shift+N 打开 PowerShell",
            "New terminal · Ctrl+Shift+N opens PowerShell",
        ),
        rail,
    );
    shell_menu(&trigger)
}

/// Shared by the session header, sidebar and empty workspace.
pub fn shell_menu(trigger: &egui::Response) -> Option<Agent> {
    let mut selected = None;
    egui::Popup::menu(trigger)
        .frame(crate::dialogs::popup_frame(&trigger.ctx.global_style()))
        .show(|ui| {
            crate::dialogs::command_menu(ui);
            ui.set_min_width(148.0);
            ui.spacing_mut().interact_size.y = chrome::CONTROL;
            let icon_id = egui::Id::new("shell-menu-icon");
            for shell in [Agent::Shell, Agent::Cmd, Agent::Bash] {
                let icon = egui::Atom::custom(icon_id, Vec2::splat(chrome::ACTION_ICON));
                let row = egui::Button::new((icon, shell.label()))
                    .gap(chrome::GAP)
                    .atom_ui(ui);
                if let Some(rect) = row.rect(icon_id) {
                    // Center the Codicons glyph on the label's visible letters.
                    chrome::paint_shell(ui.painter(), rect.translate(Vec2::Y * 1.5), shell);
                }
                if row.response.clicked() {
                    selected = Some(shell);
                    ui.close();
                }
            }
        });
    selected
}

/// Shared by the context menu and isolated native appearance captures.
pub fn color_palette(
    ui: &mut egui::Ui,
    session: &str,
    current: Option<SessionColor>,
) -> Option<Option<SessionColor>> {
    let mut changed = None;
    egui::Grid::new(("session-palette", session))
        .num_columns(7)
        .spacing(egui::vec2(6.0, 0.0))
        .show(ui, |ui| {
            for color in std::iter::once(None).chain(SessionColor::ALL.into_iter().map(Some)) {
                if color_swatch(
                    ui,
                    session,
                    color,
                    current.map(SessionColor::palette_color) == color,
                )
                .clicked()
                {
                    changed = Some(color);
                }
            }
        });
    changed
}

fn color_swatch(
    ui: &mut egui::Ui,
    session: &str,
    color: Option<SessionColor>,
    selected: bool,
) -> egui::Response {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(chrome::CONTROL), Sense::hover());
    let response = ui.interact(
        rect,
        egui::Id::new(("session-color", session, color)),
        Sense::click(),
    );
    let label = color
        .map(|color| crate::i18n::color(crate::i18n::locale(ui.ctx()), color))
        .unwrap_or(crate::i18n::tr(ui.ctx(), "无颜色", "No color"));
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), label)
    });
    ui.painter()
        .rect_filled(rect, chrome::TOOL_RADIUS, chrome::tool_fill(&response));
    if let Some(color) = color {
        let [r, g, b] = color.rgb();
        ui.painter()
            .circle_filled(rect.center(), 11.5, Color32::from_rgb(r, g, b));
    } else {
        let stroke = Stroke::new(1.7, Color32::from_gray(242));
        ui.painter().circle_stroke(rect.center(), 9.5, stroke);
        ui.painter().line_segment(
            [
                rect.center() + egui::vec2(-6.5, -6.5),
                rect.center() + egui::vec2(6.5, 6.5),
            ],
            stroke,
        );
    }
    if selected || response.has_focus() {
        ui.painter().circle_stroke(
            rect.center(),
            14.0,
            Stroke::new(2.0, Color32::from_rgb(25, 170, 216)),
        );
    }
    response.on_hover_text(label)
}

#[cfg(test)]
mod icon_tests {
    use super::*;
    #[test]
    fn small_avatars_retain_thin_source_strokes_and_transparency() {
        let mut source = egui::ColorImage::filled([64, 64], Color32::TRANSPARENT);
        for y in 0..64 {
            source[(0, y)] = Color32::WHITE;
        }
        let filtered = minify_icon(&source, 4);
        for y in 0..4 {
            assert!(
                (15..=17).contains(&filtered[(0, y)].a()),
                "thin stroke vanished"
            );
            assert_eq!(
                filtered[(0, y)].r(),
                filtered[(0, y)].a(),
                "premultiplied edge lost brightness"
            );
            assert_eq!(filtered[(1, y)], Color32::TRANSPARENT);
        }
    }
}
