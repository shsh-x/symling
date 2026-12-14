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
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."));
    let local_app_data = std::env::var_os("LOCALAPPDATA")
        .filter(|s| !s.is_empty())
        .map(PathBuf::from);
    resolve_db_path_in(&exe_dir, local_app_data.as_deref())
}

pub(crate) fn resolve_db_path_in(exe_dir: &Path, local_app_data: Option<&Path>) -> PathBuf {
    let target_db = exe_dir.join("symling.db");
    if target_db.exists() {
        return target_db;
    }

    if let Some(local) = local_app_data {
        let legacy_db = local.join("Symling").join("symling.db");
        if legacy_db.is_file() {
            let _ = std::fs::create_dir_all(exe_dir);
            // Checkpoint legacy WAL before copying so all committed frames are in the main DB file.
            if let Ok(conn) = rusqlite::Connection::open(&legacy_db) {
                let _ = conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
            }
            if std::fs::copy(&legacy_db, &target_db).is_ok() {
                for suffix in ["symling.db-wal", "symling.db-shm"] {
                    let stale = exe_dir.join(suffix);
                    if stale.exists() {
                        let _ = std::fs::remove_file(stale);
                    }
                }
            }
        }
    }

    target_db
}

pub(crate) fn format_startup_command(exe_path: &Path, start_minimized: bool) -> String {
    let exe = exe_path.to_string_lossy();
    if start_minimized {
        format!("\"{exe}\" --minimized")
    } else {
        format!("\"{exe}\"")
    }
}

pub(crate) fn sync_startup_registry(enabled: bool, start_minimized: bool) -> Result<(), String> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegSetValueExW, HKEY, HKEY_CURRENT_USER,
        KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ,
    };

    fn to_wide(s: &str) -> Vec<u16> {
        OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
    }

    let subkey = to_wide("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
    let value_name = to_wide("Symling");
    let mut hkey: HKEY = std::ptr::null_mut();

    let status = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            0,
            std::ptr::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            std::ptr::null(),
            &mut hkey,
            std::ptr::null_mut(),
        )
    };
    if status != ERROR_SUCCESS {
        return Err(format!("RegCreateKeyExW failed with code {status}"));
    }

    let result = if enabled {
        let exe_path = std::env::current_exe()
            .map_err(|e| format!("Failed to resolve executable path: {e}"))?;
        let cmd = format_startup_command(&exe_path, start_minimized);
        let cmd_w = to_wide(&cmd);
        let byte_len = (cmd_w.len() * std::mem::size_of::<u16>()) as u32;
        let set_status = unsafe {
            RegSetValueExW(
                hkey,
                value_name.as_ptr(),
                0,
                REG_SZ,
                cmd_w.as_ptr() as *const u8,
                byte_len,
            )
        };
        if set_status == ERROR_SUCCESS {
            Ok(())
        } else {
            Err(format!("RegSetValueExW failed with code {set_status}"))
        }
    } else {
        let del_status = unsafe { RegDeleteValueW(hkey, value_name.as_ptr()) };
        if del_status == ERROR_SUCCESS || del_status == ERROR_FILE_NOT_FOUND {
            Ok(())
        } else {
            Err(format!("RegDeleteValueW failed with code {del_status}"))
        }
    };

    unsafe {
        RegCloseKey(hkey);
    }
    result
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

#[cfg(test)]
#[path = "helpers_tests.rs"]
mod tests;
