// Database layer is wired into `engine/` in subsequent tasks.
#![allow(dead_code)]

use rusqlite::{params, Connection, OptionalExtension, Result};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

const SCHEMA_SQL: &str = include_str!("../../docs/SCHEMA.sql");

/// Transaction status codes matching `docs/SCHEMA.sql`.
pub mod tx_status {
    pub const PENDING: i64 = 0;
    pub const COMMITTED: i64 = 1;
    pub const ROLLED_BACK: i64 = 2;
    pub const FAILED: i64 = 3;
}

/// Transaction kind codes matching `docs/SCHEMA.sql`.
pub mod tx_kind {
    pub const MOVE_AND_LINK: i64 = 0;
    pub const MOVE_ONLY: i64 = 1;
    pub const RESTORE_LINK: i64 = 2;
    pub const AUTO_SORT: i64 = 3;
}

/// Operation codes matching `docs/SCHEMA.sql`.
pub mod op_code {
    pub const COPY_DIR: i64 = 1;
    pub const VERIFY_COPY: i64 = 2;
    pub const RENAME_BACKUP: i64 = 3;
    pub const CREATE_JUNCTION: i64 = 4;
    pub const CREATE_SYMLINK: i64 = 5;
    pub const REMOVE_BACKUP: i64 = 6;
    pub const REMOVE_JUNCTION: i64 = 7;
    pub const MOVE_BACK: i64 = 8;
}

