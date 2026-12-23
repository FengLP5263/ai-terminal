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
    DingTalk,
    WeCom,
}

impl RemoteChannel {
    pub const ICON_SIZE: f32 = 16.0;
    pub const ALL: [Self; 4] = [Self::Wechat, Self::Feishu, Self::DingTalk, Self::WeCom];

    pub fn menu_title(ctx: &egui::Context) -> &'static str {
        tr(ctx, "远程对话", "Remote chat")
    }

    pub fn label(self, ctx: &egui::Context) -> &'static str {
        match self {
            Self::Wechat => tr(ctx, "微信", "WeChat"),
            Self::Feishu => tr(ctx, "飞书", "Feishu"),
            Self::DingTalk => tr(ctx, "钉钉", "DingTalk"),
            Self::WeCom => tr(ctx, "企业微信", "WeCom"),
        }
    }

    pub fn item(self, ctx: &egui::Context) -> (egui::Image<'static>, &'static str) {
        let icon = ctx.data_mut(|data| {
            data.get_temp_mut_or_insert_with(egui::Id::new(("remote-chat-icon", self)), || {
                Arc::new(Mutex::new(self.raster()))
            })
            .clone()
        });
        let pixels = (Self::ICON_SIZE * ctx.pixels_per_point())
            .round()
            .clamp(1., 128.) as usize;
        let texture = icon.lock().unwrap().texture(ctx, pixels);
        (
            egui::Image::new((texture, egui::Vec2::splat(Self::ICON_SIZE))),
            self.label(ctx),
        )
    }

    fn raster(self) -> IconRaster {
        use resvg::{tiny_skia, usvg};
        let (name, svg) = match self {
            Self::Wechat => ("wechat", include_str!("../../assets/icons/wechat.svg")),
            Self::Feishu => ("feishu", include_str!("../../assets/icons/feishu.svg")),
            Self::DingTalk => ("dingtalk", include_str!("../../assets/icons/dingtalk.svg")),
            Self::WeCom => {
                return IconRaster::load("wecom", include_bytes!("../../assets/icons/wecom.png"));
            }
        };
        let svg = match self {
            Self::DingTalk => svg.replace("<path ", "<path fill=\"#2196FF\" "),
            _ => svg.replace("currentColor", "#07C160"),
        };
        let tree =
            usvg::Tree::from_str(&svg, &Default::default()).expect("embedded remote chat icon");
        let mut bitmap = tiny_skia::Pixmap::new(128, 128).unwrap();
        // Fit the artwork, not each brand's differently padded SVG viewBox.
        let bounds = tree.root().abs_stroke_bounding_box();
        let scale = bitmap.width() as f32 / bounds.width().max(bounds.height());
        let dx = (bitmap.width() as f32 - bounds.width() * scale) * 0.5 - bounds.x() * scale;
        let dy = (bitmap.height() as f32 - bounds.height() * scale) * 0.5 - bounds.y() * scale;
        let transform = tiny_skia::Transform::from_row(scale, 0.0, 0.0, scale, dx, dy);
        resvg::render(&tree, transform, &mut bitmap.as_mut());
        IconRaster {
            name,
            source: egui::ColorImage::from_rgba_premultiplied([128, 128], bitmap.data()),
            sizes: Default::default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::RemoteChannel;
    use crate::sidebar::minify_icon;

    #[test]
    fn channel_artwork_fills_and_centers_in_the_icon_slot_across_scales() {
        for channel in RemoteChannel::ALL {
            let icon = channel.raster();
            for size in [14, 16, 21, 24, 32] {
                let image = minify_icon(&icon.source, size);
                let mut bounds = egui::Rect::NOTHING;
                for y in 0..size {
                    for x in 0..size {
                        if image[(x, y)].a() >= 32 {
                            bounds.extend_with(egui::pos2(x as f32, y as f32));
                        }
                    }
                }
                let extent = bounds.size() + egui::Vec2::splat(1.);
                let center = egui::Vec2::splat((size as f32 - 1.) * 0.5).to_pos2();
                assert!(
                    extent.max_elem() >= size as f32 - 1.
                        && extent.min_elem() >= size as f32 * 0.72
                        && bounds.center().distance(center) <= 1.,
                    "{channel:?} at {size}px: {bounds:?}"
                );
            }
        }
    }
}
