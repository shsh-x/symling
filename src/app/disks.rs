use crate::db::Db;
use crate::fs;
use crate::{AppWindow, DriveSourceDot};
use slint::{Color, Model, ModelRc, VecModel};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::os::windows::fs::MetadataExt;
use std::path::Path;
use std::rc::Rc;
use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;

/// Returns a deterministic Fluent-friendly color dot for a Windows drive letter (`C:`, `D:`, etc.).
pub(crate) fn drive_color_for_letter(letter: &str) -> Color {
    const PALETTE: &[(u8, u8, u8)] = &[
        (0x00, 0x78, 0xD4), // C: Fluent Blue
        (0x10, 0x7C, 0x10), // D: Fluent Green
        (0x87, 0x64, 0xB8), // E: Fluent Purple
        (0xCA, 0x50, 0x10), // F: Fluent Orange
        (0x00, 0xB7, 0xC3), // G: Fluent Teal
        (0xE3, 0x00, 0x8C), // H: Fluent Magenta
        (0xFF, 0xB9, 0x00), // I: Fluent Gold
        (0xD1, 0x34, 0x38), // J: Fluent Red
    ];
    let ch = letter
        .trim()
        .chars()
        .next()
        .map(|c| c.to_ascii_uppercase())
        .unwrap_or('C');
    let idx = if ('C'..='Z').contains(&ch) {
        (ch as usize - 'C' as usize) % PALETTE.len()
    } else {
        (ch as usize) % PALETTE.len()
    };
    let (r, g, b) = PALETTE[idx];
    Color::from_rgb_u8(r, g, b)
}

fn extract_drive_letter(path: &str) -> Option<String> {
    let trimmed = path.trim();
    let bytes = trimmed.as_bytes();
    if bytes.len() >= 2 && bytes[1] == b':' && bytes[0].is_ascii_alphabetic() {
        Some(format!("{}:", (bytes[0] as char).to_ascii_uppercase()))
    } else {
        None
    }
}

/// Counts active linked folders across `watch_roots` and `custom_redirects` and
/// updates each `DiskInfo` card's `source_dots` with per-source-drive counts.
pub(crate) fn refresh_disks_summary(ui: &AppWindow, db: &Db) {
    let mut counts: HashMap<String, BTreeMap<String, usize>> = HashMap::new();
    let mut seen_srcs: HashSet<String> = HashSet::new();

    if let Ok(roots) = db.list_watch_roots() {
        for root in roots {
            let Ok(entries) = std::fs::read_dir(&root.path) else {
                continue;
            };
            for entry in entries.flatten() {
                let p = entry.path();
                let Ok(meta) = std::fs::symlink_metadata(&p) else {
                    continue;
                };
                if (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) == 0 {
                    continue;
                }
                let src_str = p.to_string_lossy().into_owned();
                let key = src_str.trim_end_matches(['\\', '/']).to_ascii_lowercase();
                if !seen_srcs.insert(key) {
                    continue;
                }
                if let Ok(Some(target)) = fs::read_junction_target(&p) {
                    if let (Some(src_drv), Some(dst_drv)) = (
                        extract_drive_letter(&src_str),
                        extract_drive_letter(&target.to_string_lossy()),
                    ) {
                        *counts
                            .entry(dst_drv)
                            .or_default()
                            .entry(src_drv)
                            .or_insert(0) += 1;
                    }
                }
            }
        }
    }

    if let Ok(redirects) = db.list_custom_redirects() {
        for cr in redirects {
            let key = cr
                .src_path
                .trim_end_matches(['\\', '/'])
                .to_ascii_lowercase();
            if !seen_srcs.insert(key) {
                continue;
            }
            let p = Path::new(&cr.src_path);
            if let Ok(Some(target)) = fs::read_junction_target(p) {
                if let (Some(src_drv), Some(dst_drv)) = (
                    extract_drive_letter(&cr.src_path),
                    extract_drive_letter(&target.to_string_lossy()),
                ) {
                    *counts
                        .entry(dst_drv)
                        .or_default()
                        .entry(src_drv)
                        .or_insert(0) += 1;
                }
            }
        }
    }

    let model = ui.get_disks();
    let mut updated = Vec::with_capacity(model.row_count());
    for i in 0..model.row_count() {
        if let Some(mut d) = model.row_data(i) {
            let dst_key = d.letter.as_str().trim_end_matches('\\').to_ascii_uppercase();
            d.drive_color = drive_color_for_letter(&dst_key);
            let dots: Vec<DriveSourceDot> = counts
                .get(&dst_key)
                .map(|src_map| {
                    src_map
                        .iter()
                        .map(|(src_drv, &count)| {
                            let noun = if count == 1 { "folder" } else { "folders" };
                            DriveSourceDot {
                                label: format!("{count} from {src_drv}").into(),
                                color: drive_color_for_letter(src_drv),
                                tooltip: format!("{count} {noun} moved from {src_drv}").into(),
                            }
                        })
                        .collect()
                })
                .unwrap_or_default();
            d.source_dots = ModelRc::from(Rc::new(VecModel::from(dots)));
            updated.push(d);
        }
    }
    ui.set_disks(ModelRc::from(Rc::new(VecModel::from(updated))));
}
