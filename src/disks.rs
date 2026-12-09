use windows_sys::Win32::Storage::FileSystem::{
    GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW,
};

const DRIVE_REMOVABLE: u32 = 2;
const DRIVE_FIXED: u32 = 3;
const DRIVE_REMOTE: u32 = 4;
const DRIVE_CDROM: u32 = 5;
const DRIVE_RAMDISK: u32 = 6;

pub struct DiskEntry {
    pub letter: String,
    pub name: String,
    pub drive_type: String,
    pub filesystem: String,
    pub used_text: String,
    pub total_text: String,
    pub free_text: String,
    pub usage_ratio: f32,
    pub usage_percent: String,
    pub has_space: bool,
}

fn format_bytes(bytes: u64) -> String {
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

fn utf16_buf_to_string(buf: &[u16]) -> String {
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..len])
}

pub fn list_disks() -> Vec<DiskEntry> {
    let mut result = Vec::new();
    let mask = unsafe { GetLogicalDrives() };

    for i in 0..26u32 {
        if (mask & (1 << i)) == 0 {
            continue;
        }

        let letter_char = (b'A' + i as u8) as char;
        let root_str = format!("{letter_char}:\\\0");
        let root_w: Vec<u16> = root_str.encode_utf16().collect();

        let dtype = unsafe { GetDriveTypeW(root_w.as_ptr()) };
        if dtype <= 1 {
            continue;
        }

        let (drive_type, default_name) = match dtype {
            DRIVE_FIXED => ("Fixed", "Local Disk"),
            DRIVE_REMOVABLE => ("Removable", "Removable Disk"),
            DRIVE_REMOTE => ("Network", "Network Drive"),
            DRIVE_CDROM => ("Optical", "CD/DVD Drive"),
            DRIVE_RAMDISK => ("RAM Disk", "RAM Disk"),
            _ => ("Drive", "Drive"),
        };

        let mut vol_name_buf = [0u16; 261];
        let mut fs_name_buf = [0u16; 64];
        let vol_ok = unsafe {
            GetVolumeInformationW(
                root_w.as_ptr(),
                vol_name_buf.as_mut_ptr(),
                vol_name_buf.len() as u32,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                fs_name_buf.as_mut_ptr(),
                fs_name_buf.len() as u32,
            )
        };

        let (name, filesystem) = if vol_ok != 0 {
            let v = utf16_buf_to_string(&vol_name_buf);
            let fs = utf16_buf_to_string(&fs_name_buf);
            (
                if v.is_empty() {
                    default_name.to_string()
                } else {
                    v
                },
                fs,
            )
        } else {
            (default_name.to_string(), String::new())
        };

        let mut free_avail: u64 = 0;
        let mut total_bytes: u64 = 0;
        let mut total_free: u64 = 0;
        let space_ok = unsafe {
            GetDiskFreeSpaceExW(
                root_w.as_ptr(),
                &mut free_avail,
                &mut total_bytes,
                &mut total_free,
            )
        };

        let (used_text, total_text, free_text, usage_ratio, usage_percent, has_space) =
            if space_ok != 0 && total_bytes > 0 {
                let used = total_bytes.saturating_sub(total_free);
                let ratio = (used as f64 / total_bytes as f64).clamp(0.0, 1.0) as f32;
                let pct = format!("{}%", (ratio * 100.0).round() as u32);
                (
                    format_bytes(used),
                    format_bytes(total_bytes),
                    format!("{} free", format_bytes(total_free)),
                    ratio,
                    pct,
                    true,
                )
            } else {
                (
                    String::new(),
                    String::new(),
                    "No media".to_string(),
                    0.0,
                    String::new(),
                    false,
                )
            };

        result.push(DiskEntry {
            letter: format!("{letter_char}:"),
            name,
            drive_type: drive_type.to_string(),
            filesystem,
            used_text,
            total_text,
            free_text,
            usage_ratio,
            usage_percent,
            has_space,
        });
    }

    result
}
