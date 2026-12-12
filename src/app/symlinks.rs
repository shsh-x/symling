use super::confirm::ConfirmState;
use super::helpers::{format_bytes, open_db_or, refresh_after_link_change};
use super::history::refresh_history;
use super::picker::pick_folder_native;
use crate::db::{ui_action_kind, Db};
use crate::engine;
use crate::engine::history::encode_meta;
use crate::fs;
use crate::{AppWindow, FolderTreeItem, FolderTreeRootItem};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

pub(crate) fn bind_symlinks_callbacks(ui: &AppWindow, db_path: &Path, confirm: ConfirmState) {
    let ui_weak = ui.as_weak();
    let db_p = db_path.to_path_buf();
    ui.on_toggle_symlink_root_expanded(move |root_id| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let model = ui.get_symlinks_roots();
        let mut updated = Vec::with_capacity(model.row_count());
        let mut scan_path: Option<String> = None;

        for i in 0..model.row_count() {
            if let Some(mut r) = model.row_data(i) {
                if r.id == root_id {
                    r.expanded = !r.expanded;
                    if r.expanded && !has_folders_for_root(&ui, r.path.as_str()) {
                        scan_path = Some(r.path.to_string());
                    }
                }
                updated.push(r);
            }
        }
        ui.set_symlinks_roots(ModelRc::from(Rc::new(VecModel::from(updated))));
        if let Some(path) = scan_path {
            spawn_scan_root(&ui, &db_p, path);
        }
    });

    let ui_weak = ui.as_weak();
    let db_p = db_path.to_path_buf();
    ui.on_scan_symlinks_requested(move || {
        let Some(ui) = ui_weak.upgrade() else { return };
        let Some(db) = open_db_or(&db_p, |msg| ui.set_symlinks_status_banner(msg.into())) else {
            return;
        };
        refresh_symlinks_roots(&ui, &db);
        let roots = ui.get_symlinks_roots();
        let scanning_paths: std::collections::HashSet<String> = (0..roots.row_count())
            .filter_map(|i| roots.row_data(i))
            .filter(|r| r.is_scanning)
            .map(|r| r.path.to_string().to_ascii_lowercase())
            .collect();
        let paths: Vec<String> = db
            .list_watch_roots()
            .unwrap_or_default()
            .into_iter()
            .filter(|r| r.enabled)
            .map(|r| r.path)
            .filter(|p| !scanning_paths.contains(&p.to_ascii_lowercase()))
            .collect();
        if paths.is_empty() {
            ui.set_symlinks_status_banner("No enabled watched roots configured.".into());
            return;
        }
        spawn_scan_roots_sequential(&ui, &db_p, paths);
    });

    let ui_weak = ui.as_weak();
    ui.on_open_move_dialog_requested(move |src_path, is_custom_link| {
        let Some(ui) = ui_weak.upgrade() else { return };
        open_move_dialog(&ui, src_path.as_str(), is_custom_link);
    });

    let ui_weak = ui.as_weak();
    ui.on_move_dialog_create_subfolder(move |folder_name| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let trimmed = folder_name.trim().to_string();
        if trimmed.is_empty() || trimmed.contains('\\') || trimmed.contains('/') || trimmed == ".."
        {
            ui.set_move_dialog_error("Enter a valid subfolder name.".into());
            return;
        }
        let store_root = ui.get_move_dialog_store_root().to_string();
        if store_root.trim().is_empty() {
            ui.set_move_dialog_error("Configure a storage root in Settings first.".into());
            return;
        }
        let new_dir = Path::new(&store_root).join(&trimmed);
        if let Err(err) = std::fs::create_dir_all(&new_dir) {
            ui.set_move_dialog_error(format!("Failed to create folder: {err}").into());
            return;
        }
        let subs = list_store_subfolders(Path::new(&store_root));
        ui.set_move_dialog_subfolders(ModelRc::from(Rc::new(VecModel::from(subs))));
        ui.set_move_dialog_selected_subfolder(trimmed.into());
        ui.set_move_dialog_creating_folder(false);
        ui.set_move_dialog_new_folder_name("".into());
        ui.set_move_dialog_error("".into());
    });

    let ui_weak = ui.as_weak();
    let db_p = db_path.to_path_buf();
    let confirm_move = confirm.clone();
    ui.on_move_and_link_confirmed(move |src_path, target_base, target_name, is_custom_link| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let base_str = target_base.trim().to_string();
        let name_str = target_name.trim().to_string();
        if base_str.is_empty() || name_str.is_empty() {
            ui.set_move_dialog_error("Specify a valid destination and folder name.".into());
            return;
        }
        ui.set_move_dialog_open(false);
        let src = PathBuf::from(src_path.as_str());
        let dst = Path::new(&base_str).join(&name_str);
        let detail = format!("{}\n-> {}", src.display(), dst.display());
        let db_run = db_p.clone();
        confirm_move.confirm_or_run(
            &ui,
            "Move & Link Folder",
            "Move this folder to the target store and replace it with an NTFS Junction?",
            &detail,
            "Move & Link",
            move |ui| {
                spawn_move_and_link(ui, &db_run, src, dst, is_custom_link);
            },
        );
    });

    let ui_weak = ui.as_weak();
    let db_p = db_path.to_path_buf();
    let confirm_wl = confirm;
    ui.on_toggle_whitelist_requested(move |folder_path, currently_wl| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let path_str = folder_path.to_string();
        let Some(db) = open_db_or(&db_p, |msg| ui.set_symlinks_status_banner(msg.into())) else {
            return;
        };

        if currently_wl {
            let prev_entry = db
                .list_whitelist()
                .ok()
                .and_then(|list| list.into_iter().find(|w| w.path.eq_ignore_ascii_case(&path_str)));
            if let Err(err) = db.remove_whitelist(&path_str) {
                ui.set_symlinks_status_banner(format!("Whitelist update failed: {err}").into());
                return;
            }
            if let Some(entry) = prev_entry {
                let meta = encode_meta(&[
                    ("recursive", if entry.recursive { "1" } else { "0" }),
                    ("reason", &entry.reason),
                ]);
                let _ = db.record_ui_history(
                    ui_action_kind::REMOVE_WHITELIST,
                    &format!("Removed from whitelist: {path_str}"),
                    &path_str,
                    &meta,
                );
                refresh_history(&ui, &db);
            }
            update_symlink_whitelist_row(&ui, &path_str, false);
            super::installer::sync_installer_detected_item(&ui, &db, &path_str);
            return;
        }

        let src_path = Path::new(&path_str);
        let junction_target = fs::read_junction_target(src_path).ok().flatten();
        if junction_target.is_some() && is_managed_link(&db, src_path, junction_target.as_deref()) {
            let tx_id = engine::find_committed_tx_for_src(&db, src_path)
                .ok()
                .flatten();
            let detail = match (junction_target, tx_id) {
                (Some(t), Some(id)) => {
                    format!("{path_str}\nTarget: {} (tx #{id})", t.display())
                }
                (Some(t), None) => format!("{path_str}\nTarget: {}", t.display()),
                (None, Some(id)) => format!("{path_str} (tx #{id})"),
                (None, None) => path_str.clone(),
            };
            let db_restore = db_p.clone();
            let path_restore = path_str.clone();
            confirm_wl.confirm_or_run(
                &ui,
                "Restore & Whitelist Folder",
                "This folder is a Symling-managed NTFS Junction. Restore the folder back to its original location and add it to the whitelist?",
                &detail,
                "Restore & Whitelist",
                move |ui| {
                    spawn_restore_and_whitelist(ui, &db_restore, path_restore);
                },
            );
            return;
        }

        apply_add_whitelist(&ui, &db, &path_str);
    });

    let ui_weak = ui.as_weak();
    ui.on_reveal_in_explorer_requested(move |path| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let path_str = path.trim();
        if path_str.is_empty() {
            return;
        }
        if let Err(err) = std::process::Command::new("explorer.exe")
            .arg(format!("/select,{path_str}"))
            .spawn()
        {
            ui.set_symlinks_status_banner(format!("Failed to open Explorer: {err}").into());
        }
    });

    let ui_weak = ui.as_weak();
    let db_p = db_path.to_path_buf();
    ui.on_add_custom_link_requested(move || {
        let Some(_ui) = ui_weak.upgrade() else { return };
        let ui_done = ui_weak.clone();
        let db_thread = db_p.clone();
        std::thread::spawn(move || {
            let picked = pick_folder_native("Select a folder to link or track");
            let _ = ui_done.upgrade_in_event_loop(move |ui| {
                let Some(folder_path) = picked else { return };
                let p = Path::new(&folder_path);
                if let Ok(Some(target)) = fs::read_junction_target(p) {
                    if let Ok(db) = Db::open(&db_thread) {
                        let target_str = target.to_string_lossy().into_owned();
                        if let Err(err) = db.add_custom_redirect(&folder_path, &target_str) {
                            ui.set_symlinks_status_banner(
                                format!("Failed to save custom link: {err}").into(),
                            );
                        } else {
                            let meta = encode_meta(&[("dst_path", &target_str)]);
                            let _ = db.record_ui_history(
                                ui_action_kind::ADD_CUSTOM_LINK,
                                &format!("Added Custom Link: {folder_path} -> {target_str}"),
                                &folder_path,
                                &meta,
                            );
                            refresh_after_link_change(&ui, &db);
                            ui.set_symlinks_status_banner(
                                format!("Added Custom Link: {folder_path} -> {target_str}").into(),
                            );
                        }
                    }
                } else {
                    open_move_dialog(&ui, &folder_path, true);
                }
            });
        });
    });
}

