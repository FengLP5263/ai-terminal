//! Decode one frame ahead of the active image view. No timer runs in a hidden tab.
use image::{
    AnimationDecoder, DynamicImage, Frames, ImageDecoder, ImageFormat,
    codecs::{gif::GifDecoder, png::PngDecoder, webp::WebPDecoder},
    metadata::LoopCount,
};
use std::{
    io::Cursor,
    sync::{
        Arc,
        mpsc::{self, Receiver, SyncSender},
    },
    time::{Duration, Instant},
};

#[derive(Debug)]
pub(crate) struct Source {
    format: ImageFormat,
    bytes: Vec<u8>,
}

impl Source {
    // Called on the file reader after validating the raster's dimensions and
    // decoding a fallback image. Never keep compressed data for inline images.
    pub(super) fn new(bytes: Vec<u8>) -> Option<Arc<Self>> {
        let format = image::guess_format(&bytes).ok()?;
        let reader = || Cursor::new(bytes.as_slice());
        match format {
            ImageFormat::Gif => {}
            ImageFormat::WebP if WebPDecoder::new(reader()).ok()?.has_animation() => {}
            ImageFormat::Png
                if PngDecoder::with_limits(reader(), super::raster_limits())
                    .ok()?
                    .is_apng()
                    .ok()? => {}
            _ => return None,
        }
        Some(Arc::new(Self { format, bytes }))
    }

    fn frames(&self) -> image::ImageResult<(LoopCount, Frames<'_>)> {
        fn frames<'a>(decoder: impl AnimationDecoder<'a>) -> (LoopCount, Frames<'a>) {
            (decoder.loop_count(), decoder.into_frames())
        }
        let reader = Cursor::new(self.bytes.as_slice());
        let limits = super::raster_limits();
        Ok(match self.format {
            ImageFormat::Gif => {
                let mut decoder = GifDecoder::new(reader)?;
                decoder.set_limits(limits)?;
                frames(decoder)
            }
            ImageFormat::WebP => {
                let mut decoder = WebPDecoder::new(reader)?;
                decoder.set_limits(limits)?;
                frames(decoder)
            }
            ImageFormat::Png => frames(PngDecoder::with_limits(reader, limits)?.apng()?),
            _ => unreachable!(),
        })
    }

    // GIF counts repeats *after* the first pass. The generic decoder maps
    // both a missing loop extension and an explicit infinite loop to Infinite.
    fn gif_passes(&self) -> Option<LoopCount> {
        if self.format != ImageFormat::Gif {
            return None;
        }
        let decoder = gif::DecodeOptions::new()
            .read_info(self.bytes.as_slice())
            .ok()?;
        Some(match decoder.repeat() {
            gif::Repeat::Infinite => LoopCount::Infinite,
            gif::Repeat::Finite(repeats) => {
                LoopCount::Finite(std::num::NonZeroU32::new(u32::from(repeats) + 1).unwrap())
            }
        })
    }

    fn play(&self, output: &Output) -> image::ImageResult<()> {
        let gif_passes = self.gif_passes();
        let mut iteration = 1u64;
        let mut deadline = None;
        loop {
            let (loops, frames) = self.frames()?;
            let mut count = 0;
            for frame in frames {
                let frame = frame?;
                count += 1;
                // Zero-delay frames must not spin the render loop.
                let delay = Duration::from(frame.delay()).max(Duration::from_millis(10));
                // The initial raster is already visible, except that an APNG
                // may have a separate poster that is not part of the animation.
                if iteration == 1 && count == 1 && self.format != ImageFormat::Png {
                    deadline = Instant::now().checked_add(delay);
                    continue;
                }
                let pixels =
                    super::preview_pixels(DynamicImage::ImageRgba8(frame.into_buffer()), 4096);
                if let Some(at) = deadline
                    && !matches!(
                        output
                            .shown
                            .recv_timeout(at.saturating_duration_since(Instant::now())),
                        Err(mpsc::RecvTimeoutError::Timeout)
                    )
                {
                    return Ok(());
                }
                if !output.send(Update::Frame {
                    pixels,
                    index: count,
                    iteration,
                }) {
                    return Ok(());
                }
                // Even if minimized, never queue more than the one frame that
                // the view is about to show. Dropping the view wakes both waits.
                let Ok(at) = output.shown.recv() else {
                    return Ok(());
                };
                deadline = at.checked_add(delay);
            }
            if count <= 1
                || matches!(gif_passes.as_ref().unwrap_or(&loops), LoopCount::Finite(n) if iteration >= u64::from(n.get()))
            {
                return Ok(());
            }
            iteration += 1;
        }
    }
}

