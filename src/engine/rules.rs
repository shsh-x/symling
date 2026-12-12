use crate::db::{op_code, op_state, tx_kind, tx_status, Db, SortRule};
use crate::engine::{execute_move_and_link, EngineError, Result};
use crate::fs::{check_locks, copy_dir_verified};
use std::fs;
use std::io;
use std::os::windows::fs::MetadataExt;
use std::path::Path;
use windows_sys::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT,
};

pub use crate::db::{action_kind, match_kind};

const BYTES_PER_KB: u64 = 1024;
const BYTES_PER_MB: u64 = 1024 * 1024;
const BYTES_PER_GB: u64 = 1024 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SizeOp {
    Gt,
    Ge,
    Lt,
    Le,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SizeCondition {
    pub op: SizeOp,
    pub bytes: u64,
}

impl SizeCondition {
    pub fn matches(&self, size_bytes: u64) -> bool {
        match self.op {
            SizeOp::Gt => size_bytes > self.bytes,
            SizeOp::Ge => size_bytes >= self.bytes,
            SizeOp::Lt => size_bytes < self.bytes,
            SizeOp::Le => size_bytes <= self.bytes,
        }
    }
}

/// Parses a size rule pattern such as `">=500MB"`, `"<100KB"`, `"<=2GB"`, or plain `"500"` (MB).
pub fn parse_size_pattern(pattern: &str) -> std::result::Result<SizeCondition, String> {
    let s = pattern.trim();
    if s.is_empty() {
        return Err("Size pattern cannot be empty (e.g. >=500MB, <100KB, or 500).".to_string());
    }

    let (op, rest) = if let Some(r) = s.strip_prefix(">=") {
        (SizeOp::Ge, r.trim())
    } else if let Some(r) = s.strip_prefix("<=") {
        (SizeOp::Le, r.trim())
    } else if let Some(r) = s.strip_prefix('>') {
        (SizeOp::Gt, r.trim())
    } else if let Some(r) = s.strip_prefix('<') {
        (SizeOp::Lt, r.trim())
    } else {
        (SizeOp::Gt, s)
    };

    let digit_end = rest
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(rest.len());
    if digit_end == 0 {
        return Err(
            "Invalid size pattern. Use an optional operator (>, >=, <, <=), a number, and unit (KB, MB, GB), e.g. >=500MB."
                .to_string(),
        );
    }

    let value: u64 = rest[..digit_end]
        .parse()
        .map_err(|_| "Size value is too large.".to_string())?;
    let unit = rest[digit_end..].trim().to_ascii_uppercase();
    let multiplier = match unit.as_str() {
        "" | "MB" | "M" => BYTES_PER_MB,
        "KB" | "K" => BYTES_PER_KB,
        "GB" | "G" => BYTES_PER_GB,
        "B" => 1,
        _ => {
            return Err(format!(
                "Unsupported size unit '{unit}'. Use KB, MB, or GB (or omit for MB)."
            ));
        }
    };

    let bytes = value
        .checked_mul(multiplier)
        .ok_or_else(|| "Size threshold overflows 64-bit byte limit.".to_string())?;
    Ok(SizeCondition { op, bytes })
}

/// Finds the highest-priority enabled sort rule for `root_id` matching `entry_path`.
///
/// Returns `Ok(None)` immediately if `entry_path` is protected by the whitelist.
pub fn match_rule(
    db: &Db,
    root_id: i64,
    entry_path: &Path,
    size_bytes: u64,
) -> Result<Option<SortRule>> {
    let path_str = entry_path.to_string_lossy();
    if db.is_whitelisted(&path_str)? {
        return Ok(None);
    }

    let rules = db.list_sort_rules_for_root(root_id)?;
    for entry in rules {
        if entry.enabled && rule_matches(&entry.rule, entry_path, size_bytes) {
            return Ok(Some(entry.rule));
        }
    }

    Ok(None)
}

/// Applies `rule` to `entry_path`, returning the resulting `tx.id`.
///
/// - `action_kind::MOVE_AND_LINK` (`0`): moves `entry_path` into `rule.target_dir/<name>` and creates an NTFS junction.
/// - `action_kind::MOVE_ONLY` (`1`): copies, verifies, and removes `entry_path` without creating a link.
pub fn apply_rule(db: &Db, entry_path: &Path, rule: &SortRule) -> Result<i64> {
    let entry_name = entry_path
        .file_name()
        .ok_or_else(|| EngineError::InvalidPath(entry_path.to_path_buf()))?;
    let dst = Path::new(&rule.target_dir).join(entry_name);

    match rule.action_kind {
        action_kind::MOVE_AND_LINK => execute_move_and_link(db, entry_path, &dst),
        action_kind::MOVE_ONLY => execute_move_only(db, entry_path, &dst),
        other => Err(EngineError::InvalidRule(format!(
            "unsupported action_kind: {other}"
        ))),
    }
}

fn rule_matches(rule: &SortRule, entry_path: &Path, size_bytes: u64) -> bool {
    match rule.match_kind {
        match_kind::FOLDER_NAME_GLOB => entry_path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|name| glob_match_ci(&rule.pattern, name)),
        match_kind::FILE_EXT => {
            let pat = rule
                .pattern
                .trim()
                .trim_start_matches('*')
                .trim_start_matches('.');
            if pat.is_empty() {
                return false;
            }
            entry_path
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case(pat))
        }
        match_kind::SIZE_GT_MB => {
            parse_size_pattern(&rule.pattern).is_ok_and(|cond| cond.matches(size_bytes))
        }
        _ => false,
    }
}