fn apply_add_whitelist(ui: &AppWindow, db: &Db, path_str: &str) {
    if let Err(err) = db.add_whitelist(path_str, true, "Whitelisted from UI") {
        ui.set_symlinks_status_banner(format!("Whitelist update failed: {err}").into());
        return;
    }
    let meta = encode_meta(&[("recursive", "1"), ("reason", "Whitelisted from UI")]);
    let _ = db.record_ui_history(
        ui_action_kind::ADD_WHITELIST,
        &format!("Whitelisted: {path_str}"),
        path_str,
        &meta,
    );
    refresh_history(ui, db);
    update_symlink_whitelist_row(ui, path_str, true);
    super::installer::sync_installer_detected_item(ui, db, path_str);
}

fn open_move_dialog(ui: &AppWindow, src_path: &str, is_custom_link: bool) {
    let store_root = ui.get_settings_default_target_dir().to_string();
    let src_name = Path::new(src_path)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let subs = if store_root.trim().is_empty() {
        Vec::new()
    } else {
        list_store_subfolders(Path::new(&store_root))
    };

    ui.set_move_dialog_src_path(src_path.into());
    ui.set_move_dialog_src_name(src_name.clone().into());
    ui.set_move_dialog_store_root(store_root.into());
    ui.set_move_dialog_subfolders(ModelRc::from(Rc::new(VecModel::from(subs))));
    ui.set_move_dialog_selected_subfolder("".into());
    ui.set_move_dialog_rename_enabled(false);
    ui.set_move_dialog_custom_name(src_name.into());
    ui.set_move_dialog_creating_folder(false);
    ui.set_move_dialog_new_folder_name("".into());
    ui.set_move_dialog_error("".into());
    ui.set_move_dialog_is_custom_link(is_custom_link);
    ui.set_move_dialog_open(true);
}

