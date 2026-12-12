-- Symling SQLite Schema (Single Source of Truth)
-- Recommended connection PRAGMAs:
--   PRAGMA journal_mode = WAL;
--   PRAGMA synchronous = NORMAL;
--   PRAGMA foreign_keys = ON;

-- 1. Interned filesystem paths (avoids duplicating long Windows paths in logs/rules)
CREATE TABLE IF NOT EXISTS paths (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    path       TEXT NOT NULL UNIQUE,   -- Normalized Windows path (e.g. C:\Users\...\AppData\Roaming\Foo)
    created_at INTEGER NOT NULL        -- Unix timestamp (seconds)
);

-- 2. Whitelist: folders/patterns that MUST remain physically on source drive (never moved/linked)
CREATE TABLE IF NOT EXISTS whitelist (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    path_id    INTEGER NOT NULL REFERENCES paths(id) ON DELETE CASCADE,
    recursive  INTEGER NOT NULL DEFAULT 1, -- 1 = protect subpaths too, 0 = exact path only
    reason     TEXT NOT NULL DEFAULT '',   -- Optional user/auto note (e.g. "App breaks on junction")
    created_at INTEGER NOT NULL,
    UNIQUE(path_id)
);

-- 3. Tracked root folders (AppData\Roaming, AppData\Local, or any user-selected folder)
CREATE TABLE IF NOT EXISTS watch_roots (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    path_id    INTEGER NOT NULL REFERENCES paths(id) ON DELETE CASCADE,
    enabled    INTEGER NOT NULL DEFAULT 1,
    mode       INTEGER NOT NULL DEFAULT 0, -- 0 = manual scan only, 1 = active background watcher
    created_at INTEGER NOT NULL,
    UNIQUE(path_id)
);

-- 4. Global reusable auto-sort / move rules
CREATE TABLE IF NOT EXISTS sort_rules (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    name         TEXT NOT NULL,
    match_kind   INTEGER NOT NULL,             -- 0 = folder_name_glob, 1 = file_ext, 2 = size (e.g. ">=500MB", "<100KB", or "500" MB)
    pattern      TEXT NOT NULL,                -- e.g. "*.log", "Cache*", ">=500MB", "500"
    target_dir   TEXT NOT NULL,                -- Destination base directory (e.g. D:\SymlingStore\Caches)
    action_kind  INTEGER NOT NULL DEFAULT 0,   -- 0 = move + create junction, 1 = move only (no link)
    created_at   INTEGER NOT NULL
);

-- 4b. Per-folder rule assignments and priority ordering
CREATE TABLE IF NOT EXISTS watch_root_rules (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    root_id    INTEGER NOT NULL REFERENCES watch_roots(id) ON DELETE CASCADE,
    rule_id    INTEGER NOT NULL REFERENCES sort_rules(id) ON DELETE CASCADE,
    enabled    INTEGER NOT NULL DEFAULT 1,
    priority   INTEGER NOT NULL DEFAULT 100,   -- Lower number = evaluated first
    UNIQUE(root_id, rule_id)
);

CREATE INDEX IF NOT EXISTS idx_watch_root_rules_root_prio
    ON watch_root_rules(root_id, priority ASC, rule_id ASC);

-- 5. Compact Saga Transaction Journal (for fast, reliable rollback)
-- status codes: 0 = Pending, 1 = Committed, 2 = RolledBack, 3 = Failed
-- kind codes:   0 = MoveAndLink, 1 = MoveOnly, 2 = RestoreLink, 3 = AutoSort
CREATE TABLE IF NOT EXISTS tx (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    ts         INTEGER NOT NULL,       -- Unix timestamp (seconds)
    kind       INTEGER NOT NULL,
    status     INTEGER NOT NULL DEFAULT 0
);

-- 6. Individual atomic steps inside a transaction (integer opcodes for speed & compactness)
-- op codes:
--   1 = CopyDir         (src -> dst)
--   2 = VerifyCopy      (src == dst)
--   3 = RenameBackup    (src -> dst_tmp)
--   4 = CreateJunction  (src -> target)
--   5 = CreateSymlink   (src -> target)
--   6 = RemoveBackup    (src_tmp)
--   7 = RemoveJunction  (src)
--   8 = MoveBack        (dst -> src)
-- state codes: 0 = Pending, 1 = Done, 2 = Reverted, 3 = Failed
CREATE TABLE IF NOT EXISTS ops (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    tx_id      INTEGER NOT NULL REFERENCES tx(id) ON DELETE CASCADE,
    seq        INTEGER NOT NULL,       -- Step order within tx (0, 1, 2...)
    op         INTEGER NOT NULL,
    src_id     INTEGER REFERENCES paths(id),
    dst_id     INTEGER REFERENCES paths(id),
    state      INTEGER NOT NULL DEFAULT 0
);

CREATE INDEX IF NOT EXISTS idx_ops_tx_seq ON ops(tx_id, seq);

-- 7. App settings (key-value)
CREATE TABLE IF NOT EXISTS settings (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);

-- 8. Standalone custom links outside watched roots
CREATE TABLE IF NOT EXISTS custom_redirects (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    src_path_id INTEGER NOT NULL REFERENCES paths(id) ON DELETE CASCADE,
    dst_path    TEXT NOT NULL DEFAULT '',
    created_at  INTEGER NOT NULL,
    UNIQUE(src_path_id)
);

-- 9. UI & configuration change history
-- action_kind codes:
--   0 = AddWatchRoot, 1 = RemoveWatchRoot,
--   2 = AddSortRule,  3 = RemoveSortRule,
--   4 = AddWhitelist, 5 = RemoveWhitelist,
--   6 = AddCustomLink, 7 = RemoveCustomLink
CREATE TABLE IF NOT EXISTS ui_history (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    ts          INTEGER NOT NULL,
    action_kind INTEGER NOT NULL,
    summary     TEXT NOT NULL,
    target_path TEXT NOT NULL DEFAULT '',
    meta        TEXT NOT NULL DEFAULT '',
    reverted    INTEGER NOT NULL DEFAULT 0
);

CREATE INDEX IF NOT EXISTS idx_ui_history_ts ON ui_history(id DESC);
