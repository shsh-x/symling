use super::{now_unix, Db};
use rusqlite::{params, Result};
use std::collections::{BTreeMap, HashMap, HashSet};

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
            let norm_to = extract_drive_letter(to_drive).unwrap_or_else(|| to_drive.trim().to_string());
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

impl Db {
    pub fn export_backup(&self, sel: &BackupSelection) -> Result<BackupData> {
        let settings = if sel.settings {
            let mut stmt = self
                .conn
                .prepare("SELECT key, value FROM settings ORDER BY key ASC")?;
            let rows = stmt
                .query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))?
                .collect::<Result<Vec<_>>>()?;
            Some(rows)
        } else {
            None
        };

        let watchers = if sel.watchers {
            let roots = self.list_watch_roots()?;
            Some(
                roots
                    .into_iter()
                    .map(|r| BackupWatchRoot {
                        path: r.path,
                        enabled: r.enabled,
                        mode: r.mode,
                    })
                    .collect(),
            )
        } else {
            None
        };

        let sort_rules = if sel.sort_rules {
            let rules = self.list_all_sort_rules()?;
            let mut stmt = self.conn.prepare(
                "SELECT p.path, wrr.enabled, wrr.priority
                 FROM watch_root_rules wrr
                 JOIN watch_roots wr ON wr.id = wrr.root_id
                 JOIN paths p ON p.id = wr.path_id
                 WHERE wrr.rule_id = ?1
                 ORDER BY wrr.priority ASC, wr.id ASC",
            )?;
            let mut out = Vec::with_capacity(rules.len());
            for r in rules {
                let assignments = stmt
                    .query_map(params![r.id], |row| {
                        Ok(BackupRuleAssignment {
                            root_path: row.get(0)?,
                            enabled: row.get::<_, i64>(1)? != 0,
                            priority: row.get(2)?,
                        })
                    })?
                    .collect::<Result<Vec<_>>>()?;
                out.push(BackupSortRule {
                    name: r.name,
                    match_kind: r.match_kind,
                    pattern: r.pattern,
                    target_dir: r.target_dir,
                    action_kind: r.action_kind,
                    assignments,
                });
            }
            Some(out)
        } else {
            None
        };

        let whitelist = if sel.whitelist {
            let items = self.list_whitelist()?;
            Some(
                items
                    .into_iter()
                    .map(|w| BackupWhitelist {
                        path: w.path,
                        recursive: w.recursive,
                        reason: w.reason,
                    })
                    .collect(),
            )
        } else {
            None
        };

        let history = if sel.history {
            let mut tx_stmt = self
                .conn
                .prepare("SELECT ts, kind, status FROM tx ORDER BY id ASC")?;
            let txs = tx_stmt
                .query_map([], |row| {
                    Ok(BackupTx {
                        ts: row.get(0)?,
                        kind: row.get(1)?,
                        status: row.get(2)?,
                    })
                })?
                .collect::<Result<Vec<_>>>()?;

            let mut ui_stmt = self.conn.prepare(
                "SELECT ts, action_kind, summary, target_path, meta, reverted
                 FROM ui_history ORDER BY id ASC",
            )?;
            let ui_history = ui_stmt
                .query_map([], |row| {
                    Ok(BackupUiHistory {
                        ts: row.get(0)?,
                        action_kind: row.get(1)?,
                        summary: row.get(2)?,
                        target_path: row.get(3)?,
                        meta: row.get(4)?,
                        reverted: row.get::<_, i64>(5)? != 0,
                    })
                })?
                .collect::<Result<Vec<_>>>()?;

            Some(BackupHistory { txs, ui_history })
        } else {
            None
        };

        let custom_links = if sel.custom_links {
            let links = self.list_custom_redirects()?;
            Some(
                links
                    .into_iter()
                    .map(|l| BackupCustomLink {
                        src_path: l.src_path,
                        dst_path: l.dst_path,
                    })
                    .collect(),
            )
        } else {
            None
        };

        Ok(BackupData {
            version: 1,
            exported_at: now_unix(),
            settings,
            watchers,
            sort_rules,
            whitelist,
            history,
            custom_links,
        })
    }

    pub fn apply_backup(
        &self,
        backup: &BackupData,
        path_map: &HashMap<String, String>,
    ) -> Result<RestoreSummary> {
        let remap = |orig: &str| -> String {
            path_map
                .get(orig)
                .cloned()
                .unwrap_or_else(|| orig.to_string())
        };

        let mut summary = RestoreSummary::default();
        self.conn.execute_batch("BEGIN IMMEDIATE;")?;
        let res = (|| -> Result<()> {
            if let Some(ref settings) = backup.settings {
                for (k, v) in settings {
                    let final_val = if k == "default_target_dir" {
                        remap(v)
                    } else if k == "install_watch_roots" {
                        v.lines()
                            .map(str::trim)
                            .filter(|l| !l.is_empty())
                            .map(&remap)
                            .collect::<Vec<_>>()
                            .join("\n")
                    } else {
                        v.clone()
                    };
                    self.set_setting(k, &final_val)?;
                    summary.settings_restored += 1;
                }
            }

            if let Some(ref watchers) = backup.watchers {
                for w in watchers {
                    let mapped = remap(&w.path);
                    let id = self.add_watch_root(&mapped, w.mode)?;
                    self.set_watch_root_enabled(id, w.enabled)?;
                    summary.watchers_restored += 1;
                }
            }

            if let Some(ref rules) = backup.sort_rules {
                let existing_roots = self.list_watch_roots()?;
                for r in rules {
                    let target = remap(&r.target_dir);
                    let rule_id = self.add_global_sort_rule(
                        &r.name,
                        r.match_kind,
                        &r.pattern,
                        &target,
                        r.action_kind,
                    )?;
                    summary.sort_rules_restored += 1;

                    for a in &r.assignments {
                        let mapped_root = remap(&a.root_path);
                        if let Some(wr) = existing_roots
                            .iter()
                            .find(|wr| wr.path.eq_ignore_ascii_case(&mapped_root))
                        {
                            self.conn.execute(
                                "INSERT OR REPLACE INTO watch_root_rules (root_id, rule_id, enabled, priority)
                                 VALUES (?1, ?2, ?3, ?4)",
                                params![wr.id, rule_id, if a.enabled { 1 } else { 0 }, a.priority],
                            )?;
                        }
                    }
                }
            }

            if let Some(ref whitelist) = backup.whitelist {
                for w in whitelist {
                    let mapped = remap(&w.path);
                    self.add_whitelist(&mapped, w.recursive, &w.reason)?;
                    summary.whitelist_restored += 1;
                }
            }

            if let Some(ref history) = backup.history {
                for t in &history.txs {
                    self.conn.execute(
                        "INSERT INTO tx (ts, kind, status) VALUES (?1, ?2, ?3)",
                        params![t.ts, t.kind, t.status],
                    )?;
                    summary.history_restored += 1;
                }
                for u in &history.ui_history {
                    let mapped_target = if u.target_path.is_empty() {
                        String::new()
                    } else {
                        remap(&u.target_path)
                    };
                    self.conn.execute(
                        "INSERT INTO ui_history (ts, action_kind, summary, target_path, meta, reverted)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                        params![
                            u.ts,
                            u.action_kind,
                            u.summary,
                            mapped_target,
                            u.meta,
                            if u.reverted { 1 } else { 0 }
                        ],
                    )?;
                    summary.history_restored += 1;
                }
            }

            if let Some(ref links) = backup.custom_links {
                for l in links {
                    let src = remap(&l.src_path);
                    let dst = remap(&l.dst_path);
                    self.add_custom_redirect(&src, &dst)?;
                    summary.custom_links_restored += 1;
                }
            }
            Ok(())
        })();

        match res {
            Ok(()) => {
                self.conn.execute_batch("COMMIT;")?;
                Ok(summary)
            }
            Err(err) => {
                let _ = self.conn.execute_batch("ROLLBACK;");
                Err(err)
            }
        }
    }

    pub fn collect_paths(&self, backup: &BackupData) -> Vec<BackupPathEntry> {
        backup.collect_paths()
    }
}

