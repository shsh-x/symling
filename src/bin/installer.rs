#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[path = "../app/picker.rs"]
#[allow(dead_code)]
mod picker;
#[path = "../win11.rs"]
#[allow(dead_code)]
mod win11;
#[path = "symling_setup/ops.rs"]
mod installer_ops;

use slint::winit_030::{winit::dpi::LogicalSize, WinitWindowAccessor};
use std::process::Command;

include!(concat!(env!("OUT_DIR"), "/setup_installer.rs"));

fn sync_window_size(ui: &SetupInstallerWindow) {
    let h = if ui.get_show_details() {
        420.0
    } else if ui.get_program_files_warning() {
        292.0
    } else {
        260.0
    };
    ui.window().with_winit_window(|winit_win| {
        let _ = winit_win.request_inner_size(LogicalSize::new(420.0, h));
    });
}

fn update_path_preview(ui: &SetupInstallerWindow, parent_dir: &str) {
    let resolved = installer_ops::resolve_install_dir(parent_dir);
    let resolved_str = resolved.to_string_lossy().to_string();
    let warn = !resolved_str.is_empty() && installer_ops::is_program_files_path(&resolved);
    ui.set_resolved_install_dir(resolved_str.into());
    if ui.get_program_files_warning() != warn {
        ui.set_program_files_warning(warn);
        sync_window_size(ui);
    }
}

