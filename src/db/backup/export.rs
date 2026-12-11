use super::{
    BackupCustomLink, BackupData, BackupHistory, BackupRuleAssignment, BackupSelection,
    BackupSortRule, BackupTx, BackupUiHistory, BackupWatchRoot, BackupWhitelist,
};
use crate::db::{now_unix, Db};
use rusqlite::{params, Result};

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
}

impl BackupData {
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
