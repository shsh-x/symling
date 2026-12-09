use std::fs;
use std::io;
use std::os::windows::fs::MetadataExt;
use std::path::Path;
use windows_sys::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT,
};

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
struct DirStats {
    file_count: u64,
    total_bytes: u64,
}

/// Recursively copies `src` to `dst`, then independently walks both trees
/// to verify that file count and total byte size match exactly.
pub fn copy_dir_verified(src: &Path, dst: &Path) -> io::Result<()> {
    let src_meta = fs::symlink_metadata(src)?;
    let src_attrs = src_meta.file_attributes();
    if (src_attrs & FILE_ATTRIBUTE_DIRECTORY) == 0 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "source path is not a directory",
        ));
    }
    if (src_attrs & FILE_ATTRIBUTE_REPARSE_POINT) != 0 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "source path is a reparse point",
        ));
    }
    if dst.exists() {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "destination directory already exists",
        ));
    }

    copy_recursive(src, dst)?;

    let expected = count_dir_stats(src)?;
    let actual = count_dir_stats(dst)?;
    if expected != actual {
        return Err(io::Error::other(format!(
            "copy verification mismatch: expected {} files ({} bytes), got {} files ({} bytes)",
            expected.file_count, expected.total_bytes, actual.file_count, actual.total_bytes
        )));
    }

    Ok(())
}

fn copy_recursive(src: &Path, dst: &Path) -> io::Result<()> {
    fs::create_dir_all(dst)?;

    for entry_res in fs::read_dir(src)? {
        let entry = entry_res?;
        let src_path = entry.path();
        let meta = fs::symlink_metadata(&src_path)?;
        let attrs = meta.file_attributes();

        // Never follow nested reparse points during directory copy.
        if (attrs & FILE_ATTRIBUTE_REPARSE_POINT) != 0 {
            continue;
        }

        let dst_path = dst.join(entry.file_name());
        if (attrs & FILE_ATTRIBUTE_DIRECTORY) != 0 {
            copy_recursive(&src_path, &dst_path)?;
        } else {
            fs::copy(&src_path, &dst_path)?;
        }
    }

    Ok(())
}

fn count_dir_stats(root: &Path) -> io::Result<DirStats> {
    let mut stats = DirStats::default();
    let mut stack = vec![root.to_path_buf()];

    while let Some(dir) = stack.pop() {
        for entry_res in fs::read_dir(&dir)? {
            let entry = entry_res?;
            let path = entry.path();
            let meta = fs::symlink_metadata(&path)?;
            let attrs = meta.file_attributes();

            if (attrs & FILE_ATTRIBUTE_REPARSE_POINT) != 0 {
                continue;
            }

            if (attrs & FILE_ATTRIBUTE_DIRECTORY) != 0 {
                stack.push(path);
            } else {
                stats.file_count = stats.file_count.saturating_add(1);
                stats.total_bytes = stats.total_bytes.saturating_add(meta.len());
            }
        }
    }

    Ok(stats)
}
