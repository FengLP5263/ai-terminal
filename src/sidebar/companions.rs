use super::{Entry, IconRaster, Icons};
use crate::{chrome, i18n, model::SessionAvatar};
use egui::{Color32, Id, Pos2, Rect, Vec2};
use std::{
    sync::{Arc, Mutex, OnceLock},
    time::Duration,
};

#[derive(Clone, Copy)]
enum Reaction {
    WarmSmile,
    Laugh,
    Curious,
    Bashful,
    Stretch,
    BrightNod,
}

struct Art {
    portrait: &'static [u8],
    key: &'static str,
    zh: &'static str,
    en: &'static str,
    background: [u8; 3],
    // Features in source pixels, before the closer framing is applied.
    eyes: [(f32, f32); 2],
    mouth: (f32, f32),
    reaction: Reaction,
}

const ART: [Art; 6] = [
    Art {
        portrait: include_bytes!("../../assets/companions/sprout.png"),
        key: "sprout",
        zh: "芽芽",
        en: "Sprout",
        background: [169, 226, 200],
        eyes: [(78.0, 72.0), (114.0, 70.0)],
        mouth: (97.0, 94.0),
        reaction: Reaction::WarmSmile,
    },
    Art {
        portrait: include_bytes!("../../assets/companions/sunny.png"),
        key: "sunny",
        zh: "小晴",
        en: "Sunny",
        background: [255, 219, 149],
        eyes: [(81.0, 72.0), (112.0, 72.0)],
        mouth: (99.0, 100.0),
        reaction: Reaction::Laugh,
    },
    Art {
        portrait: include_bytes!("../../assets/companions/bubble.png"),
        key: "bubble",
        zh: "泡泡",
        en: "Bubble",
        background: [163, 220, 250],
        eyes: [(83.0, 66.0), (117.0, 68.0)],
        mouth: (99.0, 91.0),
        reaction: Reaction::Curious,
    },
    Art {
        portrait: include_bytes!("../../assets/companions/mochi.png"),
        key: "mochi",
        zh: "团团",
        en: "Mochi",
        background: [253, 187, 200],
        eyes: [(78.0, 76.0), (113.0, 74.0)],
        mouth: (99.0, 103.0),
        reaction: Reaction::Bashful,
    },
    Art {
        portrait: include_bytes!("../../assets/companions/star.png"),
        key: "star",
        zh: "星星",
        en: "Star",
        background: [209, 194, 252],
        eyes: [(77.0, 76.0), (113.0, 71.0)],
        mouth: (98.0, 105.0),
        reaction: Reaction::Stretch,
    },
    Art {
        portrait: include_bytes!("../../assets/companions/ember.png"),
        key: "ember",
        zh: "小炭",
        en: "Ember",
        background: [255, 185, 154],
        eyes: [(85.0, 66.0), (115.0, 67.0)],
        mouth: (100.0, 91.0),
        reaction: Reaction::BrightNod,
    },
];

struct PortraitTextures {
    source: IconRaster,
    resting: IconRaster,
}

#[derive(Default, Clone)]
pub(super) struct Portraits {
    textures: Arc<[OnceLock<Mutex<PortraitTextures>>; ART.len()]>,
}

const REACTION_SECONDS: f32 = 1.55;
const SOURCE_SIDE: f32 = 192.0;

#[derive(Clone, Copy)]
struct Hover {
    id: Id,
    entered: f64,
}

fn hover_time(ctx: &egui::Context, id: Id, hovered: bool) -> f32 {
    let key = Id::new(("companion-hover", ctx.viewport_id()));
    let now = ctx.input(|input| input.time);
    ctx.data_mut(|data| {
        let current = data.get_temp::<Hover>(key).filter(|item| item.id == id);
        if let Some(item) = current {
            let elapsed = (now - item.entered).max(0.0) as f32;
            if hovered || elapsed < REACTION_SECONDS {
                return elapsed;
            }
            data.remove::<Hover>(key);
        }
        if hovered {
            data.insert_temp(key, Hover { id, entered: now });
            0.0
        } else {
            f32::INFINITY
        }
    })
}

#[derive(Clone, Copy, Default, Debug, PartialEq)]
struct Pose {
    tilt: f32,
    height: f32,
    gaze: Vec2,
    blink: f32,
    smile: f32,
    zoom: f32,
}

fn smoothstep(value: f32) -> f32 {
    let value = value.clamp(0.0, 1.0);
    value * value * (3.0 - 2.0 * value)
}

