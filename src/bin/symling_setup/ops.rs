use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteKeyW, RegDeleteValueW, RegOpenKeyExW,
    RegQueryValueExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE,
    REG_DWORD, REG_OPTION_NON_VOLATILE, REG_SZ,
};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const UNINSTALL_SUBKEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Symling";
const APP_SUBKEY: &str = "Software\\Symling";
const RUN_SUBKEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";

#[cfg(has_embedded_payload)]
const EMBEDDED_PAYLOAD: Option<&[u8]> = Some(include_bytes!(env!("SYMLING_EMBEDDED_PAYLOAD")));
#[cfg(not(has_embedded_payload))]
const EMBEDDED_PAYLOAD: Option<&[u8]> = None;

fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

pub fn default_parent_dir() -> String {
    std::env::var("USERPROFILE").unwrap_or_else(|_| "C:\\Users\\Public".to_string())
}

/// Resolves `<parent_dir>\Symling`, avoiding doubling if `parent_dir` already ends with `Symling`.
pub fn resolve_install_dir(parent_input: &str) -> PathBuf {
    let trimmed = parent_input.trim();
    if trimmed.is_empty() {
        return PathBuf::new();
    }

    let cleaned = if trimmed.len() > 3 {
        trimmed.trim_end_matches(['\\', '/'])
    } else {
        trimmed
    };

    let base = PathBuf::from(cleaned);
    let already_symling = base
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.eq_ignore_ascii_case("symling"));

    if already_symling {
        base
    } else {
        base.join("Symling")
    }
}

/// Converts an existing `InstallLocation` (e.g. `C:\Users\Alice\Symling`) back to its parent dir.
pub fn parent_for_existing_install(install_location: &str) -> String {
    let trimmed = install_location.trim().trim_end_matches(['\\', '/']);
    let p = Path::new(trimmed);
    let is_symling_leaf = p
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.eq_ignore_ascii_case("symling"));
    if is_symling_leaf {
        if let Some(parent) = p.parent() {
            let s = parent.to_string_lossy().to_string();
            if !s.is_empty() {
                return s;
            }
        }
    }
    trimmed.to_string()
}

/// Returns true if `path` (or its resolved install dir) is inside `Program Files` or `Program Files (x86)`.
pub fn is_program_files_path(path: &Path) -> bool {
    let env_roots = ["ProgramFiles", "ProgramFiles(x86)", "ProgramW6432"]
        .into_iter()
        .filter_map(|k| std::env::var(k).ok())
        .map(|v| v.to_lowercase())
        .collect::<Vec<_>>();

    let lower = path.to_string_lossy().to_lowercase();
    if env_roots.iter().any(|root| !root.is_empty() && lower.starts_with(root)) {
        return true;
    }

    path.components().any(|c| {
        let s = c.as_os_str().to_string_lossy().to_lowercase();
        s == "program files" || s == "program files (x86)"
    })
}

fn read_reg_sz(subkey: &str, value_name: &str) -> Option<String> {
    let subkey_w = to_wide(subkey);
    let value_w = to_wide(value_name);
    let mut hkey: HKEY = std::ptr::null_mut();
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            subkey_w.as_ptr(),
            0,
            KEY_READ,
            &mut hkey,
        )
    };
    if status != ERROR_SUCCESS {
        return None;
    }

    let mut data_type: u32 = 0;
    let mut byte_len: u32 = 0;
    let q1 = unsafe {
        RegQueryValueExW(
            hkey,
            value_w.as_ptr(),
            std::ptr::null_mut(),
            &mut data_type,
            std::ptr::null_mut(),
            &mut byte_len,
        )
    };
    if q1 != ERROR_SUCCESS || data_type != REG_SZ || byte_len == 0 {
        unsafe { RegCloseKey(hkey) };
        return None;
    }

    let mut buf = vec![0u16; (byte_len as usize / 2) + 1];
    let q2 = unsafe {
        RegQueryValueExW(
            hkey,
            value_w.as_ptr(),
            std::ptr::null_mut(),
            &mut data_type,
            buf.as_mut_ptr() as *mut u8,
            &mut byte_len,
        )
    };
    unsafe { RegCloseKey(hkey) };
    if q2 != ERROR_SUCCESS {
        return None;
    }

    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    let val = String::from_utf16_lossy(&buf[..end]).trim().to_string();
    if val.is_empty() {
        None
    } else {
        Some(val)
    }
}

