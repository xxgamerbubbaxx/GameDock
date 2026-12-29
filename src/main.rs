#![cfg_attr(not(test), windows_subsystem = "windows")]

mod account;
mod app;
mod catalog;
mod clients;
mod core;
mod discord;
mod fps;
mod free;
mod freely;
mod friends;
mod gallery;
mod graphics;
mod hunt;
mod identify;
mod installer;
mod look;
mod maker;
mod news;
mod pad;
mod party;
mod pictures;
mod plugins;
mod progress;
mod registered;
mod scanner;
mod saves;
mod setup;
mod shop;
mod studio;
mod switches;
mod system;
mod tray;
mod trophies;
mod updater;
mod updates;
mod web;

use eframe::egui;
use std::os::windows::fs::OpenOptionsExt;

fn main() {
    let data = core::default_data_dir();
    if setup::run(&data) {
        return;
    }
    if let Err(e) = std::fs::create_dir_all(&data) {
        return complain(&format!("OneLobby can't create its folder at {}: {e}", data.display()));
    }
    // Two copies running at once would overwrite each other's record of installed mods.
    let lock = std::fs::OpenOptions::new().write(true).create(true).truncate(false).share_mode(0).open(data.join("running.lock"));
    let Ok(lock) = lock else {
        if tray::wake_other(&data) {
            return;
        }
        return complain("OneLobby is already open.");
    };
    let (state, warning) = match core::State::load(&data) {
        Ok(s) => s,
        Err(e) => return complain(&format!("OneLobby can't read its saved settings: {e}")),
    };
    setup::refresh();
    installer::clear_staging(&data);
    let _ = std::fs::remove_dir_all(web::downloads(&data));

    // Started together with Windows: wait by the clock. The window shows for a moment before it can
    // be hidden, so it starts outside the screen.
    let quiet = std::env::args().any(|a| a == "--quiet");
    let window = egui::ViewportBuilder::default();
    let window = if quiet { window.with_position([-20_000.0, -20_000.0]).with_active(false) } else { window };
    let options = eframe::NativeOptions {
        viewport: window
            .with_title(core::APP)
            .with_inner_size([1280.0, 820.0])
            .with_min_inner_size([900.0, 600.0])
            .with_icon(look::window_icon()),
        centered: !quiet,
        ..Default::default()
    };
    let run = eframe::run_native("OneLobby", options, Box::new(move |cc| Ok(Box::new(app::App::new(cc, data, state, warning, lock, quiet)))));
    if let Err(e) = run {
        complain(&format!("OneLobby couldn't open its window. Updating your graphics driver may help.\n\n{e}"));
    }
}

fn complain(text: &str) {
    rfd::MessageDialog::new().set_title("OneLobby").set_description(text).set_level(rfd::MessageLevel::Warning).show();
}