fn list_store_subfolders(store_root: &Path) -> Vec<SharedString> {
    let Ok(entries) = std::fs::read_dir(store_root) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .flatten()
        .filter(|e| e.file_type().map(|ft| ft.is_dir()).unwrap_or(false))
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort_by_key(|a| a.to_ascii_lowercase());
    names.into_iter().map(SharedString::from).collect()
}

fn has_folders_for_root(ui: &AppWindow, root_path: &str) -> bool {
    let model = ui.get_symlinks_folders();
    (0..model.row_count())
        .filter_map(|i| model.row_data(i))
        .any(|f| f.root_path.as_str().eq_ignore_ascii_case(root_path))
}

fn set_root_scanning(ui: &AppWindow, root_path: &str, scanning: bool) {
    let model = ui.get_symlinks_roots();
    let mut updated = Vec::with_capacity(model.row_count());
    for i in 0..model.row_count() {
        if let Some(mut r) = model.row_data(i) {
            if r.path.as_str().eq_ignore_ascii_case(root_path) {
                r.is_scanning = scanning;
                if scanning {
                    r.expanded = true;
                }
            }
            updated.push(r);
        }
    }
    ui.set_symlinks_roots(ModelRc::from(Rc::new(VecModel::from(updated))));
}

fn merge_root_scan_results(ui: &AppWindow, root_path: &str, new_items: Vec<FolderTreeItem>) {
    let linked_count = new_items.iter().filter(|i| i.is_linked).count() as i32;
    let folder_count = new_items.len() as i32;

    let model = ui.get_symlinks_folders();
    let mut merged: Vec<FolderTreeItem> = (0..model.row_count())
        .filter_map(|i| model.row_data(i))
        .filter(|f| !f.root_path.as_str().eq_ignore_ascii_case(root_path))
        .collect();
    merged.extend(new_items);
    ui.set_symlinks_folders(ModelRc::from(Rc::new(VecModel::from(merged))));

    let roots_model = ui.get_symlinks_roots();
    let mut updated_roots = Vec::with_capacity(roots_model.row_count());
    for i in 0..roots_model.row_count() {
        if let Some(mut r) = roots_model.row_data(i) {
            if r.path.as_str().eq_ignore_ascii_case(root_path) {
                r.is_scanning = false;
                r.folder_count = folder_count;
                r.summary_text = format!("{folder_count} folders · {linked_count} Linked").into();
            }
            updated_roots.push(r);
        }
    }
    ui.set_symlinks_roots(ModelRc::from(Rc::new(VecModel::from(updated_roots))));
}

