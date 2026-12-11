#![allow(dead_code)]

use crate::db::{op_code, op_state, tx_kind, tx_status, Db, OpRecord};
use crate::fs::{check_locks, copy_dir_verified, create_junction, read_junction_target, remove_junction};

pub mod history;
pub mod rules;
use std::fmt;
use std::fs;
use std::io;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT,
};

const BACKUP_SUFFIX: &str = ".__symling_bak";

#[derive(Debug)]
pub enum EngineError {
    Db(rusqlite::Error),
    Io(io::Error),
    Whitelisted(PathBuf),
    AlreadyReparsePoint(PathBuf),
    NotADirectory(PathBuf),
    DestinationExists(PathBuf),
    BackupExists(PathBuf),
    Locked(Vec<String>),
    NoCommittedTx,
    TxNotFound(i64),
    TxNotCommitted {
        tx_id: i64,
        status: i64,
    },
    UndoConflict(String),
    InvalidTxRecord(String),
    InvalidRule(String),
    InvalidPath(PathBuf),
    RollbackFailed {
        cause: Box<EngineError>,
        rollback_err: io::Error,
    },
}

impl fmt::Display for EngineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Db(e) => write!(f, "database error: {e}"),
            Self::Io(e) => write!(f, "filesystem error: {e}"),
            Self::Whitelisted(p) => write!(f, "path is protected by whitelist: {}", p.display()),
            Self::AlreadyReparsePoint(p) => {
                write!(f, "path is already a reparse point/junction: {}", p.display())
            }
            Self::NotADirectory(p) => write!(f, "source is not a directory: {}", p.display()),
            Self::DestinationExists(p) => {
                write!(f, "destination already exists: {}", p.display())
            }
            Self::BackupExists(p) => write!(f, "backup path already exists: {}", p.display()),
            Self::Locked(procs) => {
                write!(f, "files are locked by running processes: {}", procs.join(", "))
            }
            Self::NoCommittedTx => write!(f, "no committed transaction available to undo"),
            Self::TxNotFound(id) => write!(f, "transaction #{id} not found"),
            Self::TxNotCommitted { tx_id, status } => {
                write!(f, "transaction #{tx_id} is not committed (status {status})")
            }
            Self::UndoConflict(msg) => write!(f, "cannot undo transaction: {msg}"),
            Self::InvalidTxRecord(msg) => write!(f, "invalid transaction journal: {msg}"),
            Self::InvalidRule(msg) => write!(f, "invalid sort rule: {msg}"),
            Self::InvalidPath(p) => write!(f, "invalid path: {}", p.display()),
            Self::RollbackFailed { cause, rollback_err } => {
                write!(f, "{cause}; rollback also failed: {rollback_err}")
            }
        }
    }
}

impl std::error::Error for EngineError {}

impl From<rusqlite::Error> for EngineError {
    fn from(err: rusqlite::Error) -> Self {
        Self::Db(err)
    }
}

impl From<io::Error> for EngineError {
    fn from(err: io::Error) -> Self {
        Self::Io(err)
    }
}

pub type Result<T> = std::result::Result<T, EngineError>;

/// Validated plan for moving `src` to `dst` and replacing `src` with an NTFS junction.
#[derive(Debug, Clone)]
pub struct MovePlan {
    pub src: PathBuf,
    pub dst: PathBuf,
    pub backup: PathBuf,
}

impl MovePlan {
    /// Validates preconditions before touching the filesystem:
    /// 1) `src` (or a recursive ancestor) is not in `whitelist`;
    /// 2) `src` exists, is a directory, and is not already a reparse point / junction;
    /// 3) `dst` and backup path do not already exist;
    /// 4) no running processes hold open file locks inside `src`.
    pub fn prepare(db: &Db, src: &Path, dst: &Path) -> Result<Self> {
        let src_str = src.to_string_lossy();
        if db.is_whitelisted(&src_str)? {
            return Err(EngineError::Whitelisted(src.to_path_buf()));
        }

        let meta = fs::symlink_metadata(src)?;
        let attrs = meta.file_attributes();
        if (attrs & FILE_ATTRIBUTE_REPARSE_POINT) != 0 {
            return Err(EngineError::AlreadyReparsePoint(src.to_path_buf()));
        }
        if (attrs & FILE_ATTRIBUTE_DIRECTORY) == 0 {
            return Err(EngineError::NotADirectory(src.to_path_buf()));
        }

        if dst.exists() {
            return Err(EngineError::DestinationExists(dst.to_path_buf()));
        }

        let backup = backup_path_for(src);
        if backup.exists() {
            return Err(EngineError::BackupExists(backup));
        }

        let locks = check_locks(src)?;
        if !locks.is_empty() {
            return Err(EngineError::Locked(locks));
        }

        Ok(Self {
            src: src.to_path_buf(),
            dst: dst.to_path_buf(),
            backup,
        })
    }
}

