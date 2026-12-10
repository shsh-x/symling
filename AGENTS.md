# Symling — Project Rules for AI Agents

Windows 11 utility for optimizing `AppData` and user folders via NTFS Junctions/Symlinks, whitelists, auto-sorting watchers, and transactional rollback.

## Tech Stack
- **Language:** Rust (edition 2021)
- **UI:** Slint `1.9` (`fluent` style configured in `build.rs`, `backend-winit`, `renderer-skia`)
- **Win32:** `windows-sys 0.59`
- **Database:** `rusqlite` (SQLite in WAL mode; see `docs/SCHEMA.sql`)

## Strict Module Boundaries
- `src/win11.rs` — Win32 DWM/Mica/CBT hook/borderless frame **only**. Do NOT modify unless explicitly asked.
- `src/disks.rs` — Drive enumeration **only**.
- `src/db/` — SQLite connection, migrations (`docs/SCHEMA.sql`), CRUD for whitelist, rules, and compact Saga journal. **Must NOT import `slint` or `win11`.**
- `src/fs/` — Pure filesystem operations: directory scan, size calc, lock check (`RmGetList`), copy+verify, NTFS Junction (`FSCTL_SET_REPARSE_POINT`) / Symlink. **Must NOT import `slint` or `win11`.**
- `src/engine/` — Orchestration (`MovePlan`, Saga executor, rollback/undo, rule matcher). Depends only on `db/` and `fs/`. **Must NOT import `slint`.**
- `src/watcher/` — Background directory watcher (`ReadDirectoryChangesW` / `notify`) with debounce and suppression set.
- `src/installer/` — (Phase 3) Install & Watch runner: launches `.exe`/`.msi`, monitors configurable root paths, and collects new/modified folders for review.
- `src/app/` — UI glue & Slint callback bindings (`core.rs`, `watchers.rs`, `installer.rs`, `demo.rs`). No business logic here.
- `src/main.rs` — Thin entrypoint: initializes window, `win11::CbtHookGuard`, and delegates to `src/app/`.
- `ui/` — Slint UI only (`fluent` style). No business logic; strictly follow WinUI 3 / Fluent 2 using `std-widgets.slint` (`Button`, `LineEdit`, `CheckBox`, `Switch`, `ComboBox`, `ScrollView`, `ProgressIndicator`, `Palette`) + `Theme` tokens from `ui/theme.slint`. Do NOT invent custom translucent colored cards/badges/borders when a standard `fluent` widget or `Theme` token fits. Store all UI icons uniformly as `.svg` files in `ui/assets/icons/` (referenced via `@image-url(...)`).

## Unified UI Terminology
- Always use **`Link`** terminology across `Symlinks`, `Installer`, `History`, and `Disks`:
  - Folder states: **`Normal`**, **`Linked`**, **`Whitelisted`**
  - Primary action: **`Move & Link...`** (never `Redirect` or standalone `Move` in `Symlinks`/`Installer`)
  - Standalone manual links outside watched roots: **`Custom Links`**
- **`Move only`** is used strictly inside `Watchers` auto-sort rule options.

## Prohibitions (Do NOT)
- Do NOT modify `src/win11.rs`, `src/disks.rs`, or `ui/titlebar.slint` unless explicitly asked.
- Do NOT touch real user `AppData` in tests or scripts; always use `tempfile`.
- Do NOT run `cargo clippy` or `cargo fmt` unless explicitly asked (the user runs them manually to save tokens).
- Do NOT run `git commit`, `git push`, `git reset`, or `git checkout` unless explicitly asked.
- Do NOT change the module architecture, add unrequested crates, or remove existing features.

## Mandatory Verification
1. After changing `db/`, `fs/`, `engine/`, or `watcher/`: run `cargo test` (use `tempfile` for all FS tests; NEVER touch real user `AppData` in tests).
2. After changing UI or `main.rs`: run `cargo check` (and `cargo build` if `symling.exe` is not running).
3. Never claim tests or builds pass without running them after your final edit.
4. Update `docs/PROGRESS.md` when completing a task.
5. Keep `docs/SCHEMA.sql` as the single source of truth for SQLite tables.
6. Put unit tests in separate `tests.rs` files (`#[cfg(test)] mod tests;`) so implementation files stay concise (~150-250 lines).
7. Write all code, comments, UI labels, and error messages strictly in English.
