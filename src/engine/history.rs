use crate::db::{
    action_kind, match_kind, op_code, tx_kind, tx_status, ui_action_kind, watch_mode, Db,
    UiHistoryEntry,
};
use crate::engine::{normalize_path_cmp, undo_tx, EngineError, Result};
use std::collections::{HashSet, VecDeque};
use std::path::Path;

#[derive(Debug, Clone)]
pub struct TxSummary {
    pub id: i64,
    pub ts: i64,
    pub kind: i64,
    pub status: i64,
    pub src_path: String,
    pub dst_path: String,
    pub can_undo: bool,
}

/// Encodes key-value pairs into a single-line-safe metadata string.
pub fn encode_meta(pairs: &[(&str, &str)]) -> String {
    let mut out = String::new();
    for (i, (k, v)) in pairs.iter().enumerate() {
        if i > 0 {
            out.push('\n');
        }
        out.push_str(k);
        out.push('=');
        out.push_str(&v.replace('\\', "\\\\").replace('\n', "\\n"));
    }
    out
}

/// Decodes a metadata string produced by [`encode_meta`].
pub fn decode_meta(meta: &str) -> Vec<(String, String)> {
    let mut result = Vec::new();
    for line in meta.lines() {
        if let Some((k, raw_v)) = line.split_once('=') {
            let mut val = String::with_capacity(raw_v.len());
            let mut chars = raw_v.chars();
            while let Some(c) = chars.next() {
                if c == '\\' {
                    match chars.next() {
                        Some('n') => val.push('\n'),
                        Some('\\') => val.push('\\'),
                        Some(other) => {
                            val.push('\\');
                            val.push(other);
                        }
                        None => val.push('\\'),
                    }
                } else {
                    val.push(c);
                }
            }
            result.push((k.to_string(), val));
        }
    }
    result
}

pub fn meta_get<'a>(pairs: &'a [(String, String)], key: &str) -> Option<&'a str> {
    pairs
        .iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.as_str())
}

/// Lists recent transactions with resolved `src_path` and `dst_path`.
pub fn list_tx_summaries(db: &Db, limit: usize) -> Result<Vec<TxSummary>> {
    let txs = db.list_recent_tx(limit)?;
    let mut out = Vec::with_capacity(txs.len());
    for tx in txs {
        let ops = db.get_tx_ops(tx.id)?;
        let (src_path, dst_path) = resolve_tx_display_paths(db, &ops);
        let can_undo = tx.status == tx_status::COMMITTED
            && matches!(tx.kind, tx_kind::MOVE_AND_LINK | tx_kind::MOVE_ONLY)
            && !src_path.is_empty()
            && !dst_path.is_empty();
        out.push(TxSummary {
            id: tx.id,
            ts: tx.ts,
            kind: tx.kind,
            status: tx.status,
            src_path,
            dst_path,
            can_undo,
        });
    }
    Ok(out)
}

fn resolve_tx_display_paths(db: &Db, ops: &[crate::db::OpRecord]) -> (String, String) {
    let primary_op = ops
        .iter()
        .find(|o| o.op == op_code::CREATE_JUNCTION)
        .or_else(|| ops.iter().find(|o| o.op == op_code::COPY_DIR))
        .or_else(|| ops.first());
    let Some(op) = primary_op else {
        return (String::new(), String::new());
    };
    let src = op
        .src_id
        .and_then(|id| db.get_path(id).ok().flatten())
        .unwrap_or_default();
    let dst = op
        .dst_id
        .and_then(|id| db.get_path(id).ok().flatten())
        .unwrap_or_default();
    (src, dst)
}

/// Finds `tx_id` plus any later `Committed` transactions whose `src` or `dst` paths
/// overlap (equal, ancestor, or descendant) with `tx_id` or each other.
/// Returns the undo plan ordered newest-first (`id DESC`) so dependencies are undone first.
pub fn find_codependent_txs(db: &Db, tx_id: i64) -> Result<Vec<TxSummary>> {
    let all = list_tx_summaries(db, 500)?;
    let Some(target) = all.iter().find(|t| t.id == tx_id) else {
        return Err(EngineError::TxNotFound(tx_id));
    };
    if target.status != tx_status::COMMITTED {
        return Err(EngineError::TxNotCommitted {
            tx_id,
            status: target.status,
        });
    }

    let mut selected_ids: HashSet<i64> = HashSet::new();
    let mut queue: VecDeque<usize> = VecDeque::new();
    let target_idx = all.iter().position(|t| t.id == tx_id).unwrap();
    selected_ids.insert(tx_id);
    queue.push_back(target_idx);

    while let Some(idx) = queue.pop_front() {
        let cur = &all[idx];
        let cur_src = normalize_path_cmp(Path::new(&cur.src_path));
        let cur_dst = normalize_path_cmp(Path::new(&cur.dst_path));

        for (other_idx, other) in all.iter().enumerate() {
            if other.id <= tx_id || !other.can_undo || selected_ids.contains(&other.id) {
                continue;
            }
            let o_src = normalize_path_cmp(Path::new(&other.src_path));
            let o_dst = normalize_path_cmp(Path::new(&other.dst_path));
            if paths_overlap(&cur_src, &o_src)
                || paths_overlap(&cur_src, &o_dst)
                || paths_overlap(&cur_dst, &o_src)
                || paths_overlap(&cur_dst, &o_dst)
            {
                selected_ids.insert(other.id);
                queue.push_back(other_idx);
            }
        }
    }

    // `all` is already ordered newest-first (`id DESC`).
    let plan: Vec<TxSummary> = all
        .into_iter()
        .filter(|t| selected_ids.contains(&t.id))
        .collect();
    Ok(plan)
}

