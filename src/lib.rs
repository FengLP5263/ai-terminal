pub mod appearance;
pub mod bridge;
pub mod chrome;
pub mod connection_ui;
pub mod control;
pub mod custom_avatar;
pub mod dialogs;
pub mod discovery;
#[cfg(windows)]
pub mod file_picker;
pub mod font_choice;
pub mod git;
pub mod git_ui;
pub mod launch;
pub mod model;
pub mod native_console;
pub mod pasted_images;
pub mod shell;
pub mod shortcut;
pub mod sidebar;
pub mod status;
pub mod ui_text;
pub mod user_protection;
pub mod window_frame;
pub mod zoom;

pub mod floating;
#[cfg(windows)]
mod floating_group;
#[cfg(windows)]
mod floating_hint;
#[cfg(windows)]
mod floating_log;
mod floating_native;
#[cfg(windows)]
mod https;
pub mod i18n;
pub mod session_search;
pub mod settings;

pub mod integration;

pub mod file_icons;
pub mod project_files;

pub mod media_player;
pub mod project_media;
pub mod project_preview;
pub mod project_ui;
#[cfg(windows)]
#[doc(hidden)]
pub mod updater;