pub fn read_existing_install_location() -> Option<String> {
    read_reg_sz(UNINSTALL_SUBKEY, "InstallLocation")
        .or_else(|| read_reg_sz(APP_SUBKEY, "InstallPath"))
}

fn set_reg_sz(hkey: HKEY, name: &str, value: &str) -> Result<(), String> {
    let name_w = to_wide(name);
    let val_w = to_wide(value);
    let byte_len = (val_w.len() * std::mem::size_of::<u16>()) as u32;
    let status = unsafe {
        RegSetValueExW(
            hkey,
            name_w.as_ptr(),
            0,
            REG_SZ,
            val_w.as_ptr() as *const u8,
            byte_len,
        )
    };
    if status == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(format!("RegSetValueExW({name}) failed with code {status}"))
    }
}

fn set_reg_dword(hkey: HKEY, name: &str, value: u32) -> Result<(), String> {
    let name_w = to_wide(name);
    let bytes = value.to_le_bytes();
    let status = unsafe {
        RegSetValueExW(
            hkey,
            name_w.as_ptr(),
            0,
            REG_DWORD,
            bytes.as_ptr(),
            bytes.len() as u32,
        )
    };
    if status == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(format!("RegSetValueExW({name}) failed with code {status}"))
    }
}

fn create_hkcu_key(subkey: &str) -> Result<HKEY, String> {
    let subkey_w = to_wide(subkey);
    let mut hkey: HKEY = std::ptr::null_mut();
    let status = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            subkey_w.as_ptr(),
            0,
            std::ptr::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            std::ptr::null(),
            &mut hkey,
            std::ptr::null_mut(),
        )
    };
    if status == ERROR_SUCCESS {
        Ok(hkey)
    } else {
        Err(format!("RegCreateKeyExW({subkey}) failed with code {status}"))
    }
}

pub fn write_install_registry(install_dir: &Path, setup_exe_dest: &Path) -> Result<(), String> {
    let install_str = install_dir.to_string_lossy().to_string();
    let exe_str = install_dir.join("symling.exe").to_string_lossy().to_string();
    let uninstall_cmd = format!("\"{}\" --uninstall", setup_exe_dest.display());

    let uninstall_key = create_hkcu_key(UNINSTALL_SUBKEY)?;
    let res_uninstall: Result<(), String> = (|| {
        set_reg_sz(uninstall_key, "DisplayName", "Symling")?;
        set_reg_sz(uninstall_key, "DisplayVersion", env!("CARGO_PKG_VERSION"))?;
        set_reg_sz(uninstall_key, "Publisher", "Symling")?;
        set_reg_sz(uninstall_key, "InstallLocation", &install_str)?;
        set_reg_sz(uninstall_key, "DisplayIcon", &format!("{exe_str},0"))?;
        set_reg_sz(uninstall_key, "UninstallString", &uninstall_cmd)?;
        set_reg_dword(uninstall_key, "NoModify", 1)?;
        set_reg_dword(uninstall_key, "NoRepair", 1)?;
        Ok(())
    })();
    unsafe { RegCloseKey(uninstall_key) };
    res_uninstall?;

    let app_key = create_hkcu_key(APP_SUBKEY)?;
    let res_app = set_reg_sz(app_key, "InstallPath", &install_str);
    unsafe { RegCloseKey(app_key) };
    res_app
}

pub fn remove_install_registry() {
    for subkey in [UNINSTALL_SUBKEY, APP_SUBKEY] {
        let w = to_wide(subkey);
        unsafe { RegDeleteKeyW(HKEY_CURRENT_USER, w.as_ptr()) };
    }

    let run_w = to_wide(RUN_SUBKEY);
    let mut hkey: HKEY = std::ptr::null_mut();
    let status = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, run_w.as_ptr(), 0, KEY_SET_VALUE, &mut hkey) };
    if status == ERROR_SUCCESS {
        let val_w = to_wide("Symling");
        let del_status = unsafe { RegDeleteValueW(hkey, val_w.as_ptr()) };
        let _ = del_status == ERROR_SUCCESS || del_status == ERROR_FILE_NOT_FOUND;
        unsafe { RegCloseKey(hkey) };
    }
}

