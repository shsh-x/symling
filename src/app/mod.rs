mod backup;
mod confirm;
mod core;
mod demo;
mod disks;
mod helpers;
mod history;
mod installer;
mod picker;
mod settings;
mod symlinks;
mod watchers;
mod wizard;

pub(crate) use core::setup_live_mode;
pub(crate) use demo::setup_demo_mode;
pub(crate) use disks::drive_color_for_letter;
