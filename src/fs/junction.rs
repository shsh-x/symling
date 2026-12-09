use std::ffi::OsString;
use std::fs;
use std::io;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::ptr;
use windows_sys::Win32::Foundation::{CloseHandle, GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS,
    FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
    MAXIMUM_REPARSE_DATA_BUFFER_SIZE, OPEN_EXISTING,
};
use windows_sys::Win32::System::Ioctl::{
    FSCTL_DELETE_REPARSE_POINT, FSCTL_GET_REPARSE_POINT, FSCTL_SET_REPARSE_POINT,
};
use windows_sys::Win32::System::SystemServices::IO_REPARSE_TAG_MOUNT_POINT;
use windows_sys::Win32::System::IO::DeviceIoControl;

const REPARSE_HEADER_SIZE: usize = 8;
const MOUNT_POINT_HEADER_SIZE: usize = 8;

struct HandleGuard(HANDLE);

impl Drop for HandleGuard {
    fn drop(&mut self) {
        if !self.0.is_null() && self.0 != INVALID_HANDLE_VALUE {
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
}

/// Creates an NTFS Directory Junction at `link_path` pointing to `target_path`
/// via `FSCTL_SET_REPARSE_POINT` (`IO_REPARSE_TAG_MOUNT_POINT`) without admin privileges.
pub fn create_junction(link_path: &Path, target_path: &Path) -> io::Result<()> {
    let (sub_name, print_name) = format_junction_paths(target_path)?;
    let sub_utf16: Vec<u16> = sub_name.encode_utf16().collect();
    let print_utf16: Vec<u16> = print_name.encode_utf16().collect();

    let sub_len_bytes = sub_utf16.len() * 2;
    let print_len_bytes = print_utf16.len() * 2;
    let path_buf_bytes = sub_len_bytes + 2 + print_len_bytes + 2;
    let reparse_data_length = MOUNT_POINT_HEADER_SIZE + path_buf_bytes;
    let total_size = REPARSE_HEADER_SIZE + reparse_data_length;

    if total_size > MAXIMUM_REPARSE_DATA_BUFFER_SIZE as usize {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "junction target path exceeds MAXIMUM_REPARSE_DATA_BUFFER_SIZE",
        ));
    }

    fs::create_dir(link_path)?;
    let result = set_mount_point_reparse_point(link_path, &sub_utf16, &print_utf16, reparse_data_length, total_size);
    if result.is_err() {
        let _ = fs::remove_dir(link_path);
    }
    result
}