fn load_payload_bytes() -> Result<Vec<u8>, String> {
    if let Some(bytes) = EMBEDDED_PAYLOAD {
        return Ok(bytes.to_vec());
    }

    if let Ok(exe_path) = std::env::current_exe() {
        if let Some(dir) = exe_path.parent() {
            for name in ["symling-win64.zip", "symling.exe"] {
                let candidate = dir.join(name);
                if candidate.is_file() {
                    return std::fs::read(&candidate)
                        .map_err(|e| format!("Failed to read adjacent payload {}: {e}", candidate.display()));
                }
            }
        }
    }

    Err(
        "No embedded payload found. Build with SYMLING_PAYLOAD_PATH or place symling-win64.zip / symling.exe next to symling-setup.exe."
            .to_string(),
    )
}

pub fn extract_payload_to(install_dir: &Path, mut log: impl FnMut(&str)) -> Result<PathBuf, String> {
    std::fs::create_dir_all(install_dir)
        .map_err(|e| format!("Failed to create install directory {}: {e}", install_dir.display()))?;
    log(&format!("Created directory: {}", install_dir.display()));

    let bytes = load_payload_bytes()?;
    let target_exe = install_dir.join("symling.exe");

    if bytes.starts_with(b"PK\x03\x04") {
        let temp_zip = std::env::temp_dir().join(format!("symling-payload-{}.zip", std::process::id()));
        std::fs::write(&temp_zip, &bytes)
            .map_err(|e| format!("Failed to write temporary archive: {e}"))?;
        log(&format!("Extracting compressed payload ({} bytes)...", bytes.len()));

        let tar_status = Command::new("tar.exe")
            .args(["-xf", &temp_zip.to_string_lossy(), "-C", &install_dir.to_string_lossy()])
            .creation_flags(CREATE_NO_WINDOW)
            .status();

        let extracted = matches!(tar_status, Ok(s) if s.success()) && target_exe.is_file();
        if !extracted {
            log("tar.exe fallback -> Expand-Archive...");
            let ps_status = Command::new("powershell.exe")
                .args([
                    "-NoProfile",
                    "-NonInteractive",
                    "-WindowStyle",
                    "Hidden",
                    "-Command",
                    "Expand-Archive -LiteralPath $env:SYMLING_ZIP -DestinationPath $env:SYMLING_DEST -Force",
                ])
                .env("SYMLING_ZIP", &temp_zip)
                .env("SYMLING_DEST", install_dir)
                .creation_flags(CREATE_NO_WINDOW)
                .status()
                .map_err(|e| format!("Failed to launch Expand-Archive: {e}"))?;

            if !ps_status.success() {
                let _ = std::fs::remove_file(&temp_zip);
                return Err(format!("Archive extraction failed with exit code {:?}", ps_status.code()));
            }
        }

        let _ = std::fs::remove_file(&temp_zip);
    } else if bytes.starts_with(b"MZ") {
        log(&format!("Writing symling.exe ({} bytes)...", bytes.len()));
        std::fs::write(&target_exe, &bytes)
            .map_err(|e| format!("Failed to write {}: {e}", target_exe.display()))?;
    } else {
        return Err("Unrecognized payload format (expected ZIP or PE executable).".to_string());
    }

    if !target_exe.is_file() {
        return Err(format!("Payload extracted, but {} was not found.", target_exe.display()));
    }
    log(&format!("Installed binary: {}", target_exe.display()));
    Ok(target_exe)
}

