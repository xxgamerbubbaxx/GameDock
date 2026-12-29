//! Screens and actions around the library: save backups, year in review, controllers, the OneLobby
//! account and the startup animation.

use super::*;
use crate::pad::Press;
use crate::saves::{self, Backup, Kind as Copy_, Place};
use crate::account::{self, Account, Shared};
use crate::switches;
use std::sync::atomic::Ordering;

/// The Saves tab of the open game.
pub struct Shelf {
    pub game: String,
    places: Vec<Place>,
    copies: Vec<Backup>,
}

impl App {
    // ------------------------------------------------------------ features that are switched off

    /// Why a feature is off right now. OneLobby Dev keeps everything on, so a fix can be tried out.
    pub(super) fn off(&self, id: &str) -> Option<String> {
        if cfg!(feature = "dev") { None } else { self.switches.off(id, &updater::current()) }
    }

    /// The feature an action belongs to. Undoing things never belongs to one.
    pub(super) fn feature_of(act: &Act) -> Option<&'static str> {
        Some(match act {
            Act::Quick(..) | Act::Grab(..) | Act::PickMod(_) | Act::Install(..) | Act::GetNewer(_) => "mods",
            Act::Go(_) => "sites",
            Act::Link(url) if catalog::site_for(url).map_or(catalog::page_name(url).is_none(), |s| s.name != "Steam Workshop") => "sites",
            Act::Friends(ask) if !matches!(ask, Ask::Leave | Ask::Forget) => "friends",
            Act::LoadFree | Act::GetFree(_) => "free",
            Act::LoadShop | Act::GetItem(_) => "shop",
            Act::LoadClients | Act::SetUpClient(_) | Act::UpdateClients(_) | Act::TakeClient(..) => "clients",
            Act::FindShots => "shots",
            Act::LoadNews(_) => "news",
            Act::Preset(_, Some(_)) => "presets",
            Act::BackUp(_) | Act::Restore(..) => "saves",
            Act::AddPlugin(_) | Act::PluginClick(..) => "plugins",
            Act::Enter(_) | Act::NewCode("pair") => "account",
            Act::Party(path, _) if *path != "partyleave" => "lobby",
            _ => return None,
        })
    }

    pub(super) fn off_note(&self, ui: &mut Ui, id: &str) -> bool {
        let why = self.off(id);
        if let Some(text) = &why {
            note(ui, icon::BLOCK, accent_color(), text);
        }
        why.is_some()
    }

    /// Things OneLobby does by itself every so often.
    pub(super) fn chores(&mut self, ctx: &Context) {
        let time = ctx.input(|i| i.time);
        // Asked once, before anyone can be found. Not while something else is going on.
        let ready = time > 5.0 && self.intro.is_none() && self.dialog.is_none() && self.busy.is_none() && !self.friends_busy && self.view == View::Library;
        let known = self.saved.friends_key.is_none() || self.circle.is_some();
        if self.saved.find.is_none() && ready && known && !cfg!(feature = "shots") && self.off("friends").is_none() {
            self.dialog = Some(Dialog::Findable);
        }
        if time >= self.switches_at {
            self.switches_at = time + 30.0 * 60.0;
            let (net, data) = (self.net.clone(), self.data.clone());
            self.background(ctx, move || Msg::Switches(switches::fetch(&net, &data)));
        }
        if time >= self.newer_at && !self.scanning && self.busy.is_none() && self.off("alerts").is_none() {
            self.newer_at = time + 6.0 * 3600.0;
            let mods = |g: &Game| -> Vec<InstalledMod> { self.saved.mods.iter().filter(|m| m.game_id == g.id).cloned().collect() };
            let games: Vec<(Game, Vec<InstalledMod>)> = self.games.iter().map(|g| (g.clone(), mods(g))).filter(|g| !g.1.is_empty()).collect();
            if !games.is_empty() {
                let net = self.net.clone();
                self.background(ctx, move || Msg::Newer(crate::updates::check(&net, &games)));
            }
        }
    }

    pub(super) fn mod_folder(&self, game: &str) -> Option<PathBuf> {
        self.game(game).and_then(|g| catalog::profile(g).target).map(|t| match t {
            catalog::Target::GameFolder { dir, .. } | catalog::Target::DropIn { dir, .. } => dir,
        })
    }

    // ------------------------------------------------------------ saves

    fn save_places(&self, g: &Game) -> Vec<Place> {
        saves::places(g, self.saved.save_dirs.get(&g.id).map(|p| p.as_path()), scanner::steam_root().as_deref())
    }

    /// Copies the saves before a mod goes in. Without a copy the mod doesn't go in either.
    pub(super) fn keep_saves(&self, game: &str) -> Box<dyn FnOnce() -> Result<(), String> + Send> {
        let Some(g) = self.game(game).filter(|_| !self.saved.no_save_backup && self.off("saves").is_none()) else { return Box::new(|| Ok(())) };
        let (places, data, id) = (self.save_places(g), self.data.clone(), g.id.clone());
        Box::new(move || {
            let done = saves::back_up(&data, &id, &places, Copy_::Mod).map(|_| ());
            done.map_err(|e| format!("{e} The mod wasn't installed. You can switch off save backups in Settings."))
        })
    }

    pub(super) fn open_shelf(&mut self, id: &str) {
        let Some(g) = self.game(id).cloned() else { return };
        self.shelf = Some(Shelf { game: g.id.clone(), places: self.save_places(&g), copies: saves::list(&self.data, &g.id) });
    }

    pub(super) fn saves_act(&mut self, ctx: &Context, act: Act) {
        match act {
            Act::BackUp(id) => {
                let Some(g) = self.game(&id).cloned() else { return };
                self.busy = Some("Backing up your saves".into());
                let (places, data) = (self.save_places(&g), self.data.clone());
                self.background(ctx, move || {
                    Msg::Saves(saves::back_up(&data, &g.id, &places, Copy_::Mine).map(|b| match b {
                        Some(b) => format!("Your {} saves are backed up ({}).", g.name, small_size(b.size)),
                        None => "Nothing changed since your last backup.".into(),
                    }))
                });
            }
            Act::Restore(id, file) => {
                self.dialog = None;
                let Some(g) = self.game(&id).cloned() else { return };
                self.busy = Some("Putting your saves back".into());
                let data = self.data.clone();
                self.background(ctx, move || {
                    Msg::Saves(if friends::is_running(&g) {
                        Err(format!("Close {} first, then restore.", g.name))
                    } else {
                        saves::restore(&data, &g.id, &file).map(|_| format!("Your {} saves are back. What you had before is in the list too.", g.name))
                    })
                });
            }
            Act::PickSaves(id) if !self.picking => {
                self.picking = true;
                self.background(ctx, move || {
                    let ask = rfd::FileDialog::new().set_title("Choose the folder with this game's saves");
                    Msg::PickedSaves(id, ask.set_directory(documents()).pick_folder())
                });
            }
            Act::OwnSaves(id) => {
                self.change(ctx, |s| drop(s.save_dirs.remove(&id)));
                self.open_shelf(&id);
            }
            Act::DropSave(id, file) => {
                self.dialog = None;
                // Only ever one of OneLobby's own copies.
                if saves::list(&self.data, &id).iter().any(|b| b.file == file) {
                    match std::fs::remove_file(&file) {
                        Ok(()) => self.say(ctx, "The backup is deleted.", GOOD),
                        Err(e) => self.say(ctx, format!("Couldn't delete that backup: {e}"), BAD),
                    }
                }
                self.open_shelf(&id);
            }
            _ => {}
        }
    }

    pub(super) fn picked_saves(&mut self, ctx: &Context, id: String, dir: Option<PathBuf>) {
        self.picking = false;
        let Some(dir) = dir else { return };
        let game = self.game(&id).and_then(|g| g.dir.clone());
        // Restoring swaps everything in the folder, so it must hold saves and nothing else.
        if identify::is_shared(&dir) || game.is_some_and(|g| g.starts_with(&dir)) {
            return self.say(ctx, "That folder holds other things too. Pick the folder that only has this game's saves.", BAD);
        }
        self.change(ctx, |s| drop(s.save_dirs.insert(id.clone(), dir)));
        self.open_shelf(&id);
    }

    pub(super) fn saves_tab(&self, ui: &mut Ui, g: &Game, acts: &mut Vec<Act>) {
        self.off_note(ui, "saves");
        let Some(shelf) = self.shelf.as_ref().filter(|s| s.game == g.id) else { return };
        let chosen = self.saved.save_dirs.contains_key(&g.id);
        let card = || Frame::new().fill(card_color()).corner_radius(8.0).inner_margin(Margin::symmetric(16, 12));
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            if shelf.places.is_empty() {
                ui.label(RichText::new("OneLobby doesn't know where this game saves").font(bold(15.0)));
                ui.add(Label::new(RichText::new("Play it once and come back, or pick the folder with its saves yourself. Some games only save online.").color(dim_color())).wrap());
            } else {
                ui.label(RichText::new("Your saves").font(bold(15.0)));
                for p in &shelf.places {
                    ui.add(Label::new(RichText::new(p.dir.display().to_string()).color(dim_color()).font(body(12.5))).truncate());
                }
                if !self.saved.no_save_backup {
                    ui.add(Label::new(RichText::new("OneLobby also copies them before it installs a mod.").color(dim_color())).wrap());
                }
            }
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if !shelf.places.is_empty() && button(ui, icon::SAVE, "Back up now", Kind::Primary).clicked() {
                    acts.push(Act::BackUp(g.id.clone()));
                }
                if button(ui, icon::FOLDER, if shelf.places.is_empty() { "Pick the folder" } else { "Use another folder" }, Kind::Plain).clicked() {
                    acts.push(Act::PickSaves(g.id.clone()));
                }
                if chosen && button(ui, icon::REFRESH, "Find it for me", Kind::Plain).on_hover_text("Forget the folder you picked").clicked() {
                    acts.push(Act::OwnSaves(g.id.clone()));
                }
            });
        });
        if shelf.copies.is_empty() {
            ui.add_space(10.0);
            ui.label(RichText::new("No backups yet.").color(dim_color()));
            return;
        }
        ui.add_space(8.0);
        ui.label(RichText::new(format!("Backups ({})", shelf.copies.len())).font(title(19.0)));
        for b in &shelf.copies {
            card().show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if button(ui, icon::DELETE, "", Kind::Danger).on_hover_text("Delete this backup").clicked() {
                            acts.push(Act::Ask(Dialog::DropSave { game: g.id.clone(), file: b.file.clone(), text: format!("The backup from {} is deleted for good. Your saves in the game stay as they are.", ago(b.at)) }));
                        }
                        if button(ui, icon::UNDO, "Restore", Kind::Plain).clicked() {
                            acts.push(Act::Ask(Dialog::Restore { game: g.id.clone(), file: b.file.clone(), text: format!("Your {} saves go back to how they were {}. What you have now is backed up first, so you can change your mind.", g.name, ago(b.at)) }));
                        }
                        ui.with_layout(Layout::top_down(Align::Min), |ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            ui.label(RichText::new(capital(&ago(b.at))).font(bold(15.0)));
                            ui.label(RichText::new(format!("{}  ·  {}", b.kind.text(), small_size(b.size))).color(dim_color()).font(body(13.0)));
                        });
                    });
                });
            });
        }
    }

    // ------------------------------------------------------------ year in review

    pub(super) fn findable_dialog(&mut self, ctx: &Context, acts: &mut Vec<Act>) {
        if !matches!(self.dialog, Some(Dialog::Findable)) {
            return;
        }
        let new = self.saved.friends_key.is_none();
        let frame = Frame::new().fill(side_color()).stroke(Stroke::new(1.0, line_color())).corner_radius(12.0).inner_margin(24.0);
        Modal::new(Id::unique("findable")).frame(frame).backdrop_color(Color32::from_black_alpha(170)).show(ctx, |ui| {
            ui.set_width(460.0);
            ui.label(RichText::new("People can find you on OneLobby").font(title(21.0)));
            ui.add(Label::new("Others can look you up by your OneLobby name and send you a friend request. They see your name and nothing else, unless you accept.").wrap());
            if new {
                ui.add_space(4.0);
                ui.add(Label::new(RichText::new("Pick the name they see. It's best not to use your real one. This also turns on Friends, so friends you accept see when you're online and what you play.").color(dim_color())).wrap());
                look::field(ui, icon::PERSON, "found-name", &mut self.my_name, "Your OneLobby name", 300.0, 24);
            }
            ui.add(Label::new(RichText::new("You can change this at any time in Settings under Privacy.").color(dim_color())).wrap());
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let ready = !new || !self.my_name.trim().is_empty();
                if ui.add_enabled_ui(ready, |ui| button(ui, icon::DONE, "OK, let people find me", Kind::Primary).clicked()).inner {
                    acts.push(Act::Findable(true));
                    if new {
                        acts.push(Act::Friends(Ask::Join(self.my_name.trim().into(), None)));
                    }
                }
                if button(ui, icon::HIDE, "Keep me hidden", Kind::Plain).clicked() {
                    acts.push(Act::Findable(false));
                }
            });
        });
    }

    /// The part of the Friends page for finding people by name.
    pub(super) fn find_people(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        ui.add_space(14.0);
        ui.label(RichText::new("Find people").font(title(20.0)));
        let look_for = |app: &mut App| {
            app.finding = app.ask.send(Ask::Find(app.their_name.trim().into())).is_ok();
        };
        if self.found.is_none() && !self.finding {
            look_for(self);
        }
        ui.horizontal(|ui| {
            let resp = look::search_box(ui, "find-people", &mut self.their_name, "Search by OneLobby name", 300.0);
            ui.add_space(8.0);
            let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            if ui.add_enabled_ui(!self.finding, |ui| button(ui, icon::SEARCH, "Search", Kind::Plain).clicked()).inner || enter && !self.finding {
                look_for(self);
            }
            if self.finding {
                ui.add(Spinner::new().size(20.0).color(accent_color()));
            }
        });
        match &self.found {
            None => {}
            Some(Err(why)) => note(ui, icon::WARNING, BAD, why),
            Some(Ok(list)) if list.is_empty() => {
                ui.label(RichText::new(if self.their_name.trim().is_empty() { "Nobody new to find right now." } else { "Nobody found with that name. They may have switched off being found." }).color(dim_color()));
            }
            Some(Ok(list)) => {
                let mut added = None;
                for p in list {
                    Frame::new().fill(card_color()).corner_radius(8.0).inner_margin(Margin::symmetric(16, 7)).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if button(ui, icon::BLOCK, "", Kind::Danger).on_hover_text("Block").clicked() {
                                    acts.push(block(p));
                                }
                                if ui.add_enabled_ui(!self.friends_busy, |ui| button(ui, icon::ADD, "Add", Kind::Plain).clicked()).inner {
                                    acts.push(super::send("add", p, format!("Request sent to {}.", p.name)));
                                    added = Some(p.id);
                                }
                                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                                    ui.add(Label::new(RichText::new(&p.name).font(bold(14.5))).truncate());
                                });
                            });
                        });
                    });
                }
                if let (Some(id), Some(Ok(list))) = (added, &mut self.found) {
                    list.retain(|p| p.id != id);
                }
            }
        }
    }

    pub(super) fn maker_page(&mut self, ui: &mut Ui) {
        if self.off_note(ui, "maker") {
            return;
        }
        // Read directly, because a game needs to know what is being held down.
        let held = (self.studio.playing() && self.pad.connected.load(Ordering::Relaxed)).then(pad::held).flatten();
        let ctx = ui.ctx().clone();
        if let Some((text, color)) = self.studio.show(ui, &self.data, held) {
            self.say(&ctx, text, color);
        }
    }

    pub(super) fn review_page(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        let (year, _, _) = today();
        let shown: Vec<Game> = self.games.iter().filter(|g| self.matches(g, &Filter::All) && normalize(&g.name) != "wallpaperengine").cloned().collect();
        let r = Review::of(&shown, &self.saved, year);
        ScrollArea::vertical().id_salt("review").auto_shrink(false).show(ui, |ui| {
            ui.set_max_width((ui.available_width() - 4.0).min(900.0));
            let top = ui.cursor().min;
            Frame::new().fill(side_color()).stroke(Stroke::new(1.0, line_color())).corner_radius(12.0).inner_margin(22.0).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new(format!("Your {year} in games")).font(title(30.0)));
                ui.add_space(8.0);
                if let Some(g) = r.top.first().and_then(|t| shown.iter().find(|g| g.id == t.0)) {
                    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 190.0), Sense::hover());
                    let hero = self.pictures.get(&format!("hero:{}", g.id), 1920, || {
                        let steam = || g.steam_id.clone().map(|id| Source::Steam { id, file: "library_hero.jpg" });
                        g.hero.clone().map(Source::File).or_else(steam)
                    });
                    match hero {
                        Some(t) => picture(ui, &t, rect, 8, 0.3),
                        None => self.paint_wide(ui, g, rect),
                    }
                    let none = Color32::TRANSPARENT;
                    fade(ui.painter(), Rect::from_min_max(pos2(rect.left(), rect.top() + 70.0), rect.max), [none, none, Color32::from_black_alpha(230), Color32::from_black_alpha(230)]);
                    ui.painter().text(rect.left_bottom() + vec2(18.0, -46.0), Align2::LEFT_CENTER, "MOST PLAYED", bold(12.0), Color32::from_white_alpha(200));
                    let name = clipped(ui.painter(), &g.name, title(24.0), Color32::WHITE, rect.width() - 220.0, 1);
                    ui.painter().galley(pos2(rect.left() + 18.0, rect.bottom() - 36.0), name, Color32::WHITE);
                    ui.painter().text(rect.right_bottom() + vec2(-18.0, -24.0), Align2::RIGHT_CENTER, hours(r.top[0].2), title(24.0), Color32::WHITE);
                    ui.add_space(12.0);
                }
                let tiles = [
                    (r.played.to_string(), format!("games played in {year}")), (hours(r.minutes), if r.whole { format!("played in {year}") } else { "played, all time".into() }),
                    (r.mods.to_string(), format!("mods installed in {year}")), (shown.len().to_string(), "games in your library".into()),
                ];
                let (gap, width) = (12.0, (ui.available_width() - 36.0) / 4.0);
                let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 84.0), Sense::hover());
                for (i, (big, small)) in tiles.iter().enumerate() {
                    let rect = Rect::from_min_size(row.min + vec2(i as f32 * (width + gap), 0.0), vec2(width, 84.0));
                    ui.painter().rect_filled(rect, 8.0, card_color());
                    ui.painter().text(rect.left_top() + vec2(14.0, 30.0), Align2::LEFT_CENTER, big, title(26.0), accent_color());
                    let small = clipped(ui.painter(), small, body(12.5), dim_color(), width - 24.0, 1);
                    ui.painter().galley(rect.left_top() + vec2(14.0, 54.0), small, dim_color());
                }
                ui.add_space(14.0);
                let most = r.top.first().map_or(1, |t| t.2.max(1));
                for (_, name, minutes) in &r.top {
                    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::hover());
                    let label = clipped(ui.painter(), name, bold(13.5), ink_color(), 230.0, 1);
                    ui.painter().galley(pos2(rect.left(), rect.center().y - label.size().y / 2.0), label, ink_color());
                    let room = Rect::from_min_max(pos2(rect.left() + 244.0, rect.center().y - 6.0), pos2(rect.right() - 90.0, rect.center().y + 6.0));
                    ui.painter().rect_filled(room, 6.0, raised_color());
                    let full = Rect::from_min_size(room.min, vec2((room.width() * *minutes as f32 / most as f32).max(12.0), 12.0));
                    ui.painter().rect_filled(full, 6.0, fire_color());
                    ui.painter().text(rect.right_center(), Align2::RIGHT_CENTER, hours(*minutes), bold(13.5), dim_color());
                }
            });
            let area = Rect::from_min_max(top, pos2(ui.min_rect().right(), ui.cursor().min.y));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if button(ui, icon::COPY, "Copy as a picture", Kind::Primary).on_hover_text("Paste it in a chat").clicked() {
                    ui.scroll_to_rect(area, Some(Align::Min));
                    self.snap = Some((0, vec2(area.width(), area.height())));
                }
                if let Some((id, name, when)) = &r.waiting {
                    if button(ui, icon::PLAY, &format!("Play {} again", clip_text(name, 26)), Kind::Plain).on_hover_text(format!("You last played it {}", ago(*when))).clicked() {
                        acts.push(Act::Show(View::Game(id.clone())));
                    }
                }
            });
            // The card's top as drawn this frame, for cutting the picture out.
            self.snap_from = area.min;
            ui.add_space(4.0);
            let counted = if r.counted > 0 { format!(" So far that's {}.", hours(r.counted)) } else { String::new() };
            if !r.whole {
                note(ui, icon::CLOCK, dim_color(), &format!("Stores only tell OneLobby your all-time hours, so the hours above aren't just from {year}. OneLobby now counts each year by itself.{counted}"));
            }
            note(ui, icon::SHIELD, GOOD, "This stays on your PC unless you share it.");
            ui.add_space(20.0);
        });
    }

    /// Copies the review once the window has been drawn without the button being pressed.
    pub(super) fn take_picture(&mut self, ctx: &Context) {
        let Some((frames, size)) = &mut self.snap else { return };
        *frames += 1;
        if *frames == 4 {
            let rect = Rect::from_min_size(self.snap_from, *size).intersect(ctx.content_rect());
            let (send, wake, scale) = (self.send.clone(), ctx.clone(), ctx.pixels_per_point());
            self.snap = None;
            ctx.send_viewport_cmd(ViewportCommand::Screenshot(ScreenshotCallback::new(move |image: Arc<ColorImage>| {
                let _ = send.send(Msg::Shot(image.region(&rect, Some(scale))));
                wake.request_repaint();
            })));
        }
        ctx.request_repaint();
    }

    // ------------------------------------------------------------ OneLobby account

    pub(super) fn account_act(&mut self, ctx: &Context, act: Act) {
        let key = self.saved.account.as_ref().map(|a| a.key.clone());
        match (act, key) {
            (Act::Enter(code), None) => {
                self.busy = Some(if code.is_some() { "Connecting this PC" } else { "Making your account" }.into());
                let friends_key = self.saved.friends_key.clone();
                self.background(ctx, move || Msg::Entered(account::enter(code.as_deref(), friends_key)));
            }
            (Act::NewCode(what), Some(key)) => {
                self.busy = Some("Making a code".into());
                self.background(ctx, move || Msg::Code(account::code(&key, what).map_err(friends::Trouble::text)));
            }
            (Act::SignOut, Some(key)) => {
                self.dialog = None;
                // This PC forgets its key either way, so there's nothing to wait for.
                std::thread::spawn(move || account::end(&key, "signout"));
                self.signed_out(ctx);
                self.say(ctx, "This PC is signed out. Your settings are still here.", GOOD);
            }
            (Act::SignOutOthers, Some(key)) => {
                self.busy = Some("Signing out your other PCs".into());
                self.background(ctx, move || Msg::OthersOut(account::end(&key, "others")));
            }
            (Act::DropAccount, Some(key)) => {
                self.dialog = None;
                self.busy = Some("Deleting your account".into());
                self.background(ctx, move || Msg::AccountGone(account::end(&key, "forget")));
            }
            _ => {}
        }
    }

    pub(super) fn entered(&mut self, ctx: &Context, result: Result<account::Entry, String>) {
        self.busy = None;
        match result {
            Ok(e) => {
                self.typed_code.clear();
                // Starting from nothing keeps what is on this PC and adds what is in the account.
                self.change(ctx, |s| s.account = Some(Account { key: e.key.clone(), base: Shared::default() }));
                self.friends_of_account(ctx, &e.key, e.friends);
                self.sync_at = 0.0;
                self.shown_code = e.recovery.map(|c| (c, None));
                self.dialog = self.shown_code.is_some().then_some(Dialog::Account);
                self.say(ctx, if self.shown_code.is_some() { "Your account is ready." } else { "This PC is connected. Your friends and settings are on their way." }, GOOD);
            }
            Err(e) => self.say(ctx, e, BAD),
        }
    }

    pub(super) fn code_news(&mut self, ctx: &Context, result: Result<(String, Option<f64>), String>) {
        self.busy = None;
        match result {
            Ok((code, seconds)) => {
                self.shown_code = Some((code, seconds.map(|s| ctx.input(|i| i.time) + s)));
                self.dialog = Some(Dialog::Account);
            }
            Err(e) => self.say(ctx, e, BAD),
        }
    }

    /// Making an account, joining one, showing a code and looking after it.
    pub(super) fn account_dialog(&mut self, ctx: &Context, acts: &mut Vec<Act>) {
        if self.busy.is_some() || !matches!(self.dialog, Some(Dialog::Account)) {
            return;
        }
        let frame = Frame::new().fill(side_color()).stroke(Stroke::new(1.0, line_color())).corner_radius(12.0).inner_margin(24.0);
        let shown = Modal::new(Id::unique("account")).frame(frame).backdrop_color(Color32::from_black_alpha(170)).show(ctx, |ui| {
            ui.set_width(480.0);
            let say = |ui: &mut Ui, text: &str| {
                ui.add(Label::new(RichText::new(text).color(dim_color())).wrap());
            };
            if let Some((code, until)) = self.shown_code.clone() {
                let left = until.map(|u| u - ui.input(|i| i.time));
                ui.label(RichText::new(if left.is_some() { "Type this on your other PC" } else { "Your recovery code" }).font(title(21.0)));
                match left {
                    Some(s) if s <= 0.0 => say(ui, "This code has run out. Get a new one."),
                    Some(s) => {
                        say(ui, "Open OneLobby there, go to Settings, press Set up next to OneLobby account, and type this code. It works once.");
                        say(ui, &format!("It lasts {} more.", if s < 60.0 { "less than a minute".into() } else { plural((s / 60.0).ceil() as usize, "minute") }));
                        ui.ctx().request_repaint_after_secs(1.0);
                    }
                    None => say(ui, "Write it down and keep it somewhere safe. It gets you back in if you lose this PC. Anyone who has it can open your account, so don't share it."),
                }
                ui.add_space(6.0);
                if left.is_none_or(|s| s > 0.0) {
                    let size = if left.is_some() { 34.0 } else { 23.0 };
                    ui.vertical_centered(|ui| ui.label(RichText::new(account::spaced(&code)).font(title(size)).color(accent_color())));
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if button(ui, icon::DONE, if left.is_some() { "Done" } else { "I saved it" }, Kind::Primary).clicked() {
                        acts.push(Act::Close);
                    }
                    match left {
                        Some(s) if s <= 0.0 => {
                            if button(ui, icon::REFRESH, "New code", Kind::Plain).clicked() {
                                acts.push(Act::NewCode("pair"));
                            }
                        }
                        _ => {
                            if button(ui, icon::COPY, "Copy", Kind::Plain).clicked() {
                                ui.ctx().copy_text(account::spaced(&code));
                            }
                        }
                    }
                });
                return;
            }
            if self.saved.account.is_none() {
                ui.label(RichText::new("Use OneLobby on every PC").font(title(21.0)));
                say(ui, "Your friends, friend code, favorites, hidden games, theme and plugin choices become the same on all your PCs. Mods and save backups stay on each PC.");
                ui.add_space(6.0);
                ui.label(RichText::new("This is my first PC").font(bold(15.0)));
                if button(ui, icon::PERSON, "Make an account", Kind::Primary).clicked() {
                    acts.push(Act::Enter(None));
                }
                ui.add_space(8.0);
                ui.label(RichText::new("I have a code").font(bold(15.0)));
                ui.horizontal(|ui| {
                    let resp = look::field(ui, icon::ADD, "account-code", &mut self.typed_code, "From your other PC", 300.0, 30);
                    ui.add_space(8.0);
                    let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                    let letters = self.typed_code.chars().filter(|c| c.is_ascii_alphanumeric()).count();
                    let ready = letters == 8 || letters == 20;
                    if ui.add_enabled_ui(ready, |ui| button(ui, icon::DONE, "Connect", Kind::Plain).clicked()).inner || (enter && ready) {
                        acts.push(Act::Enter(Some(self.typed_code.trim().to_string())));
                    }
                });
                ui.add_space(8.0);
                note(ui, icon::SHIELD, GOOD, "No email, name or password. OneLobby's server only keeps these settings and your friends list, and you can delete them at any time.");
                ui.add_space(4.0);
                if button(ui, "", "Not now", Kind::Plain).clicked() {
                    acts.push(Act::Close);
                }
                return;
            }
            ui.label(RichText::new("Your OneLobby account").font(title(21.0)));
            say(ui, "Friends, favorites, hidden games, theme and plugins are the same on every PC you add.");
            ui.add_space(4.0);
            for (glyph, name, about, kind, act) in [
                (icon::ADD, "Add a PC", "Shows a code to type on your other PC.", Kind::Primary, Act::NewCode("pair")),
                (icon::SHIELD, "New recovery code", "If you lost the old one. The old one stops working.", Kind::Plain, Act::NewCode("recovery")),
                (icon::BLOCK, "Sign out other PCs", "For a PC you sold or lost. Get a new recovery code too.", Kind::Plain, Act::SignOutOthers),
                (icon::BACK, "Sign out here", "To come back you need a code from another PC or your recovery code.", Kind::Plain, Act::SignOut),
                (icon::DELETE, "Delete account", "Deletes the synced settings and your friends list for good.", Kind::Danger, Act::Ask(Dialog::DropAccount)),
            ] {
                ui.horizontal(|ui| {
                    let (spot, _) = ui.allocate_exact_size(vec2(196.0, 34.0), Sense::hover());
                    let mut child = ui.new_child(UiBuilder::new().max_rect(spot).layout(Layout::left_to_right(Align::Center)));
                    if button(&mut child, glyph, name, kind).clicked() {
                        acts.push(act);
                    }
                    ui.add(Label::new(RichText::new(about).color(dim_color()).font(body(13.0))).wrap());
                });
            }
            ui.add_space(6.0);
            if button(ui, "", "Close", Kind::Plain).clicked() {
                acts.push(Act::Close);
            }
        });
        if shown.should_close() && acts.is_empty() {
            acts.push(Act::Close);
        }
    }

    pub(super) fn signed_out(&mut self, ctx: &Context) {
        if self.saved.account.as_ref().is_some_and(|a| self.saved.friends_key.as_ref() == Some(&a.key)) {
            let _ = self.ask.send(Ask::Forget);
            (self.circle, self.trouble, self.friends_lost) = (None, None, false);
            self.change(ctx, |s| s.friends_key = None);
        }
        self.change(ctx, |s| s.account = None);
    }

    /// Friends follows the account: on or off everywhere.
    fn friends_of_account(&mut self, ctx: &Context, key: &str, on: bool) {
        let using = self.saved.friends_key.as_deref() == Some(key);
        if on && !using {
            (self.friends_lost, self.trouble) = (false, None);
            self.change(ctx, |s| s.friends_key = Some(key.into()));
            let _ = self.ask.send(Ask::Use(key.into()));
        } else if !on && self.saved.friends_key.is_some() {
            let _ = self.ask.send(Ask::Forget);
            (self.circle, self.friends_lost) = (None, false);
            self.change(ctx, |s| s.friends_key = None);
        }
    }

    /// Syncs shortly after something changed here, and every few minutes for changes made elsewhere.
    pub(super) fn account_chores(&mut self, ctx: &Context) {
        let Some(a) = self.saved.account.clone().filter(|_| !self.syncing) else { return };
        let (time, mine) = (ctx.input(|i| i.time), Shared::of(&self.saved));
        if mine != a.base {
            // A moment of rest, so five quick clicks are one save.
            self.sync_at = self.sync_at.min(time + 3.0);
            ctx.request_repaint_after_secs(3.1);
        }
        if time >= self.sync_at {
            self.sync_at = time + 300.0;
            self.syncing = true;
            self.background(ctx, move || Msg::Synced { result: account::sync(&a.key, &a.base, &mine), key: a.key, mine });
        }
    }

    pub(super) fn synced(&mut self, ctx: &Context, key: String, mine: Shared, result: Result<(Shared, bool), friends::Trouble>) {
        self.syncing = false;
        // Someone may have signed out, or in as someone else, in the meantime.
        if self.saved.account.as_ref().is_none_or(|a| a.key != key) {
            return;
        }
        match result {
            Ok((agreed, friends)) => {
                let before = Shared::of(&self.saved);
                let now = Shared::merge(&mine, &before, &agreed);
                if now != before || self.saved.account.as_ref().is_some_and(|a| a.base != agreed) {
                    self.change(ctx, |s| {
                        now.put(s);
                        if let Some(a) = &mut s.account {
                            a.base = agreed;
                        }
                    });
                }
                if now != before {
                    self.use_plugins(ctx);
                    self.share_games();
                }
                // Turning friends on or off here takes a moment to reach the server.
                if !self.friends_busy {
                    self.friends_of_account(ctx, &key, friends);
                }
            }
            Err(friends::Trouble::Unknown) => {
                self.signed_out(ctx);
                self.say(ctx, "This PC isn't part of your OneLobby account any more. Your settings are still here.", BAD);
            }
            // Offline is fine. It tries again by itself.
            Err(_) => {}
        }
    }

    // ------------------------------------------------------------ controllers

    /// Directions become keys, so focus moves the same way for everyone. The rest waits for `pad_moves`.
    pub(super) fn feed_pad(&mut self, ctx: &Context, input: &mut RawInput) {
        #[cfg(feature = "shots")]
        if self.pad_used {
            input.focused = true; // test windows open behind others
        }
        self.pad.awake.store(input.focused && self.busy.is_none(), Ordering::Relaxed);
        let mut press = |key: Key, shift: bool| {
            let modifiers = if shift { Modifiers::SHIFT } else { Modifiers::NONE };
            for pressed in [true, false] {
                input.events.push(Event::Key { key, physical_key: None, pressed, repeat: false, modifiers });
            }
        };
        let (focused, typing) = (ctx.memory(|m| m.focused()).is_some(), ctx.text_edit_focused());
        // One at a time, because each move starts from where the last one ended.
        if let Ok(p) = self.pad.presses.try_recv() {
            ctx.request_repaint();
            self.pad_used = true;
            match p {
                p if self.view == View::Tv && self.dialog.is_none() => self.tv.moves.push(p),
                // While someone plays a game of their own, the buttons belong to that game.
                Press::Select | Press::Play if self.view == View::Maker && self.studio.playing() => self.studio.press(p == Press::Play),
                Press::Back if self.view == View::Maker && self.studio.inside() => self.studio.back(),
                _ if self.view == View::Maker && self.studio.playing() => {}
                Press::Select => press(Key::Enter, false),
                Press::Up | Press::Down | Press::Left | Press::Right if !focused && self.dialog.is_none() && self.pad_home.is_some() => {
                    ctx.memory_mut(|m| m.request_focus(self.pad_home.unwrap()));
                }
                // Nothing to move from yet, or stuck in a text box that wants the arrows itself.
                Press::Up | Press::Left if typing => press(Key::Tab, true),
                Press::Down | Press::Right if typing || !focused => press(Key::Tab, false),
                Press::Up | Press::Left if !focused => press(Key::Tab, false),
                Press::Up => press(Key::ArrowUp, false),
                Press::Down => press(Key::ArrowDown, false),
                Press::Left => press(Key::ArrowLeft, false),
                Press::Right => press(Key::ArrowRight, false),
                other => self.pad_moves.push(other),
            }
        }
        let push = self.pad.scroll.load(Ordering::Relaxed);
        if push != 0 && self.web_room.is_none() {
            // Scrolling needs to know where; the middle of the page is always right.
            let middle = ctx.content_rect().center() + vec2(115.0, 30.0);
            input.events.push(Event::PointerMoved(middle));
            input.events.push(Event::MouseWheel { unit: MouseWheelUnit::Point, delta: vec2(0.0, push as f32 * 0.22), phase: TouchPhase::Move, source: MouseWheelSource::Unknown, modifiers: Modifiers::NONE });
        }
    }

    pub(super) fn pad_acts(&mut self, acts: &mut Vec<Act>) {
        for p in std::mem::take(&mut self.pad_moves) {
            let step = if p == Press::Previous { -1 } else { 1 };
            let turn = |at: usize, len: usize| (at as i32 + step).rem_euclid(len as i32) as usize;
            match (p, &self.view) {
                (Press::Back, _) if self.dialog.is_some() => acts.push(Act::Close),
                (Press::Back, View::Web(Some(id))) => acts.push(Act::Show(View::Game(id.clone()))),
                (Press::Back, View::Library) => {}
                (Press::Back, _) => acts.push(Act::Show(View::Library)),
                _ if self.dialog.is_some() => {}
                (Press::Play, View::Game(id)) => acts.push(Act::Play(id.clone())),
                (Press::Previous | Press::Next, View::Game(_)) => {
                    let tabs = [Tab::Browse, Tab::Installed, Tab::News, Tab::Graphics, Tab::Trophies, Tab::Saves, Tab::Shots];
                    let at = tabs.iter().position(|t| *t == self.tab).unwrap_or(0);
                    acts.push(Act::Tab(tabs[turn(at, tabs.len())]));
                }
                (Press::Previous | Press::Next, view) => {
                    let pages = [View::Library, View::Mods, View::Friends, View::Lobby, View::System, View::Plugins, View::Settings];
                    let at = pages.iter().position(|v| v == view).unwrap_or(0);
                    acts.push(Act::Show(pages[turn(at, pages.len())].clone()));
                }
                _ => {}
            }
        }
    }

    /// What the buttons do, once a controller has been used.
    pub(super) fn pad_help(&self) -> Option<&'static str> {
        let on = self.pad_used && self.pad.connected.load(Ordering::Relaxed);
        on.then_some(if matches!(self.view, View::Game(_)) { "A select  ·  B back  ·  LB RB tabs  ·  Start play" } else { "A select  ·  B back  ·  LB RB pages  ·  Right stick scroll" })
    }

    // ------------------------------------------------------------ startup animation

    /// The logo is built from sparks, the name follows, and two doors open on the library.
    pub(super) fn intro(&mut self, ctx: &Context) {
        const LENGTH: f64 = 2.9;
        const OPEN: f64 = 2.35;
        let Some((clock, smooth)) = &mut self.intro else { return };
        // It has a clock of its own. When loading holds a frame up, the animation waits instead of
        // skipping ahead.
        let dt = ctx.input(|i| i.unstable_dt) as f64;
        if *clock < 0.0 {
            // Starts once the window runs smoothly, or after a second at the latest.
            *smooth = if dt < 0.03 { *smooth + 1 } else { 0 };
            *clock = if *smooth >= 5 { 0.0 } else { *clock + dt.min(0.1) };
        } else {
            *clock += dt.min(1.0 / 30.0);
        }
        let t = clock.max(0.0);
        // A key that was already down when OneLobby opened doesn't count.
        let skip = t > 0.4 && t < OPEN && ctx.input(|i| i.pointer.any_pressed() || i.events.iter().any(|e| matches!(e, Event::Key { pressed: true, repeat: false, .. })));
        if skip {
            // Goes straight to the doors, so it never ends in a jump.
            *clock = OPEN;
        }
        if t >= LENGTH {
            self.intro = None;
            return;
        }
        let part = |from: f64, to: f64| ((t - from) / (to - from)).clamp(0.0, 1.0) as f32;
        let ease = |x: f32| 1.0 - (1.0 - x).powi(3);
        let screen = ctx.content_rect();
        // An area of its own, so a click that skips the animation doesn't also press something below.
        Area::new(Id::unique("intro")).order(Order2::Foreground).fixed_pos(screen.min).show(ctx, |ui| {
            let (rect, _) = ui.allocate_exact_size(screen.size(), Sense::click());
            let p = ui.painter();
            let (c, fire) = (rect.center(), fire_color());
            let door = part(OPEN, LENGTH);
            let apart = door * door * (3.0 - 2.0 * door) * (rect.width() / 2.0 + 30.0);
            let dark = bg_color().lerp_to_gamma(Color32::BLACK, 0.45);
            for (side, x0, x1) in [(-1.0, rect.left(), c.x), (1.0, c.x, rect.right())] {
                let half = Rect::from_min_max(pos2(x0 + side * apart, rect.top()), pos2(x1 + side * apart, rect.bottom()));
                p.rect_filled(half.expand2(vec2(0.5, 0.0)), 0.0, dark);
                if apart > 0.0 {
                    let edge = if side < 0.0 { half.right() } else { half.left() };
                    for (wide, strength) in [(26.0, 0.10), (12.0, 0.22), (3.0, 1.0)] {
                        p.rect_filled(Rect::from_center_size(pos2(edge, rect.center().y), vec2(wide, rect.height())), 0.0, fire.gamma_multiply(strength * (1.0 - door)));
                    }
                }
            }
            let still = 1.0 - ease(part(OPEN, OPEN + 0.28));
            if still <= 0.0 {
                return;
            }
            // A floor of light running towards you.
            let floor = part(0.0, 0.6) * still;
            let level = rect.top() + rect.height() * 0.68;
            for n in -14..=14 {
                let far = pos2(c.x + n as f32 * 26.0, level);
                let near = pos2(c.x + n as f32 * 190.0, rect.bottom());
                p.line_segment([far, near], Stroke::new(1.0, fire.gamma_multiply(0.20 * floor)));
            }
            for n in 0..9 {
                let z = ((n as f32 + t as f32 * 1.6) % 9.0) / 9.0;
                p.hline(rect.x_range(), level + (rect.bottom() - level) * z * z, Stroke::new(1.0, fire.gamma_multiply(0.30 * floor * z)));
            }
            // Sparks fly in from everywhere and become the logo.
            let near = rect.width().hypot(rect.height()) * 0.5;
            for n in 0..90 {
                let odd = |k: f32| ((n as f32 * k).sin() * 43_758.547).fract().abs();
                let go = part(odd(12.9) as f64 * 0.35, 0.55 + odd(78.2) as f64 * 0.35);
                if go <= 0.0 || go >= 1.0 {
                    continue;
                }
                let way = Vec2::angled(odd(39.4) * std::f32::consts::TAU + (1.0 - go) * 0.9);
                let at = |g: f32| c + way * near * (1.0 - g * g * g) * (0.55 + 0.45 * odd(5.7));
                let color = if n % 4 == 0 { accent_color() } else if n % 4 == 1 { Color32::WHITE } else { fire_lit_color() };
                p.line_segment([at((go - 0.07).max(0.0)), at(go)], Stroke::new(1.2 + 2.0 * odd(3.1), color.gamma_multiply(go)));
            }
            // The hit: a flash, rings and splinters.
            let hit = 0.85;
            let flash = part(hit, hit + 0.45);
            if flash > 0.0 && flash < 1.0 {
                for (size, strength) in [(360.0, 0.10), (220.0, 0.16), (120.0, 0.35)] {
                    p.circle_filled(c, size * (0.4 + ease(flash)), fire_lit_color().gamma_multiply(strength * (1.0 - flash)));
                }
            }
            for wait in [0.0, 0.12, 0.26] {
                let ring = part(hit + wait, hit + wait + 0.75);
                if ring > 0.0 && ring < 1.0 {
                    p.circle_stroke(c, 46.0 + 330.0 * ease(ring), Stroke::new(5.0 * (1.0 - ring), fire.gamma_multiply((1.0 - ring) * 0.8)));
                }
            }
            for n in 0..26 {
                let go = part(hit, hit + 0.8);
                if go > 0.0 && go < 1.0 {
                    let way = Vec2::angled(n as f32 * 2.399);
                    let spot = c + way * (50.0 + ease(go) * (120.0 + (n * 37 % 90) as f32)) + vec2(0.0, go * go * 70.0);
                    p.circle_filled(spot, 3.4 * (1.0 - go), if n % 3 == 0 { Color32::WHITE } else { fire_lit_color() });
                }
            }
            let word: Vec<_> = APP.to_uppercase().chars().map(|l| p.layout_no_wrap(l.to_string(), title(52.0), Color32::PLACEHOLDER)).collect();
            let wide: f32 = word.iter().map(|g| g.size().x).sum();
            let land = part(hit - 0.12, hit + 0.1);
            // Lands a little too big, then settles.
            let settle = part(hit + 0.1, hit + 0.6);
            let bounce = 1.0 + 0.22 * (1.0 - settle) * (settle * 9.0).cos() * land;
            let slide = ease(part(1.2, 1.6));
            let leave = 1.0 + (1.0 - still) * 0.5;
            let size = 92.0 * land * bounce * leave;
            let gap = 26.0;
            let middle = c - vec2((wide + gap) / 2.0 * slide, 0.0);
            for (more, strength) in [(34.0, 0.05), (20.0, 0.09), (9.0, 0.16)] {
                let glow = 0.75 + 0.25 * (t as f32 * 5.0).sin();
                p.rect_filled(Rect::from_center_size(middle, Vec2::splat(size + more * land)), (size + more) * 0.24, fire.gamma_multiply(strength * glow * land * still));
            }
            p.rect_filled(Rect::from_center_size(middle, Vec2::splat(size)), size * 0.2, fire.gamma_multiply(still));
            let r = size * 0.24;
            let tip = [vec2(r * 1.05, 0.0), vec2(-r * 0.75, r), vec2(-r * 0.75, -r)].map(|v| middle + v);
            p.add(Shape::convex_polygon(tip.to_vec(), Color32::WHITE.gamma_multiply(land * still), Stroke::NONE));
            // The letters drop in one after another, and a gleam runs over them.
            let mut x = middle.x + 46.0 + gap;
            let gleam = part(1.85, 2.3);
            for (n, letter) in word.into_iter().enumerate() {
                let from = 1.25 + n as f64 * 0.045;
                let (show, fall) = (part(from, from + 0.18), ease(part(from, from + 0.32)));
                let spot = x + letter.size().x / 2.0;
                let lit = (1.0 - ((spot - middle.x - 46.0) / wide.max(1.0) - (gleam * 1.6 - 0.3)).abs() * 6.0).max(0.0) * if gleam > 0.0 && gleam < 1.0 { 1.0 } else { 0.0 };
                let color = ink_color().lerp_to_gamma(fire_lit_color(), lit).gamma_multiply(show * still);
                let (w, h) = (letter.size().x, letter.size().y);
                p.galley_with_override_text_color(pos2(x, c.y - h / 2.0 - (1.0 - fall) * 46.0), letter, color);
                x += w;
            }
            let line = ease(part(1.65, 2.1)) * wide;
            p.rect_filled(Rect::from_min_size(pos2(middle.x + 46.0 + gap, c.y + 34.0), vec2(line, 3.0)), 1.5, fire.gamma_multiply(still));
        });
        ctx.request_repaint();
    }
}

