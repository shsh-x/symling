# Symling — Development Progress

## Phase 0: Window & Shell Base (Done)
- [x] Win11 Mica backdrop + custom titlebar + CBT hook (`src/win11.rs`, `ui/titlebar.slint`)
- [x] Navigation sidebar + fixed `PageHeader` (`ui/navbar.slint`, `ui/app.slint`)
- [x] `Disks` page with live Windows drive enumeration & `ProgressIndicator` (`src/disks.rs`, `ui/disks.slint`)

---

## Phase 1: Core & AppData MVP
Goal: Safely scan `AppData`, manage whitelist in SQLite, move folders to another drive with NTFS Junctions, and roll back via compact Saga journal.

- [x] **1.1 Database Layer (`src/db/`)**
  - Add `rusqlite` (bundled) to `Cargo.toml`
  - Implement schema initialization from `docs/SCHEMA.sql` (WAL mode)
  - Implement CRUD for `paths`, `whitelist`, `watch_roots`, `tx`, `ops`, `settings`
  - **Accept:** `cargo test` passes for path interning, whitelist check, and `tx`/`ops` creation & state updates

- [x] **1.2 Filesystem Primitives (`src/fs/`)**
  - Directory scanner (recursive size, item count, junction/symlink detection via reparse points)
  - File lock checker using Windows Restart Manager (`RmStartSession` / `RmRegisterResources` / `RmGetList`)
  - NTFS Junction create / read-target / remove (without requiring Admin)
  - Safe cross-drive `copy_dir_verified`
  - **Accept:** `cargo test` passes on `tempfile` dirs (scan, create/read/remove junction, copy+verify)

- [x] **1.3 Saga Engine & Rollback (`src/engine/`)**
  - `MovePlan` builder (checks whitelist + lock status before touching disk)
  - Saga executor: `CopyDir -> VerifyCopy -> RenameBackup -> CreateJunction -> RemoveBackup`
  - `undo_last_tx()` and recovery of interrupted `Pending` transactions
  - **Accept:** `cargo test` passes for full move + junction + undo, and simulated failure rollback

- [x] **1.4a UI: `Overview`, `Symlinks`, `Settings` + `--demo` mode**
  - [x] Wire `Symlinks` page (scan `AppData`, show folders, move/link action, add/remove whitelist)
  - [x] Wire `Overview` (summary stats + recent compact journal / Undo button)
  - [x] Add `--demo` flag for testing extreme UI states (long paths, 0%/100%, errors)
  - **Accept:** `cargo check` / `cargo build` passes + visual check in app

- [x] **1.4b UI: `Settings` page**
  - Configure default target store directory (saved in `settings` table) and show DB path / app version
  - **Accept:** `cargo check` / `cargo build` passes + visual check in app

---

## Phase 2: Watchers & Auto-Sort Rules
Goal: Monitor arbitrary user-selected folders and auto-sort/move by SQLite rules.

- [x] **2.1 Rules CRUD (`src/db/`) & Rule Matcher (`src/engine/`)**
  - [x] **2.1a** `watch_roots` and `sort_rules` CRUD (`src/db/mod.rs`) with priority ordering and `ON DELETE CASCADE` tests
  - [x] **2.1b** Rule matcher & executor (`src/engine/rules.rs`) for `match_rule` (glob/ext/size, priority, whitelist override) and `apply_rule` (`MoveAndLink` & `MoveOnly`)
  - **Accept:** `cargo test` passes for priority ordering, glob/ext/size matching, whitelist override

- [x] **2.2 Background Watcher (`src/watcher/`)**
  - Directory monitoring with debounce (1-2s) and `SuppressionSet` to prevent self-trigger loops
  - **Accept:** `cargo test` passes for debounced event handling without self-loop

- [x] **2.3 UI: `Watchers` page**
  - Manage `watch_roots` and `sort_rules`, toggle active watching, run rules manually
  - **Accept:** `cargo check` / `cargo build` passes + visual check

---

## Phase 3: Install & Watch (Configurable Paths)
Goal: Launch an installer (`.exe`/`.msi`), watch configurable user/system folders during installation, and let the user Move+Link or Whitelist newly created folders after completion.

- [x] **3.1 Install & Watch Backend (`src/installer/` + `src/db/`)**
  - Store configurable install-watch root paths in `settings` (defaults: `APPDATA`, `LOCALAPPDATA`, `LocalLow`, `Documents`, `ProgramData`)
  - Launch `.exe` or `.msi` (`msiexec /i`), track process exit + support manual "Finish & Review"
  - Diff/collect newly created or modified top-level folders across configured roots
  - **Accept:** `cargo test` passes on `tempfile` roots for config persistence and folder diffing

