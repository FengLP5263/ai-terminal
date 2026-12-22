use super::IconRaster;
use crate::i18n::tr;
use std::sync::{Arc, Mutex};

#[derive(
    Debug, Default, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "lowercase")]
pub enum RemoteChannel {
    #[default]
    Wechat,
    Feishu,
}

impl RemoteChannel {
    pub const ALL: [Self; 2] = [Self::Wechat, Self::Feishu];

    pub fn menu_title(ctx: &egui::Context) -> &'static str {
        tr(ctx, "远程对话", "Remote chat")
    }

    pub fn label(self, ctx: &egui::Context) -> &'static str {
        match self {
            Self::Wechat => tr(ctx, "微信", "WeChat"),
            Self::Feishu => tr(ctx, "飞书", "Feishu"),
        }
    }

    pub fn item(self, ctx: &egui::Context) -> (egui::Image<'static>, &'static str) {
        const SIDE: f32 = 16.0;
        let icon = ctx.data_mut(|data| {
            data.get_temp_mut_or_insert_with(egui::Id::new(("remote-chat-icon", self)), || {
                Arc::new(Mutex::new(self.raster()))
            })
            .clone()
        });
        let pixels = (SIDE * ctx.pixels_per_point()).round().clamp(1., 128.) as usize;
        let texture = icon.lock().unwrap().texture(ctx, pixels);
        (
            egui::Image::new((texture, egui::Vec2::splat(SIDE))),
            self.label(ctx),
        )
    }

    fn raster(self) -> IconRaster {
        use resvg::{tiny_skia, usvg};
        let (name, svg) = match self {
            Self::Wechat => ("wechat", include_str!("../../assets/icons/wechat.svg")),
            Self::Feishu => ("feishu", include_str!("../../assets/icons/feishu.svg")),
        };
        let tree =
            usvg::Tree::from_str(&svg.replace("currentColor", "#07C160"), &Default::default())
                .expect("embedded remote chat icon");
        let mut bitmap = tiny_skia::Pixmap::new(128, 128).unwrap();
        let scale = 128.0 / tree.size().width();
        resvg::render(
            &tree,
            tiny_skia::Transform::from_scale(scale, scale),
            &mut bitmap.as_mut(),
        );
        IconRaster {
            name,
            source: egui::ColorImage::from_rgba_premultiplied([128, 128], bitmap.data()),
            sizes: Default::default(),
        }
    }
}