/// Executes a transactional Move+Link Saga:
/// `CopyDir -> VerifyCopy -> RenameBackup -> CreateJunction -> RemoveBackup`.
///
/// Records `tx` and `ops` in SQLite. If `CreateJunction` fails, automatically
/// restores `backup -> src`, removes the copied `dst`, and marks `tx` as `RolledBack`.
pub fn execute_move_and_link(db: &Db, src: &Path, dst: &Path) -> Result<i64> {
    let plan = MovePlan::prepare(db, src, dst)?;
    execute_plan_with_junction_fn(db, &plan, create_junction)
}

fn execute_plan_with_junction_fn<F>(db: &Db, plan: &MovePlan, junction_fn: F) -> Result<i64>
where
    F: FnOnce(&Path, &Path) -> io::Result<()>,
{
    let src_str = plan.src.to_string_lossy();
    let dst_str = plan.dst.to_string_lossy();
    let bak_str = plan.backup.to_string_lossy();

    let src_id = db.intern_path(&src_str)?;
    let dst_id = db.intern_path(&dst_str)?;
    let bak_id = db.intern_path(&bak_str)?;

    let tx_id = db.create_tx(tx_kind::MOVE_AND_LINK)?;
    let op_copy = db.add_op(tx_id, 0, op_code::COPY_DIR, Some(src_id), Some(dst_id))?;
    let op_verify = db.add_op(tx_id, 1, op_code::VERIFY_COPY, Some(src_id), Some(dst_id))?;
    let op_backup = db.add_op(tx_id, 2, op_code::RENAME_BACKUP, Some(src_id), Some(bak_id))?;
    let op_junction = db.add_op(tx_id, 3, op_code::CREATE_JUNCTION, Some(src_id), Some(dst_id))?;
    let op_rm_bak = db.add_op(tx_id, 4, op_code::REMOVE_BACKUP, Some(bak_id), None)?;

    // Steps 1 & 2: CopyDir + VerifyCopy
    if let Err(err) = copy_dir_verified(&plan.src, &plan.dst) {
        let _ = fs::remove_dir_all(&plan.dst);
        let _ = db.update_op_state(op_copy, op_state::FAILED);
        let _ = db.update_op_state(op_verify, op_state::FAILED);
        let _ = db.update_tx_status(tx_id, tx_status::FAILED);
        return Err(EngineError::Io(err));
    }
    db.update_op_state(op_copy, op_state::DONE)?;
    db.update_op_state(op_verify, op_state::DONE)?;

    // Step 3: RenameBackup (src -> src.__symling_bak)
    if let Err(err) = fs::rename(&plan.src, &plan.backup) {
        let _ = fs::remove_dir_all(&plan.dst);
        let _ = db.update_op_state(op_backup, op_state::FAILED);
        let _ = db.update_tx_status(tx_id, tx_status::ROLLED_BACK);
        return Err(EngineError::Io(err));
    }
    db.update_op_state(op_backup, op_state::DONE)?;

    // Step 4: CreateJunction (src -> dst)
    if let Err(err) = junction_fn(&plan.src, &plan.dst) {
        let _ = db.update_op_state(op_junction, op_state::FAILED);
        if let Err(rb_err) = fs::rename(&plan.backup, &plan.src) {
            let _ = db.update_tx_status(tx_id, tx_status::FAILED);
            return Err(EngineError::RollbackFailed {
                cause: Box::new(EngineError::Io(err)),
                rollback_err: rb_err,
            });
        }
        let _ = fs::remove_dir_all(&plan.dst);
        let _ = db.update_op_state(op_backup, op_state::REVERTED);
        let _ = db.update_tx_status(tx_id, tx_status::ROLLED_BACK);
        return Err(EngineError::Io(err));
    }
    db.update_op_state(op_junction, op_state::DONE)?;

    // Step 5: RemoveBackup
    if let Err(err) = fs::remove_dir_all(&plan.backup) {
        let _ = db.update_op_state(op_rm_bak, op_state::FAILED);
        let _ = db.update_tx_status(tx_id, tx_status::FAILED);
        return Err(EngineError::Io(err));
    }
    db.update_op_state(op_rm_bak, op_state::DONE)?;
    db.update_tx_status(tx_id, tx_status::COMMITTED)?;

    Ok(tx_id)
}

