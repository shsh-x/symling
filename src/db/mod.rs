// Database layer is wired into `engine/` in subsequent tasks.
#![allow(dead_code)]

pub mod backup;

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

/// Watch root mode codes matching `docs/SCHEMA.sql`.
pub mod watch_mode {
    pub const MANUAL: i64 = 0;
    pub const ACTIVE_WATCHER: i64 = 1;
}

/// Sort rule match kind codes matching `docs/SCHEMA.sql`.
pub mod match_kind {
    pub const FOLDER_NAME_GLOB: i64 = 0;
    pub const FILE_EXT: i64 = 1;
    pub const SIZE_GT_MB: i64 = 2;
}

/// Sort rule action kind codes matching `docs/SCHEMA.sql`.
pub mod action_kind {
    pub const MOVE_AND_LINK: i64 = 0;
    pub const MOVE_ONLY: i64 = 1;
}

/// UI & config history action kind codes matching `docs/SCHEMA.sql`.
pub mod ui_action_kind {
    pub const ADD_WATCH_ROOT: i64 = 0;
    pub const REMOVE_WATCH_ROOT: i64 = 1;
    pub const ADD_SORT_RULE: i64 = 2;
    pub const REMOVE_SORT_RULE: i64 = 3;
    pub const ADD_WHITELIST: i64 = 4;
    pub const REMOVE_WHITELIST: i64 = 5;
    pub const ADD_CUSTOM_LINK: i64 = 6;
    pub const REMOVE_CUSTOM_LINK: i64 = 7;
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
pub struct WatchRoot {
    pub id: i64,
    pub path_id: i64,
    pub path: String,
    pub enabled: bool,
    pub mode: i64,
    pub created_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SortRule {
    pub id: i64,
    pub name: String,
    pub match_kind: i64,
    pub pattern: String,
    pub target_dir: String,
    pub action_kind: i64,
    pub created_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RootSortRule {
    pub rule: SortRule,
    pub root_id: i64,
    pub enabled: bool,
    pub priority: i64,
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustomRedirect {
    pub id: i64,
    pub src_path_id: i64,
    pub src_path: String,
    pub dst_path: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UiHistoryEntry {
    pub id: i64,
    pub ts: i64,
    pub action_kind: i64,
    pub summary: String,
    pub target_path: String,
    pub meta: String,
    pub reverted: bool,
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
        migrate_legacy_sort_rules(&conn)?;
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

    /// Returns a transaction by `tx_id`, if present.
    pub fn get_tx(&self, tx_id: i64) -> Result<Option<TxRecord>> {
        self.conn
            .query_row(
                "SELECT id, ts, kind, status
                 FROM tx
                 WHERE id = ?1",
                params![tx_id],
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

    /// Adds or updates a tracked root folder in `watch_roots`, returning its `id`.
    pub fn add_watch_root(&self, path: &str, mode: i64) -> Result<i64> {
        let path_id = self.intern_path(path)?;
        let now = now_unix();
        self.conn.execute(
            "INSERT INTO watch_roots (path_id, mode, created_at)
             VALUES (?1, ?2, ?3)
             ON CONFLICT(path_id) DO UPDATE SET
                 mode = excluded.mode",
            params![path_id, mode, now],
        )?;
        self.conn.query_row(
            "SELECT id FROM watch_roots WHERE path_id = ?1",
            params![path_id],
            |row| row.get(0),
        )
    }

    /// Removes a tracked root folder by `id`. Returns `true` if a row was deleted.
    pub fn remove_watch_root(&self, id: i64) -> Result<bool> {
        let deleted = self.conn.execute(
            "DELETE FROM watch_roots WHERE id = ?1",
            params![id],
        )?;
        Ok(deleted > 0)
    }

    /// Enables or disables a tracked root folder by `id`.
    pub fn set_watch_root_enabled(&self, id: i64, enabled: bool) -> Result<()> {
        let flag = if enabled { 1_i64 } else { 0_i64 };
        self.conn.execute(
            "UPDATE watch_roots SET enabled = ?1 WHERE id = ?2",
            params![flag, id],
        )?;
        Ok(())
    }

    /// Lists all tracked root folders ordered by normalized path.
    pub fn list_watch_roots(&self) -> Result<Vec<WatchRoot>> {
        let mut stmt = self.conn.prepare(
            "SELECT wr.id, wr.path_id, p.path, wr.enabled, wr.mode, wr.created_at
             FROM watch_roots wr
             JOIN paths p ON p.id = wr.path_id
             ORDER BY p.path ASC",
        )?;
        let rows = stmt.query_map([], |row| {
            let enabled: i64 = row.get(3)?;
            Ok(WatchRoot {
                id: row.get(0)?,
                path_id: row.get(1)?,
                path: row.get(2)?,
                enabled: enabled != 0,
                mode: row.get(4)?,
                created_at: row.get(5)?,
            })
        })?;
        rows.collect()
    }

    /// Adds a global reusable auto-sort rule, returning its `sort_rules.id`.
    pub fn add_global_sort_rule(
        &self,
        name: &str,
        match_kind: i64,
        pattern: &str,
        target_dir: &str,
        action_kind: i64,
    ) -> Result<i64> {
        let normalized_target = normalize_path(target_dir);
        let now = now_unix();
        self.conn.execute(
            "INSERT INTO sort_rules (name, match_kind, pattern, target_dir, action_kind, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![name, match_kind, pattern, normalized_target, action_kind, now],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    /// Updates an existing global auto-sort rule by `id`. Returns `true` if a row was updated.
    pub fn update_global_sort_rule(
        &self,
        id: i64,
        name: &str,
        match_kind: i64,
        pattern: &str,
        target_dir: &str,
        action_kind: i64,
    ) -> Result<bool> {
        let normalized_target = normalize_path(target_dir);
        let updated = self.conn.execute(
            "UPDATE sort_rules
             SET name = ?1, match_kind = ?2, pattern = ?3, target_dir = ?4, action_kind = ?5
             WHERE id = ?6",
            params![name, match_kind, pattern, normalized_target, action_kind, id],
        )?;
        Ok(updated > 0)
    }

    /// Fetches a single global sort rule by `id`, if present.
    pub fn get_sort_rule(&self, id: i64) -> Result<Option<SortRule>> {
        self.conn
            .query_row(
                "SELECT id, name, match_kind, pattern, target_dir, action_kind, created_at
                 FROM sort_rules
                 WHERE id = ?1",
                params![id],
                map_sort_rule,
            )
            .optional()
    }

    /// Removes a global sort rule by `id` (cascades to `watch_root_rules`). Returns `true` if deleted.
    pub fn remove_sort_rule(&self, id: i64) -> Result<bool> {
        let deleted = self.conn.execute(
            "DELETE FROM sort_rules WHERE id = ?1",
            params![id],
        )?;
        Ok(deleted > 0)
    }

    /// Lists all global sort rules ordered by `id ASC`.
    pub fn list_all_sort_rules(&self) -> Result<Vec<SortRule>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, name, match_kind, pattern, target_dir, action_kind, created_at
             FROM sort_rules
             ORDER BY id ASC",
        )?;
        let rows = stmt.query_map([], map_sort_rule)?;
        rows.collect()
    }

    /// Assigns or updates a global rule for `root_id` with the given `enabled` flag and `priority`.
    pub fn assign_rule_to_root(
        &self,
        root_id: i64,
        rule_id: i64,
        enabled: bool,
        priority: i64,
    ) -> Result<()> {
        let flag = if enabled { 1_i64 } else { 0_i64 };
        self.conn.execute(
            "INSERT INTO watch_root_rules (root_id, rule_id, enabled, priority)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(root_id, rule_id) DO UPDATE SET
                 enabled = excluded.enabled,
                 priority = excluded.priority",
            params![root_id, rule_id, flag, priority],
        )?;
        Ok(())
    }

    /// Removes a rule assignment from `root_id`. Returns `true` if a row was deleted.
    pub fn unassign_rule_from_root(&self, root_id: i64, rule_id: i64) -> Result<bool> {
        let deleted = self.conn.execute(
            "DELETE FROM watch_root_rules WHERE root_id = ?1 AND rule_id = ?2",
            params![root_id, rule_id],
        )?;
        Ok(deleted > 0)
    }

    /// Enables or disables a global rule for `root_id`, creating the assignment if missing.
    pub fn set_root_rule_enabled(&self, root_id: i64, rule_id: i64, enabled: bool) -> Result<()> {
        let flag = if enabled { 1_i64 } else { 0_i64 };
        let updated = self.conn.execute(
            "UPDATE watch_root_rules SET enabled = ?1 WHERE root_id = ?2 AND rule_id = ?3",
            params![flag, root_id, rule_id],
        )?;
        if updated == 0 && enabled {
            let prio = self.next_sort_rule_priority(root_id)?;
            self.assign_rule_to_root(root_id, rule_id, true, prio)?;
        }
        Ok(())
    }

    /// Lists all rules assigned to `root_id` ordered by `watch_root_rules.priority ASC, rule_id ASC`.
    pub fn list_sort_rules_for_root(&self, root_id: i64) -> Result<Vec<RootSortRule>> {
        let mut stmt = self.conn.prepare(
            "SELECT sr.id, sr.name, sr.match_kind, sr.pattern, sr.target_dir, sr.action_kind, sr.created_at,
                    wrr.root_id, wrr.enabled, wrr.priority
             FROM watch_root_rules wrr
             JOIN sort_rules sr ON sr.id = wrr.rule_id
             WHERE wrr.root_id = ?1
             ORDER BY wrr.priority ASC, wrr.rule_id ASC",
        )?;
        let rows = stmt.query_map(params![root_id], map_root_sort_rule)?;
        rows.collect()
    }

    /// Lists all per-root rule assignments across all roots.
    pub fn list_all_root_sort_rules(&self) -> Result<Vec<RootSortRule>> {
        let mut stmt = self.conn.prepare(
            "SELECT sr.id, sr.name, sr.match_kind, sr.pattern, sr.target_dir, sr.action_kind, sr.created_at,
                    wrr.root_id, wrr.enabled, wrr.priority
             FROM watch_root_rules wrr
             JOIN sort_rules sr ON sr.id = wrr.rule_id
             ORDER BY wrr.root_id ASC, wrr.priority ASC, wrr.rule_id ASC",
        )?;
        let rows = stmt.query_map([], map_root_sort_rule)?;
        rows.collect()
    }

    /// Returns the next conflict-free priority (`max + 10`, or `10` if empty) for `root_id`.
    pub fn next_sort_rule_priority(&self, root_id: i64) -> Result<i64> {
        let max_prio: Option<i64> = self.conn.query_row(
            "SELECT MAX(priority) FROM watch_root_rules WHERE root_id = ?1",
            params![root_id],
            |row| row.get(0),
        )?;
        Ok(max_prio.unwrap_or(0) + 10)
    }

    /// Moves `rule_id` up or down within `root_id` and recomputes sequential priorities
    /// (`10, 20, 30, ...`) in `watch_root_rules`. Returns `true` if moved.
    pub fn reorder_root_sort_rule(
        &self,
        root_id: i64,
        rule_id: i64,
        move_up: bool,
    ) -> Result<bool> {
        let mut rules = self.list_sort_rules_for_root(root_id)?;
        let Some(idx) = rules.iter().position(|r| r.rule.id == rule_id) else {
            return Ok(false);
        };
        let target_idx = if move_up {
            if idx == 0 {
                return Ok(false);
            }
            idx - 1
        } else {
            if idx + 1 >= rules.len() {
                return Ok(false);
            }
            idx + 1
        };
        rules.swap(idx, target_idx);

        self.conn.execute_batch("BEGIN IMMEDIATE;")?;
        let update_res = (|| -> Result<()> {
            let mut stmt = self.conn.prepare(
                "UPDATE watch_root_rules SET priority = ?1 WHERE root_id = ?2 AND rule_id = ?3",
            )?;
            for (i, entry) in rules.iter().enumerate() {
                let prio = ((i as i64) + 1) * 10;
                stmt.execute(params![prio, root_id, entry.rule.id])?;
            }
            Ok(())
        })();
        match update_res {
            Ok(()) => {
                self.conn.execute_batch("COMMIT;")?;
                Ok(true)
            }
            Err(e) => {
                let _ = self.conn.execute_batch("ROLLBACK;");
                Err(e)
            }
        }
    }

    /// Adds or updates a standalone custom link in `custom_redirects`, returning its `id`.
    pub fn add_custom_redirect(&self, src_path: &str, dst_path: &str) -> Result<i64> {
        let src_path_id = self.intern_path(src_path)?;
        let normalized_dst = normalize_path(dst_path);
        let now = now_unix();
        self.conn.execute(
            "INSERT INTO custom_redirects (src_path_id, dst_path, created_at)
             VALUES (?1, ?2, ?3)
             ON CONFLICT(src_path_id) DO UPDATE SET
                 dst_path = excluded.dst_path",
            params![src_path_id, normalized_dst, now],
        )?;
        self.conn.query_row(
            "SELECT id FROM custom_redirects WHERE src_path_id = ?1",
            params![src_path_id],
            |row| row.get(0),
        )
    }

    /// Removes a standalone custom link by `src_path`. Returns `true` if deleted.
    pub fn remove_custom_redirect(&self, src_path: &str) -> Result<bool> {
        let normalized = normalize_path(src_path);
        let deleted = self.conn.execute(
            "DELETE FROM custom_redirects
             WHERE src_path_id = (SELECT id FROM paths WHERE path = ?1)",
            params![normalized],
        )?;
        Ok(deleted > 0)
    }

    /// Lists all standalone custom links ordered by source path.
    pub fn list_custom_redirects(&self) -> Result<Vec<CustomRedirect>> {
        let mut stmt = self.conn.prepare(
            "SELECT cr.id, cr.src_path_id, p.path, cr.dst_path, cr.created_at
             FROM custom_redirects cr
             JOIN paths p ON p.id = cr.src_path_id
             ORDER BY p.path ASC",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(CustomRedirect {
                id: row.get(0)?,
                src_path_id: row.get(1)?,
                src_path: row.get(2)?,
                dst_path: row.get(3)?,
                created_at: row.get(4)?,
            })
        })?;
        rows.collect()
    }

    /// Records a UI or configuration change in `ui_history`, returning its `id`.
    pub fn record_ui_history(
        &self,
        action_kind: i64,
        summary: &str,
        target_path: &str,
        meta: &str,
    ) -> Result<i64> {
        let now = now_unix();
        let norm_target = if target_path.trim().is_empty() {
            String::new()
        } else {
            normalize_path(target_path)
        };
        self.conn.execute(
            "INSERT INTO ui_history (ts, action_kind, summary, target_path, meta, reverted)
             VALUES (?1, ?2, ?3, ?4, ?5, 0)",
            params![now, action_kind, summary, norm_target, meta],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    /// Lists up to `limit` most recent `ui_history` entries ordered newest-first.
    pub fn list_ui_history(&self, limit: usize) -> Result<Vec<UiHistoryEntry>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, ts, action_kind, summary, target_path, meta, reverted
             FROM ui_history
             ORDER BY id DESC
             LIMIT ?1",
        )?;
        let rows = stmt.query_map(params![limit as i64], map_ui_history)?;
        rows.collect()
    }

    /// Returns a single `ui_history` entry by `id`, if present.
    pub fn get_ui_history(&self, id: i64) -> Result<Option<UiHistoryEntry>> {
        self.conn
            .query_row(
                "SELECT id, ts, action_kind, summary, target_path, meta, reverted
                 FROM ui_history
                 WHERE id = ?1",
                params![id],
                map_ui_history,
            )
            .optional()
    }

    /// Marks a `ui_history` entry as `reverted` (or un-reverted).
    pub fn mark_ui_history_reverted(&self, id: i64, reverted: bool) -> Result<()> {
        let flag = if reverted { 1_i64 } else { 0_i64 };
        self.conn.execute(
            "UPDATE ui_history SET reverted = ?1 WHERE id = ?2",
            params![flag, id],
        )?;
        Ok(())
    }
}

fn map_ui_history(row: &rusqlite::Row<'_>) -> Result<UiHistoryEntry> {
    let reverted: i64 = row.get(6)?;
    Ok(UiHistoryEntry {
        id: row.get(0)?,
        ts: row.get(1)?,
        action_kind: row.get(2)?,
        summary: row.get(3)?,
        target_path: row.get(4)?,
        meta: row.get(5)?,
        reverted: reverted != 0,
    })
}

fn migrate_legacy_sort_rules(conn: &Connection) -> Result<()> {
    let has_root_id: bool = conn
        .prepare("PRAGMA table_info(sort_rules)")?
        .query_map([], |row| row.get::<_, String>(1))?
        .filter_map(|r| r.ok())
        .any(|col| col == "root_id");
    if !has_root_id {
        return Ok(());
    }

    conn.execute_batch("PRAGMA foreign_keys = OFF;")?;
    let res = conn.execute_batch(
        "BEGIN IMMEDIATE;
         INSERT OR IGNORE INTO watch_root_rules (root_id, rule_id, enabled, priority)
         SELECT root_id, id, enabled, priority FROM sort_rules;
         CREATE TABLE sort_rules_new (
             id          INTEGER PRIMARY KEY AUTOINCREMENT,
             name        TEXT NOT NULL,
             match_kind  INTEGER NOT NULL,
             pattern     TEXT NOT NULL,
             target_dir  TEXT NOT NULL,
             action_kind INTEGER NOT NULL DEFAULT 0,
             created_at  INTEGER NOT NULL
         );
         INSERT INTO sort_rules_new (id, name, match_kind, pattern, target_dir, action_kind, created_at)
         SELECT id, name, match_kind, pattern, target_dir, action_kind, created_at FROM sort_rules;
         DROP TABLE sort_rules;
         ALTER TABLE sort_rules_new RENAME TO sort_rules;
         COMMIT;",
    );
    let _ = conn.execute_batch("PRAGMA foreign_keys = ON;");
    res
}

fn map_sort_rule(row: &rusqlite::Row<'_>) -> Result<SortRule> {
    Ok(SortRule {
        id: row.get(0)?,
        name: row.get(1)?,
        match_kind: row.get(2)?,
        pattern: row.get(3)?,
        target_dir: row.get(4)?,
        action_kind: row.get(5)?,
        created_at: row.get(6)?,
    })
}

fn map_root_sort_rule(row: &rusqlite::Row<'_>) -> Result<RootSortRule> {
    let enabled: i64 = row.get(8)?;
    Ok(RootSortRule {
        rule: map_sort_rule(row)?,
        root_id: row.get(7)?,
        enabled: enabled != 0,
        priority: row.get(9)?,
    })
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
mod tests;