fn pulse(time: f32, start: f32, peak: f32, end: f32) -> f32 {
    smoothstep((time - start) / (peak - start)) * (1.0 - smoothstep((time - peak) / (end - peak)))
}

impl Reaction {
    fn pose(self, time: f32) -> Pose {
        let lean = pulse(time, 0.0, 0.32, 1.0);
        let early_blink = pulse(time, 0.11, 0.146, 0.206);
        let late_blink = pulse(time, 0.68, 0.714, 0.775);
        match self {
            Self::WarmSmile => Pose {
                tilt: -0.13 * lean,
                height: 1.9 * lean,
                gaze: Vec2::new(0.7 * lean, 0.0),
                blink: early_blink,
                smile: 0.75 * lean,
                zoom: 0.057 * lean,
            },
            Self::Laugh => {
                let chuckle = pulse(time, 0.11, 0.25, 0.43) + 0.66 * pulse(time, 0.34, 0.51, 0.75);
                Pose {
                    tilt: 0.12 * lean,
                    height: -6.3 * chuckle,
                    gaze: Vec2::ZERO,
                    blink: (0.76 * chuckle).max(late_blink),
                    smile: 1.12 * chuckle + 0.25 * lean,
                    zoom: 0.077 * lean + 0.019 * chuckle,
                }
            }
            Self::Curious => {
                let peek = pulse(time, 0.0, 0.25, 0.61) - 0.59 * pulse(time, 0.43, 0.64, 0.97);
                Pose {
                    tilt: 0.16 * peek,
                    height: 1.8 * lean,
                    gaze: Vec2::new(2.2 * peek, -0.45 * peek),
                    blink: pulse(time, 0.43, 0.47, 0.53) - 0.21 * lean,
                    smile: 0.27 * lean,
                    zoom: 0.077 * lean,
                }
            }
            Self::Bashful => {
                let tuck = pulse(time, 0.10, 0.42, 0.99);
                Pose {
                    tilt: 0.135 * tuck,
                    height: 4.2 * tuck,
                    gaze: Vec2::new(-1.6 * tuck, 1.3 * tuck),
                    blink: (0.58 * tuck).max(late_blink),
                    smile: 0.73 * tuck,
                    zoom: 0.045 * tuck,
                }
            }
            Self::Stretch => {
                let stretch = pulse(time, 0.0, 0.53, 1.0);
                Pose {
                    tilt: 0.095 * stretch,
                    height: -7.2 * stretch + 1.7 * pulse(time, 0.61, 0.79, 0.99),
                    gaze: Vec2::new(-0.6 * stretch, 0.0),
                    blink: pulse(time, 0.18, 0.50, 0.72),
                    smile: 0.32 * stretch,
                    zoom: 0.048 * stretch,
                }
            }
            Self::BrightNod => {
                let nod = pulse(time, 0.09, 0.28, 0.48) - 0.53 * pulse(time, 0.34, 0.50, 0.71);
                Pose {
                    tilt: 0.07 * lean,
                    height: 6.4 * nod,
                    gaze: Vec2::new(1.0 * lean, 0.0),
                    blink: pulse(time, 0.20, 0.247, 0.31) - 0.15 * lean,
                    smile: 0.96 * lean,
                    zoom: 0.061 * lean,
                }
            }
        }
    }
}

fn feature_weight(distance: f32, inner: f32, outer: f32) -> f32 {
    1.0 - smoothstep((distance.abs() - inner) / (outer - inner))
}

