//! Collections, screenshots, the page for freeing up space, and OneLobby's own store.

use super::*;
use crate::gallery::{self, Places, Shot};
use crate::shop::{self, Got, Item};

pub const MOST_GROUPS: usize = 30;
const LONG_AGO: u64 = 182 * 86_400;

/// What these pages remember while OneLobby is open.
#[derive(Default)]
pub struct Kept {
    pub shots: Option<Vec<Shot>>,
    pub shots_busy: bool,
    /// Sorted by how long ago you played, and not by size.
    by_age: bool,
    /// The store with the time it was loaded.
    pub shop: Option<(u64, Result<Vec<Item>, String>)>,
    pub shop_busy: bool,
}

fn tidy(name: &str) -> String {
    name.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(24).collect::<String>().trim().to_string()
}

/// Renames, makes or changes a collection. Returns its name, or why it can't be.
fn keep_group(groups: &mut Vec<Group>, old: Option<&str>, name: &str, games: Vec<String>) -> Result<String, String> {
    let name = tidy(name);
    if name.is_empty() {
        return Err("Give your collection a name first.".into());
    }
    if groups.iter().any(|g| Some(g.name.as_str()) != old && g.name.to_lowercase() == name.to_lowercase()) {
        return Err(format!("You already have a collection called {name}."));
    }
    if old.is_none() && groups.len() >= MOST_GROUPS {
        return Err(format!("You can have up to {MOST_GROUPS} collections. Delete one first."));
    }
    let new = Group { name: name.clone(), games };
    match groups.iter_mut().find(|g| Some(g.name.as_str()) == old) {
        Some(g) => *g = new,
        None => groups.push(new),
    }
    groups.sort_by_key(|g| g.name.to_lowercase());
    Ok(name)
}

fn window(id: &str) -> Modal {
    let frame = Frame::new().fill(side_color()).stroke(Stroke::new(1.0, line_color())).corner_radius(12.0).inner_margin(24.0);
    Modal::new(Id::unique(id)).frame(frame).backdrop_color(Color32::from_black_alpha(170))
}

/// A line that can be ticked. Returns whether it was pressed.
fn tick(ui: &mut Ui, label: &str, on: bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width() - 8.0, 32.0), Sense::click());
    if !in_sight(ui, &resp, rect) {
        return false;
    }
    ui.painter().rect_filled(rect, 6.0, if resp.hovered() { raised_color() } else { card_color() });
    let spot = Rect::from_center_size(pos2(rect.left() + 20.0, rect.center().y), Vec2::splat(17.0));
    ui.painter().rect(spot, 4.0, if on { fire_color() } else { Color32::TRANSPARENT }, Stroke::new(1.0, if on { fire_color() } else { dim_color() }), StrokeKind::Inside);
    if on {
        ui.painter().text(spot.center(), Align2::CENTER_CENTER, icon::DONE, icons(11.0), Color32::WHITE);
    }
    let text = clipped(ui.painter(), label, body(14.0), ink_color(), rect.width() - 54.0, 1);
    ui.painter().galley(pos2(rect.left() + 40.0, rect.center().y - text.size().y / 2.0), text, ink_color());
    focus_ring(ui, &resp, rect);
    let label = label.to_string();
    resp.widget_info(move || WidgetInfo::selected(Role::CheckBox, true, on, &label));
    resp.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

/// How someone takes a game off their PC.
#[derive(Debug, PartialEq)]
enum Way {
    Steam(String),
    Epic,
    Windows,
    Store(String),
    /// OneLobby doesn't know how it got there, so it only shows the folder.
    Folder(PathBuf),
}

fn way_out(g: &Game, got: &HashMap<String, Got>) -> Option<Way> {
    if let Some((id, _)) = got.iter().find(|(_, o)| !o.program.as_os_str().is_empty() && g.launch.eq_ignore_ascii_case(&o.program.display().to_string())) {
        return Some(Way::Store(id.clone()));
    }
    match g.store.as_str() {
        "Steam" => g.steam_id.clone().map(Way::Steam),
        "Epic Games" => Some(Way::Epic),
        _ if g.id.starts_with("manual:") => g.dir.clone().filter(|d| d.is_dir()).map(Way::Folder),
        _ => Some(Way::Windows),
    }
}