/// Windows has a switch for people who don't want things moving on their screen.
pub fn animations_wanted() -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW};
    let mut on: i32 = 1;
    // SAFETY: Windows writes one BOOL, which is what `on` is.
    unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut on).cast(), 0) };
    on != 0
}

fn hours(minutes: u64) -> String {
    match minutes {
        0..60 => format!("{minutes} min"),
        60..600 => format!("{:.1} h", minutes as f64 / 60.0),
        _ => format!("{} h", minutes / 60),
    }
}

fn small_size(bytes: u64) -> String {
    if bytes < 1_048_576 { format!("{} KB", bytes.div_ceil(1024).max(1)) } else { size_text(bytes) }
}

fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().chain(c).collect())
}

// ---------------------------------------------------------------- counting the year

/// Adds what was played since last time to this year's page of the diary. True if anything changed.
pub fn count_minutes(s: &mut State, games: &[Game], year: u16, now: u64) -> bool {
    let mut changed = false;
    if s.counting_since == 0 {
        s.counting_since = now;
        changed = true;
    }
    for g in games.iter().filter(|g| g.minutes > 0) {
        let before = s.totals.insert(g.id.clone(), g.minutes);
        changed |= before != Some(g.minutes);
        // A game seen for the first time brings its whole past with it, which isn't from this year.
        if let Some(more) = before.and_then(|b| g.minutes.checked_sub(b)).filter(|m| *m > 0) {
            *s.diary.entry(year).or_default().entry(g.id.clone()).or_default() += more;
        }
    }
    changed
}