/// Map a point on the circular portrait back to the original art. Deforming a
/// single image keeps the eyes, cheeks, hair and neckline attached during a pose.
fn source_point(art: &Art, point: Pos2, pose: Pose) -> Pos2 {
    let anchor = Pos2::new(96.0, 81.0);
    let framed = anchor + (point - Pos2::new(0.5, 0.5)) * (SOURCE_SIDE / (1.20 + pose.zoom));
    let head = feature_weight(framed.y - 40.0, 64.0, 121.0);
    let neck = Pos2::new(96.0, 133.0);
    let rotation = egui::emath::Rot2::from_angle(-pose.tilt * head);
    let face = neck + rotation * (framed - neck - egui::vec2(0.0, pose.height * head));
    let mut source = face;
    for (x, y) in art.eyes {
        let dx = face.x - x;
        let eye_y = face.y - y;
        let across = feature_weight(dx, 6.5, 15.0);
        let around = feature_weight(eye_y, 5.0, 13.0);
        // Bring the two sides of the eyelids together while leaving the brow
        // and cheeks steady. Keeping the eye texture retains its own lashes.
        let closed = (pose.blink * across).clamp(0.0, 1.0);
        let half_open = 6.1 - 5.6 * closed;
        let dy = eye_y - (1.6 * closed + pose.gaze.y * across) * around;
        let distance = dy.abs();
        let lid_y = if distance >= 13.0 {
            distance
        } else if distance <= half_open {
            distance * 5.0 / half_open
        } else {
            5.0 + (distance - half_open) * (13.0 - 5.0) / (13.0 - half_open)
        };
        source.y += (lid_y * dy.signum()
            - eye_y
            - (1.0 * closed + dy * (-pose.blink).max(0.0) * 0.22) * around)
            * across.sqrt();
        source.x -= (0.14 * dx + pose.gaze.x) * across * around;
    }
    let dx = face.x - art.mouth.0;
    let dy = face.y - art.mouth.1;
    let lips = feature_weight(dx, 12.0, 23.0) * feature_weight(dy, 7.5, 16.0);
    source.x -= 0.105 * pose.smile * dx * lips;
    source.y += pose.smile * (2.3 * smoothstep(dx.abs() / 18.0) - 0.17 * dy) * lips;
    source
}

fn sample(source: &egui::ColorImage, point: Pos2) -> Color32 {
    let x = (point.x - 0.5).clamp(0.0, (source.width() - 1) as f32);
    let y = (point.y - 0.5).clamp(0.0, (source.height() - 1) as f32);
    let (left, top) = (x.floor() as usize, y.floor() as usize);
    let right = (left + 1).min(source.width() - 1);
    let bottom = (top + 1).min(source.height() - 1);
    let (fx, fy) = (x.fract(), y.fract());
    let upper_left = source[(left, top)].to_array();
    let upper_right = source[(right, top)].to_array();
    let lower_left = source[(left, bottom)].to_array();
    let lower_right = source[(right, bottom)].to_array();
    let channel = |i: usize| {
        let upper = egui::lerp(upper_left[i] as f32..=upper_right[i] as f32, fx);
        let lower = egui::lerp(lower_left[i] as f32..=lower_right[i] as f32, fx);
        egui::lerp(upper..=lower, fy).round() as u8
    };
    Color32::from_rgba_premultiplied(channel(0), channel(1), channel(2), channel(3))
}

impl PortraitTextures {
    fn load(art: &Art) -> Self {
        let source = IconRaster::load(art.key, art.portrait);
        let mut resting = egui::ColorImage::filled(source.source.size, Color32::TRANSPARENT);
        let side = resting.width();
        for y in 0..side {
            for x in 0..side {
                let point = Pos2::new(x as f32 + 0.5, y as f32 + 0.5) / side as f32;
                let edge = (0.5 - point.distance(Pos2::new(0.5, 0.5))) * side as f32;
                if edge > -0.5 {
                    let uv = source_point(art, point, Pose::default());
                    resting[(x, y)] =
                        sample(&source.source, uv).gamma_multiply((edge + 0.5).min(1.0));
                }
            }
        }
        Self {
            source,
            resting: IconRaster {
                name: art.key,
                source: resting,
                sizes: Default::default(),
            },
        }
    }
}

fn paint_reaction(
    painter: &egui::Painter,
    texture: egui::TextureId,
    rect: Rect,
    art: &Art,
    pose: Pose,
) {
    // The denser rows through the eyes resolve the quick lid motion at high DPI.
    const COLUMNS: u32 = 33;
    const ROWS: u32 = 51;
    let mut mesh = egui::Mesh::with_texture(texture);
    for row in 0..ROWS {
        for column in 0..COLUMNS {
            let mut radial = egui::vec2(
                column as f32 / (COLUMNS - 1) as f32 - 0.5,
                row as f32 / (ROWS - 1) as f32 - 0.5,
            );
            radial /= (radial.length() * 2.0).max(1.0);
            let point = Pos2::new(0.5, 0.5) + radial;
            mesh.vertices.push(egui::epaint::Vertex {
                pos: rect.center() + radial * rect.width(),
                uv: source_point(art, point, pose) / SOURCE_SIDE,
                color: Color32::WHITE,
            });
        }
    }
    for row in 0..ROWS - 1 {
        for column in 0..COLUMNS - 1 {
            let a = row * COLUMNS + column;
            mesh.add_triangle(a, a + 1, a + COLUMNS);
            mesh.add_triangle(a + 1, a + COLUMNS + 1, a + COLUMNS);
        }
    }
    painter.add(egui::Shape::mesh(mesh));
}