/// Executes `undo_tx` for each transaction ID in `tx_ids` (expected newest-first).
pub fn undo_tx_plan(db: &Db, tx_ids: &[i64]) -> Result<Vec<i64>> {
    let mut undone = Vec::with_capacity(tx_ids.len());
    for &id in tx_ids {
        undo_tx(db, id)?;
        undone.push(id);
    }
    Ok(undone)
}

/// Finds `entry_id` plus any co-dependent active `ui_history` entries that must be
/// reverted together (e.g., `AddWatchRoot` -> active `AddSortRule`s under that root,
/// `RemoveSortRule` -> `RemoveWatchRoot` if the root was also removed, or newer
/// overlapping path entries). Returns entries in the exact execution order to undo.
pub fn find_codependent_ui_history(db: &Db, entry_id: i64) -> Result<Vec<UiHistoryEntry>> {
    let entries = db.list_ui_history(500)?;
    let Some(target) = entries.iter().find(|e| e.id == entry_id).cloned() else {
        return Err(EngineError::InvalidTxRecord(format!(
            "UI history entry #{entry_id} not found"
        )));
    };
    if target.reverted {
        return Err(EngineError::UndoConflict(format!(
            "UI history entry #{entry_id} is already reverted"
        )));
    }

    let target_norm = normalize_path_cmp(Path::new(&target.target_path));
    let mut plan: Vec<UiHistoryEntry> = Vec::new();
    let mut seen: HashSet<i64> = HashSet::new();

    match target.action_kind {
        ui_action_kind::ADD_WATCH_ROOT => {
            // Undo any active sort rules added under this watch root first (newest-first).
            for e in &entries {
                if !e.reverted
                    && e.id > target.id
                    && e.action_kind == ui_action_kind::ADD_SORT_RULE
                    && normalize_path_cmp(Path::new(&e.target_path)) == target_norm
                    && seen.insert(e.id)
                {
                    plan.push(e.clone());
                }
            }
            if seen.insert(target.id) {
                plan.push(target);
            }
        }
        ui_action_kind::REMOVE_SORT_RULE => {
            // If the parent watch root was removed after/with this rule, restore the watch root first.
            let root_exists = db
                .list_watch_roots()?
                .iter()
                .any(|r| normalize_path_cmp(Path::new(&r.path)) == target_norm);
            if !root_exists {
                if let Some(rm_root) = entries.iter().find(|e| {
                    !e.reverted
                        && e.action_kind == ui_action_kind::REMOVE_WATCH_ROOT
                        && normalize_path_cmp(Path::new(&e.target_path)) == target_norm
                }) {
                    if seen.insert(rm_root.id) {
                        plan.push(rm_root.clone());
                    }
                }
            }
            if seen.insert(target.id) {
                plan.push(target);
            }
        }
        _ => {
            // Check for newer active UI history entries on overlapping paths (newest-first).
            if !target_norm.is_empty() {
                for e in &entries {
                    if !e.reverted && e.id > target.id && !e.target_path.is_empty() {
                        let e_norm = normalize_path_cmp(Path::new(&e.target_path));
                        if paths_overlap(&target_norm, &e_norm) && seen.insert(e.id) {
                            plan.push(e.clone());
                        }
                    }
                }
            }
            if seen.insert(target.id) {
                plan.push(target);
            }
        }
    }

    Ok(plan)
}

/// Reverts a list of `ui_history` entries in order and marks each as `reverted`.
pub fn undo_ui_history_plan(db: &Db, entry_ids: &[i64]) -> Result<usize> {
    let mut count = 0;
    for &id in entry_ids {
        let Some(entry) = db.get_ui_history(id)? else {
            return Err(EngineError::InvalidTxRecord(format!(
                "UI history entry #{id} not found"
            )));
        };
        if entry.reverted {
            continue;
        }
        revert_single_ui_entry(db, &entry)?;
        db.mark_ui_history_reverted(entry.id, true)?;
        count += 1;
    }
    Ok(count)
}

