//! Installs OneLobby for the person who runs it, and takes it out again.
//!
//! There is no separate installer program: GameDock-Setup.exe is OneLobby under another name.
//! Everything goes into the person's own folders, so Windows never asks for an administrator.

use crate::core::*;
use crate::look::{self, *};
use eframe::egui::{self, *};
use std::fs;
use std::io;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use winreg::RegKey;
use winreg::enums::HKEY_CURRENT_USER;

const PROGRAM: &str = if cfg!(feature = "dev") { "GameDock Dev.exe" } else { "GameDock.exe" };
const ICON: &str = "GameDock.ico";
const LINK: &str = if cfg!(feature = "dev") { "OneLobby Dev.lnk" } else { "OneLobby.lnk" };
/// The shortcut's name until 0.12.0.
const OLD_LINK: &str = if cfg!(feature = "dev") { "GameDock Dev.lnk" } else { "GameDock.lnk" };
const NO_WINDOW: u32 = 0x0800_0000;

pub fn home() -> PathBuf {
    env_path("LOCALAPPDATA").join("Programs").join(OLD_NAME)
}

/// Whether the running copy is the installed one.
pub fn is_installed() -> bool {
    std::env::current_exe().is_ok_and(|e| e.parent().is_some_and(|p| p.as_os_str().eq_ignore_ascii_case(home())))
}

fn desktop() -> PathBuf {
    #[cfg(any(test, feature = "shots"))]
    if let Some(d) = std::env::var_os("GAMEDOCK_DESKTOP") {
        return d.into();
    }
    // OneDrive often moves the desktop, and Windows keeps the real place here.
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Explorer\Shell Folders")
        .and_then(|k| k.get_value::<String, _>("Desktop"))
        .map_or_else(|_| env_path("USERPROFILE").join("Desktop"), PathBuf::from)
}
fn start_menu() -> PathBuf {
    env_path("APPDATA").join(r"Microsoft\Windows\Start Menu\Programs")
}
/// The entry under Settings > Apps.
fn entry() -> String {
    let name = OLD_NAME;
    #[cfg(any(test, feature = "shots"))]
    let name = &std::env::var("GAMEDOCK_ENTRY").unwrap_or(name.into());
    format!(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{name}")
}

pub fn has_desktop_link() -> bool {
    [LINK, OLD_LINK].iter().any(|l| desktop().join(l).is_file())
}

/// Makes a shortcut to the installed copy, or to this one if it isn't installed.
pub fn add_desktop_link() -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let icon = exe.with_file_name(ICON);
    if !icon.is_file() {
        let _ = fs::write(&icon, ico());
    }
    link(&desktop().join(LINK), &exe, &icon)?;
    let _ = fs::remove_file(desktop().join(OLD_LINK));
    Ok(())
}

fn link(place: &Path, program: &Path, icon: &Path) -> Result<(), String> {
    // Windows makes the shortcut itself. Paths travel as variables, never as part of the command.
    let make = "$s=(New-Object -ComObject WScript.Shell).CreateShortcut($env:GD_LINK); $s.TargetPath=$env:GD_PROGRAM; $s.WorkingDirectory=[IO.Path]::GetDirectoryName($env:GD_PROGRAM); $s.IconLocation=$env:GD_ICON; $s.Description='Your games in one place'; $s.Save()";
    let _ = place.parent().map(fs::create_dir_all);
    let done = Command::new(powershell())
        .args(["-NoProfile", "-NonInteractive", "-Command", make])
        .env("GD_LINK", place)
        .env("GD_PROGRAM", program)
        .env("GD_ICON", icon)
        .creation_flags(NO_WINDOW)
        .output();
    if done.is_ok_and(|o| o.status.success()) && place.is_file() { Ok(()) } else { Err(format!("Couldn't make the shortcut {}.", place.display())) }
}

fn powershell() -> PathBuf {
    env_path("SystemRoot").join(r"System32\WindowsPowerShell\v1.0\powershell.exe")
}

/// The app's picture in the sizes Windows uses.
fn ico() -> Vec<u8> {
    let sizes = [256usize, 64, 48, 32, 16];
    let pictures: Vec<Vec<u8>> = sizes
        .iter()
        .map(|n| {
            let i = look::app_picture(*n);
            let mut png = Vec::new();
            let _ = image::RgbaImage::from_raw(i.width, i.height, i.rgba).unwrap().write_to(&mut io::Cursor::new(&mut png), image::ImageFormat::Png);
            png
        })
        .collect();
    let mut out = vec![0, 0, 1, 0, sizes.len() as u8, 0];
    let mut at = 6 + 16 * sizes.len();
    for (n, p) in sizes.iter().zip(&pictures) {
        // 256 is written as 0.
        out.extend([*n as u8, *n as u8, 0, 0, 1, 0, 32, 0]);
        out.extend((p.len() as u32).to_le_bytes());
        out.extend((at as u32).to_le_bytes());
        at += p.len();
    }
    out.extend(pictures.concat());
    out
}

