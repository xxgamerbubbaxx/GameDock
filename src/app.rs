//! The window: library, game pages and mods.

use crate::catalog::{self, Origin, Page, Profile, Search, Sort};
use crate::core::*;
use crate::installer::{self, Plan, Scan};
use crate::look::{self, *};
use crate::pictures::{Pictures, Source};
use crate::scanner::{self, file_name};
use crate::updater::{self, Update};
use eframe::egui::{self, *};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

#[derive(Clone, PartialEq)]
enum View {
    Library,
    Game(String),
    Mods,
}

#[derive(Clone, PartialEq)]
enum Filter {
    All,
    Favorites,
    Hidden,
    Store(String),
}

#[derive(Clone, Copy, PartialEq)]
enum Order {
    Recent,
    Name,
    Hours,
}

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Browse,
    Installed,
}

/// The mod browser of the game page that is open.
struct Browser {
    profile: Profile,
    words: String,
    sort: Sort,
    page: Page,
    loading: bool,
    error: Option<String>,
    /// Answers to older searches are ignored.
    ticket: u64,
    typed_at: Option<f64>,
    asked_at: f64,
}

/// Which search a remembered page belongs to: game, words, order.
type Asked = (String, String, u8);
const REMEMBER: u64 = 15 * 60;

enum Dialog {
    Install { game: String, plan: Arc<Plan> },
    Remove { id: String, name: String },
    Update,
}

enum Msg {
    Scanned(Vec<Game>),
    Found { ticket: u64, asked: Asked, more: bool, result: Result<Page, String> },
    PickedGame(Option<PathBuf>),
    PickedMod(String, Option<PathBuf>),
    Crashed,
    /// `asked` is true when the person pressed the button, so they get an answer either way.
    Checked { asked: bool, result: Result<Option<Update>, String> },
    Updated(Result<PathBuf, String>),
    Planned(String, Result<Plan, String>),
    Finished(Result<String, String>),
}

enum Act {
    Show(View),
    Filter(Filter),
    Order(Order),
    Play(String),
    Favorite(String),
    Hide(String),
    Forget(String),
    Folder(PathBuf),
    Link(String),
    AddGame,
    Rescan,
    PickMod(String),
    Tab(Tab),
    Sort(Sort),
    Search,
    More,
    AskRemove(String, String),
    Install(String, Arc<Plan>),
    Remove(String),
    Close,
    CheckUpdate,
    AskUpdate,
    Update,
}