impl Portraits {
    pub(super) fn paint(
        &self,
        painter: &egui::Painter,
        rect: Rect,
        avatar: SessionAvatar,
        id: Id,
        hovered: bool,
    ) -> bool {
        let Some(index) = SessionAvatar::COMPANIONS
            .iter()
            .position(|choice| *choice == avatar)
        else {
            return false;
        };
        let art = &ART[index];
        let [r, g, b] = art.background;
        let radius = rect.width() * 0.5;
        painter.circle_filled(rect.center(), radius, Color32::from_rgb(r, g, b));
        let pixels = (rect.width() * painter.pixels_per_point())
            .round()
            .clamp(1.0, SOURCE_SIDE) as usize;
        let progress = hover_time(painter.ctx(), id, hovered) / REACTION_SECONDS;
        let mut textures = self.textures[index]
            .get_or_init(|| Mutex::new(PortraitTextures::load(art)))
            .lock()
            .unwrap();
        if progress > 0.0 && progress < 1.0 {
            let source_pixels = (pixels as f32 * 1.25).round().min(SOURCE_SIDE) as usize;
            let texture = textures.source.texture(painter.ctx(), source_pixels);
            paint_reaction(painter, texture, rect, art, art.reaction.pose(progress));
        } else {
            let texture = textures.resting.texture(painter.ctx(), pixels);
            painter.image(
                texture,
                rect,
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                Color32::WHITE,
            );
        }
        painter.circle_stroke(
            rect.center(),
            radius - 0.4,
            egui::Stroke::new(0.8, Color32::from_white_alpha(105)),
        );
        if progress < 1.0 {
            let ctx = painter.ctx();
            // egui subtracts the predicted frame time from repaint delays. Leave a
            // real interval so an animated tool window yields to the root window.
            let predicted = ctx.input(|i| Duration::from_secs_f32(i.predicted_dt));
            ctx.request_repaint_after(Duration::from_millis(16) + predicted);
        }
        true
    }
}

