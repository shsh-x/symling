mod export;
mod json;
mod restore;

use std::collections::{BTreeMap, HashSet};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupSelection {
    pub settings: bool,
    pub watchers: bool,
    pub sort_rules: bool,
    pub whitelist: bool,
    pub history: bool,
    pub custom_links: bool,
}

impl Default for BackupSelection {
    fn default() -> Self {
        Self {
            settings: true,
            watchers: true,
            sort_rules: true,
            whitelist: true,
            history: true,
            custom_links: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupWatchRoot {
    pub path: String,
    pub enabled: bool,
    pub mode: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupRuleAssignment {
    pub root_path: String,
    pub enabled: bool,
    pub priority: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupSortRule {
    pub name: String,
    pub match_kind: i64,
    pub pattern: String,
    pub target_dir: String,
    pub action_kind: i64,
    pub assignments: Vec<BackupRuleAssignment>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupWhitelist {
    pub path: String,
    pub recursive: bool,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupCustomLink {
    pub src_path: String,
    pub dst_path: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupTx {
    pub ts: i64,
    pub kind: i64,
    pub status: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupUiHistory {
    pub ts: i64,
    pub action_kind: i64,
    pub summary: String,
    pub target_path: String,
    pub meta: String,
    pub reverted: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BackupHistory {
    pub txs: Vec<BackupTx>,
    pub ui_history: Vec<BackupUiHistory>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupData {
    pub version: u32,
    pub exported_at: i64,
    pub settings: Option<Vec<(String, String)>>,
    pub watchers: Option<Vec<BackupWatchRoot>>,
    pub sort_rules: Option<Vec<BackupSortRule>>,
    pub whitelist: Option<Vec<BackupWhitelist>>,
    pub history: Option<BackupHistory>,
    pub custom_links: Option<Vec<BackupCustomLink>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupPathEntry {
    pub id: usize,
    pub category: String,
    pub label: String,
    pub original_path: String,
    pub source_drive: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DriveValidation {
    pub source_drive: String,
    pub target_drive: String,
    pub drive_exists: bool,
    pub item_count: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RestoreSummary {
    pub settings_restored: usize,
    pub watchers_restored: usize,
    pub sort_rules_restored: usize,
    pub whitelist_restored: usize,
    pub history_restored: usize,
    pub custom_links_restored: usize,
}

pub fn extract_drive_letter(path: &str) -> Option<String> {
    let bytes = path.trim().as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        Some(format!("{}:", (bytes[0] as char).to_ascii_uppercase()))
    } else {
        None
    }
}

pub fn remap_drive_prefix(path: &str, from_drive: &str, to_drive: &str) -> String {
    let trimmed = path.trim();
    if let Some(drv) = extract_drive_letter(trimmed) {
        if drv.eq_ignore_ascii_case(from_drive) && !to_drive.trim().is_empty() {
            let norm_to =
                extract_drive_letter(to_drive).unwrap_or_else(|| to_drive.trim().to_string());
            return format!("{norm_to}{}", &trimmed[2..]);
        }
    }
    trimmed.to_string()
}

pub fn validate_backup_against_drives(
    entries: &[BackupPathEntry],
    available_drives: &[String],
) -> Vec<DriveValidation> {
    let avail_set: HashSet<String> = available_drives
        .iter()
        .filter_map(|d| extract_drive_letter(d))
        .collect();

    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for entry in entries {
        if !entry.source_drive.is_empty() {
            *counts.entry(entry.source_drive.clone()).or_insert(0) += 1;
        }
    }

    counts
        .into_iter()
        .map(|(source_drive, item_count)| {
            let drive_exists = avail_set.contains(&source_drive);
            DriveValidation {
                target_drive: if drive_exists {
                    source_drive.clone()
                } else {
                    String::new()
                },
                source_drive,
                drive_exists,
                item_count,
            }
        })
        .collect()
}