/// Operation state codes matching `docs/SCHEMA.sql`.
pub mod op_state {
    pub const PENDING: i64 = 0;
    pub const DONE: i64 = 1;
    pub const REVERTED: i64 = 2;
    pub const FAILED: i64 = 3;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WhitelistEntry {
    pub id: i64,
    pub path_id: i64,
    pub path: String,
    pub recursive: bool,
    pub reason: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TxRecord {
    pub id: i64,
    pub ts: i64,
    pub kind: i64,
    pub status: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpRecord {
    pub id: i64,
    pub tx_id: i64,
    pub seq: i64,
    pub op: i64,
    pub src_id: Option<i64>,
    pub dst_id: Option<i64>,
    pub state: i64,
}

pub struct Db {
    conn: Connection,
}

impl Db {
    /// Opens (or creates) a SQLite database at `path`, applies WAL/FK PRAGMAs,
    /// and initializes the schema from `docs/SCHEMA.sql`.
    pub fn open<P: AsRef<Path>>(path: P) -> Result<Self> {
        let conn = Connection::open(path)?;
        Self::init(conn)
    }

    /// Opens an in-memory SQLite database initialized with `docs/SCHEMA.sql`.
    pub fn open_in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory()?;
        Self::init(conn)
    }

    fn init(conn: Connection) -> Result<Self> {
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             PRAGMA foreign_keys = ON;",
        )?;
        conn.execute_batch(SCHEMA_SQL)?;
        Ok(Self { conn })
    }

    /// Normalizes and interns a filesystem path in `paths`, returning its `id`.
    pub fn intern_path(&self, path: &str) -> Result<i64> {
        let normalized = normalize_path(path);
        let now = now_unix();
        self.conn.execute(
            "INSERT OR IGNORE INTO paths (path, created_at) VALUES (?1, ?2)",
            params![normalized, now],
        )?;
        self.conn.query_row(
            "SELECT id FROM paths WHERE path = ?1",
            params![normalized],
            |row| row.get(0),
        )
    }

    /// Resolves an interned path `id` back to its stored string, if present.
    pub fn get_path(&self, id: i64) -> Result<Option<String>> {
        self.conn
            .query_row(
                "SELECT path FROM paths WHERE id = ?1",
                params![id],
                |row| row.get(0),
            )
            .optional()
    }

    /// Adds or updates a whitelist entry for `path`, returning the `whitelist.id`.
    pub fn add_whitelist(&self, path: &str, recursive: bool, reason: &str) -> Result<i64> {
        let path_id = self.intern_path(path)?;
        let now = now_unix();
        let rec = if recursive { 1_i64 } else { 0_i64 };
        self.conn.execute(
            "INSERT INTO whitelist (path_id, recursive, reason, created_at)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(path_id) DO UPDATE SET
                 recursive = excluded.recursive,
                 reason = excluded.reason",
            params![path_id, rec, reason, now],
        )?;
        self.conn.query_row(
            "SELECT id FROM whitelist WHERE path_id = ?1",
            params![path_id],
            |row| row.get(0),
        )
    }

    /// Removes `path` from the whitelist. Returns `true` if an entry was deleted.
    pub fn remove_whitelist(&self, path: &str) -> Result<bool> {
        let normalized = normalize_path(path);
        let deleted = self.conn.execute(
            "DELETE FROM whitelist
             WHERE path_id = (SELECT id FROM paths WHERE path = ?1)",
            params![normalized],
        )?;
        Ok(deleted > 0)
    }

    /// Lists all whitelist entries ordered by path.
    pub fn list_whitelist(&self) -> Result<Vec<WhitelistEntry>> {
        let mut stmt = self.conn.prepare(
            "SELECT w.id, w.path_id, p.path, w.recursive, w.reason, w.created_at
             FROM whitelist w
             JOIN paths p ON p.id = w.path_id
             ORDER BY p.path ASC",
        )?;
        let rows = stmt.query_map([], |row| {
            let rec: i64 = row.get(3)?;
            Ok(WhitelistEntry {
                id: row.get(0)?,
                path_id: row.get(1)?,
                path: row.get(2)?,
                recursive: rec != 0,
                reason: row.get(4)?,
                created_at: row.get(5)?,
            })
        })?;
        rows.collect()
    }

    /// Checks whether `path` is protected by the whitelist, accounting for
    /// `recursive = 1` ancestor entries (case-insensitive for Windows paths).
    pub fn is_whitelisted(&self, path: &str) -> Result<bool> {
        let target = normalize_path(path).to_lowercase();
        let mut stmt = self.conn.prepare(
            "SELECT p.path, w.recursive
             FROM whitelist w
             JOIN paths p ON p.id = w.path_id",
        )?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            let raw_wl: String = row.get(0)?;
            let recursive: i64 = row.get(1)?;
            let wl = normalize_path(&raw_wl).to_lowercase();

            if target == wl {
                return Ok(true);
            }
            if recursive != 0 && is_subpath(&target, &wl) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Creates a new Saga transaction in `Pending` status and returns its `tx.id`.
    pub fn create_tx(&self, kind: i64) -> Result<i64> {
        let now = now_unix();
        self.conn.execute(
            "INSERT INTO tx (ts, kind, status) VALUES (?1, ?2, ?3)",
            params![now, kind, tx_status::PENDING],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    /// Appends an atomic operation step to transaction `tx_id`, returning its `ops.id`.
    pub fn add_op(
        &self,
        tx_id: i64,
        seq: i64,
        op: i64,
        src_id: Option<i64>,
        dst_id: Option<i64>,
    ) -> Result<i64> {
        self.conn.execute(
            "INSERT INTO ops (tx_id, seq, op, src_id, dst_id, state)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![tx_id, seq, op, src_id, dst_id, op_state::PENDING],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    /// Updates the `state` of an operation step.
    pub fn update_op_state(&self, op_id: i64, state: i64) -> Result<()> {
        self.conn.execute(
            "UPDATE ops SET state = ?1 WHERE id = ?2",
            params![state, op_id],
        )?;
        Ok(())
    }

    /// Updates the `status` of a transaction.
    pub fn update_tx_status(&self, tx_id: i64, status: i64) -> Result<()> {
        self.conn.execute(
            "UPDATE tx SET status = ?1 WHERE id = ?2",
            params![status, tx_id],
        )?;
        Ok(())
    }

    /// Returns the most recent transaction with `Committed` status, if any.
    pub fn get_last_committed_tx(&self) -> Result<Option<TxRecord>> {
        self.conn
            .query_row(
                "SELECT id, ts, kind, status
                 FROM tx
                 WHERE status = ?1
                 ORDER BY id DESC
                 LIMIT 1",
                params![tx_status::COMMITTED],
                |row| {
                    Ok(TxRecord {
                        id: row.get(0)?,
                        ts: row.get(1)?,
                        kind: row.get(2)?,
                        status: row.get(3)?,
                    })
                },
            )
            .optional()
    }

    /// Returns up to `limit` most recent transactions ordered newest-first.
    pub fn list_recent_tx(&self, limit: usize) -> Result<Vec<TxRecord>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, ts, kind, status
             FROM tx
             ORDER BY id DESC
             LIMIT ?1",
        )?;
        let rows = stmt.query_map(params![limit as i64], |row| {
            Ok(TxRecord {
                id: row.get(0)?,
                ts: row.get(1)?,
                kind: row.get(2)?,
                status: row.get(3)?,
            })
        })?;
        rows.collect()
    }

    /// Counts transactions currently in `Committed` status.
    pub fn count_committed_tx(&self) -> Result<i64> {
        self.conn.query_row(
            "SELECT COUNT(*) FROM tx WHERE status = ?1",
            params![tx_status::COMMITTED],
            |row| row.get(0),
        )
    }

    /// Returns all operations belonging to `tx_id` ordered by `seq`.
    pub fn get_tx_ops(&self, tx_id: i64) -> Result<Vec<OpRecord>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, tx_id, seq, op, src_id, dst_id, state
             FROM ops
             WHERE tx_id = ?1
             ORDER BY seq ASC, id ASC",
        )?;
        let rows = stmt.query_map(params![tx_id], |row| {
            Ok(OpRecord {
                id: row.get(0)?,
                tx_id: row.get(1)?,
                seq: row.get(2)?,
                op: row.get(3)?,
                src_id: row.get(4)?,
                dst_id: row.get(5)?,
                state: row.get(6)?,
            })
        })?;
        rows.collect()
    }

    /// Reads a setting value by `key` from `settings`, returning `None` if absent.
    pub fn get_setting(&self, key: &str) -> Result<Option<String>> {
        self.conn
            .query_row(
                "SELECT value FROM settings WHERE key = ?1",
                params![key],
                |row| row.get(0),
            )
            .optional()
    }

    /// Inserts or updates a setting value in `settings`.
    pub fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }
}

/// Normalizes a Windows path: converts `/` to `\`, collapses duplicate separators
/// (preserving UNC `\\` prefix), and trims trailing `\` except for drive roots (`C:\`).
fn normalize_path(path: &str) -> String {
    let trimmed = path.trim().replace('/', "\\");
    if trimmed.is_empty() {
        return String::new();
    }

    let is_unc = trimmed.starts_with("\\\\");
    let mut out = String::with_capacity(trimmed.len());
    let mut prev_sep = false;

    for (idx, ch) in trimmed.chars().enumerate() {
        if ch == '\\' {
            if is_unc && idx < 2 {
                out.push('\\');
                prev_sep = idx == 1;
            } else if !prev_sep {
                out.push('\\');
                prev_sep = true;
            }
        } else {
            out.push(ch);
            prev_sep = false;
        }
    }

    // Strip trailing '\' unless it's a drive root like "C:\" or bare "\\".
    while out.len() > 3 && out.ends_with('\\') {
        out.pop();
    }
    if out.len() == 2 && out.ends_with('\\') && !is_unc {
        out.pop();
    }
    out
}

fn is_subpath(target: &str, ancestor: &str) -> bool {
    if ancestor.is_empty() {
        return false;
    }
    if ancestor.ends_with('\\') {
        target.starts_with(ancestor)
    } else {
        target.starts_with(ancestor) && target.as_bytes().get(ancestor.len()) == Some(&b'\\')
    }
}

fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn intern_path_is_idempotent_and_normalized() {
        let db = Db::open_in_memory().unwrap();
        let id1 = db.intern_path("C:/Users/Alice/AppData/Roaming/Foo/").unwrap();
        let id2 = db.intern_path(r"C:\Users\Alice\AppData\Roaming\Foo").unwrap();
        let id3 = db.intern_path(r"C:\Users\Alice\AppData\Roaming\Bar").unwrap();

        assert_eq!(id1, id2);
        assert_ne!(id1, id3);
        assert_eq!(
            db.get_path(id1).unwrap().as_deref(),
            Some(r"C:\Users\Alice\AppData\Roaming\Foo")
        );
    }

