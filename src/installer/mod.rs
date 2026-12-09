#![allow(dead_code)]

use crate::db::Db;
use crate::fs::scan::dir_size_recursive;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::os::windows::fs::MetadataExt;
use std::path::PathBuf;
use std::time::SystemTime;
use windows_sys::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT,
};

pub const SETTING_INSTALL_WATCH_ROOTS: &str = "install_watch_roots";

/// Snapshot of 1st-level subdirectories and their last-modified timestamps
/// captured before launching an installer.
#[derive(Debug, Clone, Default)]
pub struct BaselineSnapshot {
    entries: HashMap<PathBuf, Option<SystemTime>>,
}

/// A 1st-level subdirectory detected as newly created or modified after installation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DetectedFolder {
    pub name: String,
    pub path: PathBuf,
    pub root: PathBuf,
    pub size_bytes: u64,
    pub file_count: u64,
    pub is_reparse_point: bool,
    pub is_whitelisted: bool,
}

/// Returns the default install-watch root directories for Windows:
/// `%APPDATA%`, `%LOCALAPPDATA%`, `%USERPROFILE%\AppData\LocalLow`,
/// `%USERPROFILE%\Documents`, and `%ProgramData%`.
pub fn default_install_watch_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();

    if let Some(appdata) = non_empty_env("APPDATA") {
        roots.push(PathBuf::from(appdata));
    }
    if let Some(local_appdata) = non_empty_env("LOCALAPPDATA") {
        roots.push(PathBuf::from(local_appdata));
    }
    if let Some(user_profile) = non_empty_env("USERPROFILE") {
        let profile = PathBuf::from(user_profile);
        roots.push(profile.join("AppData").join("LocalLow"));
        roots.push(profile.join("Documents"));
    }
    if let Some(program_data) = non_empty_env("ProgramData") {
        roots.push(PathBuf::from(program_data));
    }

    roots
}

/// Loads configured install-watch root paths from SQLite `settings`.
/// Falls back to `default_install_watch_roots()` when unset or empty.
pub fn load_install_watch_roots(db: &Db) -> Vec<PathBuf> {
    let Ok(Some(raw)) = db.get_setting(SETTING_INSTALL_WATCH_ROOTS) else {
        return default_install_watch_roots();
    };

    let parsed: Vec<PathBuf> = raw
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(PathBuf::from)
        .collect();

    if parsed.is_empty() {
        default_install_watch_roots()
    } else {
        parsed
    }
}

/// Persists install-watch root paths to SQLite `settings` as a newline-delimited list.
pub fn save_install_watch_roots(db: &Db, roots: &[PathBuf]) -> rusqlite::Result<()> {
    let serialized = roots
        .iter()
        .map(|p| p.to_string_lossy().trim().to_string())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("\n");

    db.set_setting(SETTING_INSTALL_WATCH_ROOTS, &serialized)
}

/// Captures 1st-level subdirectories under each configured root with their
/// `modified` timestamp so post-install changes can be diffed.
pub fn capture_baseline(roots: &[PathBuf]) -> BaselineSnapshot {
    let mut entries = HashMap::new();

    for root in roots {
        let Ok(read_dir) = fs::read_dir(root) else {
            continue;
        };

        for entry in read_dir.flatten() {
            let path = entry.path();
            let Ok(meta) = fs::symlink_metadata(&path) else {
                continue;
            };
            if (meta.file_attributes() & FILE_ATTRIBUTE_DIRECTORY) == 0 {
                continue;
            }
            entries.insert(path, meta.modified().ok());
        }
    }

    BaselineSnapshot { entries }
}

/// Collects 1st-level subdirectories across `roots` that were newly created
/// or had their `modified` timestamp changed compared to `baseline`.
pub fn collect_new_or_changed(
    roots: &[PathBuf],
    baseline: &BaselineSnapshot,
) -> Vec<DetectedFolder> {
    let mut detected = Vec::new();
    let mut seen = HashSet::new();

    for root in roots {
        let Ok(read_dir) = fs::read_dir(root) else {
            continue;
        };

        for entry in read_dir.flatten() {
            let path = entry.path();
            if !seen.insert(path.clone()) {
                continue;
            }

            let Ok(meta) = fs::symlink_metadata(&path) else {
                continue;
            };
            let attrs = meta.file_attributes();
            if (attrs & FILE_ATTRIBUTE_DIRECTORY) == 0 {
                continue;
            }

            let current_mtime = meta.modified().ok();
            let changed = match baseline.entries.get(&path) {
                None => true,
                Some(prev_mtime) => prev_mtime != &current_mtime,
            };
            if !changed {
                continue;
            }

            let name = entry.file_name().to_string_lossy().into_owned();
            let is_reparse_point = (attrs & FILE_ATTRIBUTE_REPARSE_POINT) != 0;
            let (size_bytes, file_count) = if is_reparse_point {
                (0, 0)
            } else {
                dir_size_recursive(&path)
            };

            detected.push(DetectedFolder {
                name,
                path,
                root: root.clone(),
                size_bytes,
                file_count,
                is_reparse_point,
                is_whitelisted: false,
            });
        }
    }

    detected.sort_by(|a, b| b.size_bytes.cmp(&a.size_bytes).then_with(|| a.name.cmp(&b.name)));
    detected
}

/// Populates `is_whitelisted` on detected folders using the database whitelist.
pub fn apply_whitelist_status(db: &Db, folders: &mut [DetectedFolder]) {
    for folder in folders {
        folder.is_whitelisted = db
            .is_whitelisted(&folder.path.to_string_lossy())
            .unwrap_or(false);
    }
}

fn non_empty_env(key: &str) -> Option<String> {
    std::env::var(key)
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

pub mod runner;

#[allow(unused_imports)]
pub use runner::{launch_installer, InstallSession};

#[cfg(test)]
mod tests;