/// Copies this program into its own folder. Returns the installed program.
pub fn install(on_desktop: bool, in_menu: bool) -> Result<PathBuf, String> {
    let me = std::env::current_exe().map_err(|e| format!("Couldn't find OneLobby's own file: {e}"))?;
    let dir = home();
    let program = dir.join(PROGRAM);
    let put = |from: &Path, to: &Path| -> io::Result<()> {
        let fresh = to.with_extension("new");
        // Written anew: a copy would keep the browser's mark, and Windows would warn at every start.
        fs::read(from).and_then(|b| fs::write(&fresh, b)).and_then(|_| fs::rename(&fresh, to)).inspect_err(|_| {
            let _ = fs::remove_file(&fresh);
        })
    };
    if !me.as_os_str().eq_ignore_ascii_case(&program) {
        fs::create_dir_all(&dir).map_err(|e| format!("Couldn't create {}: {e}", dir.display()))?;
        put(&me, &program).map_err(|e| match e.kind() {
            io::ErrorKind::PermissionDenied => "OneLobby is open. Close it and try again.".to_string(),
            _ => format!("Couldn't copy OneLobby to {}: {e}", dir.display()),
        })?;
        if let Some(name) = HELPER && me.with_file_name(name).is_file() {
            put(&me.with_file_name(name), &dir.join(name)).map_err(|e| format!("Couldn't copy a needed file: {e}"))?;
        }
    }
    let icon = dir.join(ICON);
    fs::write(&icon, ico()).map_err(|e| format!("Couldn't save OneLobby's picture: {e}"))?;
    register(&program).map_err(|e| format!("OneLobby is copied, but Windows wouldn't add it to the list of apps: {e}"))?;
    // Shortcuts from before the new name would otherwise sit beside the new ones.
    for place in [desktop(), start_menu()] {
        rename_link(&place);
    }
    if in_menu {
        link(&start_menu().join(LINK), &program, &icon)?;
    }
    if on_desktop {
        link(&desktop().join(LINK), &program, &icon)?;
    }
    Ok(program)
}

