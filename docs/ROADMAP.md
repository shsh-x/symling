# Symling — Project Roadmap

> **Feature Freeze for v1.0.0:** Phases 0–4.5 are complete. Do not add new app features until Phase 5 (packaging, updater, CI/CD, and v1.0.0 release) is shipped. New feature ideas go into **Post-1.0 Backlog**.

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
- [x] **4.4a Icons (`ui/assets/icons/`) & WinUI 3 Theme System**
  - Unify all UI icons into `ui/assets/icons/*.svg`, expand `ui/theme.slint` WinUI 3 surface/layer/radius tokens, and support Windows system accent color in `Auto` theme mode
- [x] **4.4b Unified `Symlinks` (Overview + Symlinks) + `MoveDialog` + `ContextMenu` + `Custom Links`**
  - Replace `Overview` + `Symlinks` with unified `Symlinks` folder tree, `View` header filter (`Show Linked` / `Show Whitelisted`), `ContextMenu` (RMB + `...`), `MoveDialog` (pick/create subfolder in store + optional rename), physical-path tooltip, and `Custom Links` section
- [x] **4.4c `Watchers` & `Installer` Redesign**
  - `Watchers`: `Scan` and `Add folder` in `PageHeader` (native picker), compact cards (left switch, path, `Auto` checkbox, trash icon), and modal `SortRulesDialog` with `↑`/`↓` card reordering
  - `Installer`: `Launch installer` in `PageHeader`, unified `Watched paths + Review results` tree (non-collapsible when items found), manual `Move & Link...` / `Whitelist` only
- [x] **4.4d `History` (Advanced Mode) & `Disks` Color Tags**
  - `History` tab (gated by `Advanced mode` in `Settings`) with expandable **File Operations** and **UI & Config Changes** categories + co-dependent undo detection
  - `Disks`: per-drive color dots and source-drive dot badges with folder-count tooltips
- [x] **4.4e `Symlinks` Explorer Tree, `Installer` Cleanup, Button Sizing & `--demo` Title**
  - Fix vertically stretched buttons (`height: 32px`) in `PageHeader` and cards; remove all demo banners and display `"Symling (DEMO MODE)"` in titlebar when `--demo` is active
- [x] **4.5 Watcher/Link Polish & Tooltip Glyph Fix**
  - Skip disabled watch roots in `Symlinks` roots & **Scan**; distinguish Symling-managed vs external/Windows links in `FolderTreeItem` & `ContextMenu` (`Restore & Whitelist` vs direct `Whitelist`); filter OS legacy `Hidden|System|ReparsePoint` junctions in `scan_dir`; replace `↳` tooltip glyph with `-> `
  - `Symlinks`: compact single-line Explorer-style rows (no colored pill badges), `Scan` + `Add custom` in `PageHeader`, hide empty roots by default (`Show empty roots` in `View`), keep roots with `<= 5` folders non-collapsible (configurable in `4.4g`)
  - `Installer`: keep empty roots visible, remove inline root-editing controls (moved to `Settings` in `4.4g`)
- [x] **4.4f `Watchers` Global `Configure rules` & Per-Folder `Rules` Split**
  - Remove `Scan` from `Watchers` header; add **`Configure rules`** button in `PageHeader` for global rule CRUD (create, rename, edit parameters, delete)
  - Per-folder **`Rules (N)`** button opens a modal to enable/disable global rules for that folder and reorder priority (`↑`/`↓`) via `watch_root_rules`
- [x] **4.4g `Settings` Reorganization, `Backup & Restore` & WinUI 3 Accents**
  - Categorize `Settings` (`General` -> `Storage & Paths` -> `Behavior` -> `Backup & Restore`), add `Installer` watched-roots editor, `Allow collapsing roots with < 5 folders`, auto-scan conditions, `Launch on startup` + `Start minimized` (gated by startup), and selective Backup + drive-mapping Restore wizard
  - Fix `Button` (`primary`), `CheckBox`, and `Switch` so they follow `Theme.accent` across `Auto`, `Light`, and `Dark` modes
- [x] **4.4h Code Architecture, `docs/UI_GUIDELINES.md` & Shared UI Components**
  - Refactor/split oversized Rust files (`src/app/core.rs`, `src/app/demo.rs`, `src/db/backup.rs`) and align `ui/navbar.slint` / `ui/app.slint` tab order
  - Extract shared `ui/components/` (`HeaderButton`, `HeaderToast`, `ModalDialog`, `FolderTree`) and enforce `docs/UI_GUIDELINES.md`
- [x] **4.4i Unified `FolderTree`, `HeaderToast`, `ModalDialog` (`Esc`), `Disks` Compact View & App Icon**
  - Switch `Symlinks` & `Installer` to unified `FolderTree` (even `32px` rows, crisp `folder_linked_20.svg`), move status banners into animated `HeaderToast`, unify opaque modals with `Esc` (including `ContextMenu` and `View` flyout), use `HeaderButton` in `PageHeader`
  - Compact `Disks` layout (drive icon `drive_filled_20.svg` carries color, type next to name, `%` top-right, progress bar under name, rounded `N from X:` badge at bottom-right); remove `Auto-start watchers` and `Language` row; rename themes (`Auto (System)`, `Light (Blue accent)`, `Dark (Blue accent)`); embed `ui/assets/symling.ico` via `winres` in `build.rs`
