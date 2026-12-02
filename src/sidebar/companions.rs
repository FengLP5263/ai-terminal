use super::{Entry, IconRaster, Icons};
use crate::{chrome, i18n, model::SessionAvatar};
use egui::{Color32, Id, Pos2, Rect, Vec2};
use std::{
    sync::{Arc, Mutex, OnceLock},
    time::Duration,
};

struct Art {
    bytes: &'static [u8],
    key: &'static str,
    zh: &'static str,
    en: &'static str,
    background: [u8; 3],
    lean: f32,
    bounce: f32,
}

const ART: [Art; 6] = [
    Art {
        bytes: include_bytes!("../../assets/companions/sprout.png"),
        key: "sprout",
        zh: "芽芽",
        en: "Sprout",
        background: [33, 62, 53],
        lean: 0.10,
        bounce: 0.10,
    },
    Art {
        bytes: include_bytes!("../../assets/companions/sunny.png"),
        key: "sunny",
        zh: "小晴",
        en: "Sunny",
        background: [75, 49, 32],
        lean: -0.08,
        bounce: 0.13,
    },
    Art {
        bytes: include_bytes!("../../assets/companions/bubble.png"),
        key: "bubble",
        zh: "泡泡",
        en: "Bubble",
        background: [31, 55, 76],
        lean: 0.15,
        bounce: 0.08,
    },
    Art {
        bytes: include_bytes!("../../assets/companions/mochi.png"),
        key: "mochi",
        zh: "团团",
        en: "Mochi",
        background: [73, 48, 55],
        lean: -0.11,
        bounce: 0.09,
    },
    Art {
        bytes: include_bytes!("../../assets/companions/star.png"),
        key: "star",
        zh: "星星",
        en: "Star",
        background: [53, 48, 77],
        lean: -0.15,
        bounce: 0.12,
    },
    Art {
        bytes: include_bytes!("../../assets/companions/ember.png"),
        key: "ember",
        zh: "小炭",
        en: "Ember",
        background: [65, 46, 55],
        lean: 0.12,
        bounce: 0.07,
    },
];

#[derive(Default, Clone)]
pub(super) struct Portraits {
    textures: Arc<[OnceLock<Mutex<IconRaster>>; ART.len()]>,
}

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
        if hovered {
            if let Some(item) = current {
                return (now - item.entered).max(0.0) as f32;
            }
            data.insert_temp(key, Hover { id, entered: now });
            0.0
        } else {
            if current.is_some() {
                data.remove::<Hover>(key);
            }
            f32::INFINITY
        }
    })
}

impl Portraits {
    /// Use one cached texture per physical size. The hover pose changes only its mesh.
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
        painter.circle_filled(
            rect.center(),
            rect.width() * 0.5,
            Color32::from_rgb(r, g, b),
        );
        let pixels = (rect.width() * painter.pixels_per_point())
            .round()
            .clamp(1.0, 192.0) as usize;
        let texture = self.textures[index]
            .get_or_init(|| Mutex::new(IconRaster::load(art.key, art.bytes)))
            .lock()
            .unwrap()
            .texture(painter.ctx(), pixels);
        let progress = hover_time(painter.ctx(), id, hovered) / 0.72;
        let mut center = rect.center();
        let mut size = rect.size();
        let mut angle = 0.0;
        if progress < 1.0 {
            // One buoyant reaction per hover. Resting avatars never schedule frames.
            let arc = (progress * std::f32::consts::PI).sin();
            let sway = (progress * std::f32::consts::TAU).sin();
            center.y -= rect.height() * art.bounce * arc;
            size.x *= 1.0 - 0.04 * sway;
            size.y *= 1.0 + 0.06 * sway;
            angle = art.lean * sway;
            painter
                .ctx()
                .request_repaint_after(Duration::from_millis(16));
        }
        let mut mesh = egui::Mesh::with_texture(texture);
        mesh.add_rect_with_uv(
            Rect::from_center_size(center, size),
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            Color32::WHITE,
        );
        mesh.rotate(egui::emath::Rot2::from_angle(angle), center);
        painter.add(egui::Shape::mesh(mesh));
        true
    }
}

pub(super) fn picker(ui: &mut egui::Ui, icons: &Icons, entry: &Entry<'_>) -> Option<SessionAvatar> {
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
    selected
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert_eq!(render(1.25, true), 0.25);
        assert!(render(2.0, true) >= 0.72);
        assert!(render(2.5, false).is_infinite());
        assert_eq!(render(3.0, true), 0.0);
    }
}