fn revert_single_ui_entry(db: &Db, entry: &UiHistoryEntry) -> Result<()> {
    let meta = decode_meta(&entry.meta);
    let target_norm = normalize_path_cmp(Path::new(&entry.target_path));

    match entry.action_kind {
        ui_action_kind::ADD_WATCH_ROOT => {
            if let Some(wr) = db
                .list_watch_roots()?
                .into_iter()
                .find(|r| normalize_path_cmp(Path::new(&r.path)) == target_norm)
            {
                db.remove_watch_root(wr.id)?;
            }
        }
        ui_action_kind::REMOVE_WATCH_ROOT => {
            let mode = meta_get(&meta, "mode")
                .and_then(|s| s.parse::<i64>().ok())
                .unwrap_or(watch_mode::MANUAL);
            let enabled = meta_get(&meta, "enabled")
                .map(|s| s != "false" && s != "0")
                .unwrap_or(true);
            let id = db.add_watch_root(&entry.target_path, mode)?;
            db.set_watch_root_enabled(id, enabled)?;
        }
        ui_action_kind::ADD_SORT_RULE => {
            if let Some(rule_id) = meta_get(&meta, "rule_id").and_then(|s| s.parse::<i64>().ok()) {
                db.remove_sort_rule(rule_id)?;
            } else if let Some(name) = meta_get(&meta, "name") {
                if let Some(wr) = db
                    .list_watch_roots()?
                    .into_iter()
                    .find(|r| normalize_path_cmp(Path::new(&r.path)) == target_norm)
                {
                    if let Some(rule) = db
                        .list_sort_rules_for_root(wr.id)?
                        .into_iter()
                        .rfind(|r| r.name == name)
                    {
                        db.remove_sort_rule(rule.id)?;
                    }
                }
            }
        }
        ui_action_kind::REMOVE_SORT_RULE => {
            let wr = db
                .list_watch_roots()?
                .into_iter()
                .find(|r| normalize_path_cmp(Path::new(&r.path)) == target_norm)
                .ok_or_else(|| {
                    EngineError::UndoConflict(format!(
                        "watch root no longer exists for sort rule: {}",
                        entry.target_path
                    ))
                })?;
            let name = meta_get(&meta, "name").unwrap_or("Restored rule");
            let priority = meta_get(&meta, "priority")
                .and_then(|s| s.parse::<i64>().ok())
                .unwrap_or_else(|| db.next_sort_rule_priority(wr.id).unwrap_or(10));
            let mk = meta_get(&meta, "match_kind")
                .and_then(|s| s.parse::<i64>().ok())
                .unwrap_or(match_kind::FOLDER_NAME_GLOB);
            let pattern = meta_get(&meta, "pattern").unwrap_or("*");
            let target_dir = meta_get(&meta, "target_dir").unwrap_or("");
            let ak = meta_get(&meta, "action_kind")
                .and_then(|s| s.parse::<i64>().ok())
                .unwrap_or(action_kind::MOVE_AND_LINK);
            let enabled = meta_get(&meta, "enabled")
                .map(|s| s != "false" && s != "0")
                .unwrap_or(true);
            let new_id = db.add_sort_rule(name, wr.id, priority, mk, pattern, target_dir, ak)?;
            db.set_sort_rule_enabled(new_id, enabled)?;
        }
        ui_action_kind::ADD_WHITELIST => {
            db.remove_whitelist(&entry.target_path)?;
        }
        ui_action_kind::REMOVE_WHITELIST => {
            let recursive = meta_get(&meta, "recursive")
                .map(|s| s != "false" && s != "0")
                .unwrap_or(true);
            let reason = meta_get(&meta, "reason").unwrap_or("Restored from History");
            db.add_whitelist(&entry.target_path, recursive, reason)?;
        }
        ui_action_kind::ADD_CUSTOM_LINK => {
            db.remove_custom_redirect(&entry.target_path)?;
        }
        ui_action_kind::REMOVE_CUSTOM_LINK => {
            let dst_path = meta_get(&meta, "dst_path").unwrap_or("");
            db.add_custom_redirect(&entry.target_path, dst_path)?;
        }
        other => {
            return Err(EngineError::InvalidTxRecord(format!(
                "unsupported UI history action kind: {other}"
            )));
        }
    }
    Ok(())
}

fn paths_overlap(a: &str, b: &str) -> bool {
    if a.is_empty() || b.is_empty() {
        return false;
    }
    a == b || is_subpath_cmp(a, b) || is_subpath_cmp(b, a)
}

fn is_subpath_cmp(candidate: &str, ancestor: &str) -> bool {
    if ancestor.ends_with('\\') {
        candidate.starts_with(ancestor)
    } else {
        candidate.starts_with(ancestor)
            && candidate.as_bytes().get(ancestor.len()) == Some(&b'\\')
    }
}