pub struct App {
    data: PathBuf,
    state: Arc<Mutex<State>>,
    /// What the screens read, so drawing never waits for an install to finish.
    saved: State,
    games: Vec<Game>,
    scanning: bool,
    view: View,
    filter: Filter,
    order: Order,
    words: String,
    tab: Tab,
    browser: Option<Browser>,
    dialog: Option<Dialog>,
    busy: Option<String>,
    /// A file window is open, so don't open another.
    picking: bool,
    /// A text box had the keyboard on the previous frame.
    typing: bool,
    toast: Option<(String, Color32, f64)>,
    ticket: u64,
    /// Recent results with the time they arrived. Nexus can take ten seconds to answer.
    recent: HashMap<Asked, (u64, Page)>,
    pictures: Pictures,
    net: ureq::Agent,
    send: Sender<Msg>,
    inbox: Receiver<Msg>,
    #[cfg(feature = "shots")]
    shots: shots::Script,
    update: Option<Update>,
    checking: bool,
    /// Held while open. Let go before starting the new version, which needs it.
    lock: Option<std::fs::File>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, data: PathBuf, state: State, warning: Option<String>, lock: std::fs::File) -> App {
        look::setup(&cc.egui_ctx);
        let (send, inbox) = channel();
        let mut app = App {
            pictures: Pictures::new(&cc.egui_ctx, &data),
            data,
            saved: state.clone(),
            state: Arc::new(Mutex::new(state)),
            games: vec![],
            scanning: false,
            view: View::Library,
            filter: Filter::All,
            order: Order::Recent,
            words: String::new(),
            tab: Tab::Browse,
            browser: None,
            dialog: None,
            busy: None,
            picking: false,
            typing: false,
            toast: warning.map(|w| (w, BAD, f64::MAX)),
            ticket: 0,
            recent: HashMap::new(),
            net: catalog::agent(),
            send,
            inbox,
            #[cfg(feature = "shots")]
            shots: shots::Script::from_env(),
            update: None,
            checking: false,
            lock: Some(lock),
        };
        if updater::just_updated() && app.toast.is_none() {
            app.say(&cc.egui_ctx, format!("GameDock is now version {}.", updater::current()), GOOD);
        }
        app.check_update(&cc.egui_ctx, false);
        app.scan(&cc.egui_ctx);
        app
    }

    // ------------------------------------------------------------ work

    /// Runs slow work off the window's thread and wakes the window when it is done.
    fn background(&self, ctx: &Context, work: impl FnOnce() -> Msg + Send + 'static) {
        let (send, ctx) = (self.send.clone(), ctx.clone());
        std::thread::spawn(move || {
            // Without an answer the window would wait forever.
            let msg = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)).unwrap_or(Msg::Crashed);
            let _ = send.send(msg);
            ctx.request_repaint();
        });
    }

    fn scan(&mut self, ctx: &Context) {
        self.scanning = true;
        let state = self.saved.clone();
        self.background(ctx, move || Msg::Scanned(scanner::scan(&state)));
    }

    fn check_update(&mut self, ctx: &Context, asked: bool) {
        if self.checking {
            return;
        }
        self.checking = true;
        let net = self.net.clone();
        self.background(ctx, move || Msg::Checked { asked, result: updater::check(&net) });
    }

    fn say(&mut self, ctx: &Context, text: impl Into<String>, color: Color32) {
        let seconds = if color == BAD { 12.0 } else { 5.0 };
        self.toast = Some((text.into(), color, ctx.input(|i| i.time) + seconds));
    }

    fn change(&mut self, ctx: &Context, edit: impl FnOnce(&mut State)) {
        let result = {
            let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
            edit(&mut s);
            self.saved = s.clone();
            s.save(&self.data)
        };
        if let Err(e) = result {
            self.say(ctx, format!("Couldn't save your settings: {e}"), BAD);
        }
    }

    fn game(&self, id: &str) -> Option<&Game> {
        self.games.iter().find(|g| g.id == id)
    }

    fn search(&mut self, ctx: &Context, more: bool) {
        let View::Game(id) = &self.view else { return };
        let Some(name) = self.game(id).map(|g| g.name.clone()) else { return };
        self.ticket += 1;
        let ticket = self.ticket;
        let Some(b) = &mut self.browser else { return };
        let Some(how) = b.profile.search else { return };
        let asked = (id.clone(), b.words.trim().to_lowercase(), b.sort as u8);
        if !more {
            if let Some((_, page)) = self.recent.get(&asked).filter(|(when, _)| now() < when + REMEMBER) {
                b.page = page.clone();
                (b.loading, b.error, b.ticket, b.typed_at) = (false, None, ticket, None);
                return;
            }
            b.page = Page::default();
        }
        b.asked_at = ctx.input(|i| i.time);
        (b.loading, b.error, b.ticket, b.typed_at) = (true, None, ticket, None);
        let (words, sort, offset, net) = (b.words.clone(), b.sort, b.page.next, self.net.clone());
        self.background(ctx, move || {
            Msg::Found { ticket, asked, more, result: catalog::search(&net, how, &name, &words, sort, offset) }
        });
    }

    fn check_mod(&mut self, ctx: &Context, game: String, file: PathBuf) {
        let Some(target) = self.game(&game).and_then(|g| catalog::profile(g).target) else {
            return self.say(ctx, "Mods can't be installed for this game from here.", BAD);
        };
        self.busy = Some(format!("Checking {} for viruses", file_name(&file)));
        let data = self.data.clone();
        self.background(ctx, move || Msg::Planned(game, installer::prepare(&data, &file, &target)));
    }

    fn receive(&mut self, ctx: &Context) {
        self.pictures.receive(ctx);
        while let Ok(msg) = self.inbox.try_recv() {
            match msg {
                Msg::Scanned(games) => {
                    self.games = games;
                    self.scanning = false;
                    if let View::Game(id) = &self.view {
                        if self.game(id).is_none() {
                            self.show(ctx, View::Library);
                        }
                    }
                }
                Msg::Found { ticket, asked, more, result } => {
                    if let Some(b) = self.browser.as_mut().filter(|b| b.ticket == ticket) {
                        b.loading = false;
                        match result {
                            Ok(mut page) => {
                                if more {
                                    // The list can shift between pages, so drop repeats.
                                    page.mods.retain(|m| !b.page.mods.iter().any(|x| x.url == m.url));
                                    let mut mods = std::mem::take(&mut b.page.mods);
                                    mods.append(&mut page.mods);
                                    page.mods = mods;
                                }
                                b.page = page;
                                self.recent.insert(asked, (now(), b.page.clone()));
                            }
                            Err(e) => b.error = Some(e),
                        }
                    }
                }
                Msg::Checked { asked, result } => {
                    self.checking = false;
                    match result {
                        Ok(Some(u)) => {
                            self.update = Some(u);
                            if asked && self.dialog.is_none() && self.busy.is_none() {
                                self.dialog = Some(Dialog::Update);
                            }
                        }
                        Ok(None) if asked => self.say(ctx, "You have the newest version.", GOOD),
                        Err(e) if asked => self.say(ctx, e, BAD),
                        _ => {}
                    }
                }
                Msg::Updated(Ok(exe)) => {
                    self.busy = None;
                    self.lock = None;
                    match open(&exe.display().to_string(), "", exe.parent()) {
                        Ok(()) => ctx.send_viewport_cmd(ViewportCommand::Close),
                        Err(_) => self.say(ctx, "GameDock is updated. Close it and open it again to use the new version.", GOOD),
                    }
                }
                Msg::Updated(Err(e)) => {
                    self.busy = None;
                    self.say(ctx, e, BAD);
                }
                Msg::Crashed => {
                    (self.busy, self.scanning, self.picking, self.checking) = (None, false, false, false);
                    self.saved = self.state.lock().unwrap_or_else(|e| e.into_inner()).clone();
                    if let Some(b) = &mut self.browser {
                        b.loading = false;
                    }
                    self.say(ctx, "Something went wrong inside GameDock. Please try that again.", BAD);
                }
                Msg::PickedGame(None) | Msg::PickedMod(_, None) => self.picking = false,
                Msg::PickedGame(Some(path)) => {
                    self.picking = false;
                    let name = clean_name(&path.file_stem().unwrap_or_default().to_string_lossy());
                    if self.saved.manual.iter().any(|m| m.path == path) {
                        self.say(ctx, format!("{name} is already in your library."), DIM);
                        continue;
                    }
                    self.change(ctx, |s| s.manual.push(ManualGame { name: name.clone(), path }));
                    self.say(ctx, format!("Added {name}."), GOOD);
                    self.scan(ctx);
                }
                Msg::PickedMod(game, Some(file)) => {
                    self.picking = false;
                    if self.busy.is_none() && self.dialog.is_none() {
                        self.check_mod(ctx, game, file);
                    }
                }
                Msg::Planned(game, result) => {
                    self.busy = None;
                    match result {
                        Ok(plan) if self.saved.mods.iter().any(|m| m.game_id == game && m.name == plan.name) => {
                            self.say(ctx, format!("{} is already installed. To update it, remove it first.", plan.name), BAD);
                        }
                        Ok(plan) => self.dialog = Some(Dialog::Install { game, plan: Arc::new(plan) }),
                        Err(e) => self.say(ctx, e, BAD),
                    }
                }
                Msg::Finished(result) => {
                    self.busy = None;
                    self.saved = self.state.lock().unwrap_or_else(|e| e.into_inner()).clone();
                    match result {
                        Ok(text) => {
                            self.tab = Tab::Installed;
                            self.say(ctx, text, GOOD);
                        }
                        Err(e) => self.say(ctx, e, BAD),
                    }
                }
            }
        }
    }

    fn show(&mut self, ctx: &Context, view: View) {
        if self.view == view {
            return;
        }
        self.pictures.forget("web:");
        self.browser = None;
        self.view = view;
        if let View::Game(id) = &self.view {
            let Some(g) = self.game(id) else { return };
            self.browser = Some(Browser {
                profile: catalog::profile(g),
                words: String::new(),
                sort: Sort::Popular,
                page: Page::default(),
                loading: false,
                error: None,
                ticket: 0,
                typed_at: None,
                asked_at: 0.0,
            });
            self.tab = Tab::Browse;
            self.search(ctx, false);
        }
    }

    fn act(&mut self, ctx: &Context, act: Act) {
        match act {
            Act::Show(v) => self.show(ctx, v),
            Act::Filter(f) => {
                self.filter = f;
                self.show(ctx, View::Library);
            }
            Act::Order(o) => self.order = o,
            Act::Play(id) => {
                let Some(g) = self.game(&id).cloned() else { return };
                match open(&g.launch, &g.args, g.dir.as_deref()) {
                    Ok(()) => {
                        self.say(ctx, format!("Starting {}", g.name), GOOD);
                        self.change(ctx, |s| {
                            s.played.insert(id.clone(), now());
                        });
                        if let Some(g) = self.games.iter_mut().find(|g| g.id == id) {
                            g.last_played = now();
                        }
                    }
                    Err(e) => self.say(ctx, format!("Couldn't start {}. {e}", g.name), BAD),
                }
            }
            Act::Favorite(id) => self.change(ctx, |s| toggle(&mut s.favorites, &id)),
            Act::Hide(id) => {
                self.change(ctx, |s| toggle(&mut s.hidden, &id));
                let hidden = self.saved.hidden.contains(&id);
                self.say(ctx, if hidden { "Hidden. Find it under Hidden in the sidebar." } else { "Back in your library." }, GOOD);
            }
            Act::Forget(id) => {
                self.change(ctx, |s| s.manual.retain(|m| format!("manual:{}", m.path.display()).to_lowercase() != id));
                self.games.retain(|g| g.id != id);
                self.show(ctx, View::Library);
            }
            Act::Folder(p) => {
                if let Err(e) = open(&p.display().to_string(), "", None) {
                    self.say(ctx, format!("Couldn't open that folder. {e}"), BAD);
                }
            }
            Act::Link(url) => {
                if catalog::site_for(&url).is_some() {
                    if let Err(e) = open(&url, "", None) {
                        self.say(ctx, format!("Couldn't open your browser. {e}"), BAD);
                    }
                }
            }
            Act::AddGame | Act::PickMod(_) if self.picking => {}
            Act::AddGame => {
                self.picking = true;
                self.background(ctx, || {
                    let ask = rfd::FileDialog::new().set_title("Choose a game to add");
                    Msg::PickedGame(ask.add_filter("Games and shortcuts", &["exe", "lnk", "url"]).pick_file())
                });
            }
            Act::Rescan => {
                self.pictures.forget("");
                self.scan(ctx);
            }
            Act::PickMod(id) => {
                self.picking = true;
                self.background(ctx, move || {
                    let ask = rfd::FileDialog::new().set_title("Choose the mod you downloaded");
                    let ask = ask.set_directory(env_path("USERPROFILE").join("Downloads"));
                    Msg::PickedMod(id, ask.add_filter("Mods", &["zip", "7z", "rar", "scs", "jar"]).pick_file())
                });
            }
            Act::Tab(t) => self.tab = t,
            Act::Sort(s) => {
                if let Some(b) = &mut self.browser {
                    b.sort = s;
                }
                self.search(ctx, false);
            }
            Act::Search => self.search(ctx, false),
            Act::More => self.search(ctx, true),
            Act::AskRemove(id, name) => self.dialog = Some(Dialog::Remove { id, name }),
            Act::Install(game, plan) => {
                self.dialog = None;
                self.busy = Some(format!("Installing {}", plan.name));
                let (data, state) = (self.data.clone(), self.state.clone());
                self.background(ctx, move || {
                    let done = installer::install(&data, &state, &game, &plan);
                    Msg::Finished(done.map(|n| format!("{n} is installed.")))
                });
            }
            Act::Remove(id) => {
                self.dialog = None;
                self.busy = Some("Removing the mod".into());
                let (data, state) = (self.data.clone(), self.state.clone());
                let game = self.saved.mods.iter().find(|m| m.id == id).and_then(|m| self.game(&m.game_id));
                let folder = game.and_then(|g| catalog::profile(g).target).map(|t| match t {
                    catalog::Target::GameFolder { dir, .. } | catalog::Target::DropIn { dir, .. } => dir,
                });
                self.background(ctx, move || {
                    let done = installer::remove(&data, &state, &id, folder.as_deref()).map(|(name, left)| match left.len() {
                        0 => format!("{name} is removed and the original files are back."),
                        n => format!("{name} is removed. I left {} alone because something changed since you installed it.", plural(n, "file")),
                    });
                    Msg::Finished(done)
                });
            }
            Act::Close => self.dialog = None,
            Act::CheckUpdate => self.check_update(ctx, true),
            Act::AskUpdate => self.dialog = Some(Dialog::Update),
            Act::Update => {
                self.dialog = None;
                let Some(update) = self.update.clone() else { return };
                self.busy = Some(format!("Downloading GameDock {}", update.version));
                self.background(ctx, move || Msg::Updated(updater::install(&update)));
            }
        }
    }

    // ------------------------------------------------------------ screens

    fn sidebar(&self, ui: &mut Ui, acts: &mut Vec<Act>) {
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::hover());
            ui.painter().rect_filled(r, 7.0, AMBER);
            ui.painter().text(r.center(), Align2::CENTER_CENTER, icon::PLAY, icons(14.0), BG);
            ui.label(RichText::new("GameDock").font(title(21.0)));
        });
        ui.add_space(16.0);
        let on_library = self.view == View::Library;
        let shown = |f: &Filter| self.games.iter().filter(|g| self.matches(g, f)).count();
        let mut row = |ui: &mut Ui, glyph: &str, label: &str, count: Option<usize>, on: bool, act: Act| {
            let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::click());
            if on || resp.hovered() {
                ui.painter().rect_filled(rect, 6.0, if on { RAISED } else { CARD });
            }
            focus_ring(ui, &resp, rect);
            let ink = if on { INK } else { DIM };
            let y = rect.center().y;
            ui.painter().text(pos2(rect.left() + 12.0, y), Align2::LEFT_CENTER, glyph, icons(15.0), if on { AMBER } else { DIM });
            ui.painter().text(pos2(rect.left() + 38.0, y), Align2::LEFT_CENTER, label, bold(14.0), ink);
            if let Some(n) = count {
                ui.painter().text(pos2(rect.right() - 12.0, y), Align2::RIGHT_CENTER, n, body(12.5), DIM);
            }
            let name = label.to_string();
            resp.widget_info(move || WidgetInfo::labeled(Role::Button, true, &name));
            if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                acts.push(act);
            }
        };
        ui.spacing_mut().item_spacing.y = 3.0;
        let lib = |f: Filter| on_library && self.filter == f;
        row(ui, icon::LIBRARY, "All games", Some(shown(&Filter::All)), lib(Filter::All), Act::Filter(Filter::All));
        row(ui, icon::STAR, "Favorites", Some(shown(&Filter::Favorites)), lib(Filter::Favorites), Act::Filter(Filter::Favorites));
        row(ui, icon::MODS, "Mods", None, self.view == View::Mods, Act::Show(View::Mods));
        ui.add_space(16.0);

        let mut stores: Vec<&str> = self.games.iter().map(|g| g.store.as_str()).collect();
        stores.sort();
        stores.dedup();
        for s in stores {
            let f = Filter::Store(s.into());
            row(ui, icon::GAME, s, Some(shown(&f)), lib(f.clone()), Act::Filter(f));
        }
        let hidden = shown(&Filter::Hidden);
        if hidden > 0 || self.filter == Filter::Hidden {
            row(ui, icon::HIDE, "Hidden", Some(hidden), lib(Filter::Hidden), Act::Filter(Filter::Hidden));
        }
        ui.add_space(16.0);
        if let Some(u) = &self.update {
            if button(ui, icon::DOWNLOAD, &format!("Update to {}", u.version), Kind::Primary).clicked() {
                acts.push(Act::AskUpdate);
            }
        } else {
            let label = if self.checking { "Checking for updates" } else { "Check for updates" };
            row(ui, icon::REFRESH, label, None, false, Act::CheckUpdate);
        }
        ui.add_space(4.0);
        ui.label(RichText::new(format!("Version {}", updater::current())).color(DIM).font(body(12.0)));
    }

    fn matches(&self, g: &Game, f: &Filter) -> bool {
        let hidden = self.saved.hidden.contains(&g.id);
        match f {
            Filter::Hidden => hidden,
            Filter::All => !hidden,
            Filter::Favorites => !hidden && self.saved.favorites.contains(&g.id),
            Filter::Store(s) => !hidden && g.store == *s,
        }
    }

    fn library(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        ui.horizontal(|ui| {
            let room = ui.available_width();
            let search = (room - 425.0).clamp(150.0, 340.0);
            look::search_box(ui, "find", &mut self.words, "Search your games", search);
            ui.add_space(4.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if button(ui, icon::REFRESH, "", Kind::Plain).on_hover_text("Look for newly installed games").clicked() {
                    acts.push(Act::Rescan);
                }
                if button(ui, icon::ADD, "Add game", Kind::Plain).clicked() {
                    acts.push(Act::AddGame);
                }
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    let options = [(Order::Recent, "Recent"), (Order::Name, "Name"), (Order::Hours, "Most played")];
                    if let Some(o) = choice(ui, self.order, &options) {
                        acts.push(Act::Order(o));
                    }
                });
            });
        });
        ui.add_space(10.0);

        let want = normalize(&self.words);
        let mut list: Vec<Game> =
            self.games.iter().filter(|g| self.matches(g, &self.filter) && normalize(&g.name).contains(&want)).cloned().collect();
        match self.order {
            Order::Recent => list.sort_by_key(|g| std::cmp::Reverse(g.last_played)),
            Order::Hours => list.sort_by_key(|g| std::cmp::Reverse(g.minutes)),
            Order::Name => {}
        }

        ScrollArea::vertical().id_salt("library").auto_shrink(false).show(ui, |ui| {
            if list.is_empty() {
                let text = match () {
                    _ if self.scanning => "Looking for your games",
                    _ if !want.is_empty() => "No games match that search.",
                    _ if self.filter == Filter::Favorites => "No favorites yet. Open a game and press the star.",
                    _ if self.filter == Filter::Hidden => "Nothing is hidden.",
                    _ => "No games found. Install one from a store, or press Add game to pick one yourself.",
                };
                ui.add_space(80.0);
                ui.vertical_centered(|ui| ui.label(RichText::new(text).color(DIM).font(body(16.0))));
                return;
            }
            if want.is_empty() && self.filter == Filter::All {
                let top = list.iter().max_by_key(|g| g.last_played).filter(|g| g.last_played > 0).cloned();
                if let Some(g) = top {
                    self.banner(ui, &g, 270.0, acts, true);
                    ui.add_space(14.0);
                }
            }
            let (gap, room) = (16.0, ui.available_width() - 4.0);
            let columns = ((room + gap) / (164.0 + gap)).floor().max(1.0);
            let width = (room - gap * (columns - 1.0)) / columns;
            ui.spacing_mut().item_spacing = vec2(gap, 18.0);
            for row in list.chunks(columns as usize) {
                ui.horizontal(|ui| {
                    for g in row {
                        self.card(ui, g, width, acts);
                    }
                });
            }
            ui.add_space(16.0);
        });
    }

    fn cover(&mut self, g: &Game) -> Option<TextureHandle> {
        self.pictures.get(&format!("cover:{}", g.id), 420, || {
            let steam = || g.steam_id.clone().map(|id| Source::Steam { id, file: "library_600x900.jpg" });
            g.cover.clone().map(Source::File).or_else(steam)
        })
    }

    fn paint_cover(&mut self, ui: &Ui, g: &Game, rect: Rect, radius: u8) {
        if let Some(t) = self.cover(g) {
            return picture(ui, &t, rect, radius, 0.5);
        }
        ui.painter().rect_filled(rect, radius, RAISED);
        let art = self.pictures.get(&format!("icon:{}", g.id), 300, || g.icon.clone().map(Source::File));
        let small = rect.width() < 100.0;
        let spot = Rect::from_center_size(rect.center() - vec2(0.0, if small { 0.0 } else { rect.height() * 0.1 }), Vec2::splat(rect.width() * 0.5));
        match art {
            Some(t) => picture(ui, &t, spot, 6, 0.5),
            None => {
                ui.painter().text(spot.center(), Align2::CENTER_CENTER, icon::GAME, icons(rect.width() * 0.3), DIM);
            }
        }
        if !small {
            let name = clipped(ui.painter(), &g.name, title(17.0), INK, rect.width() - 24.0, 3);
            ui.painter().galley(pos2(rect.center().x - name.size().x / 2.0, rect.bottom() - rect.height() * 0.28), name, INK);
        }
    }

    fn card(&mut self, ui: &mut Ui, g: &Game, width: f32, acts: &mut Vec<Act>) {
        let art_height = width * 1.5;
        let (rect, resp) = ui.allocate_exact_size(vec2(width, art_height + 44.0), Sense::click());
        if !ui.is_rect_visible(rect) {
            return;
        }
        let art = Rect::from_min_size(rect.min, vec2(width, art_height));
        self.paint_cover(ui, g, art, 8);

        let play = Rect::from_center_size(art.right_bottom() - vec2(30.0, 30.0), Vec2::splat(44.0));
        let play_resp = ui.interact(play, ui.scope_id().with(("play", &g.id)), Sense::click());
        let over = resp.hovered() || play_resp.hovered() || resp.has_focus() || play_resp.has_focus();
        if over {
            ui.painter().rect_stroke(art, 8.0, Stroke::new(2.0, AMBER), StrokeKind::Inside);
            let fill = if play_resp.hovered() { Color32::from_rgb(255, 203, 108) } else { AMBER };
            ui.painter().circle_filled(play.center(), 22.0, fill);
            ui.painter().text(play.center(), Align2::CENTER_CENTER, icon::PLAY, icons(17.0), BG);
        }
        focus_ring(ui, &play_resp, play);
        let name = clipped(ui.painter(), &g.name, bold(14.0), INK, width, 1);
        ui.painter().galley(art.left_bottom() + vec2(0.0, 7.0), name, INK);
        let line = clipped(ui.painter(), &format!("{}  ·  {}", g.store, played_text(g)), body(12.0), DIM, width, 1);
        ui.painter().galley(art.left_bottom() + vec2(0.0, 26.0), line, DIM);

        let (label, play_label) = (g.name.clone(), format!("Play {}", g.name));
        resp.widget_info(move || WidgetInfo::labeled(Role::Button, true, &label));
        play_resp.widget_info(move || WidgetInfo::labeled(Role::Button, true, &play_label));
        if play_resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            acts.push(Act::Play(g.id.clone()));
        } else if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            acts.push(Act::Show(View::Game(g.id.clone())));
        }
    }

    /// Wide artwork with the game's logo and main buttons.
    fn banner(&mut self, ui: &mut Ui, g: &Game, height: f32, acts: &mut Vec<Act>, in_library: bool) {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width() - 4.0, height), Sense::hover());
        let hero = self.pictures.get(&format!("hero:{}", g.id), 1920, || {
            let steam = || g.steam_id.clone().map(|id| Source::Steam { id, file: "library_hero.jpg" });
            g.hero.clone().map(Source::File).or_else(steam)
        });
        ui.painter().rect_filled(rect, 10.0, CARD);
        if let Some(t) = &hero {
            picture(ui, t, rect, 10, 0.3);
            let dark = BG.gamma_multiply(0.94);
            let none = Color32::TRANSPARENT;
            let left = Rect::from_min_max(rect.min, pos2(rect.left() + rect.width() * 0.65, rect.bottom()));
            fade(ui.painter(), left, [BG.gamma_multiply(0.6), none, none, BG.gamma_multiply(0.6)]);
            fade(ui.painter(), Rect::from_min_max(pos2(rect.left(), rect.center().y), rect.max), [none, none, dark, dark]);
        }
        let logo = self.pictures.get(&format!("logo:{}", g.id), 640, || {
            let steam = || g.steam_id.clone().map(|id| Source::Steam { id, file: "logo.png" });
            g.logo.clone().map(Source::File).or_else(steam)
        });
        let area = Rect::from_min_max(rect.min + vec2(26.0, 22.0), pos2(rect.left() + 26.0 + (rect.width() - 52.0).min(340.0), rect.bottom() - 100.0));
        match logo.filter(|_| hero.is_some()) {
            Some(t) => {
                let s = t.resolution_vec2();
                let size = s * (area.width() / s.x).min(area.height() / s.y).min(1.0);
                let spot = Rect::from_min_size(pos2(area.left(), area.bottom() - size.y), size);
                Image::from_texture((t.id(), s)).paint_at(ui, spot);
            }
            None => {
                let name = clipped(ui.painter(), &g.name, title(34.0), INK, rect.width() - 52.0, 2);
                ui.painter().galley(pos2(area.left(), area.bottom() - name.size().y), name, INK);
            }
        }
        let facts: Vec<String> =
            [g.store.clone(), played_text(g), hours_text(g.minutes), size_text(g.size)].into_iter().filter(|s| !s.is_empty()).collect();
        ui.painter().text(pos2(rect.left() + 26.0, rect.bottom() - 82.0), Align2::LEFT_CENTER, facts.join("   ·   "), body(13.5), INK);

        let bar = Rect::from_min_max(pos2(rect.left() + 26.0, rect.bottom() - 58.0), pos2(rect.right() - 20.0, rect.bottom() - 20.0));
        // A separate child, so these buttons don't move where the next section starts.
        let mut child = ui.new_child(UiBuilder::new().max_rect(bar).layout(Layout::left_to_right(Align::Center)));
        let ui = &mut child;
        {
            if button(ui, icon::PLAY, "Play", Kind::Primary).clicked() {
                acts.push(Act::Play(g.id.clone()));
            }
            if in_library {
                if button(ui, icon::MODS, "Mods and details", Kind::Plain).clicked() {
                    acts.push(Act::Show(View::Game(g.id.clone())));
                }
                return;
            }
            if let Some(dir) = g.dir.as_ref().filter(|d| d.is_dir()) {
                if button(ui, icon::FOLDER, "Open folder", Kind::Plain).clicked() {
                    acts.push(Act::Folder(dir.clone()));
                }
            }
            let fav = self.saved.favorites.contains(&g.id);
            let hint = if fav { "Remove from favorites" } else { "Add to favorites" };
            if button(ui, if fav { icon::STAR_ON } else { icon::STAR }, "", Kind::Plain).on_hover_text(hint).clicked() {
                acts.push(Act::Favorite(g.id.clone()));
            }
            let hidden = self.saved.hidden.contains(&g.id);
            let hint = if hidden { "Show in library" } else { "Hide from library" };
            if button(ui, if hidden { icon::SHOW } else { icon::HIDE }, "", Kind::Plain).on_hover_text(hint).clicked() {
                acts.push(Act::Hide(g.id.clone()));
            }
            if g.id.starts_with("manual:") && button(ui, icon::DELETE, "", Kind::Danger).on_hover_text("Take off the list. The game stays installed.").clicked() {
                acts.push(Act::Forget(g.id.clone()));
            }
        }
    }

    fn game_page(&mut self, ui: &mut Ui, id: &str, acts: &mut Vec<Act>) {
        let Some(g) = self.game(id).cloned() else { return };
        if button(ui, icon::BACK, "Library", Kind::Plain).clicked() {
            acts.push(Act::Show(View::Library));
        }
        ui.add_space(4.0);
        ScrollArea::vertical().id_salt(("game", id)).auto_shrink(false).show(ui, |ui| {
            self.banner(ui, &g, 300.0, acts, false);
            ui.add_space(14.0);
            let Some(profile) = self.browser.as_ref().map(|b| b.profile.clone()) else { return };
            let mine: Vec<InstalledMod> = self.saved.mods.iter().filter(|m| m.game_id == g.id).cloned().collect();
            ui.set_max_width(ui.available_width() - 4.0);

            if let Some(why) = profile.blocked {
                ui.label(RichText::new("Mods").font(title(22.0)));
                note(ui, icon::SHIELD, AMBER, why);
                if !mine.is_empty() {
                    self.installed(ui, &mine, acts);
                }
                return;
            }
            ui.horizontal(|ui| {
                let count = format!("Installed ({})", mine.len());
                if let Some(t) = choice(ui, self.tab, &[(Tab::Browse, "Browse mods"), (Tab::Installed, &count)]) {
                    acts.push(Act::Tab(t));
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if profile.target.is_some() && button(ui, icon::DOWNLOAD, "Install a downloaded mod", Kind::Primary).clicked() {
                        acts.push(Act::PickMod(g.id.clone()));
                    }
                });
            });
            ui.add_space(4.0);
            match self.tab {
                Tab::Installed => self.installed(ui, &mine, acts),
                Tab::Browse => self.browse(ui, &profile, acts),
            }
            ui.add_space(20.0);
        });
    }

    fn installed(&self, ui: &mut Ui, mods: &[InstalledMod], acts: &mut Vec<Act>) {
        if mods.is_empty() {
            ui.add_space(30.0);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new("No mods installed from GameDock yet.").color(DIM).font(body(15.0)));
                ui.label(RichText::new("Download one, then drop the file on this window.").color(DIM));
            });
        }
        for m in mods.iter().rev() {
            Frame::new().fill(CARD).corner_radius(8.0).inner_margin(Margin::symmetric(16, 12)).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if button(ui, icon::DELETE, "Remove", Kind::Danger).clicked() {
                            acts.push(Act::AskRemove(m.id.clone(), m.name.clone()));
                        }
                        if button(ui, icon::FOLDER, "", Kind::Plain).on_hover_text("Open the mod's folder").clicked() {
                            acts.push(Act::Folder(m.root.clone()));
                        }
                        ui.with_layout(Layout::top_down(Align::Min), |ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            ui.add(Label::new(RichText::new(&m.name).font(bold(15.0))).truncate());
                            let files = plural(m.files.len(), "file");
                            ui.label(RichText::new(format!("{}  ·  {files}  ·  installed {}", m.source, ago(m.installed_at))).color(DIM).font(body(13.0)));
                        });
                    });
                });
            });
        }
    }

    fn browse(&mut self, ui: &mut Ui, profile: &Profile, acts: &mut Vec<Act>) {
        if let Some(text) = profile.note {
            note(ui, icon::SHIELD, AMBER, text);
        }
        if !profile.links.is_empty() {
            ui.horizontal(|ui| {
                for (name, url) in &profile.links {
                    if button(ui, icon::OPEN, &format!("Open {name}"), Kind::Plain).clicked() {
                        acts.push(Act::Link(url.clone()));
                    }
                }
            });
        }
        let time = ui.input(|i| i.time);
        let Some(b) = &mut self.browser else { return };
        let Some(how) = profile.search else { return };
        let site = if how == Search::Modrinth { "Modrinth" } else { "Nexus Mods" };
        // A game Nexus doesn't know needs one plain sentence, not an empty search form.
        if how == Search::NexusByName && !b.loading && b.error.is_none() && b.page.total == 0 && b.words.trim().is_empty() {
            ui.add_space(30.0);
            ui.vertical_centered(|ui| ui.label(RichText::new("None of the trusted sites have mods for this game.").color(DIM).font(body(15.0))));
            return;
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let width = (ui.available_width() - 330.0).clamp(180.0, 420.0);
            let resp = look::search_box(ui, "mods", &mut b.words, &format!("Search {site}"), width);
            if resp.changed() {
                b.typed_at = Some(time);
            }
            if resp.lost_focus() && b.typed_at.is_some() {
                acts.push(Act::Search);
            }
            ui.add_space(4.0);
            if let Some(s) = choice(ui, b.sort, &[(Sort::Popular, "Popular"), (Sort::Downloads, "Downloads"), (Sort::Updated, "New")]) {
                acts.push(Act::Sort(s));
            }
        });
        // Search once typing pauses instead of on every letter.
        if let Some(t) = b.typed_at {
            if time - t > 0.5 { acts.push(Act::Search) } else { ui.ctx().request_repaint_after_secs(0.1) }
        }
        if b.page.total > 0 {
            let count = if b.page.total == 1 { "1 mod".into() } else { format!("{} mods", count_text(b.page.total)) };
            ui.label(RichText::new(format!("{count} on {site}. Click one to open its page and download it there.")).color(DIM).font(body(13.0)));
        }

        let slow = time - b.asked_at > 4.0;
        let (mods, loading, error, more) = (b.page.mods.clone(), b.loading, b.error.clone(), b.page.next < b.page.total);
        let gap = 12.0;
        let room = ui.available_width();
        let columns = ((room + gap) / (330.0 + gap)).floor().max(1.0);
        let width = (room - gap * (columns - 1.0)) / columns;
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing = vec2(gap, gap);
            for row in mods.chunks(columns as usize) {
                ui.horizontal(|ui| {
                    for m in row {
                        self.mod_card(ui, m, width, acts);
                    }
                });
            }
        });
        if let Some(e) = error {
            note(ui, icon::WARNING, BAD, &e);
            if button(ui, icon::REFRESH, "Try again", Kind::Plain).clicked() {
                acts.push(if mods.is_empty() { Act::Search } else { Act::More });
            }
        } else if loading {
            ui.add_space(10.0);
            ui.vertical_centered(|ui| {
                ui.add(Spinner::new().size(26.0).color(AMBER));
                if slow {
                    ui.label(RichText::new(format!("{site} is slow to answer right now. Still waiting.")).color(DIM));
                }
            });
        } else if mods.is_empty() {
            ui.add_space(30.0);
            ui.vertical_centered(|ui| ui.label(RichText::new("No mods match that search.").color(DIM).font(body(15.0))));
        } else if more {
            ui.add_space(4.0);
            if button(ui, "", "Show more", Kind::Plain).clicked() {
                acts.push(Act::More);
            }
        }
    }

    fn mod_card(&mut self, ui: &mut Ui, m: &catalog::Mod, width: f32, acts: &mut Vec<Act>) {
        let (rect, resp) = ui.allocate_exact_size(vec2(width, 112.0), Sense::click());
        if !ui.is_rect_visible(rect) {
            return;
        }
        ui.painter().rect_filled(rect, 8.0, if resp.hovered() { RAISED } else { CARD });
        let art = Rect::from_min_size(rect.min + vec2(8.0, 8.0), vec2(118.0, 96.0));
        ui.painter().rect_filled(art, 5.0, RAISED);
        let web = m.image.clone();
        match web.as_ref().and_then(|u| self.pictures.get(&format!("web:{u}"), 300, || Some(Source::Web(u.clone())))) {
            Some(t) => picture(ui, &t, art, 5, 0.5),
            None => {
                ui.painter().text(art.center(), Align2::CENTER_CENTER, icon::MODS, icons(24.0), DIM);
            }
        }
        let x = art.right() + 12.0;
        let room = rect.right() - x - 12.0;
        let name = clipped(ui.painter(), &m.name, bold(14.5), INK, room, 1);
        ui.painter().galley(pos2(x, rect.top() + 9.0), name, INK);
        let line = clipped(ui.painter(), &format!("{}  ·  {} downloads", m.author, count_text(m.downloads)), body(12.0), DIM, room, 1);
        ui.painter().galley(pos2(x, rect.top() + 30.0), line, DIM);
        let about = clipped(ui.painter(), &m.summary, body(12.5), INK, room, 3);
        ui.painter().galley(pos2(x, rect.top() + 50.0), about, INK);
        focus_ring(ui, &resp, rect);
        let label = m.name.clone();
        resp.widget_info(move || WidgetInfo::labeled(Role::Link, true, &label));
        let hint = if m.updated.is_empty() { m.name.clone() } else { format!("{}\nUpdated {}", m.name, m.updated) };
        if resp.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(hint).clicked() {
            acts.push(Act::Link(m.url.clone()));
        }
    }

    fn mods_page(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        ScrollArea::vertical().id_salt("mods").auto_shrink(false).show(ui, |ui| {
            ui.set_max_width((ui.available_width() - 4.0).min(980.0));
            ui.label(RichText::new("Mods for your games").font(title(26.0)));
            ui.add_space(4.0);
            let games: Vec<Game> = self.games.iter().filter(|g| self.matches(g, &Filter::All)).cloned().collect();
            let mut rows: Vec<(Game, Profile)> = games.into_iter().map(|g| { let p = catalog::profile(&g); (g, p) }).collect();
            rows.sort_by_key(|(_, p)| (p.blocked.is_some(), p.search == Some(Search::NexusByName)));
            for (g, p) in &rows {
                let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 66.0), Sense::click());
                if !ui.is_rect_visible(rect) {
                    continue;
                }
                ui.painter().rect_filled(rect, 8.0, if resp.hovered() { RAISED } else { CARD });
                self.paint_cover(ui, g, Rect::from_min_size(rect.min + vec2(10.0, 7.0), vec2(35.0, 52.0)), 4);
                let count = self.saved.mods.iter().filter(|m| m.game_id == g.id).count();
                let (glyph, color, status) = if p.blocked.is_some() {
                    (icon::SHIELD, DIM, "Online game, mods are off".to_string())
                } else if count > 0 {
                    (icon::DONE, GOOD, format!("{count} installed"))
                } else {
                    (icon::MODS, AMBER, "Browse mods".to_string())
                };
                let mut sites: Vec<&str> = p.links.iter().map(|l| l.0.as_str()).collect();
                match p.search {
                    Some(Search::Nexus(_)) => sites.push("Nexus Mods"),
                    Some(Search::Modrinth) => sites.push("Modrinth"),
                    Some(Search::NexusByName) => sites.push("Checks Nexus Mods when opened"),
                    None => {}
                }
                let status = ui.painter().layout_no_wrap(status, bold(13.0), color);
                let sx = rect.right() - 16.0 - status.size().x;
                let room = sx - rect.left() - 100.0;
                let name = clipped(ui.painter(), &g.name, bold(15.0), INK, room, 1);
                ui.painter().galley(rect.min + vec2(58.0, 13.0), name, INK);
                let from = if sites.is_empty() { g.store.clone() } else { format!("{}  ·  {}", g.store, sites.join(", ")) };
                let from = clipped(ui.painter(), &from, body(12.5), DIM, room, 1);
                ui.painter().galley(rect.min + vec2(58.0, 35.0), from, DIM);
                ui.painter().galley(pos2(sx, rect.center().y - status.size().y / 2.0), status, color);
                ui.painter().text(pos2(sx - 10.0, rect.center().y), Align2::RIGHT_CENTER, glyph, icons(15.0), color);
                focus_ring(ui, &resp, rect);
                let label = g.name.clone();
                resp.widget_info(move || WidgetInfo::labeled(Role::Button, true, &label));
                if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                    acts.push(Act::Show(View::Game(g.id.clone())));
                }
            }
            ui.add_space(20.0);
            ui.label(RichText::new("Trusted sites").font(title(22.0)));
            ui.add(Label::new(RichText::new("GameDock only links to these. It refuses files your browser marked as coming from anywhere else.").color(DIM)).wrap());
            for s in &catalog::SITES {
                Frame::new().fill(CARD).corner_radius(8.0).inner_margin(Margin::symmetric(16, 10)).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if button(ui, icon::OPEN, "Open", Kind::Plain).clicked() {
                                acts.push(Act::Link(s.url.into()));
                            }
                            ui.with_layout(Layout::top_down(Align::Min), |ui| {
                                ui.spacing_mut().item_spacing.y = 2.0;
                                ui.label(RichText::new(s.name).font(bold(14.5)));
                                ui.add(Label::new(RichText::new(s.about).color(DIM).font(body(13.0))).truncate());
                            });
                        });
                    });
                });
            }
            ui.add_space(20.0);
        });
    }

    // ------------------------------------------------------------ on top of the screens

    fn dialogs(&self, ctx: &Context, acts: &mut Vec<Act>) {
        let modal = |id: &str| {
            Modal::new(Id::unique(id))
                .frame(Frame::new().fill(SIDE).stroke(Stroke::new(1.0, LINE)).corner_radius(12.0).inner_margin(24.0))
                .backdrop_color(Color32::from_black_alpha(170))
        };
        if let Some(text) = &self.busy {
            modal("busy").show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.add(Spinner::new().size(22.0).color(AMBER));
                    ui.label(RichText::new(text).font(bold(15.0)));
                });
            });
            return;
        }
        let shown = match &self.dialog {
            None => return,
            Some(Dialog::Update) => modal("update").show(ctx, |ui| {
                let Some(u) = &self.update else { return };
                ui.set_width(460.0);
                ui.label(RichText::new(format!("Update GameDock to {}?", u.version)).font(title(21.0)));
                ui.add(Label::new("GameDock downloads the new version, then closes and reopens by itself. Your games, mods and settings stay as they are.").wrap());
                if !u.notes.is_empty() {
                    ui.add_space(4.0);
                    ui.label(RichText::new("What's new").font(bold(14.0)));
                    ScrollArea::vertical().max_height(180.0).auto_shrink([false, true]).show(ui, |ui| {
                        ui.add(Label::new(RichText::new(&u.notes).color(DIM)).wrap());
                    });
                }
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if button(ui, icon::DOWNLOAD, "Update now", Kind::Primary).clicked() {
                        acts.push(Act::Update);
                    }
                    if button(ui, "", "Later", Kind::Plain).clicked() {
                        acts.push(Act::Close);
                    }
                });
            }),
            Some(Dialog::Remove { id, name }) => modal("remove").show(ctx, |ui| {
                ui.set_width(420.0);
                ui.label(RichText::new(format!("Remove {name}?")).font(title(21.0)));
                ui.add(Label::new("Its files are taken out and anything it replaced is put back. Close the game first.").wrap());
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if button(ui, icon::DELETE, "Remove mod", Kind::Danger).clicked() {
                        acts.push(Act::Remove(id.clone()));
                    }
                    if button(ui, "", "Cancel", Kind::Plain).clicked() {
                        acts.push(Act::Close);
                    }
                });
            }),
            Some(Dialog::Install { game, plan }) => modal("install").show(ctx, |ui| {
                ui.set_width(520.0);
                ui.label(RichText::new(format!("Install {}?", plan.name)).font(title(21.0)));
                ui.add_space(4.0);
                let line = |ui: &mut Ui, glyph: &str, color: Color32, text: String| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(glyph).font(icons(15.0)).color(color));
                        ui.add(Label::new(text).wrap());
                    });
                };
                match &plan.origin {
                    Origin::Trusted(site) => line(ui, icon::DONE, GOOD, format!("Downloaded from {site}")),
                    _ => line(ui, icon::WARNING, BAD, "Windows has no record of where this file came from. Only continue if you got it from a trusted site.".into()),
                }
                match &plan.scan {
                    Scan::Clean => line(ui, icon::DONE, GOOD, "Windows Defender found no threats".into()),
                    Scan::Skipped(why) => line(ui, icon::WARNING, BAD, format!("Not checked for viruses. {why}.")),
                }
                if !plan.programs.is_empty() {
                    let names: Vec<String> = plan.programs.iter().take(4).map(|p| file_name(p)).collect();
                    line(ui, icon::WARNING, BAD, format!("Contains programs that can run on your PC: {}", names.join(", ")));
                }
                if !plan.replaces.is_empty() {
                    line(ui, icon::SHIELD, AMBER, format!("Replaces {}. Copies are kept so you can undo this.", plural(plan.replaces.len(), "existing file")));
                }
                let extra = if plan.skipped > 0 { format!(". Leaves out {} the game doesn't need", plural(plan.skipped, "file")) } else { String::new() };
                line(ui, icon::FOLDER, DIM, format!("Puts {} in {}{extra}", plural(plan.files.len(), "file"), plan.root.display()));
                ScrollArea::vertical().max_height(130.0).auto_shrink([false, true]).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    for (_, rel) in plan.files.iter().take(200) {
                        ui.add(Label::new(RichText::new(rel.display().to_string()).font(body(12.0)).color(DIM)).truncate());
                    }
                });
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if button(ui, icon::DOWNLOAD, "Install", Kind::Primary).clicked() {
                        acts.push(Act::Install(game.clone(), plan.clone()));
                    }
                    if button(ui, "", "Cancel", Kind::Plain).clicked() {
                        acts.push(Act::Close);
                    }
                });
            }),
        };
        if shown.should_close() && acts.is_empty() {
            acts.push(Act::Close);
        }
    }

    fn toast(&mut self, ctx: &Context) {
        let Some((text, color, until)) = &self.toast else { return };
        let left = until - ctx.input(|i| i.time);
        if left <= 0.0 {
            self.toast = None;
            return;
        }
        ctx.request_repaint_after_secs(left.min(60.0) as f32);
        let area = Area::new(Id::unique("toast")).order(Order2::Foreground).anchor(Align2::CENTER_BOTTOM, vec2(108.0, -24.0));
        let clicked = area
            .show(ctx, |ui| {
                Frame::new().fill(RAISED).stroke(Stroke::new(1.0, *color)).corner_radius(8.0).inner_margin(Margin::symmetric(18, 12)).show(ui, |ui| {
                    ui.set_max_width(540.0);
                    ui.add(Label::new(text).wrap());
                });
            })
            .response
            .interact(Sense::click())
            .clicked();
        if clicked {
            self.toast = None;
        }
    }

    fn keys_and_drops(&mut self, ctx: &Context, acts: &mut Vec<Act>) {
        if self.busy.is_some() {
            // Closing mid-install would leave a mod half copied.
            if ctx.input(|i| i.viewport().close_requested()) {
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            }
            return;
        }
        if self.dialog.is_some() {
            return;
        }
        // Esc in a search box should only leave the box. egui has already cleared the focus by now.
        let typing = std::mem::replace(&mut self.typing, ctx.text_edit_focused());
        if !typing && ctx.input(|i| i.key_pressed(Key::Escape)) && self.view != View::Library {
            acts.push(Act::Show(View::Library));
        }
        if ctx.input(|i| i.key_pressed(Key::F5)) {
            acts.push(Act::Rescan);
        }
        if ctx.input(|i| i.modifiers.command && i.key_pressed(Key::F)) {
            let id = if self.view == View::Library { "find" } else { "mods" };
            ctx.memory_mut(|m| m.request_focus(Id::unique(id)));
        }
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect());
        if let Some(file) = dropped.first().cloned() {
            match &self.view {
                View::Game(id) if dropped.len() == 1 => self.check_mod(ctx, id.clone(), file),
                View::Game(_) => self.say(ctx, "Drop one mod at a time.", DIM),
                _ => self.say(ctx, "Open a game first, then drop the mod on its page.", DIM),
            }
        }
    }
}