- [x] **4.4j Two-Step Rule Builder, Dual-Tier Tooltips & First-Run Setup Wizard**
  - Two-step `Configure rules` modal (`+ New rule` / `Edit` -> builder screen with `<- Back`, size operators `>`, `>=`, `<`, `<=` and units `KB`/`MB`/`GB`, inline hints)
  - Hybrid delayed (~450ms) tooltips: mandatory (`Locked`, `↳ target`, truncated text `preferred-width > width`) vs toggleable educational hints in `Settings`
  - 3-step first-run Setup Wizard (Theme -> Default Storage Root -> Starter folders `Scan & Start`)
- [x] **4.5 Pre-Release Bugfixes: Enabled-Only Scan, External Link Whitelisting & Tooltip Glyph**
  - `Scan` in `Symlinks` skips disabled `watch_roots` (`enabled == false`)
  - Distinguish Symling-managed links vs external/Windows links (`is_managed_link`): external links allow direct **`Whitelist`** without `Restore`, while Symling-managed links keep **`Restore & Whitelist`**; skip/hide unreadable Windows legacy system junctions (`HIDDEN | SYSTEM | REPARSE_POINT`)
  - Replace missing-glyph `↳` in `Symlinks` tooltips with `->` / `Target:`
- [x] **4.4k Fix AppData Scan Hang & Lightweight File Logger**
  - Remove per-folder `fs::check_locks` from `scan_folders_with_status` (`src/app/symlinks.rs`), keep `is_locked = false` during scan, and guarantee `is_scanning` is cleared in `spawn_scan_root`
  - Add thread-safe `src/logger.rs` writing `symling.log` next to DB (2 MB rotation) for startup, scan timings, slow folders (>500ms), Move & Link, Undo, Watcher, and Setup Wizard events

---

## Phase 5: Release Packaging, Portable Data & Auto-Updater
Goal: Deliver a cohesive WinUI 3 installer, portable exe-adjacent DB storage, Windows startup integration, and a fast optional auto-updater with jsDelivr fallback.

- [x] **5.1 Portable Storage (`symling.db` next to `.exe`) & Windows Startup Wiring**
  - Always store `symling.db` next to `symling.exe` (`<exe_dir>\symling.db`) by default (with one-time migration from `%LOCALAPPDATA%\Symling\symling.db` if present) and clean up `<exe_path>.old` on every startup
  - Wire `Launch on startup` (`HKCU\...\Run` + `--minimized` support) so Windows Task Manager Startup Apps can toggle it natively
- [x] **5.2 Custom WinUI 3 Installer (`symling-setup.exe`)**
  - Compact, narrow Mica/Fluent installer window (`~420x260`) with expandable bottom log drawer (`Show details`), parent install path (installs into `<parent>\Symling`, warns if `Program Files` is chosen that Admin rights will be needed on every launch), embedded compressed payload, Start Menu/Desktop shortcut, and `HKCU\...\Uninstall\Symling` + `InstallLocation` registration
- [ ] **5.3 Seamless Startup Auto-Updater & jsDelivr Mirror**
  - `Settings` controls: `Auto-update` toggle (can be turned completely off), `Use jsDelivr CDN mirror` toggle, **`Check for updates`** button, and version display
  - Fast `latest.json` check with SHA-256 verification, self-replace via `.exe` -> `.exe.old` rename, and changelog prompt modal for `significant: true` releases
- [ ] **5.4 Pre-1.0.0 Default AppData Whitelist**
  - Seed safe built-in Windows/system `AppData` whitelist defaults on fresh DB initialization (`Microsoft`, `Packages`, `ConnectedDevicesPlatform`, `Comms`, `Temp`, etc.) without overwriting user edits
- [ ] **5.5 GitHub CI/CD, Auto-Close PRs & Release Pipeline**
  - `.github/workflows/ci.yml` (`cargo test` + `cargo check`), `.github/workflows/close-prs.yml` (politely auto-close PRs, direct users to Issues), `.github/ISSUE_TEMPLATE/` (`bug_report.yml`, `feature_request.yml`), and `.github/workflows/release.yml` (builds `symling.exe`, `symling-win64.zip`, `symling-setup.exe`, publishes GitHub Release, pushes `latest.json` + zip to `dist` branch/tag for jsDelivr)

---

## Post-1.0 Backlog (v1.1+)
- **Relocate Target:** context menu action on a `Linked` folder to move its physical target to another subfolder/drive and update the junction atomically.
- **Dual Explorer Reveal:** split `Reveal in Explorer` on linked folders into `Open Link Location` (source junction path) and `Open Target Folder` (physical destination contents).
