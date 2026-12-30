use std::path::PathBuf;

pub enum Kind {
    Avatar,
    Directory,
}

pub fn pick(owner: isize, english: bool, kind: Kind) -> windows::core::Result<Option<PathBuf>> {
    use std::{ffi::OsString, os::windows::ffi::OsStringExt};
    use windows::{
        Win32::{
            Foundation::{ERROR_CANCELLED, HWND},
            System::Com::{
                CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
                CoTaskMemFree, CoUninitialize,
            },
            UI::Shell::{
                Common::COMDLG_FILTERSPEC, FOS_DONTADDTORECENT, FOS_FILEMUSTEXIST,
                FOS_FORCEFILESYSTEM, FOS_NOCHANGEDIR, FOS_PATHMUSTEXIST, FOS_PICKFOLDERS,
                FileOpenDialog, IFileOpenDialog, SIGDN_FILESYSPATH,
            },
        },
        core::{HRESULT, w},
    };

    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) {
            unsafe { CoUninitialize() };
        }
    }
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let _apartment = Apartment;
        let dialog: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        dialog.SetOptions(
            dialog.GetOptions()?
                | match kind {
                    Kind::Avatar => FOS_FILEMUSTEXIST,
                    Kind::Directory => FOS_PICKFOLDERS | FOS_PATHMUSTEXIST,
                }
                | FOS_FORCEFILESYSTEM
                | FOS_NOCHANGEDIR
                | FOS_DONTADDTORECENT,
        )?;
        match kind {
            Kind::Directory => dialog.SetTitle(if english {
                w!("Choose a project folder")
            } else {
                w!("选择项目目录")
            })?,
            Kind::Avatar => {
                dialog.SetTitle(if english {
                    w!("Choose a session avatar")
                } else {
                    w!("选择会话头像")
                })?;
                dialog.SetFileTypes(&[COMDLG_FILTERSPEC {
                    pszName: if english { w!("Images") } else { w!("图片") },
                    pszSpec: w!("*.png;*.jpg;*.jpeg;*.webp"),
                }])?;
            }
        }
        match dialog.Show((owner != 0).then_some(HWND(owner as *mut _))) {
            Err(err) if err.code() == HRESULT::from_win32(ERROR_CANCELLED.0) => return Ok(None),
            result => result?,
        }
        let name = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
        let path = OsString::from_wide(name.as_wide());
        CoTaskMemFree(Some(name.0.cast()));
        Ok(Some(path.into()))
    }
}
