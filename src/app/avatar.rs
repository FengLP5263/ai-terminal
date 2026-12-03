use ai_terminal::{custom_avatar, i18n::tr};
use image::RgbaImage;
use std::sync::mpsc::{Receiver, TryRecvError};

type Selection = Result<Option<RgbaImage>, String>;

#[derive(Default)]
pub(super) struct Picker {
    pending: Option<(String, Receiver<Selection>)>,
    pub error: Option<String>,
}

impl Picker {
    pub fn open(&mut self, session: String, ctx: &egui::Context) {
        if self.pending.is_some() {
            return;
        }
        self.error = None;
        #[cfg(windows)]
        {
            use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow;
            let owner = unsafe { GetActiveWindow() } as isize;
            let english = ai_terminal::i18n::locale(ctx) == ai_terminal::i18n::Locale::En;
            let invalid_image = tr(
                ctx,
                "无法导入图片。请选择不超过 16 MiB、2000 万像素的 PNG、JPEG 或 WebP。",
                "Choose a valid PNG, JPEG, or WebP up to 16 MiB and 20 million pixels.",
            )
            .to_owned();
            let dialog_error = tr(
                ctx,
                "无法打开头像选择窗口。",
                "Could not open the avatar picker.",
            )
            .to_owned();
            let (sender, receiver) = std::sync::mpsc::sync_channel(1);
            let wake = ctx.clone();
            let worker = std::thread::Builder::new()
                .name("session-avatar-picker".into())
                .spawn(move || {
                    let result = custom_avatar::pick_file(owner, english)
                        .map_err(|_| dialog_error)
                        .and_then(|path| {
                            path.map(|path| custom_avatar::import(&path).ok_or(invalid_image))
                                .transpose()
                        });
                    let _ = sender.send(result);
                    wake.request_repaint_of(egui::ViewportId::ROOT);
                });
            match worker {
                Ok(_) => self.pending = Some((session, receiver)),
                Err(_) => {
                    self.error = Some(
                        tr(
                            ctx,
                            "无法启动头像选择。",
                            "Could not start the avatar picker.",
                        )
                        .into(),
                    );
                }
            }
        }
        #[cfg(not(windows))]
        {
            let _ = (session, ctx);
        }
    }

    pub fn poll(&mut self, ctx: &egui::Context) -> Option<(String, RgbaImage)> {
        let (_, receiver) = self.pending.as_ref()?;
        let result = match receiver.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => {
                Err(tr(ctx, "头像导入中断。", "Avatar import was interrupted.").into())
            }
        };
        let (session, _) = self.pending.take().expect("pending selection");
        match result {
            Ok(image) => image.map(|image| (session, image)),
            Err(error) => {
                self.error = Some(error);
                None
            }
        }
    }
}