#[derive(Debug, Default, PartialEq)]
struct Review {
    /// Id, name and minutes of the five most played.
    top: Vec<(String, String, u64)>,
    minutes: u64,
    /// The minutes are really from this year, because OneLobby counted all of it.
    whole: bool,
    counted: u64,
    played: usize,
    mods: usize,
    /// The game that was left alone the longest: id, name, last played.
    waiting: Option<(String, String, u64)>,
}

impl Review {
    fn of(games: &[Game], s: &State, year: u16) -> Review {
        let start = free::iso(&format!("{year}-01-01T00:00:00")).unwrap_or(0);
        let whole = s.counting_since > 0 && s.counting_since <= start;
        let empty = HashMap::new();
        let page = s.diary.get(&year).unwrap_or(&empty);
        let minutes = |g: &Game| if whole { page.get(&g.id).copied().unwrap_or(0) } else { g.minutes };
        let mut top: Vec<(String, String, u64)> = games.iter().map(|g| (g.id.clone(), g.name.clone(), minutes(g))).filter(|g| g.2 > 0).collect();
        top.sort_by(|a, b| b.2.cmp(&a.2).then(a.1.cmp(&b.1)));
        let waiting = games.iter().filter(|g| g.last_played > 0 && g.minutes >= 30).min_by_key(|g| g.last_played);
        Review {
            minutes: top.iter().map(|t| t.2).sum(),
            whole,
            counted: games.iter().filter_map(|g| page.get(&g.id)).sum(),
            played: games.iter().filter(|g| g.last_played >= start).count(),
            mods: s.mods.iter().filter(|m| m.installed_at >= start).count(),
            waiting: waiting.filter(|_| games.len() > 1).map(|g| (g.id.clone(), g.name.clone(), g.last_played)),
            top: top.into_iter().take(5).collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game(id: &str, minutes: u64, last_played: u64) -> Game {
        Game { id: id.into(), name: id.to_uppercase(), minutes, last_played, ..Default::default() }
    }

    #[test]
    fn only_new_minutes_count_for_the_year() {
        let mut s = State::default();
        assert!(count_minutes(&mut s, &[game("a", 6000, 0)], 2026, 50));
        assert!(s.diary.is_empty(), "hours from before OneLobby aren't this year's");
        assert!(!count_minutes(&mut s, &[game("a", 6000, 0)], 2026, 60));
        count_minutes(&mut s, &[game("a", 6030, 0), game("b", 100, 0)], 2026, 70);
        count_minutes(&mut s, &[game("a", 10, 0)], 2026, 80); // another Steam account
        count_minutes(&mut s, &[game("a", 15, 0), game("b", 101, 0)], 2027, 90);
        assert_eq!((s.diary[&2026]["a"], s.diary[&2027]["a"], s.diary[&2027]["b"], s.counting_since), (30, 5, 1, 50));
        assert!(!s.diary[&2026].contains_key("b"));
    }

    #[test]
    fn the_review_says_what_it_knows() {
        let start = free::iso("2026-01-01T00:00:00").unwrap();
        let games = [game("a", 6000, start + 9), game("b", 60, start - 9), game("c", 0, 0)];
        let mut s = State { counting_since: start + 100, ..Default::default() };
        s.diary.entry(2026).or_default().insert("b".into(), 20);
        let r = Review::of(&games, &s, 2026);
        assert_eq!((r.whole, r.minutes, r.counted, r.played, r.top.len()), (false, 6060, 20, 1, 2));
        assert_eq!(r.waiting.unwrap().0, "b");
        s.counting_since = start - 5;
        let r = Review::of(&games, &s, 2026);
        assert_eq!((r.whole, r.minutes, r.top[0].0.as_str()), (true, 20, "b"));
        assert_eq!(Review::of(&[], &State::default(), 2026).top, []);
        assert_eq!((hours(59), hours(90), hours(471_840)), ("59 min".into(), "1.5 h".into(), "7864 h".into()));
    }

    #[test]
    fn a_broken_feature_can_never_trap_anyone() {
        for act in [Act::Remove("x".into()), Act::ModOn("x".into(), false), Act::Update, Act::CheckUpdate, Act::Preset("x".into(), None), Act::Friends(Ask::Leave), Act::SignOut, Act::SignOutOthers, Act::NewCode("recovery"), Act::DropAccount, Act::ForgetSites, Act::DropPlugin("x".into())] {
            assert_eq!(App::feature_of(&act), None);
        }
        assert_eq!(App::feature_of(&Act::Quick("g".into(), "m".into())), Some("mods"));
        assert_eq!(App::feature_of(&Act::Link("https://www.nexusmods.com/".into())), Some("sites"));
        assert_eq!(App::feature_of(&Act::Link("https://some-site.example/".into())), Some("sites"));
        assert_eq!(App::feature_of(&Act::Link("https://store.steampowered.com/app/1/".into())), None);
    }
}