impl App {
    pub(super) fn more_act(&mut self, ctx: &Context, act: Act) {
        match act {
            Act::InGroup(game, name) => self.change(ctx, |s| {
                if let Some(g) = s.groups.iter_mut().find(|g| g.name == name) {
                    toggle(&mut g.games, &game);
                }
            }),
            Act::KeepGroup { old, name, games, stay } => {
                let mut groups = self.saved.groups.clone();
                match keep_group(&mut groups, old.as_deref(), &name, games) {
                    Ok(name) => {
                        self.change(ctx, |s| s.groups = groups);
                        match (stay, &mut self.dialog) {
                            // Made from a game's own window, which stays open.
                            (true, Some(Dialog::Groups { name, .. })) => name.clear(),
                            _ => {
                                self.dialog = None;
                                self.filter = Filter::Group(name);
                                self.show(ctx, View::Library);
                            }
                        }
                    }
                    Err(e) => self.say(ctx, e, BAD),
                }
            }
            Act::DropGroup(name) => {
                self.dialog = None;
                self.change(ctx, |s| s.groups.retain(|g| g.name != name));
                if self.filter == Filter::Group(name.clone()) {
                    self.filter = Filter::All;
                }
                self.say(ctx, format!("{name} is gone. The games in it are still in your library."), GOOD);
            }
            Act::Uninstall(id) => {
                let Some(g) = self.game(&id).cloned() else { return };
                let (result, said) = match way_out(&g, &self.saved.shop) {
                    Some(Way::Steam(app)) => (open(&format!("steam://uninstall/{app}"), "", None), "Steam asks you before it removes anything.".to_string()),
                    Some(Way::Epic) => (open("com.epicgames.launcher://library", "", None), format!("In Epic's library, press the three dots at {} and then Uninstall.", g.name)),
                    Some(Way::Windows) => (open("ms-settings:appsfeatures", "", None), format!("Windows shows your apps. Look for {} there and press Uninstall.", g.name)),
                    Some(Way::Store(item)) => {
                        self.dialog = Some(Dialog::DropItem { id: item, name: g.name });
                        return;
                    }
                    Some(Way::Folder(dir)) => (open(&dir.display().to_string(), "", None), format!("You added {} yourself, so OneLobby doesn't know how to uninstall it. This is its folder.", g.name)),
                    None => return,
                };
                match result {
                    Ok(()) => self.say(ctx, said, GOOD),
                    Err(e) => self.say(ctx, format!("Couldn't open that. {e}"), BAD),
                }
            }
            Act::FindShots if !self.more.shots_busy && !self.scanning => {
                self.more.shots_busy = true;
                let (games, state) = (self.games.clone(), self.saved.clone());
                self.background(ctx, move || Msg::Shots(gallery::find(&games, &Places::of(&state))));
            }
            Act::PickShots if !self.picking => {
                self.picking = true;
                self.background(ctx, || Msg::PickedShots(rfd::FileDialog::new().set_title("Choose a folder with screenshots").pick_folder()));
            }
            Act::DropShots(dir) => {
                self.change(ctx, |s| s.shot_dirs.retain(|d| *d != dir));
                self.more.shots = None;
            }
            Act::CopyShot(file) => {
                self.background(ctx, move || {
                    let image = image::ImageReader::open(&file).ok().and_then(|r| r.with_guessed_format().ok()).and_then(|r| r.decode().ok()).map(|i| i.to_rgba8());
                    Msg::CopiedShot(image.map(|i| ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], &i)))
                });
            }
            Act::ShotAsPhoto(file) => {
                self.dialog = None;
                let to = self.data.join("background.jpg");
                self.background(ctx, move || Msg::Photo(Some(look::prepare_photo(&file, &to))));
            }
            Act::ShowFile(file) => {
                let program = env_path("SystemRoot").join("explorer.exe");
                if let Err(e) = open(&program.display().to_string(), &format!("/select,\"{}\"", file.display()), None) {
                    self.say(ctx, format!("Couldn't open that folder. {e}"), BAD);
                }
            }
            Act::LoadShop if !self.more.shop_busy => {
                self.more.shop_busy = true;
                let net = self.net.clone();
                self.background(ctx, move || Msg::Shop(shop::fetch(&net)));
            }
            Act::GetItem(item) if self.busy.is_none() => {
                if !item.code.is_empty() {
                    match crate::maker::Made::from_code(&item.code).and_then(|mut g| {
                        g.name = item.name.clone();
                        crate::maker::save(&self.data, &mut g)
                    }) {
                        Ok(()) => {
                            self.change(ctx, |s| drop(s.shop.insert(item.id.clone(), Got::default())));
                            self.studio = Studio::default();
                            self.say(ctx, format!("{} is yours. Find it under Make a game.", item.name), GOOD);
                        }
                        Err(e) => self.say(ctx, e, BAD),
                    }
                    return;
                }
                self.busy = Some(format!("Getting {}", item.name));
                let progress = Progress::new(&item.name);
                self.progress = Some(progress.clone());
                let data = self.data.clone();
                self.background(ctx, move || {
                    let result = shop::install(&data, &item, &progress).map(|program| {
                        let art = item.picture_url().and_then(|u| crate::catalog::agent().get(&u).call().ok()?.body_mut().with_config().limit(8_000_000).read_to_vec().ok());
                        let cover = data.join("art").join(format!("shop-{}.jpg", item.id));
                        let kept = art.is_some_and(|a| image::load_from_memory(&a).is_ok() && std::fs::create_dir_all(data.join("art")).and_then(|_| std::fs::write(&cover, a)).is_ok());
                        let root = data.join("games").join(&item.id);
                        let size = identify::folder_size(&root, &mut 200_000);
                        ManualGame { name: item.name.clone(), path: program.clone(), exe: Some(program), root: Some(root), size, cover: kept.then_some(cover), checked: true, ..Default::default() }
                    });
                    Msg::GotItem(item, result)
                });
            }
            Act::Buy(name, url) => match open(&url, "", None) {
                Ok(()) => self.say(ctx, format!("The page for {name} is open in your browser. You buy it there, and OneLobby never sees your payment details."), GOOD),
                Err(e) => self.say(ctx, format!("Couldn't open the page. {e}"), BAD),
            },
            Act::DropItem(id) => {
                self.dialog = None;
                match shop::remove(&self.data, &id) {
                    Ok(()) => {
                        let program = self.saved.shop.get(&id).map(|g| g.program.clone()).unwrap_or_default();
                        self.change(ctx, |s| {
                            s.shop.remove(&id);
                            s.manual.retain(|m| m.path != program);
                        });
                        self.scan(ctx);
                        if matches!(self.view, View::Game(_)) {
                            self.show(ctx, View::Library);
                        }
                        self.say(ctx, "It's off your PC. You can get it again from the store.", GOOD);
                    }
                    Err(e) => self.say(ctx, e, BAD),
                }
            }
            _ => {}
        }
    }

    pub(super) fn got_item(&mut self, ctx: &Context, item: Item, result: Result<ManualGame, String>) {
        (self.busy, self.progress) = (None, None);
        match result {
            Ok(game) => {
                self.change(ctx, |s| {
                    s.shop.insert(item.id, Got { sha256: item.sha256, program: game.path.clone() });
                    match s.manual.iter_mut().find(|m| m.path == game.path) {
                        // Keeps the play time, and a name or picture someone picked.
                        Some(m) => (m.size, m.root) = (game.size, game.root),
                        None => s.manual.push(game),
                    }
                });
                self.pictures.forget("");
                self.scan(ctx);
                self.say(ctx, format!("{} is in your library.", item.name), GOOD);
            }
            Err(e) => self.say(ctx, e, BAD),
        }
    }

    // ------------------------------------------------------------ collections

    /// Which collections one game is in.
    pub(super) fn groups_dialog(&mut self, ctx: &Context, acts: &mut Vec<Act>) {
        let Some(Dialog::Groups { game, .. }) = &self.dialog else { return };
        let Some(title_text) = self.game(game).map(|g| g.name.clone()) else { return };
        let groups = &self.saved.groups;
        let Some(Dialog::Groups { game, name }) = &mut self.dialog else { return };
        let shown = window("groups").show(ctx, |ui| {
            ui.set_width(400.0);
            ui.add(Label::new(RichText::new(format!("Collections for {title_text}")).font(title(21.0))).truncate());
            if groups.is_empty() {
                ui.add(Label::new(RichText::new("Collections are your own groups of games, like Horror, Finished or With friends. Make your first one here.").color(dim_color())).wrap());
            }
            ScrollArea::vertical().max_height(260.0).auto_shrink([false, true]).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                for g in groups {
                    if tick(ui, &g.name, g.games.contains(game)) {
                        acts.push(Act::InGroup(game.clone(), g.name.clone()));
                    }
                }
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let resp = field(ui, icon::EDIT, "group-new", name, "Name a new collection", 290.0, 24);
                let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                ui.add_space(6.0);
                let ready = !name.trim().is_empty();
                if ui.add_enabled_ui(ready, |ui| button(ui, icon::ADD, "Make", Kind::Plain).clicked()).inner || enter && ready {
                    acts.push(Act::KeepGroup { old: None, name: name.clone(), games: vec![game.clone()], stay: true });
                }
            });
            ui.add_space(8.0);
            if button(ui, icon::DONE, "Done", Kind::Primary).clicked() {
                acts.push(Act::Close);
            }
        });
        if shown.should_close() && acts.is_empty() {
            acts.push(Act::Close);
        }
    }

    /// Makes a collection or changes one: its name and the games in it.
    pub(super) fn group_dialog(&mut self, ctx: &Context, acts: &mut Vec<Act>) {
        let mut all: Vec<(String, String)> = self.games.iter().filter(|g| !self.saved.hidden.contains(&g.id)).map(|g| (g.id.clone(), g.name.clone())).collect();
        let Some(Dialog::Group { old, name, games, sure }) = &mut self.dialog else { return };
        all.sort_by_key(|g| g.1.to_lowercase());
        let shown = window("group").show(ctx, |ui| {
            ui.set_width(440.0);
            ui.label(RichText::new(if old.is_some() { "Change this collection" } else { "New collection" }).font(title(21.0)));
            field(ui, icon::EDIT, "group-name", name, "Its name, like Horror or With friends", 440.0, 24);
            ui.label(RichText::new(format!("Games in it ({})", all.iter().filter(|g| games.contains(&g.0)).count())).color(dim_color()));
            ScrollArea::vertical().max_height(300.0).auto_shrink([false, true]).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                for (id, label) in &all {
                    if tick(ui, label, games.contains(id)) {
                        toggle(games, id);
                    }
                }
            });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.add_enabled_ui(!name.trim().is_empty(), |ui| button(ui, icon::DONE, "Save", Kind::Primary).clicked()).inner {
                    acts.push(Act::KeepGroup { old: old.clone(), name: name.clone(), games: games.clone(), stay: false });
                }
                if button(ui, "", "Cancel", Kind::Plain).clicked() {
                    acts.push(Act::Close);
                }
                if let Some(old) = old {
                    if button(ui, icon::DELETE, if *sure { "Press again to delete" } else { "Delete" }, Kind::Danger).on_hover_text("The games stay in your library").clicked() {
                        if *sure {
                            acts.push(Act::DropGroup(old.clone()));
                        }
                        *sure = !*sure;
                    }
                }
            });
        });
        if shown.should_close() && acts.is_empty() {
            acts.push(Act::Close);
        }
    }

    // ------------------------------------------------------------ freeing up space

    pub(super) fn space_page(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        let drives = self.load.lock().unwrap_or_else(|e| e.into_inner()).drives.clone();
        let mut list: Vec<Game> = self.games.iter().filter(|g| g.size > 0).cloned().collect();
        let old = |g: &Game| g.last_played > 0 && now().saturating_sub(g.last_played) > LONG_AGO;
        if self.more.by_age {
            // Games OneLobby never saw anyone play come after the ones left alone for long.
            list.sort_by_key(|g| (g.last_played == 0, g.last_played, std::cmp::Reverse(g.size)));
        } else {
            list.sort_by_key(|g| std::cmp::Reverse(g.size));
        }
        ScrollArea::vertical().id_salt("space").auto_shrink(false).show(ui, |ui| {
            ui.set_max_width((ui.available_width() - 4.0).min(900.0));
            ui.label(RichText::new("Free up space").font(title(26.0)));
            let forgotten: Vec<&Game> = list.iter().filter(|g| old(g)).collect();
            let total: u64 = list.iter().map(|g| g.size).sum();
            let mut text = format!("Your games take up {}.", size_text(total));
            if !forgotten.is_empty() {
                text += &format!(" {} of that is games you haven't played in half a year.", size_text(forgotten.iter().map(|g| g.size).sum()));
            }
            ui.add(Label::new(RichText::new(text).color(dim_color())).wrap());
            for d in &drives {
                let used = (d.total - d.free.min(d.total)) as f32 / d.total.max(1) as f32 * 100.0;
                meter(ui, &format!("Drive {}", d.name), &format!("{} free of {}", size_text(d.free), size_text(d.total)), used, true);
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if let Some(age) = choice(ui, self.more.by_age, &[(false, "Biggest first"), (true, "Longest not played")]) {
                    self.more.by_age = age;
                }
                ui.add_space(8.0);
                if button(ui, icon::REFRESH, "Look again", Kind::Plain).on_hover_text("After you uninstalled something").clicked() {
                    acts.push(Act::Rescan);
                }
            });
            if list.is_empty() {
                ui.label(RichText::new(if self.scanning { "Looking for your games" } else { "OneLobby doesn't know how big any of your games are." }).color(dim_color()));
            }
            let top = list.iter().map(|g| g.size).max().unwrap_or(1) as f32;
            ui.spacing_mut().item_spacing.y = 8.0;
            for g in &list {
                let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 58.0), Sense::hover());
                if !ui.is_rect_visible(rect) {
                    continue;
                }
                ui.painter().rect_filled(rect, 8.0, card_color());
                self.paint_wide(ui, g, Rect::from_min_size(rect.min + vec2(8.0, 7.0), vec2(94.0, 44.0)));
                let (x, right) = (rect.left() + 116.0, rect.right() - 150.0);
                let name = clipped(ui.painter(), &g.name, bold(14.0), ink_color(), right - x - 100.0, 1);
                ui.painter().galley(pos2(x, rect.top() + 9.0), name, ink_color());
                ui.painter().text(pos2(right - 10.0, rect.top() + 17.0), Align2::RIGHT_CENTER, size_text(g.size), bold(14.0), ink_color());
                let bar = Rect::from_min_size(pos2(x, rect.bottom() - 18.0), vec2((right - x - 180.0).max(40.0), 6.0));
                ui.painter().rect_filled(bar, 3.0, raised_color());
                ui.painter().rect_filled(Rect::from_min_size(bar.min, vec2(bar.width() * g.size as f32 / top, 6.0)), 3.0, if old(g) { BAD } else { accent_color() });
                let played = clipped(ui.painter(), &played_text(g), body(12.5), if old(g) { BAD } else { dim_color() }, 160.0, 1);
                ui.painter().galley(pos2(right - 10.0 - played.size().x, rect.bottom() - 25.0), played, dim_color());
                let spot = Rect::from_min_max(pos2(right + 4.0, rect.top()), rect.max - vec2(10.0, 0.0));
                let mut child = ui.new_child(UiBuilder::new().id_salt(&g.id).max_rect(spot).layout(Layout::right_to_left(Align::Center)));
                match way_out(g, &self.saved.shop) {
                    Some(Way::Folder(_)) if button(&mut child, icon::FOLDER, "Folder", Kind::Plain).clicked() => acts.push(Act::Uninstall(g.id.clone())),
                    Some(Way::Folder(_)) | None => {}
                    Some(_) => if button(&mut child, icon::DELETE, "Uninstall", Kind::Danger).clicked() { acts.push(Act::Uninstall(g.id.clone())) },
                }
            }
            ui.add_space(20.0);
        });
    }

    // ------------------------------------------------------------ screenshots

    pub(super) fn shots_page(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        ScrollArea::vertical().id_salt("shots").auto_shrink(false).show(ui, |ui| {
            ui.set_max_width(ui.available_width() - 4.0);
            ui.label(RichText::new("Screenshots").font(title(26.0)));
            if self.off_note(ui, "shots") {
                return;
            }
            ui.add(Label::new(RichText::new("From Steam, Windows, NVIDIA and your games' own folders. They stay where they are, on this PC.").color(dim_color())).wrap());
            self.shot_grid(ui, None, acts);
            ui.add_space(20.0);
        });
    }

    /// All screenshots, or those of one game.
    pub(super) fn shot_grid(&mut self, ui: &mut Ui, game: Option<&str>, acts: &mut Vec<Act>) {
        if self.more.shots.is_none() {
            acts.push(Act::FindShots);
        }
        ui.horizontal_wrapped(|ui| {
            if button(ui, icon::REFRESH, "Look again", Kind::Plain).clicked() {
                self.more.shots = None;
            }
            if button(ui, icon::FOLDER, "Add a folder", Kind::Plain).on_hover_text("If you keep screenshots somewhere else").clicked() {
                acts.push(Act::PickShots);
            }
            if game.is_none() {
                for d in &self.saved.shot_dirs {
                    if button(ui, icon::DELETE, &file_name(d), Kind::Plain).on_hover_text("Stop looking in this folder. Nothing in it is deleted.").clicked() {
                        acts.push(Act::DropShots(d.clone()));
                    }
                }
            }
        });
        let Some(all) = self.more.shots.clone() else {
            ui.add_space(30.0);
            ui.vertical_centered(|ui| ui.add(Spinner::new().size(26.0).color(accent_color())));
            return;
        };
        let list: Vec<&Shot> = all.iter().filter(|s| game.is_none_or(|g| s.game == g)).collect();
        if list.is_empty() {
            note(ui, icon::CAMERA, accent_color(), "No screenshots yet. Press F12 in a Steam game, or the Windows key + Alt + Print Screen in any game, and they show up here.");
            return;
        }
        let (gap, room) = (12.0, ui.available_width());
        let columns = ((room + gap) / (250.0 + gap)).floor().max(1.0);
        let width = (room - gap * (columns - 1.0)) / columns;
        let art = (width * 9.0 / 16.0).round();
        ui.spacing_mut().item_spacing = vec2(gap, 12.0);
        for row in list.chunks(columns as usize) {
            ui.horizontal(|ui| {
                for s in row {
                    let (rect, resp) = ui.allocate_exact_size(vec2(width, art + 30.0), Sense::click());
                    if !in_sight(ui, &resp, rect) {
                        continue;
                    }
                    let spot = Rect::from_min_size(rect.min, vec2(width, art));
                    ui.painter().rect_filled(spot, 8.0, raised_color());
                    let file = s.file.clone();
                    match self.pictures.get(&format!("shot:{}", s.file.display()), 480, || Some(Source::File(file))) {
                        Some(t) => picture(ui, &t, spot, 8, 0.5),
                        None => {
                            ui.painter().text(spot.center(), Align2::CENTER_CENTER, icon::PICTURE, icons(26.0), dim_color());
                        }
                    }
                    ui.painter().rect_stroke(spot, 8.0, Stroke::new(if resp.hovered() { 2.0 } else { 1.0 }, if resp.hovered() { accent_color() } else { line_color() }), StrokeKind::Inside);
                    focus_ring(ui, &resp, spot);
                    let label = if game.is_some() { ago(s.when) } else { format!("{}  ·  {}", s.name, ago(s.when)) };
                    let text = clipped(ui.painter(), &label, body(12.5), dim_color(), width - 4.0, 1);
                    ui.painter().galley(pos2(rect.left() + 2.0, spot.bottom() + 6.0), text, dim_color());
                    resp.widget_info(move || WidgetInfo::labeled(Role::Button, true, &label));
                    if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                        acts.push(Act::Ask(Dialog::Shot { file: s.file.clone(), game: game.map(str::to_string) }));
                    }
                }
            });
        }
    }

    /// One screenshot, as big as the window allows.
    pub(super) fn shot_dialog(&mut self, ctx: &Context, acts: &mut Vec<Act>) {
        let Some(Dialog::Shot { file, game }) = &self.dialog else { return };
        let (file, game) = (file.clone(), game.clone());
        let list: Vec<Shot> = self.more.shots.iter().flatten().filter(|s| game.as_ref().is_none_or(|g| s.game == *g)).cloned().collect();
        let at = list.iter().position(|s| s.file == file);
        let texture = self.pictures.get(&format!("bigshot:{}", file.display()), 2560, || Some(Source::File(file.clone())));
        let room = ctx.content_rect().size() - vec2(110.0, 150.0);
        let mut step = ctx.input(|i| i.key_pressed(Key::ArrowRight) as i32 - i.key_pressed(Key::ArrowLeft) as i32);
        let shown = window("shot").show(ctx, |ui| {
            let size = texture.as_ref().map_or(vec2(16.0, 9.0), |t| t.resolution_vec2());
            let size = size * (room.x / size.x).min(room.y / size.y);
            // Small pictures stay below their buttons.
            ui.set_width(size.x.max(560.0));
            let (rect, _) = ui.allocate_exact_size(vec2(size.x.max(560.0), size.y), Sense::hover());
            match &texture {
                Some(t) => picture(ui, t, Rect::from_center_size(rect.center(), size), 6, 0.5),
                None => {
                    ui.put(Rect::from_center_size(rect.center(), Vec2::splat(30.0)), Spinner::new().size(30.0).color(accent_color()));
                }
            }
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if ui.add_enabled_ui(at.is_some_and(|a| a > 0), |ui| button(ui, icon::BACK, "", Kind::Plain).on_hover_text("Newer").clicked()).inner {
                    step = -1;
                }
                if ui.add_enabled_ui(at.is_some_and(|a| a + 1 < list.len()), |ui| button(ui, icon::NEXT, "", Kind::Plain).on_hover_text("Older").clicked()).inner {
                    step = 1;
                }
                if button(ui, icon::COPY, "Copy", Kind::Plain).clicked() {
                    acts.push(Act::CopyShot(file.clone()));
                }
                if button(ui, icon::PICTURE, "Use as background", Kind::Plain).clicked() {
                    acts.push(Act::ShotAsPhoto(file.clone()));
                }
                if button(ui, icon::FOLDER, "Show the file", Kind::Plain).clicked() {
                    acts.push(Act::ShowFile(file.clone()));
                }
                if button(ui, icon::DONE, "Close", Kind::Primary).clicked() {
                    acts.push(Act::Close);
                }
            });
        });
        let next = at.and_then(|a| a.checked_add_signed(step as isize)).filter(|_| step != 0).and_then(|n| list.get(n));
        if let Some(s) = next {
            self.pictures.forget("bigshot:");
            self.dialog = Some(Dialog::Shot { file: s.file.clone(), game });
        } else if shown.should_close() && acts.is_empty() {
            acts.push(Act::Close);
        }
    }

    // ------------------------------------------------------------ OneLobby's own store

    pub(super) fn shop_page(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        let old = |s: &(u64, Result<Vec<Item>, String>)| now() > s.0 + if s.1.is_ok() { 5 * 60 } else { 60 };
        let off = self.off("shop").is_some();
        if self.more.shop.as_ref().is_none_or(old) && !self.more.shop_busy && !off {
            acts.push(Act::LoadShop);
        }
        ScrollArea::vertical().id_salt("shop").auto_shrink(false).show(ui, |ui| {
            ui.set_max_width(ui.available_width() - 4.0);
            ui.label(RichText::new("OneLobby store").font(title(26.0)));
            if self.off_note(ui, "shop") {
                return;
            }
            ui.add(Label::new(RichText::new("Games picked by the maker of OneLobby. Free ones go straight into your library. Games that cost money are sold on their own site.").color(dim_color())).wrap());
            ui.horizontal(|ui| {
                if self.more.shop_busy {
                    ui.add(Spinner::new().size(20.0).color(accent_color()));
                } else if button(ui, icon::REFRESH, "Look again", Kind::Plain).clicked() {
                    acts.push(Act::LoadShop);
                }
                #[cfg(feature = "dev")]
                if button(ui, icon::ADD, "Add a game", Kind::Primary).clicked() {
                    acts.push(Act::Show(View::Stock));
                }
            });
            let list = match self.more.shop.clone() {
                None => return,
                Some((_, Err(e))) => return note(ui, icon::WARNING, BAD, &e),
                Some((_, Ok(list))) => list,
            };
            if list.is_empty() {
                note(ui, icon::SHOP, accent_color(), "No games here yet. Look again soon.");
            }
            let (gap, room) = (16.0, ui.available_width());
            let columns = ((room + gap) / (270.0 + gap)).floor().max(1.0);
            let width = (room - gap * (columns - 1.0)) / columns;
            ui.spacing_mut().item_spacing = vec2(gap, 14.0);
            for row in list.chunks(columns as usize) {
                ui.horizontal(|ui| {
                    for i in row {
                        self.item_card(ui, i, width, acts);
                    }
                });
            }
            ui.add_space(20.0);
        });
    }

    fn item_card(&mut self, ui: &mut Ui, i: &Item, width: f32, acts: &mut Vec<Act>) {
        let art = (width * 0.467).round();
        let (rect, resp) = ui.allocate_exact_size(vec2(width, art + 140.0), Sense::hover());
        if !ui.is_rect_visible(rect) {
            return;
        }
        ui.painter().rect(rect, 8.0, card_color(), Stroke::new(1.0, line_color()), StrokeKind::Inside);
        let spot = Rect::from_min_size(rect.min, vec2(width, art));
        let round = CornerRadius { nw: 8, ne: 8, sw: 0, se: 0 };
        match self.pictures.get(&format!("shop:{}:{}", i.id, i.picture), 640, || i.picture_url().map(Source::Web)) {
            Some(t) => picture(ui, &t, spot, round, 0.5),
            None => {
                ui.painter().rect_filled(spot, round, raised_color());
                ui.painter().text(spot.center(), Align2::CENTER_CENTER, icon::GAME, icons(art * 0.3), dim_color());
            }
        }
        let (x, room) = (rect.left() + 12.0, width - 24.0);
        let name = clipped(ui.painter(), &i.name, bold(14.5), ink_color(), room, 1);
        ui.painter().galley(pos2(x, spot.bottom() + 9.0), name, ink_color());
        let mut facts = vec![];
        if !i.by.is_empty() {
            facts.push(format!("by {}", i.by));
        }
        if i.size > 0 {
            facts.push(if i.size < 1_073_741_824 { format!("{} MB", i.size.div_ceil(1_048_576)) } else { size_text(i.size) });
        }
        if !i.code.is_empty() {
            facts.push("made in OneLobby".into());
        }
        let line = clipped(ui.painter(), &facts.join("  ·  "), body(12.0), dim_color(), room, 1);
        ui.painter().galley(pos2(x, spot.bottom() + 30.0), line, dim_color());
        let about = clipped(ui.painter(), &i.about, body(13.0), ink_color(), room, 2);
        ui.painter().galley(pos2(x, spot.bottom() + 50.0), about, ink_color());
        if !i.about.is_empty() {
            resp.on_hover_text(&i.about);
        }
        let spot = Rect::from_min_max(pos2(x, rect.bottom() - 45.0), rect.max - vec2(9.0, 9.0));
        let mut child = ui.new_child(UiBuilder::new().id_salt(&i.id).max_rect(spot).layout(Layout::left_to_right(Align::Center)));
        let ui = &mut child;
        ui.spacing_mut().item_spacing.x = 6.0;
        if !i.buy.is_empty() {
            if button(ui, icon::SHOP, &format!("Buy  ·  {}", i.price), Kind::Primary).on_hover_text(format!("Opens {} in your browser", web_name(&i.buy))).clicked() {
                acts.push(Act::Buy(i.name.clone(), i.buy.clone()));
            }
            return;
        }
        let got = self.saved.shop.get(&i.id).filter(|g| !i.code.is_empty() || g.program.is_file()).cloned();
        let Some(got) = got else {
            if button(ui, icon::DOWNLOAD, "Get it free", Kind::Primary).clicked() {
                acts.push(Act::GetItem(Box::new(i.clone())));
            }
            return;
        };
        if !i.code.is_empty() {
            if button(ui, icon::PLAY, "Play", Kind::Primary).on_hover_text("It's under Make a game").clicked() {
                acts.push(Act::Show(View::Maker));
            }
            if button(ui, icon::DOWNLOAD, "", Kind::Plain).on_hover_text("Get it again, for example after you deleted it").clicked() {
                acts.push(Act::GetItem(Box::new(i.clone())));
            }
            return;
        }
        if got.sha256 != i.sha256 && button(ui, icon::DOWNLOAD, "Update", Kind::Primary).clicked() {
            acts.push(Act::GetItem(Box::new(i.clone())));
        }
        let id = ManualGame { path: got.program, ..Default::default() }.id();
        if button(ui, icon::PLAY, "Play", if got.sha256 == i.sha256 { Kind::Primary } else { Kind::Plain }).clicked() {
            acts.push(Act::Play(id));
        }
        if button(ui, icon::DELETE, "", Kind::Danger).on_hover_text("Take it off your PC").clicked() {
            acts.push(Act::Ask(Dialog::DropItem { id: i.id.clone(), name: i.name.clone() }));
        }
    }
}