enum Update {
    Frame {
        pixels: Arc<egui::ColorImage>,
        index: u64,
        iteration: u64,
    },
    Finished,
    Failed,
}

struct Output {
    ctx: egui::Context,
    frames: SyncSender<Update>,
    shown: Receiver<Instant>,
}

impl Output {
    fn send(&self, update: Update) -> bool {
        if self.frames.send(update).is_err() {
            return false;
        }
        self.ctx.request_repaint_of(egui::ViewportId::ROOT);
        true
    }
}

pub(crate) struct Player {
    frames: Receiver<Update>,
    shown: SyncSender<Instant>,
    index: u64,
    iteration: u64,
    state: &'static str,
}

impl Player {
    pub(crate) fn start(ctx: &egui::Context, source: Arc<Source>) -> Self {
        let (tx, frames) = mpsc::sync_channel(1);
        let (shown, rx) = mpsc::sync_channel(1);
        let output = Output {
            ctx: ctx.clone(),
            frames: tx,
            shown: rx,
        };
        let worker = std::thread::Builder::new()
            .name("image-animation".into())
            .spawn(move || {
                let result = source.play(&output);
                output.send(if result.is_ok() {
                    Update::Finished
                } else {
                    Update::Failed
                });
            });
        Self {
            frames,
            shown,
            index: 1,
            iteration: 1,
            state: if worker.is_ok() { "loading" } else { "failed" },
        }
    }

    pub(crate) fn update(&mut self, texture: &mut egui::TextureHandle) {
        match self.frames.try_recv() {
            Ok(Update::Frame {
                pixels,
                index,
                iteration,
            }) => {
                texture.set(egui::ImageData::Color(pixels), egui::TextureOptions::LINEAR);
                self.index = index;
                self.iteration = iteration;
                self.state = "playing";
                let _ = self.shown.try_send(Instant::now());
            }
            Ok(Update::Finished) => {
                self.state = if self.state == "loading" {
                    "static"
                } else {
                    "finished"
                }
            }
            Ok(Update::Failed) => self.state = "failed",
            Err(mpsc::TryRecvError::Disconnected)
                if matches!(self.state, "loading" | "playing") =>
            {
                self.state = "failed"
            }
            Err(_) => {}
        }
    }

    pub(crate) fn failed(&self) -> bool {
        self.state == "failed"
    }