fn main() -> Result<(), slint::PlatformError> {
    if std::env::args().any(|a| a == "--uninstall") {
        let silent = std::env::args().any(|a| a == "--silent");
        std::process::exit(installer_ops::run_uninstall(silent));
    }

    let ui = SetupInstallerWindow::new()?;
    let is_dark = ui.global::<Theme>().get_is_dark();
    ui.set_app_version(env!("CARGO_PKG_VERSION").into());

    if let Some((r, g, b)) = win11::get_system_accent_rgb() {
        let theme = ui.global::<Theme>();
        theme.set_has_system_accent(true);
        theme.set_use_system_accent(true);
        theme.set_system_accent(slint::Color::from_rgb_u8(r, g, b));
    }

    if let Some(existing) = installer_ops::read_existing_install_location() {
        ui.set_existing_install_detected(true);
        let parent = installer_ops::parent_for_existing_install(&existing);
        ui.set_parent_dir(parent.clone().into());
        update_path_preview(&ui, &parent);
    } else {
        let def = installer_ops::default_parent_dir();
        ui.set_parent_dir(def.clone().into());
        update_path_preview(&ui, &def);
    }

    let ui_active = ui.as_weak();
    let ui_max = ui.as_weak();
    let ui_hover = ui.as_weak();
    let ui_pressed = ui.as_weak();
    let ui_min = ui.as_weak();
    let ui_close = ui.as_weak();

    let _hook = win11::CbtHookGuard::install(
        is_dark,
        win11::Win11Callbacks {
            on_active: Box::new(move |active| {
                let _ = ui_active.upgrade_in_event_loop(move |ui| {
                    if ui.get_is_active() != active {
                        ui.set_is_active(active);
                    }
                });
            }),
            on_maximized: Box::new(move |is_max| {
                let _ = ui_max.upgrade_in_event_loop(move |ui| {
                    if ui.get_is_maximized() != is_max {
                        ui.set_is_maximized(is_max);
                    }
                });
            }),
            on_hover: Box::new(move |min, max, close| {
                let _ = ui_hover.upgrade_in_event_loop(move |ui| {
                    ui.set_titlebar_min_hover(min);
                    ui.set_titlebar_max_hover(max);
                    ui.set_titlebar_close_hover(close);
                });
            }),
            on_pressed: Box::new(move |min, max, close| {
                let _ = ui_pressed.upgrade_in_event_loop(move |ui| {
                    ui.set_titlebar_min_pressed(min);
                    ui.set_titlebar_max_pressed(max);
                    ui.set_titlebar_close_pressed(close);
                });
            }),
            on_minimize: Box::new(move || {
                let _ = ui_min.upgrade_in_event_loop(|ui| {
                    ui.window().with_winit_window(|w| w.set_minimized(true));
                });
            }),
            on_toggle_maximize: Box::new(|| {}),
            on_close: Box::new(move || {
                let _ = ui_close.upgrade_in_event_loop(|ui| {
                    let _ = ui.hide();
                });
            }),
        },
    );

    let ui_weak = ui.as_weak();
    ui.on_request_drag(move || {
        if let Some(ui) = ui_weak.upgrade() {
            ui.window().with_winit_window(|w| {
                let _ = w.drag_window();
            });
        }
    });

    let ui_weak = ui.as_weak();
    ui.on_request_minimize(move || {
        if let Some(ui) = ui_weak.upgrade() {
            ui.window().with_winit_window(|w| w.set_minimized(true));
        }
    });

    ui.on_request_toggle_maximize(|| {});

    let ui_weak = ui.as_weak();
    ui.on_request_close(move || {
        if let Some(ui) = ui_weak.upgrade() {
            let _ = ui.hide();
        }
    });

    let ui_weak = ui.as_weak();
    ui.on_parent_dir_edited(move |val| {
        if let Some(ui) = ui_weak.upgrade() {
            update_path_preview(&ui, &val);
        }
    });

    let ui_weak = ui.as_weak();
    ui.on_browse_parent_dir(move || {
        if let Some(picked) = picker::pick_folder_native("Select Install Location") {
            if let Some(ui) = ui_weak.upgrade() {
                ui.set_parent_dir(picked.clone().into());
                update_path_preview(&ui, &picked);
            }
        }
    });

    let ui_weak = ui.as_weak();
    ui.on_toggle_details_requested(move |_| {
        if let Some(ui) = ui_weak.upgrade() {
            sync_window_size(&ui);
        }
    });

    let ui_weak = ui.as_weak();
    ui.on_install_requested(move || {
        let Some(ui) = ui_weak.upgrade() else { return };
        let parent_dir = ui.get_parent_dir().to_string();
        let install_dir = installer_ops::resolve_install_dir(&parent_dir);
        if install_dir.as_os_str().is_empty() {
            ui.set_status_text("Please select an install directory.".into());
            ui.set_status_is_error(true);
            return;
        }

        let create_desktop = ui.get_create_desktop_shortcut();
        let launch_after = ui.get_launch_after_install();

        ui.set_is_installing(true);
        ui.set_status_text("Installing...".into());
        ui.set_status_is_error(false);
        ui.set_log_text("Starting Symling installation...\n".into());

        let ui_bg = ui.as_weak();
        std::thread::spawn(move || {
            let append_log = |line: &str| {
                let msg = format!("{line}\n");
                let _ = ui_bg.upgrade_in_event_loop(move |ui| {
                    let mut current = ui.get_log_text().to_string();
                    current.push_str(&msg);
                    ui.set_log_text(current.into());
                });
            };

            let result: Result<std::path::PathBuf, String> = (|| {
                let exe_path = installer_ops::extract_payload_to(&install_dir, |m| append_log(m))?;
                let setup_dest = installer_ops::copy_uninstaller_to(&install_dir)?;
                append_log(&format!("Copied uninstaller: {}", setup_dest.display()));

                if let Some(start_lnk) = installer_ops::start_menu_shortcut_path() {
                    installer_ops::create_shortcut(&start_lnk, &exe_path, &install_dir)?;
                    append_log(&format!("Created Start Menu shortcut: {}", start_lnk.display()));
                }

                if create_desktop {
                    if let Some(desk_lnk) = installer_ops::desktop_shortcut_path() {
                        installer_ops::create_shortcut(&desk_lnk, &exe_path, &install_dir)?;
                        append_log(&format!("Created Desktop shortcut: {}", desk_lnk.display()));
                    }
                }

                installer_ops::write_install_registry(&install_dir, &setup_dest)?;
                append_log("Registered HKCU Uninstall & InstallLocation keys.");
                Ok(exe_path)
            })();

            let _ = ui_bg.upgrade_in_event_loop(move |ui| {
                ui.set_is_installing(false);
                match result {
                    Ok(exe_path) => {
                        ui.set_is_installed(true);
                        ui.set_status_text("Installed successfully.".into());
                        ui.set_status_is_error(false);
                        let mut current = ui.get_log_text().to_string();
                        current.push_str("Installation complete.\n");
                        ui.set_log_text(current.into());
                        if launch_after {
                            let _ = Command::new(&exe_path).current_dir(&install_dir).spawn();
                            let _ = ui.hide();
                        }
                    }
                    Err(err) => {
                        ui.set_status_text("Installation failed.".into());
                        ui.set_status_is_error(true);
                        let mut current = ui.get_log_text().to_string();
                        current.push_str(&format!("ERROR: {err}\n"));
                        ui.set_log_text(current.into());
                    }
                }
            });
        });
    });

    ui.window().with_winit_window(|winit_win| {
        winit_win.set_resizable(false);
    });
    ui.show()?;
    ui.run()
}