impl BackupData {
    pub fn collect_paths(&self) -> Vec<BackupPathEntry> {
        let mut entries = Vec::new();
        let mut seen = HashSet::new();
        let mut next_id = 1usize;

        let mut push_path = |category: &str, label: &str, path: &str| {
            let trimmed = path.trim();
            if trimmed.is_empty() || !seen.insert(trimmed.to_string()) {
                return;
            }
            let source_drive = extract_drive_letter(trimmed).unwrap_or_default();
            entries.push(BackupPathEntry {
                id: next_id,
                category: category.to_string(),
                label: label.to_string(),
                original_path: trimmed.to_string(),
                source_drive,
            });
            next_id += 1;
        };

        if let Some(ref settings) = self.settings {
            for (k, v) in settings {
                if k == "default_target_dir" {
                    push_path("Settings", "Default Storage Root", v);
                } else if k == "install_watch_roots" {
                    for line in v.lines().map(str::trim).filter(|l| !l.is_empty()) {
                        push_path("Settings", "Installer Watched Root", line);
                    }
                }
            }
        }

        if let Some(ref watchers) = self.watchers {
            for w in watchers {
                push_path("Watchers", "Watched Root", &w.path);
            }
        }

        if let Some(ref rules) = self.sort_rules {
            for r in rules {
                push_path("Sort Rules", &format!("Rule '{}'", r.name), &r.target_dir);
                for a in &r.assignments {
                    push_path("Sort Rules", "Assigned Root", &a.root_path);
                }
            }
        }

        if let Some(ref whitelist) = self.whitelist {
            for w in whitelist {
                push_path("Whitelist", "Protected Path", &w.path);
            }
        }

        if let Some(ref links) = self.custom_links {
            for l in links {
                push_path("Custom Links", "Source Path", &l.src_path);
                push_path("Custom Links", "Target Path", &l.dst_path);
            }
        }

        entries
    }