pub fn copy_uninstaller_to(install_dir: &Path) -> Result<PathBuf, String> {
    let dest = install_dir.join("symling-setup.exe");
    let current = std::env::current_exe()
        .map_err(|e| format!("Failed to resolve current executable: {e}"))?;
    if !current.eq(&dest) {
        std::fs::copy(&current, &dest)
            .map_err(|e| format!("Failed to copy uninstaller to {}: {e}", dest.display()))?;
    }
    Ok(dest)
}

pub fn start_menu_shortcut_path() -> Option<PathBuf> {
    std::env::var("APPDATA")
        .ok()
        .map(|d| PathBuf::from(d).join("Microsoft\\Windows\\Start Menu\\Programs\\Symling.lnk"))
}

pub fn desktop_shortcut_path() -> Option<PathBuf> {
    std::env::var("USERPROFILE")
        .ok()
        .map(|d| PathBuf::from(d).join("Desktop\\Symling.lnk"))
}

pub fn create_shortcut(lnk_path: &Path, target_exe: &Path, work_dir: &Path) -> Result<(), String> {
    if let Some(parent) = lnk_path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create shortcut folder {}: {e}", parent.display()))?;
    }

    let script = "$ws = New-Object -ComObject WScript.Shell; \
        $s = $ws.CreateShortcut($env:SYMLING_LNK_PATH); \
        $s.TargetPath = $env:SYMLING_TARGET_PATH; \
        $s.WorkingDirectory = $env:SYMLING_WORK_DIR; \
        $s.IconLocation = $env:SYMLING_TARGET_PATH + ',0'; \
        $s.Description = 'Symling - Windows AppData & Folder Optimizer'; \
        $s.Save()";

    let status = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command", script])
        .env("SYMLING_LNK_PATH", lnk_path)
        .env("SYMLING_TARGET_PATH", target_exe)
        .env("SYMLING_WORK_DIR", work_dir)
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .map_err(|e| format!("Failed to create shortcut {}: {e}", lnk_path.display()))?;

    if status.success() {
        Ok(())
    } else {
        Err(format!("Shortcut creation failed for {} (exit {:?})", lnk_path.display(), status.code()))
    }
}

pub fn run_uninstall(silent: bool) -> i32 {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        MessageBoxW, IDYES, MB_ICONINFORMATION, MB_ICONQUESTION, MB_OK, MB_YESNO,
    };

    if !silent {
        let msg = to_wide("Uninstall Symling and remove its shortcuts and registry entries?");
        let title = to_wide("Uninstall Symling");
        let resp = unsafe { MessageBoxW(std::ptr::null_mut(), msg.as_ptr(), title.as_ptr(), MB_YESNO | MB_ICONQUESTION) };
        if resp != IDYES {
            return 0;
        }
    }

    let install_dir = read_existing_install_location().map(PathBuf::from);
    if let Some(lnk) = start_menu_shortcut_path() {
        let _ = std::fs::remove_file(lnk);
    }
    if let Some(lnk) = desktop_shortcut_path() {
        let _ = std::fs::remove_file(lnk);
    }
    remove_install_registry();

    if let Some(dir) = install_dir {
        let _ = std::fs::remove_file(dir.join("symling.exe"));
        let setup_in_dir = dir.join("symling-setup.exe");
        let running_from_dir = std::env::current_exe()
            .ok()
            .is_some_and(|cur| cur == setup_in_dir);

        if running_from_dir {
            let cmd = format!(
                "ping -n 2 127.0.0.1 >nul & del /f /q \"{}\" & rmdir \"{}\"",
                setup_in_dir.display(),
                dir.display()
            );
            let _ = Command::new("cmd.exe")
                .args(["/C", &cmd])
                .creation_flags(CREATE_NO_WINDOW)
                .spawn();
        } else {
            let _ = std::fs::remove_file(&setup_in_dir);
            let _ = std::fs::remove_dir(&dir);
        }
    }

    if !silent {
        let msg = to_wide("Symling has been uninstalled.");
        let title = to_wide("Uninstall Symling");
        unsafe { MessageBoxW(std::ptr::null_mut(), msg.as_ptr(), title.as_ptr(), MB_OK | MB_ICONINFORMATION) };
    }
    0
}

#[cfg(test)]
#[path = "ops_tests.rs"]
mod tests;