fn spawn_scan_root(ui: &AppWindow, db_path: &Path, root_path: String) {
    spawn_scan_roots_sequential(ui, db_path, vec![root_path]);
}

fn spawn_scan_roots_sequential(ui: &AppWindow, db_path: &Path, root_paths: Vec<String>) {
    for root_path in &root_paths {
        set_root_scanning(ui, root_path, true);
    }
    let ui_done = ui.as_weak();
    let db_thread = db_path.to_path_buf();
    std::thread::spawn(move || {
        for root_path in root_paths {
            run_scan_one_root(&ui_done, &db_thread, root_path);
        }
    });
}

fn run_scan_one_root(ui_done: &slint::Weak<AppWindow>, db_thread: &Path, root_path: String) {
    crate::logger::info(&format!("Scan root started: {root_path}"));
    let started = std::time::Instant::now();
    let result = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        scan_folders_with_status(db_thread, Path::new(&root_path))
    })) {
        Ok(res) => res,
        Err(_) => Err("Scan panicked unexpectedly.".to_string()),
    };
    let elapsed_ms = started.elapsed().as_millis();

    match &result {
        Ok(items) => crate::logger::info(&format!(
            "Scan root finished: {root_path} ({} folders in {elapsed_ms} ms)",
            items.len()
        )),
        Err(err) => crate::logger::error(&format!(
            "Scan root failed: {root_path} ({elapsed_ms} ms): {err}"
        )),
    }

    let _ = ui_done.upgrade_in_event_loop(move |ui| {
        set_root_scanning(&ui, &root_path, false);
        match result {
            Ok(items) => {
                let count = items.len();
                merge_root_scan_results(&ui, &root_path, items);
                ui.set_symlinks_status_banner(
                    format!("Scanned {count} folder(s) in {root_path}.").into(),
                );
            }
            Err(err) => {
                ui.set_symlinks_status_banner(format!("Scan failed: {err}").into());
            }
        }
    });
}