/// Case-insensitive glob matcher supporting `*` (zero or more chars) and `?` (single char).
fn glob_match_ci(pattern: &str, text: &str) -> bool {
    let pat: Vec<char> = pattern.to_lowercase().chars().collect();
    let txt: Vec<char> = text.to_lowercase().chars().collect();

    let (mut pi, mut ti) = (0usize, 0usize);
    let mut star_pi: Option<usize> = None;
    let mut star_ti = 0usize;

    while ti < txt.len() {
        if pi < pat.len() && (pat[pi] == '?' || pat[pi] == txt[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < pat.len() && pat[pi] == '*' {
            star_pi = Some(pi);
            star_ti = ti;
            pi += 1;
        } else if let Some(sp) = star_pi {
            pi = sp + 1;
            star_ti += 1;
            ti = star_ti;
        } else {
            return false;
        }
    }

    while pi < pat.len() && pat[pi] == '*' {
        pi += 1;
    }

    pi == pat.len()
}

/// Executes a MoveOnly Saga (`CopyDir -> VerifyCopy -> RemoveSrc`), recorded with `tx_kind::MOVE_ONLY`.
fn execute_move_only(db: &Db, src: &Path, dst: &Path) -> Result<i64> {
    let src_str = src.to_string_lossy();
    if db.is_whitelisted(&src_str)? {
        return Err(EngineError::Whitelisted(src.to_path_buf()));
    }

    let meta = fs::symlink_metadata(src)?;
    let attrs = meta.file_attributes();
    if (attrs & FILE_ATTRIBUTE_REPARSE_POINT) != 0 {
        return Err(EngineError::AlreadyReparsePoint(src.to_path_buf()));
    }
    if dst.exists() {
        return Err(EngineError::DestinationExists(dst.to_path_buf()));
    }

    let locks = check_locks(src)?;
    if !locks.is_empty() {
        return Err(EngineError::Locked(locks));
    }

    let is_dir = (attrs & FILE_ATTRIBUTE_DIRECTORY) != 0;
    let dst_str = dst.to_string_lossy();
    let src_id = db.intern_path(&src_str)?;
    let dst_id = db.intern_path(&dst_str)?;

    let tx_id = db.create_tx(tx_kind::MOVE_ONLY)?;
    let op_copy = db.add_op(tx_id, 0, op_code::COPY_DIR, Some(src_id), Some(dst_id))?;
    let op_verify = db.add_op(tx_id, 1, op_code::VERIFY_COPY, Some(src_id), Some(dst_id))?;
    let op_rm_src = db.add_op(tx_id, 2, op_code::REMOVE_BACKUP, Some(src_id), None)?;

    let copy_res = if is_dir {
        copy_dir_verified(src, dst)
    } else {
        copy_file_verified(src, dst, meta.len())
    };
    if let Err(err) = copy_res {
        cleanup_path(dst, is_dir);
        let _ = db.update_op_state(op_copy, op_state::FAILED);
        let _ = db.update_op_state(op_verify, op_state::FAILED);
        let _ = db.update_tx_status(tx_id, tx_status::FAILED);
        return Err(EngineError::Io(err));
    }
    db.update_op_state(op_copy, op_state::DONE)?;
    db.update_op_state(op_verify, op_state::DONE)?;

    let rm_res = if is_dir {
        fs::remove_dir_all(src)
    } else {
        fs::remove_file(src)
    };
    if let Err(err) = rm_res {
        let _ = db.update_op_state(op_rm_src, op_state::FAILED);
        let _ = db.update_tx_status(tx_id, tx_status::FAILED);
        return Err(EngineError::Io(err));
    }
    db.update_op_state(op_rm_src, op_state::DONE)?;
    db.update_tx_status(tx_id, tx_status::COMMITTED)?;

    Ok(tx_id)
}

pub(super) fn copy_file_verified(src: &Path, dst: &Path, expected_len: u64) -> io::Result<()> {
    if let Some(parent) = dst.parent() {
        fs::create_dir_all(parent)?;
    }
    let copied = fs::copy(src, dst)?;
    let actual_len = fs::metadata(dst)?.len();
    if copied != expected_len || actual_len != expected_len {
        return Err(io::Error::other(format!(
            "file copy verification mismatch: expected {expected_len} bytes, got {actual_len} bytes"
        )));
    }
    Ok(())
}

fn cleanup_path(path: &Path, is_dir: bool) {
    if is_dir {
        let _ = fs::remove_dir_all(path);
    } else {
        let _ = fs::remove_file(path);
    }
}

#[cfg(test)]
#[path = "rules_tests.rs"]
mod tests;
