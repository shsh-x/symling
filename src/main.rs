#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod db;
mod disks;
mod engine;
mod fs;
mod installer;
mod logger;
mod watcher;
mod win11;

use slint::winit_030::WinitWindowAccessor;
use slint::ModelRc;
use std::rc::Rc;

slint::include_modules!();

fn cleanup_old_exe() {
    if let Ok(exe_path) = std::env::current_exe() {
        let mut old_os = exe_path.into_os_string();
        old_os.push(".old");
        let old_path = std::path::PathBuf::from(old_os);
        if old_path.exists() {
            let _ = std::fs::remove_file(&old_path);
        }
    }
}

fn main() -> Result<(), slint::PlatformError> {
    cleanup_old_exe();
    let is_demo = std::env::args().any(|a| a == "--demo");
    let is_minimized = std::env::args().any(|a| a == "--minimized");
    let ui = AppWindow::new()?;
    let is_dark = ui.global::<Theme>().get_is_dark();

    let disk_entries = disks::list_disks();
    let default_target_base = disk_entries
        .iter()
        .find(|d| d.drive_type == "Fixed" && !d.letter.starts_with('C'))
        .map(|d| format!("{}\\SymlingStore", d.letter))
        .unwrap_or_else(|| "D:\\SymlingStore".to_string());

    let disk_items: Vec<DiskInfo> = disk_entries
        .into_iter()
        .map(|d| {
            let drive_color = app::drive_color_for_letter(&d.letter);
            DiskInfo {
                letter: d.letter.into(),
                name: d.name.into(),
                drive_type: d.drive_type.into(),
                filesystem: d.filesystem.into(),
                used_text: d.used_text.into(),
                total_text: d.total_text.into(),
                free_text: d.free_text.into(),
                usage_ratio: d.usage_ratio,
                usage_percent: d.usage_percent.into(),
                has_space: d.has_space,
                drive_color,
                source_dots: ModelRc::default(),
            }
        })
        .collect();
    ui.set_disks(ModelRc::from(Rc::new(slint::VecModel::from(disk_items))));

    if is_demo {
        app::setup_demo_mode(&ui);
    } else {
        app::setup_live_mode(&ui, default_target_base);
    }

    let ui_active = ui.as_weak();
    let ui_max = ui.as_weak();
    let ui_hover = ui.as_weak();
    let ui_pressed = ui.as_weak();
    let ui_min = ui.as_weak();
    let ui_toggle_max = ui.as_weak();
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
                    if ui.get_titlebar_min_hover() != min {
                        ui.set_titlebar_min_hover(min);
                    }
                    if ui.get_titlebar_max_hover() != max {
                        ui.set_titlebar_max_hover(max);
                    }
                    if ui.get_titlebar_close_hover() != close {
                        ui.set_titlebar_close_hover(close);
                    }
                });
            }),
            on_pressed: Box::new(move |min, max, close| {
                let _ = ui_pressed.upgrade_in_event_loop(move |ui| {
                    if ui.get_titlebar_min_pressed() != min {
                        ui.set_titlebar_min_pressed(min);
                    }
                    if ui.get_titlebar_max_pressed() != max {
                        ui.set_titlebar_max_pressed(max);
                    }
                    if ui.get_titlebar_close_pressed() != close {
                        ui.set_titlebar_close_pressed(close);
                    }
                });
            }),
            on_minimize: Box::new(move || {
                let _ = ui_min.upgrade_in_event_loop(|ui| {
                    ui.window().with_winit_window(|winit_win| {
                        winit_win.set_minimized(true);
                    });
                });
            }),
            on_toggle_maximize: Box::new(move || {
                let _ = ui_toggle_max.upgrade_in_event_loop(|ui| {
                    ui.window().with_winit_window(|winit_win| {
                        winit_win.set_maximized(!winit_win.is_maximized());
                    });
                });
            }),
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
            ui.window().with_winit_window(|winit_win| {
                let _ = winit_win.drag_window();
            });
        }
    });

    let ui_weak = ui.as_weak();
    ui.on_request_minimize(move || {
        if let Some(ui) = ui_weak.upgrade() {
            ui.window().with_winit_window(|winit_win| {
                winit_win.set_minimized(true);
            });
        }
    });

    let ui_weak = ui.as_weak();
    ui.on_request_toggle_maximize(move || {
        if let Some(ui) = ui_weak.upgrade() {
            ui.window().with_winit_window(|winit_win| {
                winit_win.set_maximized(!winit_win.is_maximized());
            });
        }
    });

    let ui_weak = ui.as_weak();
    ui.on_request_close(move || {
        if let Some(ui) = ui_weak.upgrade() {
            let _ = ui.hide();
        }
    });

    ui.show()?;
    if is_minimized {
        ui.window().with_winit_window(|winit_win| {
            winit_win.set_minimized(true);
        });
    }

    ui.run()
}