    pub(crate) fn status(&self) -> Option<serde_json::Value> {
        (self.state != "static").then(|| {
            serde_json::json!({
                "state":self.state, "frame":self.index, "iteration":self.iteration
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{
        Delay, Frame, Rgba, RgbaImage,
        codecs::gif::{GifEncoder, Repeat},
    };

    fn gif(repeat: Option<Repeat>, frames: usize, delay: u32) -> Vec<u8> {
        let mut bytes = Vec::new();
        {
            let mut writer = GifEncoder::new(&mut bytes);
            if let Some(repeat) = repeat {
                writer.set_repeat(repeat).unwrap();
            }
            for color in [[255, 255, 255, 255], [255, 0, 0, 255]]
                .into_iter()
                .take(frames)
            {
                writer
                    .encode_frame(Frame::from_parts(
                        RgbaImage::from_pixel(2, 1, Rgba(color)),
                        0,
                        0,
                        Delay::from_numer_denom_ms(delay, 1),
                    ))
                    .unwrap();
            }
        }
        bytes
    }

    fn player(bytes: Vec<u8>) -> Player {
        Player::start(&egui::Context::default(), Source::new(bytes).unwrap())
    }

    fn next(player: &Player) -> Update {
        player.frames.recv_timeout(Duration::from_secs(4)).unwrap()
    }

    fn check_frame(player: &Player, pass: u64, number: u64, color: egui::Color32) {
        let Update::Frame {
            pixels,
            index,
            iteration,
        } = next(player)
        else {
            panic!("expected frame")
        };
        assert_eq!((index, iteration), (number, pass));
        assert_eq!(pixels.pixels, [color, color]);
        player.shown.send(Instant::now()).unwrap();
    }

    #[test]
    fn gif_animation_advances_from_white_and_honors_repeat_extension() {
        let start = Instant::now();
        let p = player(gif(Some(Repeat::Finite(1)), 2, 40));
        check_frame(&p, 1, 2, egui::Color32::RED);
        assert!(start.elapsed() >= Duration::from_millis(40));
        check_frame(&p, 2, 1, egui::Color32::WHITE);
        check_frame(&p, 2, 2, egui::Color32::RED);
        assert!(matches!(next(&p), Update::Finished));
        let once = player(gif(None, 2, 0));
        check_frame(&once, 1, 2, egui::Color32::RED);
        assert!(matches!(next(&once), Update::Finished));
    }

    #[test]
    fn gif_animation_never_runs_ahead_and_static_images_finish() {
        let p = player(gif(Some(Repeat::Infinite), 2, 10));
        assert!(matches!(next(&p), Update::Frame { index: 2, .. }));
        assert!(matches!(
            p.frames.recv_timeout(Duration::from_millis(60)),
            Err(mpsc::RecvTimeoutError::Timeout)
        ));
        p.shown.send(Instant::now()).unwrap();
        check_frame(&p, 2, 1, egui::Color32::WHITE);
        check_frame(&p, 2, 2, egui::Color32::RED);
        drop(p.shown);
        assert!(matches!(
            p.frames.recv_timeout(Duration::from_secs(4)).unwrap(),
            Update::Finished
        ));
        let still = player(gif(Some(Repeat::Infinite), 1, 10));
        assert!(matches!(next(&still), Update::Finished));
    }

    #[test]
    fn gif_animation_stops_during_long_delay_and_reports_corrupt_frames() {
        let p = player(gif(None, 2, 60000));
        drop(p.shown);
        assert!(matches!(
            p.frames.recv_timeout(Duration::from_secs(4)).unwrap(),
            Update::Finished
        ));
        let mut bad = gif(None, 2, 20);
        bad.truncate(bad.len() - 5);
        assert!(matches!(next(&player(bad)), Update::Failed));
    }

    #[test]
    fn apng_animation_plays_and_static_png_skips_the_worker() {
        let dir = tempfile::tempdir().unwrap();
        let path = std::path::Path::new("motion.apng");
        assert!(super::super::image_path(path));
        for animated in [false, true] {
            let mut bytes = Vec::new();
            {
                let mut encoder = png::Encoder::new(&mut bytes, 2, 1);
                encoder.set_color(png::ColorType::Rgba);
                if animated {
                    encoder.set_animated(2, 1).unwrap();
                    encoder.set_frame_delay(1, 50).unwrap();
                }
                let mut writer = encoder.write_header().unwrap();
                writer.write_image_data(&[255; 8]).unwrap();
                if animated {
                    writer
                        .write_image_data(&[255, 0, 0, 255, 255, 0, 0, 255])
                        .unwrap();
                }
            }
            std::fs::write(dir.path().join(path), bytes).unwrap();
            let preview = super::super::read_image(dir.path(), path, false, &|| false).unwrap();
            assert_eq!(preview.animation.is_some(), animated);
            if let Some(source) = preview.animation {
                let p = Player::start(&egui::Context::default(), source);
                check_frame(&p, 1, 1, egui::Color32::WHITE);
                check_frame(&p, 1, 2, egui::Color32::RED);
                assert!(matches!(next(&p), Update::Finished));
            }
        }
    }

    #[test]
    fn gif_animation_only_attaches_to_standalone_image_previews() {
        let dir = tempfile::tempdir().unwrap();
        let path = std::path::Path::new("white.gif");
        std::fs::write(dir.path().join(path), gif(None, 2, 10)).unwrap();
        for inline in [true, false] {
            let preview = super::super::read_image(dir.path(), path, inline, &|| false).unwrap();
            assert_eq!(preview.pixels.pixels[0], egui::Color32::WHITE);
            assert_eq!(preview.animation.is_some(), !inline);
        }
    }
}
