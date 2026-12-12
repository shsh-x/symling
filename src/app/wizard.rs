use super::disks::refresh_disks_summary;
use super::helpers::sync_dwm_theme;
use super::picker::pick_folder_native;
use super::symlinks::refresh_symlinks_roots;
use super::watchers::refresh_watchers;
use crate::db::{watch_mode, Db};
use crate::AppWindow;
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};
use std::path::PathBuf;
use std::rc::Rc;

pub(crate) fn maybe_show_setup_wizard(ui: &AppWindow, db: &Db, default_target_base: &str) {
    let done = db
        .get_setting("onboarding_done")
        .ok()
        .flatten()
        .is_some_and(|v| {
            let t = v.trim();
            t == "1" || t.eq_ignore_ascii_case("true")
        });
    if done {
        return;
    }

    let current_store = ui.get_settings_default_target_dir().to_string();
    let store = if current_store.trim().is_empty() {
        default_target_base.to_string()
    } else {
        current_store
    };

    ui.set_setup_wizard_step(0);
    ui.set_setup_wizard_theme_index(ui.get_settings_theme_index());
    ui.set_setup_wizard_store_root(store.into());
    ui.set_setup_wizard_include_roaming(true);
    ui.set_setup_wizard_include_local(true);
    ui.set_setup_wizard_custom_folders(ModelRc::from(Rc::new(VecModel::from(
        Vec::<SharedString>::new(),
    ))));
    ui.set_setup_wizard_error("".into());
    ui.set_setup_wizard_open(true);
}

pub(crate) fn bind_setup_wizard_callbacks(ui: &AppWindow, db_path: PathBuf) {
    let ui_weak = ui.as_weak();
    ui.on_setup_wizard_browse_store_root(move || {
        let Some(ui) = ui_weak.upgrade() else { return };
        if let Some(picked) = pick_folder_native("Select default storage root (SymlingStore)") {
            ui.set_setup_wizard_store_root(picked.into());
            ui.set_setup_wizard_error("".into());
        }
    });

    let ui_weak = ui.as_weak();
    ui.on_setup_wizard_add_custom_folder(move || {
        let Some(ui) = ui_weak.upgrade() else { return };
        let Some(picked) = pick_folder_native("Select starter folder to watch") else {
            return;
        };
        let model = ui.get_setup_wizard_custom_folders();
        let mut items: Vec<SharedString> = (0..model.row_count())
            .filter_map(|i| model.row_data(i))
            .collect();
        if !items
            .iter()
            .any(|p| p.as_str().eq_ignore_ascii_case(&picked))
        {
            items.push(SharedString::from(picked));
        }
        ui.set_setup_wizard_custom_folders(ModelRc::from(Rc::new(VecModel::from(items))));
    });

    let ui_weak = ui.as_weak();
    ui.on_setup_wizard_remove_custom_folder(move |path| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let model = ui.get_setup_wizard_custom_folders();
        let items: Vec<SharedString> = (0..model.row_count())
            .filter_map(|i| model.row_data(i))
            .filter(|p| !p.as_str().eq_ignore_ascii_case(path.as_str()))
            .collect();
        ui.set_setup_wizard_custom_folders(ModelRc::from(Rc::new(VecModel::from(items))));
    });

    let ui_weak = ui.as_weak();
    let db_p = db_path.clone();
    ui.on_setup_wizard_skip(move || {
        let Some(ui) = ui_weak.upgrade() else { return };
        if let Ok(db) = Db::open(&db_p) {
            let _ = db.set_setting("onboarding_done", "1");
        }
        ui.set_setup_wizard_open(false);
    });

    let ui_weak = ui.as_weak();
    let db_p = db_path;
    ui.on_setup_wizard_finish(move |theme_idx, store_root, include_roaming, include_local| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let store_str = store_root.trim().to_string();
        if store_str.is_empty() {
            ui.set_setup_wizard_error("Please choose a default storage root folder.".into());
            return;
        }

        let Ok(db) = Db::open(&db_p) else {
            ui.set_setup_wizard_error("Failed to open database.".into());
            return;
        };

        let theme_str = match theme_idx {
            1 => "light",
            2 => "dark",
            _ => "auto",
        };
        if let Err(err) = db.set_setting("app_theme", theme_str) {
            ui.set_setup_wizard_error(format!("Failed to save theme: {err}").into());
            return;
        }
        ui.set_settings_theme_index(theme_idx);
        ui.invoke_apply_theme(theme_idx);
        sync_dwm_theme(&ui);

        if let Err(err) = db.set_setting("default_target_dir", &store_str) {
            ui.set_setup_wizard_error(format!("Failed to save storage root: {err}").into());
            return;
        }
        ui.set_settings_default_target_dir(store_str.clone().into());
        ui.set_global_rules_dialog_new_target_dir(format!("{store_str}\\Sorted").into());

        if include_roaming {
            if let Ok(roaming) = std::env::var("APPDATA") {
                if !roaming.trim().is_empty() {
                    let _ = db.add_watch_root(&roaming, watch_mode::MANUAL);
                }
            }
        }
        if include_local {
            if let Ok(local) = std::env::var("LOCALAPPDATA") {
                if !local.trim().is_empty() {
                    let _ = db.add_watch_root(&local, watch_mode::MANUAL);
                }
            }
        }
        let custom_model = ui.get_setup_wizard_custom_folders();
        for i in 0..custom_model.row_count() {
            if let Some(custom) = custom_model.row_data(i) {
                let trimmed = custom.trim();
                if !trimmed.is_empty() {
                    let _ = db.add_watch_root(trimmed, watch_mode::MANUAL);
                }
            }
        }

        if let Err(err) = db.set_setting("onboarding_done", "1") {
            ui.set_setup_wizard_error(format!("Failed to save onboarding state: {err}").into());
            return;
        }

        crate::logger::info(&format!(
            "Setup Wizard finished: theme={theme_str}, store_root={store_str}, roaming={include_roaming}, local={include_local}"
        ));

        refresh_watchers(&ui, &db);
        refresh_symlinks_roots(&ui, &db);
        refresh_disks_summary(&ui, &db);

        ui.set_setup_wizard_open(false);
        ui.invoke_navigate_to(0);
        ui.invoke_scan_symlinks_requested();
    });
}