use eframe::egui::Order as Order2;

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.receive(&ctx);
        let mut acts = Vec::new();
        self.keys_and_drops(&ctx, &mut acts);

        let side = Frame::new().fill(SIDE).inner_margin(Margin::symmetric(14, 16));
        egui::Panel::left("side").exact_size(216.0).resizable(false).show_separator_line(false).frame(side).show(ui, |ui| {
            ScrollArea::vertical().auto_shrink(false).show(ui, |ui| self.sidebar(ui, &mut acts));
        });
        let main = Frame::new().fill(BG).inner_margin(Margin { left: 24, right: 16, top: 18, bottom: 0 });
        CentralPanel::default().frame(main).show(ui, |ui| match self.view.clone() {
            View::Library => self.library(ui, &mut acts),
            View::Game(id) => self.game_page(ui, &id, &mut acts),
            View::Mods => self.mods_page(ui, &mut acts),
        });
        self.dialogs(&ctx, &mut acts);
        self.toast(&ctx);
        for a in acts {
            self.act(&ctx, a);
        }
        #[cfg(feature = "shots")]
        self.run_script(&ctx);
    }
}

fn toggle(list: &mut Vec<String>, id: &str) {
    match list.iter().position(|x| x == id) {
        Some(i) => {
            list.remove(i);
        }
        None => list.push(id.to_string()),
    }
}

