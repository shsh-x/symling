use std::ffi::OsString;
use std::fs;
use std::io;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::ptr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex};
use windows_sys::Win32::Foundation::{HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::{
    FindClose, FindExInfoBasic, FindExSearchNameMatch, FindFirstFileExW, FindNextFileW,
    FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_REPARSE_POINT,
    FILE_ATTRIBUTE_SYSTEM, FIND_FIRST_EX_LARGE_FETCH, WIN32_FIND_DATAW,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirEntryInfo {
    pub name: String,
    pub path: PathBuf,
    pub size_bytes: u64,
    pub file_count: u64,
    pub is_reparse_point: bool,
    pub target_path: Option<PathBuf>,
}

struct FindHandleGuard(HANDLE);

impl Drop for FindHandleGuard {
    fn drop(&mut self) {
        if self.0 != INVALID_HANDLE_VALUE {
            unsafe {
                FindClose(self.0);
            }
        }
    }
}

/// Scans 1st-level subdirectories of `root`, computing recursive size and file count
/// for normal directories using work-stealing `FindFirstFileExW` workers.
pub fn scan_dir(root: &Path) -> io::Result<Vec<DirEntryInfo>> {
    let mut entries = Vec::new();
    let mut initial_dirs = Vec::new();

    for entry_res in fs::read_dir(root)? {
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
        if (attrs & FILE_ATTRIBUTE_DIRECTORY) == 0 {
            continue;
        }
        // Skip Windows legacy OS compatibility junctions (e.g. Application Data, History).
        const OS_COMPAT_JUNCTION_MASK: u32 =
            FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM | FILE_ATTRIBUTE_REPARSE_POINT;
        if (attrs & OS_COMPAT_JUNCTION_MASK) == OS_COMPAT_JUNCTION_MASK {
            continue;
        }

        let name = entry.file_name().to_string_lossy().into_owned();
        let is_reparse_point = (attrs & FILE_ATTRIBUTE_REPARSE_POINT) != 0;
        let target_path = if is_reparse_point {
            fs::read_link(&path).ok()
        } else {
            initial_dirs.push((entries.len(), path.clone()));
            None
        };

        entries.push(DirEntryInfo {
            name,
            path,
            size_bytes: 0,
            file_count: 0,
            is_reparse_point,
            target_path,
        });
    }

    if !initial_dirs.is_empty() {
        let worker_count = std::thread::available_parallelism()
            .map(|n| n.get().clamp(2, 6))
            .unwrap_or(4);
        let active_dirs = AtomicUsize::new(initial_dirs.len());
        let shared = Mutex::new(initial_dirs);
        let cvar = Condvar::new();
        let entry_count = entries.len();
        let merged_totals = Mutex::new(vec![(0u64, 0u64); entry_count]);

        std::thread::scope(|s| {
            for _ in 0..worker_count {
                s.spawn(|| {
                    let mut local_stack: Vec<(usize, PathBuf)> = Vec::new();
                    let mut local_totals = vec![(0u64, 0u64); entry_count];
                    let mut subdirs = Vec::new();
                    let mut data: WIN32_FIND_DATAW = unsafe { std::mem::zeroed() };

                    loop {
                        let (entry_idx, current) = match local_stack.pop() {
                            Some(item) => item,
                            None => {
                                let mut queue = shared.lock().unwrap();
                                while queue.is_empty() {
                                    if active_dirs.load(Ordering::Acquire) == 0 {
                                        break;
                                    }
                                    queue = cvar.wait(queue).unwrap();
                                }
                                match queue.pop() {
                                    Some(item) => item,
                                    None => break,
                                }
                            }
                        };

                        subdirs.clear();
                        let (sz, cnt) = scan_single_dir(&current, &mut data, &mut subdirs);
                        local_totals[entry_idx].0 = local_totals[entry_idx].0.saturating_add(sz);
                        local_totals[entry_idx].1 = local_totals[entry_idx].1.saturating_add(cnt);

                        if !subdirs.is_empty() {
                            active_dirs.fetch_add(subdirs.len(), Ordering::AcqRel);
                            // Keep one subdir locally and share the rest if the global queue is low.
                            if local_stack.is_empty() {
                                if let Some(first) = subdirs.pop() {
                                    local_stack.push((entry_idx, first));
                                }
                            }
                            if !subdirs.is_empty() {
                                if let Ok(mut queue) = shared.try_lock() {
                                    if queue.len() < worker_count * 2 {
                                        for d in subdirs.drain(..) {
                                            queue.push((entry_idx, d));
                                        }
                                        cvar.notify_all();
                                    }
                                }
                                for d in subdirs.drain(..) {
                                    local_stack.push((entry_idx, d));
                                }
                            }
                        }

                        if active_dirs.fetch_sub(1, Ordering::AcqRel) == 1 {
                            let _guard = shared.lock().unwrap();
                            cvar.notify_all();
                        }
                    }

                    let mut out = merged_totals.lock().unwrap();
                    for (i, (sz, cnt)) in local_totals.into_iter().enumerate() {
                        out[i].0 = out[i].0.saturating_add(sz);
                        out[i].1 = out[i].1.saturating_add(cnt);
                    }
                });
            }
        });

        let totals = merged_totals.into_inner().unwrap();
        for (i, (sz, cnt)) in totals.into_iter().enumerate() {
            entries[i].size_bytes = sz;
            entries[i].file_count = cnt;
        }
    }

    entries.sort_by(|a, b| b.size_bytes.cmp(&a.size_bytes).then_with(|| a.name.cmp(&b.name)));
    Ok(entries)
}

/// Computes `(total_bytes, total_files)` recursively using `FindFirstFileExW`
/// (`FindExInfoBasic` + `FIND_FIRST_EX_LARGE_FETCH`) to avoid per-file `CreateFileW` syscalls.
pub fn dir_size_recursive(dir: &Path) -> (u64, u64) {
    let mut total_size: u64 = 0;
    let mut total_files: u64 = 0;
    let mut stack = vec![dir.to_path_buf()];
    let mut subdirs = Vec::new();
    let mut data: WIN32_FIND_DATAW = unsafe { std::mem::zeroed() };

    while let Some(current) = stack.pop() {
        subdirs.clear();
        let (sz, cnt) = scan_single_dir(&current, &mut data, &mut subdirs);
        total_size = total_size.saturating_add(sz);
        total_files = total_files.saturating_add(cnt);
        stack.append(&mut subdirs);
    }

    (total_size, total_files)
}

fn scan_single_dir(
    current: &Path,
    data: &mut WIN32_FIND_DATAW,
    subdirs: &mut Vec<PathBuf>,
) -> (u64, u64) {
    let pattern = build_search_pattern(current);
    let handle = unsafe {
        FindFirstFileExW(
            pattern.as_ptr(),
            FindExInfoBasic,
            (data as *mut WIN32_FIND_DATAW).cast(),
            FindExSearchNameMatch,
            ptr::null(),
            FIND_FIRST_EX_LARGE_FETCH,
        )
    };
    if handle == INVALID_HANDLE_VALUE {
        return (0, 0);
    }
    let _guard = FindHandleGuard(handle);

    let mut total_size: u64 = 0;
    let mut total_files: u64 = 0;

    loop {
        if !is_dot_or_dotdot(&data.cFileName) {
            let attrs = data.dwFileAttributes;
            // Never traverse into nested reparse points (junctions/symlinks).
            if (attrs & FILE_ATTRIBUTE_REPARSE_POINT) == 0 {
                if (attrs & FILE_ATTRIBUTE_DIRECTORY) != 0 {
                    let len = data
                        .cFileName
                        .iter()
                        .position(|&c| c == 0)
                        .unwrap_or(data.cFileName.len());
                    let name = OsString::from_wide(&data.cFileName[..len]);
                    subdirs.push(current.join(name));
                } else {
                    let size = ((data.nFileSizeHigh as u64) << 32) | (data.nFileSizeLow as u64);
                    total_size = total_size.saturating_add(size);
                    total_files = total_files.saturating_add(1);
                }
            }
        }

        let ok = unsafe { FindNextFileW(handle, data) };
        if ok == 0 {
            break;
        }
    }

    (total_size, total_files)
}

fn build_search_pattern(dir: &Path) -> Vec<u16> {
    let mut wide: Vec<u16> = Vec::with_capacity(dir.as_os_str().len() + 8);
    let raw: Vec<u16> = dir.as_os_str().encode_wide().collect();

    // Prepend `\\?\` for drive-letter paths so deep trees (>260 chars) are enumerated cleanly.
    let is_drive_abs = raw.len() >= 3
        && raw[1] == b':' as u16
        && (raw[2] == b'\\' as u16 || raw[2] == b'/' as u16);
    if is_drive_abs {
        wide.extend_from_slice(&[b'\\' as u16, b'\\' as u16, b'?' as u16, b'\\' as u16]);
    }
    wide.extend_from_slice(&raw);
    if !wide.ends_with(&[b'\\' as u16]) && !wide.ends_with(&[b'/' as u16]) {
        wide.push(b'\\' as u16);
    }
    wide.push(b'*' as u16);
    wide.push(0);
    wide
}

fn is_dot_or_dotdot(name: &[u16]) -> bool {
    name[0] == b'.' as u16 && (name[1] == 0 || (name[1] == b'.' as u16 && name[2] == 0))
}
