use super::disks::refresh_disks_summary;
use super::history::refresh_history;
use super::symlinks::{refresh_custom_links, refresh_symlinks_roots};
use crate::db::Db;
use crate::{AppWindow, Theme};
use raw_window_handle::HasWindowHandle;
use slint::winit_030::WinitWindowAccessor;
use slint::ComponentHandle;
use std::path::{Path, PathBuf};

pub(crate) fn open_db_or(db_path: &Path, on_err: impl FnOnce(String)) -> Option<Db> {
    match Db::open(db_path) {
        Ok(db) => Some(db),
        Err(err) => {
            on_err(format!("Failed to open database: {err}"));
            None
        }
    }
}

pub(crate) fn refresh_after_link_change(ui: &AppWindow, db: &Db) {
    refresh_symlinks_roots(ui, db);
    refresh_custom_links(ui, db);
    refresh_history(ui, db);
    refresh_disks_summary(ui, db);
}

pub(crate) fn parse_bool_setting(val: &str, default: bool) -> bool {
    let lower = val.trim().to_ascii_lowercase();
    if default {
        !matches!(lower.as_str(), "false" | "0" | "no")
    } else {
        matches!(lower.as_str(), "true" | "1" | "yes")
    }
}

pub(crate) fn resolve_db_path() -> PathBuf {
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        if !local.is_empty() {
            return PathBuf::from(local).join("Symling").join("symling.db");
        }
    }
    PathBuf::from("symling.db")
}

pub(crate) fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    const TB: f64 = GB * 1024.0;

    let b = bytes as f64;
    if b >= TB {
        format!("{:.2} TB", b / TB)
    } else if b >= GB {
        format!("{:.1} GB", b / GB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.0} KB", b / KB)
    } else {
        format!("{bytes} B")
    }
}

pub(crate) fn sync_system_accent(ui: &AppWindow) {
    let theme = ui.global::<Theme>();
    if let Some((r, g, b)) = crate::win11::get_system_accent_rgb() {
        theme.set_system_accent(slint::Color::from_rgb_u8(r, g, b));
        let luma = 0.299 * (r as f32) + 0.587 * (g as f32) + 0.114 * (b as f32);
        theme.set_system_accent_is_light(luma > 150.0);
        theme.set_has_system_accent(true);
    } else {
        theme.set_has_system_accent(false);
    }
    let idx = ui.get_settings_theme_index();
    theme.set_use_system_accent(idx == 0 && theme.get_has_system_accent());
}

pub(crate) fn sync_dwm_theme(ui: &AppWindow) {
    sync_system_accent(ui);
    let is_dark = ui.global::<Theme>().get_is_dark();
    ui.window().with_winit_window(|winit_win| {
        if let Ok(handle) = winit_win.window_handle() {
            if let raw_window_handle::RawWindowHandle::Win32(win32) = handle.as_raw() {
                let hwnd = win32.hwnd.get() as windows_sys::Win32::Foundation::HWND;
                let dark_val: windows_sys::Win32::Foundation::BOOL = if is_dark { 1 } else { 0 };
                unsafe {
                    windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute(
                        hwnd,
                        windows_sys::Win32::Graphics::Dwm::DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
                        &dark_val as *const _ as *const std::ffi::c_void,
                        std::mem::size_of::<windows_sys::Win32::Foundation::BOOL>() as u32,
                    );
                }
            }
        }
    });
}
