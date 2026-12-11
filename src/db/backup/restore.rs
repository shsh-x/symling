use super::json::{JsonParser, JsonVal};
use super::{
    extract_drive_letter, BackupCustomLink, BackupData, BackupHistory, BackupPathEntry,
    BackupRuleAssignment, BackupSortRule, BackupTx, BackupUiHistory, BackupWatchRoot,
    BackupWhitelist, RestoreSummary,
};
use crate::db::Db;
use rusqlite::{params, Result};
use std::collections::{HashMap, HashSet};

impl Db {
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