/// Opens a program, folder or link the way double-clicking it would.
fn open(target: &str, args: &str, dir: Option<&Path>) -> Result<(), String> {
    use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (verb, target_w, args_w) = (wide("open"), wide(target), wide(args));
    let dir_w = dir.filter(|d| d.is_dir()).map(|d| wide(&d.display().to_string()));
    let code = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            target_w.as_ptr(),
            args_w.as_ptr(),
            dir_w.as_ref().map_or(std::ptr::null(), |d| d.as_ptr()),
            SW_SHOWNORMAL,
        )
    } as usize;
    match code {
        33.. => Ok(()),
        2 | 3 => Err("The file is missing. Try rescanning your library.".into()),
        5 => Err("Windows didn't allow it.".into()),
        31 => Err("The store app it needs isn't installed.".into()),
        c => Err(format!("Windows error {c}.")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Starts a small script and checks it ran with its arguments, inside its own folder.
    #[test]
    fn programs_start_in_their_folder() {
        let dir = std::env::temp_dir().join(format!("gamedock open {}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let script = dir.join("fake game.cmd");
        std::fs::write(&script, "@echo %1> started.txt\r\n").unwrap();
        open(&script.display().to_string(), "--windowed", Some(&dir)).unwrap();
        let marker = dir.join("started.txt");
        for _ in 0..100 {
            if std::fs::read_to_string(&marker).is_ok_and(|t| t.contains("--windowed")) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        assert!(std::fs::read_to_string(&marker).unwrap().contains("--windowed"));
        assert!(open(&dir.join("missing.exe").display().to_string(), "", None).unwrap_err().contains("missing"));
        std::thread::sleep(std::time::Duration::from_millis(200));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// Test helper: steps through screens and saves pictures of them. Left out of normal builds.
#[cfg(feature = "shots")]
mod shots {
    use super::*;

    pub struct Script {
        steps: Vec<Vec<String>>,
        started: Option<f64>,
        asked: bool,
        saved: Arc<Mutex<bool>>,
    }
    impl Script {
        /// GAMEDOCK_SHOTS = "command|argument|picture.png|seconds" separated by ";"
        pub fn from_env() -> Script {
            let text = std::env::var("GAMEDOCK_SHOTS").unwrap_or_default();
            let steps = text.split(';').filter(|s| !s.is_empty()).map(|s| s.split('|').map(str::to_string).collect()).rev().collect();
            Script { steps, started: None, asked: false, saved: Default::default() }
        }
    }
    impl App {
        pub fn run_script(&mut self, ctx: &Context) {
            ctx.request_repaint_after_secs(0.05);
            if self.scanning {
                return;
            }
            let time = ctx.input(|i| i.time);
            let Some(step) = self.shots.steps.last().cloned() else {
                return ctx.send_viewport_cmd(ViewportCommand::Close);
            };
            let Some(start) = self.shots.started else {
                self.shots.started = Some(time);
                let arg = step[1].clone();
                match step[0].as_str() {
                    "library" => self.act(ctx, Act::Filter(Filter::All)),
                    "mods" => self.act(ctx, Act::Show(View::Mods)),
                    "game" => self.act(ctx, Act::Show(View::Game(arg))),
                    "find" => self.words = arg,
                    "words" => {
                        self.browser.as_mut().unwrap().words = arg;
                        self.act(ctx, Act::Search);
                    }
                    "more" => self.act(ctx, Act::More),
                    "drop" => {
                        let View::Game(id) = self.view.clone() else { return };
                        self.check_mod(ctx, id, arg.into());
                    }
                    "yes" => match self.dialog.take() {
                        Some(Dialog::Install { game, plan }) => self.act(ctx, Act::Install(game, plan)),
                        Some(Dialog::Remove { id, .. }) => self.act(ctx, Act::Remove(id)),
                        Some(Dialog::Update) => self.act(ctx, Act::Update),
                        None => eprintln!("no dialog to accept"),
                    },
                    "remove" => {
                        let m = self.saved.mods.last().unwrap().clone();
                        self.act(ctx, Act::AskRemove(m.id, m.name));
                    }
                    "size" => {
                        let (w, h) = arg.split_once('x').unwrap();
                        ctx.send_viewport_cmd(ViewportCommand::InnerSize(vec2(w.parse().unwrap(), h.parse().unwrap())));
                    }
                    "update" => self.act(ctx, Act::AskUpdate),
                    "check" => self.act(ctx, Act::CheckUpdate),
                    other => panic!("unknown step {other}"),
                }
                return;
            };
            if *self.shots.saved.lock().unwrap() {
                self.shots.steps.pop();
                (self.shots.started, self.shots.asked) = (None, false);
                *self.shots.saved.lock().unwrap() = false;
            } else if !self.shots.asked && time - start > step[3].parse::<f64>().unwrap() {
                self.shots.asked = true;
                let (flag, out) = (self.shots.saved.clone(), step[2].clone());
                let done = ScreenshotCallback::new(move |img: Arc<ColorImage>| {
                    if !out.is_empty() {
                        let raw: Vec<u8> = img.pixels().iter().flat_map(|p| p.to_array()).collect();
                        image::save_buffer(&out, &raw, img.resolution()[0] as u32, img.resolution()[1] as u32, image::ColorType::Rgba8).unwrap();
                    }
                    *flag.lock().unwrap() = true;
                });
                ctx.send_viewport_cmd(ViewportCommand::Screenshot(done));
            }
        }
    }
}