- [x] **3.2 Install & Watch UI (`ui/installer.slint` / `Settings` + `src/main.rs`)**
  - Configurable watched-paths list (add/remove/reset defaults) + "Install & Watch" launch & review flow (Move & Link / Whitelist)
  - **Accept:** `cargo check` / `cargo build` passes + visual check in `--demo` and live mode

---

## Phase 4: Post-MVP UX, Features & WinUI 3 Polish
Goal: Slice oversized UI glue, add selective undo, tooltips, extended settings, confirmation modals, smart whitelist, and bring all screens to strict WinUI 3 / Fluent 2 polish.

- [x] **4.0 Slice `src/main.rs` into `src/app/`**
  - Extract UI glue from `src/main.rs` (2123 lines) into `src/app/{mod.rs, core.rs, watchers.rs, installer.rs, demo.rs}` with zero logic changes
- [x] **4.1 Selective History Undo (`src/engine/` + `Overview`)**
  - Support `undo_tx(tx_id)` for specific committed transactions (with safety checks for path conflicts / subsequent ops), not only `undo_last_tx()`
- [x] **4.2 Extended Settings, Hints & Hover Tooltips**
  - Expand `Settings` (behavior/safety/UI options), add concise contextual hints, and show full paths/names in tooltips on hover when truncated
- [x] **4.3 Confirmation Modals & Smart Whitelist**
  - Reusable Fluent `ConfirmDialog` for destructive/move/undo actions
  - Whitelist button on an already-linked folder offers "Restore folder back & add to whitelist"
- [ ] **4.4a Icons (`ui/assets/icons/`) & WinUI 3 Theme System**
  - Unify all UI icons into `ui/assets/icons/*.svg`, expand `ui/theme.slint` WinUI 3 surface/layer/radius tokens, and support Windows system accent color in `Auto` theme mode
- [ ] **4.4b Unified `Symlinks` (Overview + Symlinks) + `MoveDialog` + `ContextMenu` + `Custom Links`**
  - Replace `Overview` + `Symlinks` with unified `Symlinks` folder tree, `View` header filter (`Show Linked` / `Show Whitelisted`), `ContextMenu` (RMB + `...`), `MoveDialog` (pick/create subfolder in store + optional rename), physical-path tooltip, and `Custom Links` section
- [ ] **4.4c `Watchers` & `Installer` Redesign**
  - `Watchers`: `Scan` and `Add folder` in `PageHeader` (native picker), compact cards (left switch, path, `Auto` checkbox, trash icon), and modal `SortRulesDialog` with `↑`/`↓` card reordering
  - `Installer`: `Launch installer` in `PageHeader`, unified `Watched paths + Review results` tree (non-collapsible when items found), manual `Move & Link...` / `Whitelist` only
- [ ] **4.4d `History` (Advanced Mode) & `Disks` Color Tags**
  - `History` tab (gated by `Advanced mode` in `Settings`) with expandable **File Operations** and **UI & Config Changes** categories + co-dependent undo detection
  - `Disks`: per-drive color dots and source-drive dot badges with folder-count tooltips
- [ ] **4.4e `Settings` Reorganization & `Backup & Restore`**
  - Categorize `Settings` (`General` -> `Storage & Paths` -> `Behavior` -> `Backup & Restore`), including `Launch on startup` + `Start minimized` (gated by startup) and auto-scan conditions, plus selective export and mandatory drive/path mapping wizard on restore
- [ ] **4.4f Final WinUI 3 Visual Polish & `--demo` Sync**
  - Align spacing, animations, Light/Dark/Auto themes, `900x600` & maximized layouts, and `--demo` mock data across all redesigned screens

---

## Phase 5: Release Packaging & Auto-Updater
Goal: Deliver a cohesive WinUI 3 release experience after core features and UI are polished.

- [ ] **5.1 Custom WinUI 3 Installer**
  - Compact, narrow Mica/Fluent installer window (no empty square box) with an expandable bottom log drawer to view live/post-install details
- [ ] **5.2 Seamless Startup Auto-Updater**
  - Near-instant silent update on app launch for regular releases; if marked as a significant release, pause and show a concise summary of changes and UX adjustments before updating
