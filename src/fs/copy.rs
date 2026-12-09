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

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::File;
    use std::io::Write;
    use tempfile::tempdir;

    #[test]
    fn copy_dir_verified_copies_nested_tree_byte_for_byte() {
        let tmp = tempdir().unwrap();
        let src = tmp.path().join("src_app");
        let dst = tmp.path().join("dst_app");

        fs::create_dir_all(src.join("a").join("b")).unwrap();
        fs::create_dir_all(src.join("empty_sub")).unwrap();

        File::create(src.join("root.bin"))
            .unwrap()
            .write_all(&[1u8; 128])
            .unwrap();
        File::create(src.join("a").join("mid.dat"))
            .unwrap()
            .write_all(&[2u8; 4096])
            .unwrap();
        File::create(src.join("a").join("b").join("leaf.txt"))
            .unwrap()
            .write_all(b"hello symling")
            .unwrap();

        copy_dir_verified(&src, &dst).unwrap();

        assert!(dst.join("empty_sub").is_dir());
        assert_eq!(fs::read(dst.join("root.bin")).unwrap(), vec![1u8; 128]);
        assert_eq!(fs::read(dst.join("a").join("mid.dat")).unwrap(), vec![2u8; 4096]);
        assert_eq!(
            fs::read(dst.join("a").join("b").join("leaf.txt")).unwrap(),
            b"hello symling"
        );
    }

    #[test]
    fn copy_dir_verified_fails_when_dst_exists() {
        let tmp = tempdir().unwrap();
        let src = tmp.path().join("src");
        let dst = tmp.path().join("dst");
        fs::create_dir_all(&src).unwrap();
        fs::create_dir_all(&dst).unwrap();

        let err = copy_dir_verified(&src, &dst).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::AlreadyExists);
    }
}