    pub fn to_json(&self) -> String {
        let mut out = String::new();
        out.push_str("{\"version\":");
        out.push_str(&self.version.to_string());
        out.push_str(",\"exported_at\":");
        out.push_str(&self.exported_at.to_string());

        if let Some(ref settings) = self.settings {
            out.push_str(",\"settings\":[");
            for (i, (k, v)) in settings.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push_str("{\"k\":");
                push_json_str(&mut out, k);
                out.push_str(",\"v\":");
                push_json_str(&mut out, v);
                out.push('}');
            }
            out.push(']');
        }

        if let Some(ref watchers) = self.watchers {
            out.push_str(",\"watchers\":[");
            for (i, w) in watchers.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push_str("{\"path\":");
                push_json_str(&mut out, &w.path);
                out.push_str(",\"enabled\":");
                out.push_str(if w.enabled { "true" } else { "false" });
                out.push_str(",\"mode\":");
                out.push_str(&w.mode.to_string());
                out.push('}');
            }
            out.push(']');
        }

        if let Some(ref rules) = self.sort_rules {
            out.push_str(",\"sort_rules\":[");
            for (i, r) in rules.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push_str("{\"name\":");
                push_json_str(&mut out, &r.name);
                out.push_str(",\"match_kind\":");
                out.push_str(&r.match_kind.to_string());
                out.push_str(",\"pattern\":");
                push_json_str(&mut out, &r.pattern);
                out.push_str(",\"target_dir\":");
                push_json_str(&mut out, &r.target_dir);
                out.push_str(",\"action_kind\":");
                out.push_str(&r.action_kind.to_string());
                out.push_str(",\"assignments\":[");
                for (j, a) in r.assignments.iter().enumerate() {
                    if j > 0 {
                        out.push(',');
                    }
                    out.push_str("{\"root_path\":");
                    push_json_str(&mut out, &a.root_path);
                    out.push_str(",\"enabled\":");
                    out.push_str(if a.enabled { "true" } else { "false" });
                    out.push_str(",\"priority\":");
                    out.push_str(&a.priority.to_string());
                    out.push('}');
                }
                out.push_str("]}");
            }
            out.push(']');
        }

        if let Some(ref whitelist) = self.whitelist {
            out.push_str(",\"whitelist\":[");
            for (i, w) in whitelist.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push_str("{\"path\":");
                push_json_str(&mut out, &w.path);
                out.push_str(",\"recursive\":");
                out.push_str(if w.recursive { "true" } else { "false" });
                out.push_str(",\"reason\":");
                push_json_str(&mut out, &w.reason);
                out.push('}');
            }
            out.push(']');
        }

        if let Some(ref history) = self.history {
            out.push_str(",\"history\":{\"txs\":[");
            for (i, t) in history.txs.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push_str("{\"ts\":");
                out.push_str(&t.ts.to_string());
                out.push_str(",\"kind\":");
                out.push_str(&t.kind.to_string());
                out.push_str(",\"status\":");
                out.push_str(&t.status.to_string());
                out.push('}');
            }
            out.push_str("],\"ui_history\":[");
            for (i, u) in history.ui_history.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push_str("{\"ts\":");
                out.push_str(&u.ts.to_string());
                out.push_str(",\"action_kind\":");
                out.push_str(&u.action_kind.to_string());
                out.push_str(",\"summary\":");
                push_json_str(&mut out, &u.summary);
                out.push_str(",\"target_path\":");
                push_json_str(&mut out, &u.target_path);
                out.push_str(",\"meta\":");
                push_json_str(&mut out, &u.meta);
                out.push_str(",\"reverted\":");
                out.push_str(if u.reverted { "true" } else { "false" });
                out.push('}');
            }
            out.push_str("]}");
        }

        if let Some(ref links) = self.custom_links {
            out.push_str(",\"custom_links\":[");
            for (i, l) in links.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push_str("{\"src_path\":");
                push_json_str(&mut out, &l.src_path);
                out.push_str(",\"dst_path\":");
                push_json_str(&mut out, &l.dst_path);
                out.push('}');
            }
            out.push(']');
        }

        out.push('}');
        out
    }

    pub fn from_json(input: &str) -> std::result::Result<Self, String> {
        let val = JsonParser::new(input).parse()?;
        let obj = val.as_object()?;
        let version = obj
            .get("version")
            .and_then(JsonVal::as_i64)
            .ok_or_else(|| "Missing or invalid 'version'".to_string())? as u32;
        let exported_at = obj
            .get("exported_at")
            .and_then(JsonVal::as_i64)
            .unwrap_or(0);

        let settings = if let Some(v) = obj.get("settings") {
            let arr = v.as_array()?;
            let mut items = Vec::with_capacity(arr.len());
            for item in arr {
                let m = item.as_object()?;
                let k = m.get("k").and_then(JsonVal::as_str).unwrap_or_default().to_string();
                let v = m.get("v").and_then(JsonVal::as_str).unwrap_or_default().to_string();
                items.push((k, v));
            }
            Some(items)
        } else {
            None
        };

        let watchers = if let Some(v) = obj.get("watchers") {
            let arr = v.as_array()?;
            let mut items = Vec::with_capacity(arr.len());
            for item in arr {
                let m = item.as_object()?;
                items.push(BackupWatchRoot {
                    path: m.get("path").and_then(JsonVal::as_str).unwrap_or_default().to_string(),
                    enabled: m.get("enabled").and_then(JsonVal::as_bool).unwrap_or(true),
                    mode: m.get("mode").and_then(JsonVal::as_i64).unwrap_or(0),
                });
            }
            Some(items)
        } else {
            None
        };

        let sort_rules = if let Some(v) = obj.get("sort_rules") {
            let arr = v.as_array()?;
            let mut items = Vec::with_capacity(arr.len());
            for item in arr {
                let m = item.as_object()?;
                let mut assignments = Vec::new();
                if let Some(a_val) = m.get("assignments") {
                    for a_item in a_val.as_array()? {
                        let am = a_item.as_object()?;
                        assignments.push(BackupRuleAssignment {
                            root_path: am.get("root_path").and_then(JsonVal::as_str).unwrap_or_default().to_string(),
                            enabled: am.get("enabled").and_then(JsonVal::as_bool).unwrap_or(true),
                            priority: am.get("priority").and_then(JsonVal::as_i64).unwrap_or(100),
                        });
                    }
                }
                items.push(BackupSortRule {
                    name: m.get("name").and_then(JsonVal::as_str).unwrap_or_default().to_string(),
                    match_kind: m.get("match_kind").and_then(JsonVal::as_i64).unwrap_or(0),
                    pattern: m.get("pattern").and_then(JsonVal::as_str).unwrap_or_default().to_string(),
                    target_dir: m.get("target_dir").and_then(JsonVal::as_str).unwrap_or_default().to_string(),
                    action_kind: m.get("action_kind").and_then(JsonVal::as_i64).unwrap_or(0),
                    assignments,
                });
            }
            Some(items)
        } else {
            None
        };

        let whitelist = if let Some(v) = obj.get("whitelist") {
            let arr = v.as_array()?;
            let mut items = Vec::with_capacity(arr.len());
            for item in arr {
                let m = item.as_object()?;
                items.push(BackupWhitelist {
                    path: m.get("path").and_then(JsonVal::as_str).unwrap_or_default().to_string(),
                    recursive: m.get("recursive").and_then(JsonVal::as_bool).unwrap_or(true),
                    reason: m.get("reason").and_then(JsonVal::as_str).unwrap_or_default().to_string(),
                });
            }
            Some(items)
        } else {
            None
        };

        let history = if let Some(v) = obj.get("history") {
            let m = v.as_object()?;
            let mut txs = Vec::new();
            if let Some(tx_arr) = m.get("txs") {
                for item in tx_arr.as_array()? {
                    let tm = item.as_object()?;
                    txs.push(BackupTx {
                        ts: tm.get("ts").and_then(JsonVal::as_i64).unwrap_or(0),
                        kind: tm.get("kind").and_then(JsonVal::as_i64).unwrap_or(0),
                        status: tm.get("status").and_then(JsonVal::as_i64).unwrap_or(0),
                    });
                }
            }
            let mut ui_history = Vec::new();
            if let Some(ui_arr) = m.get("ui_history") {
                for item in ui_arr.as_array()? {
                    let um = item.as_object()?;
                    ui_history.push(BackupUiHistory {
                        ts: um.get("ts").and_then(JsonVal::as_i64).unwrap_or(0),
                        action_kind: um.get("action_kind").and_then(JsonVal::as_i64).unwrap_or(0),
                        summary: um.get("summary").and_then(JsonVal::as_str).unwrap_or_default().to_string(),
                        target_path: um.get("target_path").and_then(JsonVal::as_str).unwrap_or_default().to_string(),
                        meta: um.get("meta").and_then(JsonVal::as_str).unwrap_or_default().to_string(),
                        reverted: um.get("reverted").and_then(JsonVal::as_bool).unwrap_or(false),
                    });
                }
            }
            Some(BackupHistory { txs, ui_history })
        } else {
            None
        };

        let custom_links = if let Some(v) = obj.get("custom_links") {
            let arr = v.as_array()?;
            let mut items = Vec::with_capacity(arr.len());
            for item in arr {
                let m = item.as_object()?;
                items.push(BackupCustomLink {
                    src_path: m.get("src_path").and_then(JsonVal::as_str).unwrap_or_default().to_string(),
                    dst_path: m.get("dst_path").and_then(JsonVal::as_str).unwrap_or_default().to_string(),
                });
            }
            Some(items)
        } else {
            None
        };

        Ok(BackupData {
            version,
            exported_at,
            settings,
            watchers,
            sort_rules,
            whitelist,
            history,
            custom_links,
        })
    }
}