fn find_matching_root_for_path(ui: &AppWindow, folder_path: &Path) -> Option<String> {
    let parent = folder_path.parent()?.to_string_lossy().into_owned();
    let roots = ui.get_symlinks_roots();
    (0..roots.row_count())
        .filter_map(|i| roots.row_data(i))
        .find(|r| r.path.as_str().eq_ignore_ascii_case(&parent))
        .map(|r| r.path.to_string())
}

fn spawn_move_and_link(
    ui: &AppWindow,
    db_path: &Path,
    src: PathBuf,
    dst: PathBuf,
    is_custom_link: bool,
) {
    let matching_root = find_matching_root_for_path(ui, &src);
    ui.set_symlinks_is_busy(true);
    ui.set_symlinks_status_banner(
        format!("Moving {} -> {}...", src.display(), dst.display()).into(),
    );
    crate::logger::info(&format!(
        "Move & Link started: {} -> {} (custom={is_custom_link})",
        src.display(),
        dst.display()
    ));

    let ui_done = ui.as_weak();
    let db_path_thread = db_path.to_path_buf();
    std::thread::spawn(move || {
        let outcome = (|| -> Result<i64, String> {
            let db = Db::open(&db_path_thread).map_err(|e| e.to_string())?;
            if let Some(parent) = dst.parent() {
                std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            let tx_id = engine::execute_move_and_link(&db, &src, &dst).map_err(|e| e.to_string())?;
            if is_custom_link {
                let src_s = src.to_string_lossy().into_owned();
                let dst_s = dst.to_string_lossy().into_owned();
                let _ = db.add_custom_redirect(&src_s, &dst_s);
                let meta = encode_meta(&[("dst_path", &dst_s)]);
                let _ = db.record_ui_history(
                    ui_action_kind::ADD_CUSTOM_LINK,
                    &format!("Added Custom Link: {src_s} -> {dst_s}"),
                    &src_s,
                    &meta,
                );
            }
            Ok(tx_id)
        })();

        match &outcome {
            Ok(tx_id) => crate::logger::info(&format!(
                "Move & Link succeeded (tx #{tx_id}): {} -> {}",
                src.display(),
                dst.display()
            )),
            Err(err) => crate::logger::error(&format!(
                "Move & Link failed: {} -> {}: {err}",
                src.display(),
                dst.display()
            )),
        }

        let rescanned = matching_root
            .as_ref()
            .and_then(|r| scan_folders_with_status(&db_path_thread, Path::new(r)).ok());

        let _ = ui_done.upgrade_in_event_loop(move |ui| {
            ui.set_symlinks_is_busy(false);
            match outcome {
                Ok(tx_id) => {
                    ui.set_symlinks_status_banner(
                        format!(
                            "Moved & linked (tx #{tx_id}): {} -> {}",
                            src.display(),
                            dst.display()
                        )
                        .into(),
                    );
                }
                Err(err) => {
                    ui.set_symlinks_status_banner(format!("Move & Link failed: {err}").into());
                }
            }
            if let (Some(root_p), Some(items)) = (matching_root, rescanned) {
                merge_root_scan_results(&ui, &root_p, items);
            }
            if let Ok(db) = Db::open(&db_path_thread) {
                refresh_after_link_change(&ui, &db);
                super::installer::sync_installer_detected_item(&ui, &db, &src.to_string_lossy());
            }
        });
    });
}

fn spawn_restore_and_whitelist(ui: &AppWindow, db_path: &Path, path_str: String) {
    let matching_root = find_matching_root_for_path(ui, Path::new(&path_str));
    ui.set_symlinks_is_busy(true);
    ui.set_symlinks_status_banner(format!("Restoring {path_str} and adding to whitelist...").into());

    let ui_done = ui.as_weak();
    let db_path_thread = db_path.to_path_buf();
    std::thread::spawn(move || {
        let outcome = (|| -> Result<Option<i64>, String> {
            let db = Db::open(&db_path_thread).map_err(|e| e.to_string())?;
            let res = engine::restore_and_whitelist(
                &db,
                Path::new(&path_str),
                "Restored & whitelisted from UI",
            )
            .map_err(|e| e.to_string())?;
            let _ = db.remove_custom_redirect(&path_str);
            let wl_meta = encode_meta(&[
                ("recursive", "1"),
                ("reason", "Restored & whitelisted from UI"),
            ]);
            let _ = db.record_ui_history(
                ui_action_kind::ADD_WHITELIST,
                &format!("Whitelisted: {path_str}"),
                &path_str,
                &wl_meta,
            );
            Ok(res)
        })();

        let rescanned = matching_root
            .as_ref()
            .and_then(|r| scan_folders_with_status(&db_path_thread, Path::new(r)).ok());

        let _ = ui_done.upgrade_in_event_loop(move |ui| {
            ui.set_symlinks_is_busy(false);
            match outcome {
                Ok(Some(tx_id)) => {
                    ui.set_symlinks_status_banner(
                        format!("Restored folder (tx #{tx_id}) and whitelisted: {path_str}").into(),
                    );
                }
                Ok(None) => {
                    ui.set_symlinks_status_banner(
                        format!("Restored junction target and whitelisted: {path_str}").into(),
                    );
                }
                Err(err) => {
                    ui.set_symlinks_status_banner(
                        format!("Restore & Whitelist failed: {err}").into(),
                    );
                }
            }
            if let (Some(root_p), Some(items)) = (matching_root, rescanned) {
                merge_root_scan_results(&ui, &root_p, items);
            }
            if let Ok(db) = Db::open(&db_path_thread) {
                refresh_after_link_change(&ui, &db);
                super::installer::sync_installer_detected_item(&ui, &db, &path_str);
            }
        });
    });
}

fn update_whitelist_items(
    items: impl Iterator<Item = FolderTreeItem>,
    path_str: &str,
    new_wl: bool,
) -> Vec<FolderTreeItem> {
    items
        .map(|mut item| {
            if item.path.as_str().eq_ignore_ascii_case(path_str) {
                item.is_whitelisted = new_wl;
                if new_wl {
                    item.status_text = "Whitelisted".into();
                } else if item.is_linked {
                    item.status_text = "Linked".into();
                } else if !item.is_locked {
                    item.status_text = "Normal".into();
                }
            }
            item
        })
        .collect()
}

fn update_symlink_whitelist_row(ui: &AppWindow, path_str: &str, new_wl: bool) {
    let model = ui.get_symlinks_folders();
    let updated = update_whitelist_items(
        (0..model.row_count()).filter_map(|i| model.row_data(i)),
        path_str,
        new_wl,
    );
    ui.set_symlinks_folders(ModelRc::from(Rc::new(VecModel::from(updated))));

    let custom_model = ui.get_symlinks_custom_links();
    let updated_custom = update_whitelist_items(
        (0..custom_model.row_count()).filter_map(|i| custom_model.row_data(i)),
        path_str,
        new_wl,
    );
    ui.set_symlinks_custom_links(ModelRc::from(Rc::new(VecModel::from(updated_custom))));
}

pub(crate) fn refresh_symlinks_roots(ui: &AppWindow, db: &Db) {
    let existing = ui.get_symlinks_roots();
    let mut prev_state: HashMap<i32, FolderTreeRootItem> = HashMap::new();
    for i in 0..existing.row_count() {
        if let Some(r) = existing.row_data(i) {
            prev_state.insert(r.id, r);
        }
    }

    let roots = db.list_watch_roots().unwrap_or_default();
    let items: Vec<FolderTreeRootItem> = roots
        .into_iter()
        .filter(|r| r.enabled)
        .map(|r| {
            let prev = prev_state.get(&(r.id as i32));
            FolderTreeRootItem {
                id: r.id as i32,
                path: r.path.into(),
                expanded: prev.map(|p| p.expanded).unwrap_or(false),
                is_scanning: prev.map(|p| p.is_scanning).unwrap_or(false),
                folder_count: prev.map(|p| p.folder_count).unwrap_or(0),
                summary_text: prev
                    .map(|p| p.summary_text.clone())
                    .unwrap_or_else(|| "0 folders · 0 Linked".into()),
            }
        })
        .collect();
    ui.set_symlinks_roots(ModelRc::from(Rc::new(VecModel::from(items))));
}

pub(crate) fn refresh_custom_links(ui: &AppWindow, db: &Db) {
    let redirects = db.list_custom_redirects().unwrap_or_default();
    let items: Vec<FolderTreeItem> = redirects
        .into_iter()
        .map(|cr| {
            let src = Path::new(&cr.src_path);
            let name = src
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| cr.src_path.clone());
            let junction_target = fs::read_junction_target(src).ok().flatten();
            let is_linked = junction_target.is_some();
            let is_whitelisted = db.is_whitelisted(&cr.src_path).unwrap_or(false);
            let target_path = junction_target
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_else(|| cr.dst_path.clone());

            let status_text = if is_linked {
                "Linked"
            } else if is_whitelisted {
                "Whitelisted"
            } else {
                "Normal"
            };

            FolderTreeItem {
                root_path: "".into(),
                name: name.into(),
                path: cr.src_path.into(),
                target_path: target_path.into(),
                size_text: "—".into(),
                status_text: status_text.into(),
                is_linked,
                is_managed_link: is_linked,
                is_whitelisted,
                is_locked: false,
            }
        })
        .collect();
    ui.set_symlinks_custom_links(ModelRc::from(Rc::new(VecModel::from(items))));
}

