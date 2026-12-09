use std::fs;
use std::io;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT,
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

/// Scans 1st-level subdirectories of `root`, computing recursive size and file count
/// for normal directories and detecting NTFS junctions / symlinks via reparse point attributes.
pub fn scan_dir(root: &Path) -> io::Result<Vec<DirEntryInfo>> {
    let mut entries = Vec::new();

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

        let name = entry.file_name().to_string_lossy().into_owned();
        let is_reparse_point = (attrs & FILE_ATTRIBUTE_REPARSE_POINT) != 0;

        let (size_bytes, file_count, target_path) = if is_reparse_point {
            let target = fs::read_link(&path).ok();
            (0, 0, target)
        } else {
            let (sz, cnt) = dir_size_recursive(&path);
            (sz, cnt, None)
        };

        entries.push(DirEntryInfo {
            name,
            path,
            size_bytes,
            file_count,
            is_reparse_point,
            target_path,
        });
    }

    entries.sort_by(|a, b| b.size_bytes.cmp(&a.size_bytes).then_with(|| a.name.cmp(&b.name)));
    Ok(entries)
}

fn dir_size_recursive(dir: &Path) -> (u64, u64) {
    let mut total_size: u64 = 0;
    let mut total_files: u64 = 0;
    let mut stack = vec![dir.to_path_buf()];

    while let Some(current) = stack.pop() {
        let read_dir = match fs::read_dir(&current) {
            Ok(rd) => rd,
            Err(_) => continue,
        };

        for entry_res in read_dir {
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
            // Never traverse into nested reparse points (junctions/symlinks).
            if (attrs & FILE_ATTRIBUTE_REPARSE_POINT) != 0 {
                continue;
            }

            if (attrs & FILE_ATTRIBUTE_DIRECTORY) != 0 {
                stack.push(path);
            } else {
                total_size = total_size.saturating_add(meta.len());
                total_files = total_files.saturating_add(1);
            }
        }
    }

    (total_size, total_files)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::File;
    use std::io::Write;
    use tempfile::tempdir;

    #[test]
    fn scan_dir_counts_sizes_and_files_only_for_subdirs() {
        let tmp = tempdir().unwrap();
        let root = tmp.path();

        // Top-level file should be ignored by 1st-level folder scan.
        File::create(root.join("top_file.txt"))
            .unwrap()
            .write_all(b"ignored")
            .unwrap();

        // Empty subdir.
        fs::create_dir(root.join("EmptyDir")).unwrap();

        // Subdir with nested files.
        let app_a = root.join("AppA");
        fs::create_dir_all(app_a.join("cache")).unwrap();
        File::create(app_a.join("data.bin"))
            .unwrap()
            .write_all(&[1u8; 100])
            .unwrap();
        File::create(app_a.join("cache").join("c.bin"))
            .unwrap()
            .write_all(&[2u8; 250])
            .unwrap();

        let res = scan_dir(root).unwrap();
        assert_eq!(res.len(), 2);

        assert_eq!(res[0].name, "AppA");
        assert_eq!(res[0].size_bytes, 350);
        assert_eq!(res[0].file_count, 2);
        assert!(!res[0].is_reparse_point);
        assert_eq!(res[0].target_path, None);

        assert_eq!(res[1].name, "EmptyDir");
        assert_eq!(res[1].size_bytes, 0);
        assert_eq!(res[1].file_count, 0);
        assert!(!res[1].is_reparse_point);
        assert_eq!(res[1].target_path, None);
    }

    #[test]
    fn scan_dir_detects_junction_reparse_point() {
        let tmp = tempdir().unwrap();
        let root = tmp.path().join("root");
        let target = tmp.path().join("target");
        fs::create_dir_all(&root).unwrap();
        fs::create_dir_all(&target).unwrap();

        File::create(target.join("payload.dat"))
            .unwrap()
            .write_all(&[9u8; 512])
            .unwrap();

        let link = root.join("LinkedApp");
        let status = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&link)
            .arg(&target)
            .output()
            .unwrap();
        assert!(
            status.status.success(),
            "mklink /J failed: {}",
            String::from_utf8_lossy(&status.stderr)
        );

        let res = scan_dir(&root).unwrap();
        assert_eq!(res.len(), 1);
        assert_eq!(res[0].name, "LinkedApp");
        assert!(res[0].is_reparse_point);
        assert_eq!(res[0].size_bytes, 0);
        assert_eq!(res[0].file_count, 0);
        assert!(res[0].target_path.is_some());
    }
}