fn push_json_str(out: &mut String, s: &str) {
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                out.push_str(&format!("\\u{:04x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

enum JsonVal {
    Null,
    Bool(bool),
    Num(i64),
    Str(String),
    Arr(Vec<JsonVal>),
    Obj(HashMap<String, JsonVal>),
}

impl JsonVal {
    fn as_object(&self) -> std::result::Result<&HashMap<String, JsonVal>, String> {
        match self {
            JsonVal::Obj(m) => Ok(m),
            _ => Err("Expected JSON object".to_string()),
        }
    }
    fn as_array(&self) -> std::result::Result<&Vec<JsonVal>, String> {
        match self {
            JsonVal::Arr(a) => Ok(a),
            _ => Err("Expected JSON array".to_string()),
        }
    }
    fn as_str(&self) -> Option<&str> {
        match self {
            JsonVal::Str(s) => Some(s.as_str()),
            _ => None,
        }
    }
    fn as_i64(&self) -> Option<i64> {
        match self {
            JsonVal::Num(n) => Some(*n),
            _ => None,
        }
    }
    fn as_bool(&self) -> Option<bool> {
        match self {
            JsonVal::Bool(b) => Some(*b),
            _ => None,
        }
    }
}

struct JsonParser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> JsonParser<'a> {
    fn new(input: &'a str) -> Self {
        Self {
            bytes: input.as_bytes(),
            pos: 0,
        }
    }

    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
    }

    fn peek(&mut self) -> Option<u8> {
        self.skip_ws();
        self.bytes.get(self.pos).copied()
    }

    fn parse(&mut self) -> std::result::Result<JsonVal, String> {
        let v = self.parse_value()?;
        self.skip_ws();
        Ok(v)
    }

    fn parse_value(&mut self) -> std::result::Result<JsonVal, String> {
        match self.peek() {
            Some(b'{') => self.parse_obj(),
            Some(b'[') => self.parse_arr(),
            Some(b'"') => Ok(JsonVal::Str(self.parse_str()?)),
            Some(b't') => {
                self.expect_bytes(b"true")?;
                Ok(JsonVal::Bool(true))
            }
            Some(b'f') => {
                self.expect_bytes(b"false")?;
                Ok(JsonVal::Bool(false))
            }
            Some(b'n') => {
                self.expect_bytes(b"null")?;
                Ok(JsonVal::Null)
            }
            Some(b'-') | Some(b'0'..=b'9') => Ok(JsonVal::Num(self.parse_num()?)),
            _ => Err(format!("Unexpected token at byte {}", self.pos)),
        }
    }

    fn expect_bytes(&mut self, expected: &[u8]) -> std::result::Result<(), String> {
        self.skip_ws();
        if self.bytes[self.pos..].starts_with(expected) {
            self.pos += expected.len();
            Ok(())
        } else {
            Err(format!("Invalid literal at byte {}", self.pos))
        }
    }

    fn parse_obj(&mut self) -> std::result::Result<JsonVal, String> {
        self.pos += 1; // '{'
        let mut map = HashMap::new();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(JsonVal::Obj(map));
        }
        loop {
            if self.peek() != Some(b'"') {
                return Err(format!("Expected string key at byte {}", self.pos));
            }
            let key = self.parse_str()?;
            if self.peek() != Some(b':') {
                return Err(format!("Expected ':' at byte {}", self.pos));
            }
            self.pos += 1;
            let val = self.parse_value()?;
            map.insert(key, val);
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b'}') => {
                    self.pos += 1;
                    break;
                }
                _ => return Err(format!("Expected ',' or '}}' at byte {}", self.pos)),
            }
        }
        Ok(JsonVal::Obj(map))
    }

    fn parse_arr(&mut self) -> std::result::Result<JsonVal, String> {
        self.pos += 1; // '['
        let mut arr = Vec::new();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(JsonVal::Arr(arr));
        }
        loop {
            arr.push(self.parse_value()?);
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b']') => {
                    self.pos += 1;
                    break;
                }
                _ => return Err(format!("Expected ',' or ']' at byte {}", self.pos)),
            }
        }
        Ok(JsonVal::Arr(arr))
    }

    fn parse_str(&mut self) -> std::result::Result<String, String> {
        self.pos += 1; // '"'
        let mut out = String::new();
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            self.pos += 1;
            if b == b'"' {
                return Ok(out);
            } else if b == b'\\' {
                if self.pos >= self.bytes.len() {
                    return Err("Unterminated escape".to_string());
                }
                let esc = self.bytes[self.pos];
                self.pos += 1;
                match esc {
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    b'/' => out.push('/'),
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    b'u' => {
                        if self.pos + 4 > self.bytes.len() {
                            return Err("Invalid unicode escape".to_string());
                        }
                        let hex = std::str::from_utf8(&self.bytes[self.pos..self.pos + 4])
                            .map_err(|_| "Invalid UTF-8 in unicode escape".to_string())?;
                        let code = u32::from_str_radix(hex, 16)
                            .map_err(|_| "Invalid hex in unicode escape".to_string())?;
                        if let Some(ch) = char::from_u32(code) {
                            out.push(ch);
                        }
                        self.pos += 4;
                    }
                    _ => return Err(format!("Unsupported escape '\\{}'", esc as char)),
                }
            } else if b < 0x80 {
                out.push(b as char);
            } else {
                let start = self.pos - 1;
                let rest = std::str::from_utf8(&self.bytes[start..])
                    .map_err(|_| "Invalid UTF-8 in JSON string".to_string())?;
                let ch = rest.chars().next().ok_or("Unexpected EOF")?;
                out.push(ch);
                self.pos = start + ch.len_utf8();
            }
        }
        Err("Unterminated JSON string".to_string())
    }

    fn parse_num(&mut self) -> std::result::Result<i64, String> {
        self.skip_ws();
        let start = self.pos;
        if self.bytes.get(self.pos) == Some(&b'-') {
            self.pos += 1;
        }
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
            self.pos += 1;
        }
        let s = std::str::from_utf8(&self.bytes[start..self.pos])
            .map_err(|_| "Invalid number".to_string())?;
        s.parse::<i64>().map_err(|_| format!("Invalid integer: {s}"))
    }
}