/// The site an address leads to, like "itch.io".
pub fn web_name(url: &str) -> String {
    url.trim_start_matches("https://").split(['/', '?', '#', ':']).next().unwrap_or("").trim_start_matches("www.").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collections_have_names_of_their_own() {
        let mut g = vec![];
        assert_eq!(keep_group(&mut g, None, "  With   friends ", vec!["a".into()]).unwrap(), "With friends");
        assert_eq!(keep_group(&mut g, None, "Horror", vec![]).unwrap(), "Horror");
        assert_eq!(g.iter().map(|g| g.name.as_str()).collect::<Vec<_>>(), ["Horror", "With friends"]);
        assert!(keep_group(&mut g, None, "horror", vec![]).is_err() && keep_group(&mut g, None, "  ", vec![]).is_err());
        assert!(keep_group(&mut g, Some("Horror"), "WITH friends", vec![]).is_err(), "can't take another one's name");
        assert_eq!(keep_group(&mut g, Some("Horror"), "horror", vec!["b".into()]).unwrap(), "horror");
        assert_eq!((g.len(), g[0].games.len()), (2, 1));
        for n in 0..40 {
            let _ = keep_group(&mut g, None, &format!("Group {n}"), vec![]);
        }
        assert_eq!(g.len(), MOST_GROUPS);
        assert_eq!(tidy(&"é".repeat(60)).chars().count(), 24);
    }

    #[test]
    fn each_game_is_removed_the_way_it_came() {
        let g = |id: &str, store: &str| Game { id: id.into(), store: store.into(), steam_id: Some("10".into()), launch: r"C:\d\games\x\g.exe".into(), dir: Some(std::env::temp_dir()), ..Default::default() };
        let none = HashMap::new();
        assert_eq!(way_out(&g("steam:10", "Steam"), &none), Some(Way::Steam("10".into())));
        assert_eq!(way_out(&g("epic:1", "Epic Games"), &none), Some(Way::Epic));
        assert_eq!(way_out(&g("xbox:1", "Xbox"), &none), Some(Way::Windows));
        assert_eq!(way_out(&g("manual:1", "Added by you"), &none), Some(Way::Folder(std::env::temp_dir())));
        let got = HashMap::from([("x".to_string(), Got { program: r"C:\D\games\x\g.exe".into(), ..Default::default() }), ("made".into(), Got::default())]);
        assert_eq!(way_out(&g("manual:1", "OneLobby store"), &got), Some(Way::Store("x".into())));
        assert_eq!(way_out(&Game { launch: String::new(), store: "Epic Games".into(), ..Default::default() }, &got), Some(Way::Epic));
        assert_eq!(web_name("https://www.someone.itch.io/game?x=1"), "someone.itch.io");
    }
}
