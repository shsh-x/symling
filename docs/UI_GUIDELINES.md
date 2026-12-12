# Symling — UI & Anti-Bloat Guidelines

Read this before modifying any file under `ui/` or `src/app/`. Keep UI code minimal, consistent, and WinUI 3 / Fluent 2 compliant.

## 1. Shared Component Registry (`ui/components/`)
Never reimplement these per page — always import and reuse:
- `HeaderButton` (`ui/components/header_button.slint`): `32px` height, `min-width: 0`, `padding-left/right: 12px`.
  - `primary: true` uses `Theme.accent` (never oversized).
  - `primary: false` is transparent at rest and uses `Theme.subtle-hover` / `Theme.subtle-pressed` (Task Manager / Explorer style).
- `HeaderToast` (`ui/components/header_toast.slint`): animated status/feedback pill inside `PageHeader` between title and right actions. Truncates long text with `elide`, shows full text on hover, auto-hides success messages (~3.5s), keeps errors until dismissed or replaced.
- `ModalDialog` (`ui/components/modal_dialog.slint`): opaque WinUI 3 backdrop (`Theme.flyout-bg` + `Theme.flyout-border` + `Theme.overlay-dim`), uniform padding (`20px`), `8px` radius, close button, and `Esc` key dismissal.
- `FolderTree` (`ui/components/folder_tree.slint`): unified Explorer-style tree used by BOTH `Symlinks` and `Installer`.
  - Fixed `32px` row height, uniform `2px` vertical spacing, `20px` folder-state icons (`folder_20.svg`, `folder_linked_20.svg`, `folder_whitelisted_20.svg`, `folder_linked_unmanaged_20.svg`, `folder_linked_unmanaged_whitelisted_20.svg`).
  - No colored pill badges; subtle `Locked` text indicator only.
  - `show-empty-roots` prop (`false` by default in `Symlinks`, `true` in `Installer`); `collapse-small-roots` prop (`<= 5` folders stay expanded when `false`).
- `TooltipArea` (`ui/tooltip.slint`):
  - Appears after **~450 ms** hover delay.
  - Supports **mandatory** info tooltips (e.g., lock reason, physical `↳ target` path, or truncated text via `preferred-width > width`) and **educational** tooltips (gated by `show-educational-tooltips` setting).

## 2. Layout & Sizing Rules
- **No stretched header/card buttons:** every button in headers/rows must be `height: 32px` (or `36px` for `NavBar` items matching Windows 11 Task Manager) and vertically centered.
- **No per-page demo banners:** demo mode is indicated only by `"Symling (DEMO MODE)"` in `TitleBar`.
- **Icons:** all icons live in `ui/assets/icons/*.svg` at **1:1 target sizes** (no 48px->16px downscaling):
  - `20px Regular` (`20x20`): `nav_symlinks_20.svg`, `nav_watchers_20.svg`, `nav_installer_20.svg`, `nav_drives_20.svg`, `nav_history_20.svg`, `nav_settings_20.svg`, `view_20.svg`.
  - `20px Filled` (`20x20`): `drive_filled_20.svg` for colored drive icons on `Disks` cards.
  - `20px` full-color (`20x20`): `folder_20.svg`, `folder_linked_20.svg`, `folder_whitelisted_20.svg`, `folder_linked_unmanaged_20.svg`, `folder_linked_unmanaged_whitelisted_20.svg` for `FolderTree`.
  - `16px Regular` (`16x16`): `delete_16.svg`, `edit_16.svg`, `more_horizontal_16.svg`, `chevron_right_16.svg`, `chevron_down_16.svg`, `arrow_up_16.svg`, `arrow_down_16.svg`.
  - `12px Filled` (`12x12`): `checkmark_12.svg` inside checkboxes so it stays crisp and legible.
  - Never `colorize` full-color `folder*_20.svg` icons.
- **Keep files small:** split large UI dialogs or Rust glue modules (~200–350 lines max per file); do not duplicate structs/models or helper logic across `src/app/`.
