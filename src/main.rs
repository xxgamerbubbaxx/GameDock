#![cfg_attr(not(test), windows_subsystem = "windows")]

mod account;
mod app;
mod catalog;
mod clients;
mod core;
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
        return complain(&format!("GameDock can't create its folder at {}: {e}", data.display()));
    }
    // Two copies running at once would overwrite each other's record of installed mods.
    let lock = std::fs::OpenOptions::new().write(true).create(true).truncate(false).share_mode(0).open(data.join("running.lock"));
    let Ok(lock) = lock else {
        return complain("GameDock is already open.");
    };
    let (state, warning) = match core::State::load(&data) {
        Ok(s) => s,
        Err(e) => return complain(&format!("GameDock can't read its saved settings: {e}")),
    };
    setup::refresh();
    installer::clear_staging(&data);
    let _ = std::fs::remove_dir_all(web::downloads(&data));

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(core::APP)
            .with_inner_size([1280.0, 820.0])
            .with_min_inner_size([900.0, 600.0])
            .with_icon(look::window_icon()),
        centered: true,
        ..Default::default()
    };
    let run = eframe::run_native("GameDock", options, Box::new(move |cc| Ok(Box::new(app::App::new(cc, data, state, warning, lock)))));
    if let Err(e) = run {
        complain(&format!("GameDock couldn't open its window. Updating your graphics driver may help.\n\n{e}"));
    }
}

fn complain(text: &str) {
    rfd::MessageDialog::new().set_title("GameDock").set_description(text).set_level(rfd::MessageLevel::Warning).show();
}