fn register(program: &Path) -> io::Result<()> {
    let (key, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(entry())?;
    let dir = program.parent().unwrap_or(program);
    key.set_value("DisplayName", &APP)?;
    key.set_value("DisplayVersion", &env!("CARGO_PKG_VERSION"))?;
    key.set_value("Publisher", &"OneLobby")?;
    key.set_value("DisplayIcon", &dir.join(ICON).as_os_str())?;
    key.set_value("InstallLocation", &dir.as_os_str())?;
    key.set_value("UninstallString", &format!("\"{}\" --uninstall", program.display()))?;
    key.set_value("EstimatedSize", &(fs::metadata(program)?.len() as u32 / 1024))?;
    key.set_value("NoModify", &1u32)?;
    key.set_value("NoRepair", &1u32)
}

/// Gives a shortcut made before 0.12.0 the new name. It keeps pointing at the same program.
fn rename_link(place: &Path) {
    let (old, new) = (place.join(OLD_LINK), place.join(LINK));
    if old.is_file() {
        let _ = if new.exists() { fs::remove_file(old) } else { fs::rename(old, new) };
    }
}

/// Keeps the name and version Windows shows right after OneLobby has updated itself.
pub fn refresh() {
    if is_installed() {
        let _ = std::env::current_exe().and_then(|e| register(&e));
        for place in [desktop(), start_menu()] {
            rename_link(&place);
        }
    }
}

/// Takes out what `install` put in. Settings stay, because they hold the way back for mods.
fn uninstall() -> Result<(), String> {
    let (dir, program) = (home(), home().join(PROGRAM));
    for l in [LINK, OLD_LINK] {
        let _ = fs::remove_file(desktop().join(l));
        let _ = fs::remove_file(start_menu().join(l));
    }
    let _ = RegKey::predef(HKEY_CURRENT_USER).delete_subkey_all(entry());
    for f in [ICON.to_string(), format!("{PROGRAM}.old")] {
        let _ = fs::remove_file(dir.join(f));
    }
    // A running program can't delete itself, so Windows does it a moment later. Only OneLobby's own
    // two files are named, and the folder goes only when nothing else is in it.
    let clean = "for($i=0; $i -lt 40 -and (Test-Path -LiteralPath $env:GD_PROGRAM); $i++){ Start-Sleep -Milliseconds 300; Remove-Item -LiteralPath $env:GD_PROGRAM -Force -ErrorAction SilentlyContinue }; Remove-Item -LiteralPath $env:GD_HELPER -Force -ErrorAction SilentlyContinue; if(-not (Get-ChildItem -LiteralPath $env:GD_DIR -Force)){ Remove-Item -LiteralPath $env:GD_DIR -Force }";
    Command::new(powershell())
        .args(["-NoProfile", "-NonInteractive", "-Command", clean])
        .env("GD_PROGRAM", &program)
        .env("GD_HELPER", dir.join(HELPER.unwrap_or(ICON)))
        .env("GD_DIR", &dir)
        .current_dir(env_path("SystemRoot"))
        .creation_flags(NO_WINDOW)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Couldn't delete the last files in {}: {e}", dir.display()))
}

/// Handles the installer's own ways of starting. False means: start OneLobby as usual.
pub fn run(data: &Path) -> bool {
    let has = |a: &str| std::env::args().any(|x| x == a);
    let tell = |text: &str, level| rfd::MessageDialog::new().set_title("OneLobby").set_description(text).set_level(level).show();
    if has("--uninstall") {
        let quiet = has("--quiet");
        let mods = State::load(data).map_or(0, |s| s.0.mods.len());
        let warn = if mods > 0 { format!("\n\nYou still have {} installed. To get your original game files back, choose No, open OneLobby and remove the mods first.", plural(mods, "mod")) } else { String::new() };
        let ask = || {
            let text = format!("Remove OneLobby from this PC? Your games aren't touched, and your OneLobby settings stay in case you come back.{warn}");
            rfd::MessageDialog::new().set_title("OneLobby").set_description(text).set_buttons(rfd::MessageButtons::YesNo).set_level(rfd::MessageLevel::Warning).show() == rfd::MessageDialogResult::Yes
        };
        if quiet || ask() {
            match uninstall() {
                Ok(()) if !quiet => drop(tell("OneLobby is removed.", rfd::MessageLevel::Info)),
                Ok(()) => {}
                Err(e) => drop(tell(&e, rfd::MessageLevel::Warning)),
            }
        }
        return true;
    }
    if has("--install") {
        if let Err(e) = install(true, true) {
            eprintln!("{e}");
            std::process::exit(1);
        }
        return true;
    }
    let named = std::env::current_exe().is_ok_and(|e| e.file_stem().is_some_and(|n| n.to_string_lossy().to_lowercase().contains("setup")));
    if named {
        let options = eframe::NativeOptions {
            viewport: ViewportBuilder::default().with_title("OneLobby Setup").with_inner_size([520.0, 400.0]).with_resizable(false).with_maximize_button(false).with_icon(look::window_icon()),
            centered: true,
            ..Default::default()
        };
        let window = eframe::run_native("OneLobby Setup", options, Box::new(|cc| Ok(Box::new(Window::new(cc)))));
        if window.is_err() {
            // No window on this PC's graphics: install with the usual choices instead.
            match install(true, true) {
                Ok(_) => drop(tell("OneLobby is installed. You'll find it on your desktop.", rfd::MessageLevel::Info)),
                Err(e) => drop(tell(&e, rfd::MessageLevel::Warning)),
            }
        }
        return true;
    }
    false
}

/// The installer's window.
struct Window {
    desktop: bool,
    menu: bool,
    done: Option<Result<PathBuf, String>>,
    work: Option<std::sync::mpsc::Receiver<Result<PathBuf, String>>>,
}

impl Window {
    fn new(cc: &eframe::CreationContext<'_>) -> Window {
        look::setup(&cc.egui_ctx);
        Window { desktop: true, menu: true, done: None, work: None }
    }
}

impl eframe::App for Window {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if let Some(answer) = self.work.as_ref().and_then(|w| w.try_recv().ok()) {
            (self.done, self.work) = (Some(answer), None);
        }
        let frame = Frame::new().fill(bg_color()).inner_margin(Margin::symmetric(32, 28));
        CentralPanel::default().frame(frame).show(ui, |ui| {
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(44.0, 44.0), Sense::hover());
                ui.painter().rect_filled(r, 10.0, fire_color());
                ui.painter().text(r.center(), Align2::CENTER_CENTER, icon::PLAY, icons(20.0), Color32::WHITE);
                ui.add_space(6.0);
                ui.label(RichText::new("ONELOBBY").font(title(30.0)));
            });
            ui.add_space(10.0);
            if let Some(Ok(program)) = &self.done {
                ui.label(RichText::new("OneLobby is installed").font(title(22.0)));
                ui.add(Label::new("You can delete this setup file. OneLobby keeps itself up to date from now on.").wrap());
                ui.add_space(24.0);
                if launch(ui, "Open OneLobby").clicked() {
                    let _ = Command::new(program).spawn();
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                }
                return;
            }
            let again = home().join(PROGRAM).is_file();
            ui.label(RichText::new(if again { "Install over the copy you have" } else { "All your games in one place" }).font(title(22.0)));
            ui.add(Label::new(RichText::new("Installs just for you, in your own folder. Your settings, friends and mods stay as they are.").color(dim_color())).wrap());
            ui.add_space(14.0);
            for (on, text) in [(&mut self.desktop, "Put a shortcut on the desktop"), (&mut self.menu, "Add it to the Start menu")] {
                ui.horizontal(|ui| {
                    if switch(ui, *on, text) {
                        *on = !*on;
                    }
                    ui.add_space(6.0);
                    ui.label(text);
                });
            }
            ui.add_space(16.0);
            if self.work.is_some() {
                ui.horizontal(|ui| {
                    ui.add(Spinner::new().size(22.0).color(accent_color()));
                    ui.label("Installing OneLobby");
                });
            } else if launch(ui, "Install").clicked() {
                self.done = None;
                let (send, work) = std::sync::mpsc::channel();
                let (desktop, menu, wake) = (self.desktop, self.menu, ctx.clone());
                std::thread::spawn(move || {
                    let _ = send.send(install(desktop, menu));
                    wake.request_repaint();
                });
                self.work = Some(work);
            }
            if let Some(Err(e)) = &self.done {
                ui.add_space(8.0);
                note(ui, icon::WARNING, BAD, e);
            }
        });
        #[cfg(feature = "shots")]
        self.script(&ctx);
    }
}

