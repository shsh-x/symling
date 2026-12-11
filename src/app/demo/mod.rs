mod disks_history;
mod installer;
mod settings;
mod symlinks;
mod watchers;

use super::confirm::ConfirmState;
use super::helpers::sync_system_accent;
use crate::AppWindow;

pub(crate) fn setup_demo_mode(ui: &AppWindow) {
    let confirm = ConfirmState::default();
    confirm.bind(ui);

    ui.set_symlinks_is_demo(true);
    sync_system_accent(ui);
    ui.invoke_apply_theme(ui.get_settings_theme_index());

    settings::setup_demo_settings(ui);
    symlinks::setup_demo_symlinks(ui, confirm.clone());
    watchers::setup_demo_watchers(ui, confirm.clone());
    installer::setup_demo_installer(ui);
    disks_history::setup_demo_disks_and_history(ui, confirm);
}
