#![allow(dead_code)]

use crate::db::{op_code, op_state, tx_kind, tx_status, Db};
use crate::fs::{check_locks, copy_dir_verified, create_junction, remove_junction};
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
    InvalidTxRecord(String),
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
            Self::InvalidTxRecord(msg) => write!(f, "invalid transaction journal: {msg}"),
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

/// Rolls back the most recent `Committed` transaction:
/// removes the junction at `src`, restores `dst` back to `src`, removes `dst`,
/// and marks `tx` as `RolledBack`.
pub fn undo_last_tx(db: &Db) -> Result<()> {
    let tx = db
        .get_last_committed_tx()?
        .ok_or(EngineError::NoCommittedTx)?;
    let ops = db.get_tx_ops(tx.id)?;

    let junction_op = ops
        .iter()
        .find(|op| op.op == op_code::CREATE_JUNCTION)
        .ok_or_else(|| EngineError::InvalidTxRecord("missing CREATE_JUNCTION op".into()))?;

    let src_id = junction_op
        .src_id
        .ok_or_else(|| EngineError::InvalidTxRecord("missing src_id".into()))?;
    let dst_id = junction_op
        .dst_id
        .ok_or_else(|| EngineError::InvalidTxRecord("missing dst_id".into()))?;

    let src_str = db
        .get_path(src_id)?
        .ok_or_else(|| EngineError::InvalidTxRecord("src path not found in paths".into()))?;
    let dst_str = db
        .get_path(dst_id)?
        .ok_or_else(|| EngineError::InvalidTxRecord("dst path not found in paths".into()))?;

    let src = PathBuf::from(&src_str);
    let dst = PathBuf::from(&dst_str);

    remove_junction(&src)?;
    if let Err(err) = copy_dir_verified(&dst, &src) {
        // Restore junction so the user is not left with a broken link.
        let _ = fs::remove_dir_all(&src);
        let _ = create_junction(&src, &dst);
        return Err(EngineError::Io(err));
    }
    fs::remove_dir_all(&dst)?;

    for op in &ops {
        if op.state == op_state::DONE {
            db.update_op_state(op.id, op_state::REVERTED)?;
        }
    }
    db.update_tx_status(tx.id, tx_status::ROLLED_BACK)?;

    Ok(())
}

fn backup_path_for(src: &Path) -> PathBuf {
    let mut os = src.as_os_str().to_os_string();
    os.push(BACKUP_SUFFIX);
    PathBuf::from(os)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fs::read_junction_target;
    use tempfile::tempdir;

    fn seed_sample_dir(dir: &Path) {
        fs::create_dir_all(dir.join("nested")).unwrap();
        fs::write(dir.join("root.txt"), b"hello symling").unwrap();
        fs::write(dir.join("nested").join("data.bin"), vec![42u8; 256]).unwrap();
    }

    #[test]
    fn move_and_link_then_undo_last_tx() {
        let tmp = tempdir().unwrap();
        let db = Db::open_in_memory().unwrap();

        let src = tmp.path().join("AppData").join("CoolApp");
        let dst = tmp.path().join("Store").join("CoolApp");
        seed_sample_dir(&src);

        let tx_id = execute_move_and_link(&db, &src, &dst).unwrap();

        // src is now an NTFS junction pointing to dst, and backup is gone.
        let src_meta = fs::symlink_metadata(&src).unwrap();
        assert_ne!(src_meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT, 0);
        let target = read_junction_target(&src).unwrap().unwrap();
        assert_eq!(
            fs::canonicalize(&target).unwrap(),
            fs::canonicalize(&dst).unwrap()
        );
        assert!(!backup_path_for(&src).exists());
        assert_eq!(fs::read(dst.join("root.txt")).unwrap(), b"hello symling");
        assert_eq!(
            fs::read(src.join("nested").join("data.bin")).unwrap(),
            vec![42u8; 256]
        );

        let last_tx = db.get_last_committed_tx().unwrap().unwrap();
        assert_eq!(last_tx.id, tx_id);
        assert_eq!(last_tx.status, tx_status::COMMITTED);
        assert!(db
            .get_tx_ops(tx_id)
            .unwrap()
            .iter()
            .all(|o| o.state == op_state::DONE));

        // Undo restores real directory at src and removes dst.
        undo_last_tx(&db).unwrap();

        let restored_meta = fs::symlink_metadata(&src).unwrap();
        assert_eq!(
            restored_meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT,
            0
        );
        assert!(!dst.exists());
        assert_eq!(fs::read(src.join("root.txt")).unwrap(), b"hello symling");
        assert_eq!(
            fs::read(src.join("nested").join("data.bin")).unwrap(),
            vec![42u8; 256]
        );
        assert!(db.get_last_committed_tx().unwrap().is_none());
    }

    #[test]
    fn move_plan_rejects_whitelisted_path_and_recursive_child() {
        let tmp = tempdir().unwrap();
        let db = Db::open_in_memory().unwrap();

        let protected_root = tmp.path().join("AppData").join("Microsoft");
        let child = protected_root.join("Edge");
        seed_sample_dir(&child);

        db.add_whitelist(&protected_root.to_string_lossy(), true, "System")
            .unwrap();

        let dst = tmp.path().join("Store").join("Edge");
        let err = execute_move_and_link(&db, &child, &dst).unwrap_err();
        assert!(matches!(err, EngineError::Whitelisted(_)));
        assert!(!dst.exists());
    }

    #[test]
    fn move_plan_rejects_existing_junction() {
        let tmp = tempdir().unwrap();
        let db = Db::open_in_memory().unwrap();

        let src = tmp.path().join("AppData").join("AlreadyLinked");
        let dst1 = tmp.path().join("Store").join("AlreadyLinked");
        let dst2 = tmp.path().join("Store").join("AlreadyLinked2");
        seed_sample_dir(&src);

        execute_move_and_link(&db, &src, &dst1).unwrap();
        let err = execute_move_and_link(&db, &src, &dst2).unwrap_err();
        assert!(matches!(err, EngineError::AlreadyReparsePoint(_)));
    }

    #[test]
    fn junction_failure_rolls_back_backup_and_cleans_dst() {
        let tmp = tempdir().unwrap();
        let db = Db::open_in_memory().unwrap();

        let src = tmp.path().join("AppData").join("FailApp");
        let dst = tmp.path().join("Store").join("FailApp");
        seed_sample_dir(&src);

        let plan = MovePlan::prepare(&db, &src, &dst).unwrap();
        let err = execute_plan_with_junction_fn(&db, &plan, |_src, _dst| {
            Err(io::Error::new(io::ErrorKind::PermissionDenied, "simulated"))
        })
        .unwrap_err();

        assert!(matches!(err, EngineError::Io(_)));
        assert!(src.exists());
        assert_eq!(
            fs::symlink_metadata(&src).unwrap().file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT,
            0
        );
        assert_eq!(fs::read(src.join("root.txt")).unwrap(), b"hello symling");
        assert!(!dst.exists());
        assert!(!backup_path_for(&src).exists());
        assert!(db.get_last_committed_tx().unwrap().is_none());
    }
}