fn launch(ui: &mut Ui, label: &str) -> egui::Response {
    button(ui, icon::DONE, label, Kind::Primary)
}

/// Test helper: presses Install and saves pictures. Left out of normal builds.
#[cfg(feature = "shots")]
impl Window {
    fn script(&mut self, ctx: &Context) {
        let Ok(out) = std::env::var("GAMEDOCK_SETUP") else { return };
        ctx.request_repaint_after_secs(0.1);
        let time = ctx.input(|i| i.time);
        let shot = |name: &str| {
            let file = format!("{out}\\{name}.png");
            if !Path::new(&file).exists() {
                let done = ScreenshotCallback::new(move |img: std::sync::Arc<ColorImage>| {
                    let raw: Vec<u8> = img.pixels().iter().flat_map(|p| p.to_array()).collect();
                    let _ = image::save_buffer(&file, &raw, img.resolution()[0] as u32, img.resolution()[1] as u32, image::ColorType::Rgba8);
                });
                ctx.send_viewport_cmd(ViewportCommand::Screenshot(done));
            }
        };
        match (&self.done, &self.work) {
            (None, None) if time > 1.5 => self.done = Some(install(self.desktop, self.menu)),
            (None, None) if time > 0.7 => shot("before"),
            (Some(_), _) if time > 6.0 => ctx.send_viewport_cmd(ViewportCommand::Close),
            (Some(_), _) => shot("after"),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_icon_holds_every_size() {
        let i = ico();
        assert_eq!((i[2], i[4]), (1, 5));
        for n in 0..5 {
            let e = 6 + n * 16;
            let part = |a: usize| u32::from_le_bytes(i[a..a + 4].try_into().unwrap()) as usize;
            let png = image::load_from_memory(&i[part(e + 12)..part(e + 12) + part(e + 8)]).unwrap();
            assert_eq!(png.width() as u8, i[e], "256 is written as 0");
        }
    }

    #[test]
    fn old_shortcuts_get_the_new_name() {
        let dir = std::env::temp_dir().join(format!("gamedock-rename-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let (old, new) = (dir.join(OLD_LINK), dir.join(LINK));
        rename_link(&dir);
        assert!(!new.exists(), "nobody gets a shortcut they didn't have");
        fs::write(&old, "a").unwrap();
        rename_link(&dir);
        assert!(!old.exists() && fs::read(&new).unwrap() == b"a");
        fs::write(&old, "b").unwrap();
        rename_link(&dir);
        assert!(!old.exists() && fs::read(&new).unwrap() == b"a", "never two of them");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_places_from_before_the_new_name_stay() {
        // Changing any of these would leave people without updates or settings.
        assert!(home().ends_with(OLD_NAME) && PROGRAM.starts_with("GameDock"));
        assert!(entry().ends_with(OLD_NAME));
        assert!(OLD_NAME.starts_with("GameDock") && APP.starts_with("OneLobby"));
    }

    #[test]
    fn shortcuts_are_made() {
        let dir = std::env::temp_dir().join(format!("gamedock-link {}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let (program, icon) = (dir.join("It's $a.exe"), dir.join("a.ico"));
        fs::write(&program, "x").unwrap();
        fs::write(&icon, ico()).unwrap();
        link(&dir.join("sub").join("Go.lnk"), &program, &icon).unwrap();
        assert!(link(&dir.join("bad?name.lnk"), &program, &icon).is_err());
        fs::remove_dir_all(&dir).unwrap();
    }
}