pub(crate) fn scan_folders_with_status(
    db_path: &Path,
    root: &Path,
) -> Result<Vec<FolderTreeItem>, String> {
    let db = Db::open(db_path).map_err(|e| e.to_string())?;
    let entries = fs::scan_dir(root).map_err(|e| e.to_string())?;
    let root_str = root.to_string_lossy().into_owned();

    let mut items = Vec::with_capacity(entries.len());
    for entry in entries {
        let path_str = entry.path.to_string_lossy().into_owned();
        let is_whitelisted = db.is_whitelisted(&path_str).unwrap_or(false);
        let is_linked = entry.is_reparse_point;
        let is_managed = is_linked && is_managed_link(&db, &entry.path, entry.target_path.as_deref());
        let target_path = entry
            .target_path
            .as_ref()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();

        let is_locked = false;

        let status_text = if is_linked {
            "Linked".to_string()
        } else if is_whitelisted {
            "Whitelisted".to_string()
        } else {
            "Normal".to_string()
        };

        items.push(FolderTreeItem {
            root_path: root_str.clone().into(),
            name: entry.name.into(),
            path: path_str.into(),
            target_path: target_path.into(),
            size_text: format_bytes(entry.size_bytes).into(),
            status_text: status_text.into(),
            is_linked,
            is_managed_link: is_managed,
            is_whitelisted,
            is_locked,
        });
    }

    Ok(items)
}

fn normalize_win_path(p: &Path) -> String {
    let s = p.to_string_lossy();
    let trimmed = s.strip_prefix(r"\\?\").unwrap_or(&s);
    trimmed
        .trim_end_matches(['\\', '/'])
        .to_ascii_lowercase()
}

pub(crate) fn is_managed_link(db: &Db, src: &Path, target: Option<&Path>) -> bool {
    if engine::find_committed_tx_for_src(db, src)
        .ok()
        .flatten()
        .is_some()
    {
        return true;
    }

    let src_norm = normalize_win_path(src);
    if db
        .list_custom_redirects()
        .unwrap_or_default()
        .iter()
        .any(|cr| normalize_win_path(Path::new(&cr.src_path)) == src_norm)
    {
        return true;
    }

    if let Some(target_path) = target {
        if let Some(default_dir) = db
            .get_setting("default_target_dir")
            .ok()
            .flatten()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
        {
            let target_norm = normalize_win_path(target_path);
            let default_norm = normalize_win_path(Path::new(&default_dir));
            if !default_norm.is_empty()
                && (target_norm == default_norm
                    || target_norm.starts_with(&format!("{default_norm}\\")))
            {
                return true;
            }
        }
    }

    false
}