pub(super) fn picker(
    ui: &mut egui::Ui,
    icons: &Icons,
    entry: &Entry<'_>,
    actions: &mut super::Actions,
) {
    let locale = i18n::locale(ui.ctx());
    let mut selected = ui
        .selectable_label(
            entry.avatar == SessionAvatar::Agent,
            locale.text("随 Agent 显示", "Agent icon"),
        )
        .clicked()
        .then_some(SessionAvatar::Agent);
    ui.separator();
    for offset in [0, 3] {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            for (index, art) in ART.iter().enumerate().skip(offset).take(3) {
                let choice = SessionAvatar::COMPANIONS[index];
                let name = locale.text(art.zh, art.en);
                let (tile, _) =
                    ui.allocate_exact_size(egui::vec2(55.0, 68.0), egui::Sense::hover());
                let response = ui.interact(
                    tile,
                    ui.make_persistent_id(("companion-choice", entry.id, choice)),
                    egui::Sense::click(),
                );
                let active = entry.avatar == choice;
                response.widget_info(|| {
                    egui::WidgetInfo::selected(egui::WidgetType::Button, true, active, name)
                });
                if active || response.hovered() {
                    let fill = if active {
                        chrome::SELECTED
                    } else {
                        chrome::HOVER
                    };
                    ui.painter().rect_filled(tile, chrome::PANEL_RADIUS, fill);
                }
                let portrait = Rect::from_center_size(
                    Pos2::new(tile.center().x, tile.top() + 24.0),
                    Vec2::splat(42.0),
                );
                icons.paint_avatar(
                    ui.painter(),
                    portrait,
                    entry.agent,
                    choice,
                    response.id,
                    response.hovered(),
                );
                ui.painter().text(
                    Pos2::new(tile.center().x, tile.bottom() - 12.0),
                    egui::Align2::CENTER_CENTER,
                    name,
                    egui::TextStyle::Button.resolve(ui.style()),
                    chrome::TEXT,
                );
                if response.clicked() {
                    selected = Some(choice);
                }
            }
        });
    }
    ui.separator();
    let library = icons.custom_avatar_ids();
    let manage_id = ui.make_persistent_id(("manage-custom-avatars", entry.id));
    let frame = ui.ctx().cumulative_frame_nr();
    // A reopened menu always starts in selection mode.
    let mut managing = !library.is_empty()
        && ui.data(|d| {
            d.get_temp::<u64>(manage_id)
                .is_some_and(|last| frame.saturating_sub(last) <= 1)
        });
    ui.horizontal(|ui| {
        ui.weak(locale.text("自定义头像", "Custom avatars"));
        if !library.is_empty()
            && ui
                .small_button(if managing {
                    locale.text("完成", "Done")
                } else {
                    locale.text("管理", "Manage")
                })
                .clicked()
        {
            managing = !managing;
        }
    });
    ui.data_mut(|d| {
        if managing {
            d.insert_temp(manage_id, frame);
        } else {
            d.remove::<u64>(manage_id);
        }
    });
    if !library.is_empty() {
        chrome::scroll_rows(
            ui,
            egui::ScrollArea::vertical()
                .id_salt(("avatar-library", entry.id))
                .max_height(120.0),
            48.0,
            library.len().div_ceil(3),
            |ui, rows| {
                for row in rows {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        for &key in library.iter().skip(row * 3).take(3) {
                            let avatar = SessionAvatar::Custom(key);
                            let active = entry.avatar == avatar;
                            let (tile, response) = ui
                                .allocate_exact_size(egui::vec2(55.0, 48.0), egui::Sense::click());
                            let name = if managing {
                                locale.text("删除头像", "Delete avatar")
                            } else {
                                locale.text("使用头像", "Use avatar")
                            };
                            response.widget_info(|| {
                                egui::WidgetInfo::selected(
                                    egui::WidgetType::Button,
                                    true,
                                    active,
                                    name,
                                )
                            });
                            if active || response.hovered() {
                                ui.painter().rect_filled(
                                    tile,
                                    chrome::PANEL_RADIUS,
                                    if active {
                                        chrome::SELECTED
                                    } else {
                                        chrome::HOVER
                                    },
                                );
                            }
                            let portrait = Rect::from_center_size(tile.center(), Vec2::splat(40.0));
                            icons.paint_avatar(
                                ui.painter(),
                                portrait,
                                entry.agent,
                                avatar,
                                response.id,
                                false,
                            );
                            if managing {
                                let center = tile.right_top() + egui::vec2(-8.0, 8.0);
                                ui.painter()
                                    .circle_filled(center, 7.0, Color32::from_gray(50));
                                ui.painter().text(
                                    center,
                                    egui::Align2::CENTER_CENTER,
                                    "×",
                                    egui::FontId::proportional(13.0),
                                    chrome::TEXT,
                                );
                            }
                            if response.on_hover_text(name).clicked() {
                                if managing {
                                    actions.delete_avatar = Some(key);
                                    ui.close();
                                } else {
                                    selected = Some(avatar);
                                }
                            }
                        }
                    });
                }
            },
        );
    }
    if ui
        .button(locale.text("上传自定义头像…", "Upload custom avatar…"))
        .clicked()
    {
        actions.upload_avatar = Some(entry.id.into());
        ui.close();
    }
    if let Some(avatar) = selected {
        actions.avatar = Some((entry.id.into(), avatar));
        ui.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn six_reactions_are_distinct_and_return_to_rest() {
        let mut peaks = Vec::new();
        for art in &ART {
            assert_eq!(art.reaction.pose(0.0), Pose::default());
            assert_eq!(art.reaction.pose(1.0), Pose::default());
            let peak = art.reaction.pose(0.37);
            assert!(peak.tilt.abs() > 0.02 && peak.zoom > 0.025);
            assert!(!peaks.contains(&peak));
            peaks.push(peak);
        }
        assert!(Reaction::WarmSmile.pose(0.146).blink > 0.99);
        assert!(Reaction::Curious.pose(0.25).gaze.x > 2.0);
        assert!(Reaction::Stretch.pose(0.53).height < -6.0);
        assert!(Reaction::Laugh.pose(0.25).smile > 1.0);
    }
    #[test]
    fn leaving_and_reentering_starts_a_new_hover_reaction() {
        let ctx = egui::Context::default();
        let avatar = Id::new("fixture-avatar");
        let render = |time, hovered| {
            let mut elapsed = None;
            let _ = ctx.run_ui(
                egui::RawInput {
                    time: Some(time),
                    ..Default::default()
                },
                |ui| {
                    elapsed = Some(hover_time(ui.ctx(), avatar, hovered));
                },
            );
            elapsed.unwrap()
        };
        assert!(render(0.0, false).is_infinite());
        assert_eq!(render(1.0, true), 0.0);
        assert_eq!(render(1.25, false), 0.25);
        assert!(render(2.6, true) >= REACTION_SECONDS);
        assert!(render(2.7, false).is_infinite());
        assert_eq!(render(3.0, true), 0.0);
    }
}