/// Reads the target path of an NTFS junction at `link_path`.
/// Returns `Ok(None)` if `link_path` is not a mount-point reparse point.
pub fn read_junction_target(link_path: &Path) -> io::Result<Option<PathBuf>> {
    let meta = fs::symlink_metadata(link_path)?;
    if (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) == 0 {
        return Ok(None);
    }

    let handle = open_reparse_point(link_path, 0)?;
    let mut buf = vec![0u8; MAXIMUM_REPARSE_DATA_BUFFER_SIZE as usize];
    let mut bytes_returned: u32 = 0;

    let ok = unsafe {
        DeviceIoControl(
            handle.0,
            FSCTL_GET_REPARSE_POINT,
            ptr::null(),
            0,
            buf.as_mut_ptr().cast(),
            buf.len() as u32,
            &mut bytes_returned,
            ptr::null_mut(),
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }

    let len = bytes_returned as usize;
    if len < REPARSE_HEADER_SIZE + MOUNT_POINT_HEADER_SIZE {
        return Ok(None);
    }

    let tag = u32::from_le_bytes(buf[0..4].try_into().unwrap());
    if tag != IO_REPARSE_TAG_MOUNT_POINT {
        return Ok(None);
    }

    let sub_offset = u16::from_le_bytes(buf[8..10].try_into().unwrap()) as usize;
    let sub_len = u16::from_le_bytes(buf[10..12].try_into().unwrap()) as usize;
    let print_offset = u16::from_le_bytes(buf[12..14].try_into().unwrap()) as usize;
    let print_len = u16::from_le_bytes(buf[14..16].try_into().unwrap()) as usize;

    let path_base = REPARSE_HEADER_SIZE + MOUNT_POINT_HEADER_SIZE;
    let raw = if print_len > 0 && path_base + print_offset + print_len <= len {
        decode_utf16_bytes(&buf[path_base + print_offset..path_base + print_offset + print_len])
    } else if sub_len > 0 && path_base + sub_offset + sub_len <= len {
        let s = decode_utf16_bytes(&buf[path_base + sub_offset..path_base + sub_offset + sub_len]);
        strip_nt_prefix(&s)
    } else {
        return Ok(None);
    };

    Ok(Some(PathBuf::from(raw)))
}

/// Removes an NTFS junction at `link_path` without touching the target directory or its files.
pub fn remove_junction(link_path: &Path) -> io::Result<()> {
    if read_junction_target(link_path)?.is_none() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "path is not an NTFS junction",
        ));
    }

    {
        let handle = open_reparse_point(link_path, GENERIC_WRITE)?;
        let mut buf = [0u8; REPARSE_HEADER_SIZE];
        buf[0..4].copy_from_slice(&IO_REPARSE_TAG_MOUNT_POINT.to_le_bytes());

        let mut bytes_returned: u32 = 0;
        let ok = unsafe {
            DeviceIoControl(
                handle.0,
                FSCTL_DELETE_REPARSE_POINT,
                buf.as_ptr().cast(),
                buf.len() as u32,
                ptr::null_mut(),
                0,
                &mut bytes_returned,
                ptr::null_mut(),
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
    }

    fs::remove_dir(link_path)
}

fn set_mount_point_reparse_point(
    link_path: &Path,
    sub_utf16: &[u16],
    print_utf16: &[u16],
    reparse_data_length: usize,
    total_size: usize,
) -> io::Result<()> {
    let sub_len_bytes = (sub_utf16.len() * 2) as u16;
    let print_offset_bytes = sub_len_bytes + 2;
    let print_len_bytes = (print_utf16.len() * 2) as u16;

    let mut buf = vec![0u8; total_size];
    buf[0..4].copy_from_slice(&IO_REPARSE_TAG_MOUNT_POINT.to_le_bytes());
    buf[4..6].copy_from_slice(&(reparse_data_length as u16).to_le_bytes());
    // [6..8] Reserved = 0
    // [8..10] SubstituteNameOffset = 0
    buf[10..12].copy_from_slice(&sub_len_bytes.to_le_bytes());
    buf[12..14].copy_from_slice(&print_offset_bytes.to_le_bytes());
    buf[14..16].copy_from_slice(&print_len_bytes.to_le_bytes());

    let mut pos = REPARSE_HEADER_SIZE + MOUNT_POINT_HEADER_SIZE;
    for &unit in sub_utf16 {
        buf[pos..pos + 2].copy_from_slice(&unit.to_le_bytes());
        pos += 2;
    }
    pos += 2; // null terminator
    for &unit in print_utf16 {
        buf[pos..pos + 2].copy_from_slice(&unit.to_le_bytes());
        pos += 2;
    }

    let handle = open_reparse_point(link_path, GENERIC_WRITE)?;
    let mut bytes_returned: u32 = 0;
    let ok = unsafe {
        DeviceIoControl(
            handle.0,
            FSCTL_SET_REPARSE_POINT,
            buf.as_ptr().cast(),
            buf.len() as u32,
            ptr::null_mut(),
            0,
            &mut bytes_returned,
            ptr::null_mut(),
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

fn open_reparse_point(path: &Path, desired_access: u32) -> io::Result<HandleGuard> {
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let handle = unsafe {
        CreateFileW(
            wide.as_ptr(),
            desired_access,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            ptr::null(),
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,
            ptr::null_mut(),
        )
    };
    if handle == INVALID_HANDLE_VALUE || handle.is_null() {
        return Err(io::Error::last_os_error());
    }
    Ok(HandleGuard(handle))
}

fn format_junction_paths(target_path: &Path) -> io::Result<(String, String)> {
    let abs = if target_path.exists() {
        fs::canonicalize(target_path)?
    } else {
        std::path::absolute(target_path)?
    };

    let mut s = abs.to_string_lossy().into_owned();
    if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        s = format!(r"\\{rest}");
    } else if let Some(rest) = s.strip_prefix(r"\\?\") {
        s = rest.to_string();
    }

    // Strip trailing backslash except for drive roots like `C:\`.
    while s.len() > 3 && s.ends_with('\\') {
        s.pop();
    }

    let sub_name = if let Some(unc_rest) = s.strip_prefix(r"\\") {
        format!(r"\??\UNC\{unc_rest}")
    } else {
        format!(r"\??\{s}")
    };

    Ok((sub_name, s))
}

fn decode_utf16_bytes(bytes: &[u8]) -> OsString {
    let units: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&[lo, hi]| u16::from_le_bytes([lo, hi]))
        .collect();
    OsString::from_wide(&units)
}

fn strip_nt_prefix(s: &OsString) -> OsString {
    let lossy = s.to_string_lossy();
    if let Some(rest) = lossy.strip_prefix(r"\??\UNC\") {
        OsString::from(format!(r"\\{rest}"))
    } else if let Some(rest) = lossy.strip_prefix(r"\??\") {
        OsString::from(rest)
    } else {
        s.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::File;
    use std::io::{Read, Write};
    use tempfile::tempdir;

    #[test]
    fn junction_create_read_and_remove_preserves_target() {
        let tmp = tempdir().unwrap();
        let target = tmp.path().join("target_dir");
        let link = tmp.path().join("link_dir");
        fs::create_dir_all(target.join("nested")).unwrap();

        let payload = b"important appdata payload";
        File::create(target.join("nested").join("config.json"))
            .unwrap()
            .write_all(payload)
            .unwrap();

        create_junction(&link, &target).unwrap();

        // Read target back from reparse point.
        let resolved = read_junction_target(&link).unwrap().expect("expected junction target");
        assert_eq!(
            fs::canonicalize(&resolved).unwrap(),
            fs::canonicalize(&target).unwrap()
        );

        // Read file through the junction.
        let mut read_back = Vec::new();
        File::open(link.join("nested").join("config.json"))
            .unwrap()
            .read_to_end(&mut read_back)
            .unwrap();
        assert_eq!(read_back, payload);

        // Remove junction and verify target and its files remain intact.
        remove_junction(&link).unwrap();
        assert!(!link.exists());
        assert!(target.join("nested").join("config.json").exists());
        assert_eq!(
            fs::read(target.join("nested").join("config.json")).unwrap(),
            payload
        );
    }

    #[test]
    fn read_and_remove_on_regular_dir_behave_safely() {
        let tmp = tempdir().unwrap();
        let regular = tmp.path().join("regular");
        fs::create_dir_all(&regular).unwrap();
        File::create(regular.join("keep.txt"))
            .unwrap()
            .write_all(b"keep")
            .unwrap();

        assert_eq!(read_junction_target(&regular).unwrap(), None);
        let err = remove_junction(&regular).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
        assert!(regular.join("keep.txt").exists());
    }
}