/// Rolls back the most recent `Committed` transaction by delegating to [`undo_tx`].
pub fn undo_last_tx(db: &Db) -> Result<()> {
    let tx = db
        .get_last_committed_tx()?
        .ok_or(EngineError::NoCommittedTx)?;
    undo_tx(db, tx.id)?;
    Ok(())
}

/// Rolls back a specific `Committed` transaction (`tx_id`):
/// verifies status, path conflicts, and file locks before modifying disk,
/// restores `dst` back to `src`, removes `dst`, and marks `tx` as `RolledBack`.
pub fn undo_tx(db: &Db, tx_id: i64) -> Result<i64> {
    let tx = db.get_tx(tx_id)?.ok_or(EngineError::TxNotFound(tx_id))?;
    if tx.status != tx_status::COMMITTED {
        return Err(EngineError::TxNotCommitted {
            tx_id,
            status: tx.status,
        });
    }

    let ops = db.get_tx_ops(tx.id)?;
    let (src, dst, is_junction_tx) = resolve_undo_paths(db, tx.kind, &ops)?;

    let dst_meta = fs::symlink_metadata(&dst).map_err(|err| {
        if err.kind() == io::ErrorKind::NotFound {
            EngineError::UndoConflict(format!("destination no longer exists: {}", dst.display()))
        } else {
            EngineError::Io(err)
        }
    })?;
    if (dst_meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0 {
        return Err(EngineError::UndoConflict(format!(
            "destination is a reparse point/junction (possibly moved by a later transaction): {}",
            dst.display()
        )));
    }
    let dst_is_dir = (dst_meta.file_attributes() & FILE_ATTRIBUTE_DIRECTORY) != 0;

    if is_junction_tx {
        if !dst_is_dir {
            return Err(EngineError::UndoConflict(format!(
                "destination is not a directory: {}",
                dst.display()
            )));
        }
        validate_junction_src(&src, &dst)?;
    } else if fs::symlink_metadata(&src).is_ok() {
        return Err(EngineError::UndoConflict(format!(
            "source path already exists: {}",
            src.display()
        )));
    }

    let locks = check_locks(&dst)?;
    if !locks.is_empty() {
        return Err(EngineError::Locked(locks));
    }

    if is_junction_tx {
        remove_junction(&src)?;
        if let Err(err) = copy_dir_verified(&dst, &src) {
            // Restore junction so the user is not left with a broken link.
            let _ = fs::remove_dir_all(&src);
            let _ = create_junction(&src, &dst);
            return Err(EngineError::Io(err));
        }
        fs::remove_dir_all(&dst)?;
    } else if dst_is_dir {
        if let Err(err) = copy_dir_verified(&dst, &src) {
            let _ = fs::remove_dir_all(&src);
            return Err(EngineError::Io(err));
        }
        fs::remove_dir_all(&dst)?;
    } else {
        if let Err(err) = rules::copy_file_verified(&dst, &src, dst_meta.len()) {
            let _ = fs::remove_file(&src);
            return Err(EngineError::Io(err));
        }
        fs::remove_file(&dst)?;
    }

    for op in &ops {
        if op.state == op_state::DONE {
            db.update_op_state(op.id, op_state::REVERTED)?;
        }
    }
    db.update_tx_status(tx.id, tx_status::ROLLED_BACK)?;

    Ok(tx.id)
}

/// Finds the most recent `Committed` junction transaction whose source path matches `src`.
pub fn find_committed_tx_for_src(db: &Db, src: &Path) -> Result<Option<i64>> {
    let target_norm = normalize_path_cmp(src);
    let txs = db.list_recent_tx(200)?;
    for tx in txs {
        if tx.status != tx_status::COMMITTED {
            continue;
        }
        if tx.kind != tx_kind::MOVE_AND_LINK && tx.kind != tx_kind::AUTO_SORT {
            continue;
        }
        let ops = db.get_tx_ops(tx.id)?;
        if let Ok((tx_src, _, true)) = resolve_undo_paths(db, tx.kind, &ops) {
            if normalize_path_cmp(&tx_src) == target_norm {
                return Ok(Some(tx.id));
            }
        }
    }
    Ok(None)
}

/// Restores an already-linked folder back to `src` (via committed transaction undo
/// or direct junction target restoration) and adds `src` to the whitelist.
/// Returns `Ok(Some(tx_id))` when a committed transaction was rolled back, or
/// `Ok(None)` when restored directly from the junction target on disk.
pub fn restore_and_whitelist(db: &Db, src: &Path, reason: &str) -> Result<Option<i64>> {
    let tx_id = find_committed_tx_for_src(db, src)?;
    if let Some(id) = tx_id {
        undo_tx(db, id)?;
        db.add_whitelist(&src.to_string_lossy(), true, reason)?;
        return Ok(Some(id));
    }

    let target = read_junction_target(src)?.ok_or_else(|| {
        EngineError::UndoConflict(format!(
            "no committed transaction or junction target found for {}",
            src.display()
        ))
    })?;

    let target_meta = fs::symlink_metadata(&target).map_err(|err| {
        if err.kind() == io::ErrorKind::NotFound {
            EngineError::UndoConflict(format!(
                "junction target no longer exists: {}",
                target.display()
            ))
        } else {
            EngineError::Io(err)
        }
    })?;
    if (target_meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0 {
        return Err(EngineError::UndoConflict(format!(
            "junction target is itself a reparse point: {}",
            target.display()
        )));
    }
    if (target_meta.file_attributes() & FILE_ATTRIBUTE_DIRECTORY) == 0 {
        return Err(EngineError::UndoConflict(format!(
            "junction target is not a directory: {}",
            target.display()
        )));
    }

    let locks = check_locks(&target)?;
    if !locks.is_empty() {
        return Err(EngineError::Locked(locks));
    }

    remove_junction(src)?;
    if let Err(err) = copy_dir_verified(&target, src) {
        let _ = fs::remove_dir_all(src);
        let _ = create_junction(src, &target);
        return Err(EngineError::Io(err));
    }
    fs::remove_dir_all(&target)?;
    db.add_whitelist(&src.to_string_lossy(), true, reason)?;
    Ok(None)
}

fn normalize_path_cmp(path: &Path) -> String {
    path.to_string_lossy()
        .trim_end_matches(['\\', '/'])
        .to_ascii_lowercase()
}

fn resolve_undo_paths(db: &Db, kind: i64, ops: &[OpRecord]) -> Result<(PathBuf, PathBuf, bool)> {
    let (target_op_code, is_junction_tx) = match kind {
        tx_kind::MOVE_AND_LINK => (op_code::CREATE_JUNCTION, true),
        tx_kind::MOVE_ONLY => (op_code::COPY_DIR, false),
        other => {
            return Err(EngineError::InvalidTxRecord(format!(
                "unsupported transaction kind for undo: {other}"
            )));
        }
    };

    let op = ops
        .iter()
        .find(|op| op.op == target_op_code)
        .ok_or_else(|| {
            EngineError::InvalidTxRecord(format!("missing op code {target_op_code}"))
        })?;

    let src_id = op
        .src_id
        .ok_or_else(|| EngineError::InvalidTxRecord("missing src_id".into()))?;
    let dst_id = op
        .dst_id
        .ok_or_else(|| EngineError::InvalidTxRecord("missing dst_id".into()))?;

    let src_str = db
        .get_path(src_id)?
        .ok_or_else(|| EngineError::InvalidTxRecord("src path not found in paths".into()))?;
    let dst_str = db
        .get_path(dst_id)?
        .ok_or_else(|| EngineError::InvalidTxRecord("dst path not found in paths".into()))?;

    Ok((PathBuf::from(src_str), PathBuf::from(dst_str), is_junction_tx))
}

fn validate_junction_src(src: &Path, dst: &Path) -> Result<()> {
    let src_meta = fs::symlink_metadata(src).map_err(|err| {
        if err.kind() == io::ErrorKind::NotFound {
            EngineError::UndoConflict(format!(
                "expected junction at source is missing: {}",
                src.display()
            ))
        } else {
            EngineError::Io(err)
        }
    })?;

    if (src_meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) == 0 {
        return Err(EngineError::UndoConflict(format!(
            "source is no longer a junction: {}",
            src.display()
        )));
    }

    if let Some(target) = read_junction_target(src)? {
        let same_target = match (fs::canonicalize(&target), fs::canonicalize(dst)) {
            (Ok(t), Ok(d)) => t == d,
            _ => target == dst,
        };
        if !same_target {
            return Err(EngineError::UndoConflict(format!(
                "junction at {} points to {} instead of {}",
                src.display(),
                target.display(),
                dst.display()
            )));
        }
    }

    Ok(())
}

fn backup_path_for(src: &Path) -> PathBuf {
    let mut os = src.as_os_str().to_os_string();
    os.push(BACKUP_SUFFIX);
    PathBuf::from(os)
}

#[cfg(test)]
mod tests;
