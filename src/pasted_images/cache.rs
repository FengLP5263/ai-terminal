//! Account for retained preview pixels by bytes rather than attachment count.
//! Only small textures stay on the GPU; the larger buffer is uploaded on demand.
use std::sync::atomic::{AtomicUsize, Ordering};

use egui::{ColorImage, Context, TextureHandle, TextureId, Vec2};

use super::MAX_EDGE;

const THUMB_WIDTH: usize = 200;
const THUMB_HEIGHT: usize = 116;

// Leave room for thumbnails even after the enlargement cache reaches its
// preferred working set. These are resource budgets, not attachment limits.
const PREVIEW_BYTES: usize = 192 * 1024 * 1024;
const DETAIL_BYTES: usize = 128 * 1024 * 1024;
static BUDGET: PixelBudget = PixelBudget::new(PREVIEW_BYTES, DETAIL_BYTES);

struct PixelBudget {
    used: AtomicUsize,
    total: usize,
    detail: usize,
}

impl PixelBudget {
    const fn new(total: usize, detail: usize) -> Self {
        Self {
            used: AtomicUsize::new(0),
            total,
            detail,
        }
    }

    fn reserve(&'static self, bytes: usize, limit: usize) -> Option<Lease> {
        let mut used = self.used.load(Ordering::Relaxed);
        loop {
            let next = used.checked_add(bytes).filter(|&next| next <= limit)?;
            match self
                .used
                .compare_exchange_weak(used, next, Ordering::AcqRel, Ordering::Relaxed)
            {
                Ok(_) => break,
                Err(current) => used = current,
            }
        }
        Some(Lease {
            budget: self,
            bytes,
        })
    }
}

struct Lease {
    budget: &'static PixelBudget,
    bytes: usize,
}

impl Drop for Lease {
    fn drop(&mut self) {
        self.budget.used.fetch_sub(self.bytes, Ordering::AcqRel);
    }
}

struct Detail {
    pixels: ColorImage,
    _lease: Lease,
}

/// Can be prepared on the file decoder thread without a GPU or UI context.
pub(super) struct PreparedPreview {
    thumb: ColorImage,
    original_size: [usize; 2],
    detail: Option<Detail>,
    lease: Lease,
}

impl PreparedPreview {
    pub fn new(image: ColorImage) -> Option<Self> {
        Self::with_budget(image, &BUDGET)
    }

    fn with_budget(image: ColorImage, budget: &'static PixelBudget) -> Option<Self> {
        let size = image.size;
        if size.contains(&0) || size.iter().any(|&n| n > MAX_EDGE as usize) {
            return None;
        }
        let mut thumbnail_size = fit(size, [THUMB_WIDTH, THUMB_HEIGHT]);
        // Reduce newly captured thumbnail resolution only under exceptional
        // pressure. A later paste never removes an earlier preview.
        let lease = loop {
            if let Some(lease) = budget.reserve(pixel_bytes(thumbnail_size), budget.total) {
                break lease;
            }
            if thumbnail_size == [1, 1] {
                return None;
            }
            thumbnail_size = thumbnail_size.map(|n| (n / 2).max(1));
        };
        if thumbnail_size == size {
            return Some(Self {
                thumb: image,
                original_size: size,
                detail: None,
                lease,
            });
        }
        let thumb = resize(&image, thumbnail_size);
        // Preserve the previous enlarged-preview resolution in normal use;
        // when detail memory is full, the thumbnail still remains usable.
        let detail = budget
            .reserve(pixel_bytes(size), budget.detail)
            .map(|lease| Detail {
                pixels: image,
                _lease: lease,
            });
        Some(Self {
            thumb,
            original_size: size,
            detail,
            lease,
        })
    }

    pub fn upload(self, ctx: &Context) -> PreviewTexture {
        PreviewTexture {
            thumb: ctx.load_texture(
                "clipboard-thumbnail",
                self.thumb,
                egui::TextureOptions::LINEAR,
            ),
            original_size: self.original_size,
            detail: self.detail,
            _lease: self.lease,
        }
    }
}

pub(super) struct PreviewTexture {
    thumb: TextureHandle,
    original_size: [usize; 2],
    detail: Option<Detail>,
    _lease: Lease,
}

impl PreviewTexture {
    pub fn id(&self) -> TextureId {
        self.thumb.id()
    }

    #[cfg(test)]
    pub fn size(&self) -> [usize; 2] {
        self.original_size
    }

    pub fn size_vec2(&self) -> Vec2 {
        egui::vec2(self.original_size[0] as f32, self.original_size[1] as f32)
    }

    pub fn enlarged(&self, ctx: &Context) -> TextureHandle {
        self.detail.as_ref().map_or_else(
            || self.thumb.clone(),
            |detail| {
                ctx.load_texture(
                    "clipboard-expanded-detail",
                    detail.pixels.clone(),
                    egui::TextureOptions::LINEAR,
                )
            },
        )
    }
}

fn pixel_bytes(size: [usize; 2]) -> usize {
    size[0] * size[1] * 4
}

fn fit(size: [usize; 2], bound: [usize; 2]) -> [usize; 2] {
    let scale = (bound[0] as f64 / size[0] as f64)
        .min(bound[1] as f64 / size[1] as f64)
        .min(1.0);
    size.map(|n| ((n as f64 * scale) as usize).max(1))
}

fn resize(image: &ColorImage, size: [usize; 2]) -> ColorImage {
    let rgba = image::RgbaImage::from_raw(
        image.size[0] as u32,
        image.size[1] as u32,
        image
            .pixels
            .iter()
            .flat_map(|color| color.to_array())
            .collect(),
    )
    .expect("ColorImage pixel count matches dimensions");
    let rgba = image::imageops::thumbnail(&rgba, size[0] as u32, size[1] as u32);
    // thumbnail may round one dimension; use its actual dimensions.
    ColorImage::from_rgba_premultiplied(
        [rgba.width() as usize, rgba.height() as usize],
        rgba.as_raw(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn byte_budget_reduces_new_detail_without_discarding_previous_previews() {
        static TEST: PixelBudget = PixelBudget::new(300_000, 220_000);
        let image = ColorImage::filled([200, 200], egui::Color32::WHITE);
        let first = PreparedPreview::with_budget(image.clone(), &TEST).unwrap();
        assert!(first.detail.is_some());
        let second = PreparedPreview::with_budget(image.clone(), &TEST).unwrap();
        assert!(second.detail.is_none());
        assert!(first.detail.is_some());
        let third = PreparedPreview::with_budget(image, &TEST).unwrap();
        assert_eq!(third.original_size, [200, 200]);
        assert!(TEST.used.load(Ordering::Relaxed) <= TEST.total);
        drop((first, second, third));
        assert_eq!(TEST.used.load(Ordering::Relaxed), 0);
    }
}