    #[test]
    fn whitelist_crud_and_recursive_matching() {
        let db = Db::open_in_memory().unwrap();

        let rec_path = r"C:\Users\Alice\AppData\Local\Microsoft";
        let exact_path = r"C:\Users\Alice\AppData\Roaming\ExactOnly";

        db.add_whitelist(rec_path, true, "System component").unwrap();
        db.add_whitelist(exact_path, false, "Exact folder only").unwrap();

        // Exact matches (case-insensitive on Windows)
        assert!(db.is_whitelisted(rec_path).unwrap());
        assert!(db.is_whitelisted(r"c:\users\alice\appdata\local\microsoft").unwrap());
        assert!(db.is_whitelisted(exact_path).unwrap());

        // Subpath under recursive entry -> protected
        assert!(db
            .is_whitelisted(r"C:\Users\Alice\AppData\Local\Microsoft\Edge\User Data")
            .unwrap());

        // Sibling prefix must NOT match ("MicrosoftEdge" != "Microsoft\...")
        assert!(!db
            .is_whitelisted(r"C:\Users\Alice\AppData\Local\MicrosoftEdge")
            .unwrap());

        // Subpath under non-recursive entry -> NOT protected
        assert!(!db
            .is_whitelisted(r"C:\Users\Alice\AppData\Roaming\ExactOnly\Sub")
            .unwrap());

        let entries = db.list_whitelist().unwrap();
        assert_eq!(entries.len(), 2);

        assert!(db.remove_whitelist(exact_path).unwrap());
        assert!(!db.remove_whitelist(exact_path).unwrap());
        assert!(!db.is_whitelisted(exact_path).unwrap());
    }

