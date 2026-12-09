use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::ptr;
use windows_sys::Win32::Foundation::{CloseHandle, ERROR_MORE_DATA, ERROR_SUCCESS, WIN32_ERROR};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT,
};
use windows_sys::Win32::System::RestartManager::{
    RmEndSession, RmGetList, RmRegisterResources, RmStartSession, CCH_RM_SESSION_KEY,
    RM_PROCESS_INFO,
};
use windows_sys::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
};

struct RmSessionGuard(u32);

impl Drop for RmSessionGuard {
    fn drop(&mut self) {
        unsafe {
            RmEndSession(self.0);
        }
    }
}

/// Checks which processes currently hold open file handles inside `path`
/// using Windows Restart Manager (`RmStartSession` / `RmRegisterResources` / `RmGetList`).
pub fn check_locks(path: &Path) -> io::Result<Vec<String>> {
    let files = collect_files(path)?;
    if files.is_empty() {
        return Ok(Vec::new());
    }

    let mut session_handle: u32 = 0;
    let mut session_key = [0u16; (CCH_RM_SESSION_KEY as usize) + 1];

    let err = unsafe { RmStartSession(&mut session_handle, 0, session_key.as_mut_ptr()) };
    if err != ERROR_SUCCESS {
        return Err(win32_err(err));
    }
    let _guard = RmSessionGuard(session_handle);

    // Register files in chunks to avoid oversized pointer arrays.
    for chunk in files.chunks(512) {
        let wide_paths: Vec<Vec<u16>> = chunk
            .iter()
            .map(|p| p.as_os_str().encode_wide().chain(Some(0)).collect())
            .collect();
        let ptrs: Vec<*const u16> = wide_paths.iter().map(|w| w.as_ptr()).collect();

        let err = unsafe {
            RmRegisterResources(
                session_handle,
                ptrs.len() as u32,
                ptrs.as_ptr(),
                0,
                ptr::null(),
                0,
                ptr::null(),
            )
        };
        if err != ERROR_SUCCESS {
            return Err(win32_err(err));
        }
    }

    let mut needed: u32 = 0;
    let mut count: u32 = 0;
    let mut reboot_reasons: u32 = 0;

    let err = unsafe {
        RmGetList(
            session_handle,
            &mut needed,
            &mut count,
            ptr::null_mut(),
            &mut reboot_reasons,
        )
    };

    if err == ERROR_SUCCESS && needed == 0 {
        return Ok(Vec::new());
    }
    if err != ERROR_MORE_DATA && err != ERROR_SUCCESS {
        return Err(win32_err(err));
    }
    if needed == 0 {
        return Ok(Vec::new());
    }

    let mut process_info: Vec<RM_PROCESS_INFO> = vec![unsafe { std::mem::zeroed() }; needed as usize];
    count = needed;

    let err = unsafe {
        RmGetList(
            session_handle,
            &mut needed,
            &mut count,
            process_info.as_mut_ptr(),
            &mut reboot_reasons,
        )
    };
    if err != ERROR_SUCCESS {
        return Err(win32_err(err));
    }

    let mut names = BTreeSet::new();
    for info in process_info.iter().take(count as usize) {
        let name = process_exe_name(info.Process.dwProcessId)
            .or_else(|| utf16_z_to_string(&info.strAppName))
            .unwrap_or_else(|| format!("pid:{}", info.Process.dwProcessId));
        names.insert(name);
    }

    Ok(names.into_iter().collect())
}

fn collect_files(root: &Path) -> io::Result<Vec<PathBuf>> {
    let meta = fs::symlink_metadata(root)?;
    let attrs = meta.file_attributes();

    if (attrs & FILE_ATTRIBUTE_REPARSE_POINT) != 0 {
        return Ok(Vec::new());
    }
    if (attrs & FILE_ATTRIBUTE_DIRECTORY) == 0 {
        return Ok(vec![root.to_path_buf()]);
    }

    let mut files = Vec::new();
    let mut stack = vec![root.to_path_buf()];

    while let Some(dir) = stack.pop() {
        let rd = match fs::read_dir(&dir) {
            Ok(r) => r,
            Err(_) => continue,
        };
        for entry_res in rd {
            let entry = match entry_res {
                Ok(e) => e,
                Err(_) => continue,
            };
            let path = entry.path();
            let meta = match fs::symlink_metadata(&path) {
                Ok(m) => m,
                Err(_) => continue,
            };
            let attrs = meta.file_attributes();
            if (attrs & FILE_ATTRIBUTE_REPARSE_POINT) != 0 {
                continue;
            }
            if (attrs & FILE_ATTRIBUTE_DIRECTORY) != 0 {
                stack.push(path);
            } else {
                files.push(path);
            }
        }
    }

    Ok(files)
}

fn process_exe_name(pid: u32) -> Option<String> {
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if handle.is_null() {
        return None;
    }

    let mut buf = [0u16; 1024];
    let mut len = buf.len() as u32;
    let ok = unsafe { QueryFullProcessImageNameW(handle, 0, buf.as_mut_ptr(), &mut len) };
    unsafe {
        CloseHandle(handle);
    }

    if ok == 0 || len == 0 {
        return None;
    }

    let full = String::from_utf16_lossy(&buf[..len as usize]);
    Path::new(&full)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
}

fn utf16_z_to_string(slice: &[u16]) -> Option<String> {
    let end = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
    if end == 0 {
        None
    } else {
        Some(String::from_utf16_lossy(&slice[..end]))
    }
}

fn win32_err(code: WIN32_ERROR) -> io::Error {
    io::Error::from_raw_os_error(code as i32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::OpenOptions;
    use std::io::Write;
    use std::os::windows::fs::OpenOptionsExt;
    use tempfile::tempdir;

    #[test]
    fn check_locks_empty_dir_returns_empty() {
        let tmp = tempdir().unwrap();
        let locks = check_locks(tmp.path()).unwrap();
        assert!(locks.is_empty());
    }

    #[test]
    fn check_locks_unlocked_file_returns_empty() {
        let tmp = tempdir().unwrap();
        let file_path = tmp.path().join("unlocked.txt");
        fs::write(&file_path, b"hello").unwrap();

        let locks = check_locks(tmp.path()).unwrap();
        assert!(locks.is_empty());
    }

    #[test]
    fn check_locks_detects_exclusively_locked_file() {
        let tmp = tempdir().unwrap();
        let file_path = tmp.path().join("locked.dat");

        // Hold an exclusive handle (share_mode = 0) in the current test process.
        let mut f = OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .share_mode(0)
            .open(&file_path)
            .unwrap();
        f.write_all(b"locked").unwrap();

        let locks = check_locks(tmp.path()).unwrap();
        assert!(
            !locks.is_empty(),
            "expected at least one locking process for exclusively opened file"
        );
    }
}