    #[test]
    fn saga_journal_tx_and_ops_lifecycle() {
        let db = Db::open_in_memory().unwrap();
        let src_id = db.intern_path(r"C:\Users\Alice\AppData\Roaming\BigApp").unwrap();
        let dst_id = db.intern_path(r"D:\SymlingStore\BigApp").unwrap();

        assert!(db.get_last_committed_tx().unwrap().is_none());

        let tx1 = db.create_tx(tx_kind::MOVE_AND_LINK).unwrap();
        let op1 = db
            .add_op(tx1, 0, op_code::COPY_DIR, Some(src_id), Some(dst_id))
            .unwrap();
        let op2 = db
            .add_op(tx1, 1, op_code::CREATE_JUNCTION, Some(src_id), Some(dst_id))
            .unwrap();

        db.update_op_state(op1, op_state::DONE).unwrap();
        db.update_op_state(op2, op_state::DONE).unwrap();
        db.update_tx_status(tx1, tx_status::COMMITTED).unwrap();

        // Create a second pending tx that must not shadow the last committed tx.
        let tx2 = db.create_tx(tx_kind::MOVE_ONLY).unwrap();
        let _op3 = db
            .add_op(tx2, 0, op_code::COPY_DIR, Some(src_id), Some(dst_id))
            .unwrap();

        let last_committed = db.get_last_committed_tx().unwrap().unwrap();
        assert_eq!(last_committed.id, tx1);
        assert_eq!(last_committed.kind, tx_kind::MOVE_AND_LINK);
        assert_eq!(last_committed.status, tx_status::COMMITTED);

        let ops = db.get_tx_ops(tx1).unwrap();
        assert_eq!(ops.len(), 2);
        assert_eq!(ops[0].seq, 0);
        assert_eq!(ops[0].op, op_code::COPY_DIR);
        assert_eq!(ops[0].state, op_state::DONE);
        assert_eq!(ops[1].seq, 1);
        assert_eq!(ops[1].op, op_code::CREATE_JUNCTION);
        assert_eq!(ops[1].state, op_state::DONE);
    }

    #[test]
    fn settings_get_and_set_roundtrip() {
        let db = Db::open_in_memory().unwrap();
        assert_eq!(db.get_setting("default_target_dir").unwrap(), None);

        db.set_setting("default_target_dir", r"D:\SymlingStore")
            .unwrap();
        assert_eq!(
            db.get_setting("default_target_dir").unwrap().as_deref(),
            Some(r"D:\SymlingStore")
        );

        db.set_setting("default_target_dir", r"E:\Archive")
            .unwrap();
        assert_eq!(
            db.get_setting("default_target_dir").unwrap().as_deref(),
            Some(r"E:\Archive")
        );
    }
}
