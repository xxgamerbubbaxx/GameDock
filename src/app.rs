//! The window: library, game pages and mods.

use crate::catalog::{self, Origin, Page, Profile, Search, Sort};
use crate::core::*;
use crate::graphics::{self, Preset};
use crate::identify::{self, Found, Match};
use crate::news::{self, Feeds, News};
use crate::friends::{self, Ask, Circle, Person, Report, code_text};
use crate::installer::{self, Plan, Scan, Staging};
use crate::look::{self, *};
use crate::pictures::{Pictures, Source};
use crate::scanner::{self, file_name};
use crate::system::{self, Load, Pc};
use crate::updater::{self, Update};
use crate::web::{self, Web};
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
    Friends,
    System,
    Settings,
    /// A mod site, opened from this game's page if there is one.
    Web(Option<String>),
}

#[derive(Clone, PartialEq)]
enum Filter {
    All,
    Favorites,
    Hidden,
    /// Has mods installed by GameDock.
    Modded,
    Unplayed,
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
    News,
    Graphics,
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
    /// Asks before something on the friends server that can't be undone.
    Sure { title: String, text: &'static str, yes: &'static str, ask: Ask },
    Surprise(String),
    /// Name, artwork and match of a game added by hand.
    Edit(Edit),
}

struct Edit {
    id: String,
    name: String,
    app: Option<String>,
    cover: Option<PathBuf>,
    root: Option<PathBuf>,
    /// None while Steam is being asked.
    list: Option<Result<Vec<Match>, String>>,
    ticket: u64,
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
    /// `quick` installs straight away when nothing about the mod is unusual.
    Planned { game: String, quick: bool, result: Result<Plan, String> },
    Friends(Report),
    Web(web::Event),
    News(String, News),
    Inspected { path: PathBuf, fresh: bool, found: Found },
    Matches(u64, Result<Vec<Match>, String>),
    PickedCover(Option<PathBuf>),
    PickedRoot(Option<PathBuf>),
    Played(String),
    Graphics(Result<String, String>),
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
    Quick(String, String),
    Friends(Ask),
    Ask(Dialog),
    Copy(String),
    Surprise,
    WebBack,
    WebReload,
    InSteam(String),
    Run(PathBuf, &'static str),
    ForgetSites,
    LoadNews(String),
    EditGame(String),
    FindMatch,
    Choose(Option<Match>),
    PickCover,
    NoCover,
    PickRoot,
    SaveEdit,
    Preset(String, Option<Preset>),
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
    ask: Sender<Ask>,
    circle: Option<Circle>,
    /// Why the friends list may be out of date.
    trouble: Option<String>,
    friends_lost: bool,
    friends_busy: bool,
    my_name: String,
    their_code: String,
    /// Games added by hand, for the play time clock.
    timed: Arc<Mutex<Vec<friends::Playable>>>,
    /// Minutes that arrived while an install was busy with the saved state.
    minutes: Vec<String>,
    web: Option<Web>,
    web_url: String,
    /// News per game with the time it arrived. None while it is on its way.
    news: HashMap<String, Option<(u64, News)>>,
    feeds: Arc<Feeds>,
    pc: Pc,
    load: Arc<Mutex<Load>>,
    utilities: Vec<(&'static str, PathBuf, &'static str)>,
    web_room: Option<Rect>,
    downloading: Option<String>,
    /// Finished downloads waiting for their turn.
    caught: std::collections::VecDeque<(String, PathBuf, &'static str)>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, data: PathBuf, state: State, warning: Option<String>, lock: std::fs::File) -> App {
        look::setup(&cc.egui_ctx);
        let (send, inbox) = channel();
        let (tell, wake) = (send.clone(), cc.egui_ctx.clone());
        let ask = friends::start(state.friends_key.clone(), move |r| {
            let _ = tell.send(Msg::Friends(r));
            wake.request_repaint();
        });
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
            ask,
            circle: None,
            trouble: None,
            friends_lost: false,
            friends_busy: false,
            my_name: String::new(),
            their_code: String::new(),
            timed: Default::default(),
            minutes: vec![],
            web: None,
            web_url: String::new(),
            news: HashMap::new(),
            feeds: Default::default(),
            pc: Pc::read(),
            load: system::watch(),
            utilities: system::utilities(),
            web_room: None,
            downloading: None,
            caught: Default::default(),
        };
        if updater::just_updated() && app.toast.is_none() {
            app.say(&cc.egui_ctx, format!("GameDock is now version {}.", updater::current()), GOOD);
        }
        let (tell, wake) = (app.send.clone(), cc.egui_ctx.clone());
        friends::clock(app.timed.clone(), move |id| {
            let _ = tell.send(Msg::Played(id));
            wake.request_repaint();
        });
        // Games added before GameDock could recognise them, or while offline.
        for m in app.saved.manual.iter().filter(|m| !m.checked) {
            app.inspect(&cc.egui_ctx, m.path.clone(), false);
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

    /// `site` is set when GameDock downloaded the file itself. It then also deletes it afterwards.
    fn check_mod(&mut self, ctx: &Context, game: String, file: PathBuf, site: Option<&'static str>) {
        let download = site.and(file.parent()).map(|d| Staging(d.to_path_buf()));
        let Some(target) = self.game(&game).and_then(|g| catalog::profile(g).target) else {
            return self.say(ctx, "Mods can't be installed for this game from here.", BAD);
        };
        self.busy = Some(format!("Checking {} for viruses", file_name(&file)));
        let data = self.data.clone();
        self.background(ctx, move || {
            let result = installer::prepare(&data, &file, &target, site).map(|p| Plan { _download: download, ..p });
            Msg::Planned { game, quick: site.is_some(), result }
        });
    }

    /// Fetches a Minecraft mod and everything it needs, then installs them all.
    fn quick(&mut self, ctx: &Context, game: String, slug: String) {
        let Some(g) = self.game(&game) else { return };
        let (Some(target), Some(home)) = (catalog::profile(g).target, g.dir.clone()) else { return };
        let Some(loader) = catalog::minecraft_loader(&home) else {
            return self.say(ctx, "Install a mod loader such as Fabric first, and start Minecraft with it once. Then GameDock knows which version you need.", BAD);
        };
        let have: Vec<String> = self.saved.mods.iter().filter(|m| m.game_id == game && !m.project.is_empty()).map(|m| m.project.clone()).collect();
        self.busy = Some(format!("Getting {slug} for Minecraft {}", loader.version));
        let (data, state, net) = (self.data.clone(), self.state.clone(), catalog::agent_with(std::time::Duration::from_secs(300)));
        self.background(ctx, move || {
            let work = || -> Result<String, String> {
                let mut plans = Vec::new();
                // Check every file before the first one is installed.
                for d in catalog::modrinth_files(&net, &slug, &loader, &have)? {
                    let dir = web::downloads(&data).join(installer::unique());
                    let download = Some(Staging(dir.clone()));
                    let file = catalog::fetch(&net, &d, &dir)?;
                    let plan = installer::prepare(&data, &file, &target, Some("Modrinth"))?;
                    if let Scan::Skipped(why) = &plan.scan {
                        return Err(format!("{} wasn't checked for viruses, so I didn't install it. {why}.", d.name));
                    }
                    if !plan.replaces.is_empty() {
                        if plans.is_empty() {
                            return Err(format!("{} is already in your mods folder.", d.name));
                        }
                        continue;
                    }
                    plans.push(Plan { project: d.project, _download: download, ..plan });
                }
                // What the mod needs goes in first, so a failure never leaves it without.
                for plan in plans.iter().rev() {
                    installer::install(&data, &state, &game, plan)?;
                }
                let name = &plans[0].name;
                Ok(match plans.len() - 1 {
                    0 => format!("{name} is installed."),
                    n => format!("{name} is installed, plus {} it needs.", plural(n, "mod")),
                })
            };
            Msg::Finished(work())
        });
    }

    fn friends_news(&mut self, ctx: &Context, report: Report) {
        self.friends_busy = false;
        match report {
            Report::Joined { key, circle } => {
                self.change(ctx, |s| s.friends_key = Some(key));
                self.my_name = circle.name.clone();
                self.circle = Some(circle);
                self.trouble = None;
                self.say(ctx, "Friends is on. Send your code to a friend.", GOOD);
            }
            Report::Fresh { circle, said } => {
                let known = |id: u64| self.circle.as_ref().is_none_or(|c| c.requests.iter().any(|p| p.id == id));
                let fresh = circle.requests.iter().find(|p| !known(p.id)).map(|p| p.name.clone());
                if self.circle.as_ref().is_none_or(|c| c.name != circle.name) {
                    self.my_name = circle.name.clone();
                }
                self.circle = Some(circle);
                self.trouble = None;
                if let Some(text) = said {
                    self.their_code.clear();
                    self.say(ctx, text, GOOD);
                } else if let Some(name) = fresh {
                    self.say(ctx, format!("{name} wants to be friends. Open Friends to answer."), GOOD);
                }
            }
            Report::Left => {
                self.change(ctx, |s| s.friends_key = None);
                self.circle = None;
                self.say(ctx, "Friends is off and your friends data is deleted.", GOOD);
            }
            Report::Unknown => self.friends_lost = true,
            Report::Failed { text, asked: true } => self.say(ctx, text, BAD),
            Report::Failed { text, asked: false } => self.trouble = Some(text),
        }
    }

    fn web_news(&mut self, ctx: &Context, event: web::Event) {
        match event {
            web::Event::Moved(url) => {
                if catalog::page_name(&url).is_some() {
                    self.web_url = url;
                }
            }
            web::Event::Open(url) => {
                if let Some(w) = &self.web {
                    w.go(&url);
                }
            }
            web::Event::Blocked(what) if what == "nxm" => {
                self.say(ctx, "That button is for other mod managers. Press Manual download instead.", ACCENT);
            }
            web::Event::Blocked(what) => self.say(ctx, format!("GameDock blocked {what}. It only opens trusted mod and news sites."), DIM),
            web::Event::Started(name) => self.downloading = Some(name),
            web::Event::Fetch { url, name, site } => {
                self.downloading = Some(name.clone());
                let data = self.data.clone();
                self.background(ctx, move || match web::fetch(&data, &url, &name) {
                    Ok(file) => Msg::Web(web::Event::Finished(file, site)),
                    Err(_) => Msg::Web(web::Event::Failed),
                });
            }
            web::Event::Failed => {
                self.downloading = None;
                self.say(ctx, "The download didn't finish. Try again.", BAD);
            }
            web::Event::Finished(file, site) => {
                self.downloading = None;
                match &self.view {
                    View::Web(Some(game)) => self.caught.push_back((game.clone(), file, site)),
                    // They left the site before the download finished, so they don't want it any more.
                    v => {
                        let asked = *v == View::Web(None);
                        drop(file.parent().map(|d| Staging(d.to_path_buf())));
                        if asked {
                            self.say(ctx, "Open this site from a game's page, so GameDock knows which game the mod is for.", BAD);
                        }
                    }
                }
            }
        }
    }

    fn receive(&mut self, ctx: &Context) {
        self.pictures.receive(ctx);
        if self.busy.is_none() && !self.minutes.is_empty() {
            for id in std::mem::take(&mut self.minutes) {
                self.edit_manual(ctx, &id, |m| m.minutes += 1);
                self.change(ctx, |s| {
                    s.played.insert(id.clone(), now());
                });
                if let Some(g) = self.games.iter_mut().find(|g| g.id == id) {
                    g.minutes += 1;
                    g.last_played = now();
                }
            }
        }
        if self.busy.is_none() && self.dialog.is_none() {
            if let Some((game, file, site)) = self.caught.pop_front() {
                self.check_mod(ctx, game, file, Some(site));
            }
        }
        while let Ok(msg) = self.inbox.try_recv() {
            match msg {
                Msg::Scanned(games) => {
                    self.games = games;
                    self.scanning = false;
                    self.share_games();
                    if let View::Game(id) | View::Web(Some(id)) = &self.view {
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
                Msg::Friends(r) => self.friends_news(ctx, r),
                Msg::Web(e) => self.web_news(ctx, e),
                Msg::Inspected { path, fresh, found } => {
                    let id = ManualGame { path, ..Default::default() }.id();
                    let (sure, name) = (found.sure.is_some(), found.name.clone());
                    self.edit_manual(ctx, &id, |m| {
                        (m.exe, m.root, m.size) = (found.exe, found.root, found.size);
                        m.checked = found.asked;
                        // Never replace a name or a match that someone chose.
                        if m.app.is_none() {
                            m.app = found.sure.map(|s| s.app);
                            if fresh || sure {
                                m.name = found.name;
                            }
                        }
                    });
                    self.scan(ctx);
                    if fresh {
                        self.busy = None;
                        if sure {
                            self.say(ctx, format!("Added {name}."), GOOD);
                        } else {
                            self.act(ctx, Act::EditGame(id));
                        }
                    }
                }
                Msg::Matches(ticket, list) => {
                    if let Some(Dialog::Edit(e)) = &mut self.dialog {
                        if e.ticket == ticket {
                            e.list = Some(list);
                        }
                    }
                }
                Msg::PickedCover(file) => {
                    self.picking = false;
                    if let (Some(Dialog::Edit(e)), Some(f)) = (&mut self.dialog, file) {
                        e.cover = Some(f);
                    }
                }
                Msg::PickedRoot(dir) => {
                    self.picking = false;
                    match dir {
                        Some(d) if identify::is_shared(&d) => {
                            self.say(ctx, "That folder holds other things too. Pick the folder that belongs to this game alone.", BAD);
                        }
                        Some(d) => {
                            if let Some(Dialog::Edit(e)) = &mut self.dialog {
                                e.root = Some(d);
                            }
                        }
                        None => {}
                    }
                }
                Msg::Played(id) => self.minutes.push(id),
                Msg::News(id, n) => {
                    self.news.insert(id, Some((now(), n)));
                }
                Msg::Graphics(result) => {
                    self.busy = None;
                    match result {
                        Ok(text) => self.say(ctx, text, GOOD),
                        Err(e) => self.say(ctx, e, BAD),
                    }
                }
                Msg::Crashed => {
                    (self.busy, self.scanning, self.picking, self.checking) = (None, false, false, false);
                    self.saved = self.state.lock().unwrap_or_else(|e| e.into_inner()).clone();
                    if let Some(b) = &mut self.browser {
                        b.loading = false;
                    }
                    self.news.retain(|_, n| n.is_some());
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
                    self.change(ctx, |s| s.manual.push(ManualGame { name: name.clone(), path: path.clone(), ..Default::default() }));
                    self.busy = Some(format!("Finding out which game {name} is"));
                    self.inspect(ctx, path, true);
                }
                Msg::PickedMod(game, Some(file)) => {
                    self.picking = false;
                    if self.busy.is_none() && self.dialog.is_none() {
                        self.check_mod(ctx, game, file, None);
                    }
                }
                Msg::Planned { game, quick, result } => {
                    self.busy = None;
                    match result {
                        Ok(plan) if self.saved.mods.iter().any(|m| m.game_id == game && m.name == plan.name) => {
                            self.say(ctx, format!("{} is already installed. To update it, remove it first.", plan.name), BAD);
                        }
                        Ok(plan) if quick && plan.is_plain() => self.act(ctx, Act::Install(game, Arc::new(plan))),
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

    fn inspect(&self, ctx: &Context, path: PathBuf, fresh: bool) {
        let net = self.net.clone();
        self.background(ctx, move || {
            let found = identify::inspect(&net, &path);
            Msg::Inspected { path, fresh, found }
        });
    }

    fn find_match(&mut self, ctx: &Context) {
        self.ticket += 1;
        let (ticket, net) = (self.ticket, self.net.clone());
        let Some(Dialog::Edit(e)) = &mut self.dialog else { return };
        (e.list, e.ticket) = (None, ticket);
        let words = e.name.clone();
        self.background(ctx, move || Msg::Matches(ticket, identify::search(&net, &words)));
    }

    fn edit_manual(&mut self, ctx: &Context, id: &str, edit: impl FnOnce(&mut ManualGame)) {
        self.change(ctx, |s| {
            if let Some(m) = s.manual.iter_mut().find(|m| m.id() == id) {
                edit(m);
            }
        });
    }

    fn share_games(&self) {
        let mine: Vec<Game> = self.games.iter().filter(|g| g.id.starts_with("manual:")).cloned().collect();
        *self.timed.lock().unwrap_or_else(|e| e.into_inner()) = friends::playables(&mine, &[]);
        let _ = self.ask.send(Ask::Games(friends::playables(&self.games, &self.saved.hidden)));
    }

    fn show(&mut self, ctx: &Context, view: View) {
        if self.view == view {
            return;
        }
        self.pictures.forget("web:");
        let from_news = matches!(self.view, View::Web(_)) && self.tab == Tab::News;
        self.browser = None;
        if !matches!(view, View::Web(_)) {
            (self.web, self.downloading) = (None, None);
        }
        self.view = view;
        if self.view == View::Friends && self.saved.friends_key.is_some() {
            let _ = self.ask.send(Ask::CheckIn);
        }
        if let View::Game(id) = &self.view {
            let Some(profile) = self.game(id).map(catalog::profile) else { return };
            let blocked = profile.blocked.is_some();
            self.browser = Some(Browser {
                profile,
                words: String::new(),
                sort: Sort::Popular,
                page: Page::default(),
                loading: false,
                error: None,
                ticket: 0,
                typed_at: None,
                asked_at: 0.0,
            });
            // Coming back from an article should land on the news again.
            self.tab = if from_news || blocked { Tab::News } else { Tab::Browse };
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
                if matches!(self.dialog, Some(Dialog::Surprise(_))) {
                    self.dialog = None;
                }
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
                self.share_games();
                let hidden = self.saved.hidden.contains(&id);
                self.say(ctx, if hidden { "Hidden. Find it under Hidden in the sidebar." } else { "Back in your library." }, GOOD);
            }
            Act::Forget(id) => {
                self.change(ctx, |s| s.manual.retain(|m| m.id() != id));
                self.games.retain(|g| g.id != id);
                self.show(ctx, View::Library);
            }
            Act::Folder(p) => {
                if let Err(e) = open(&p.display().to_string(), "", None) {
                    self.say(ctx, format!("Couldn't open that folder. {e}"), BAD);
                }
            }
            Act::Link(url) => {
                if catalog::page_name(&url).is_some() {
                    let game = if let View::Game(id) = &self.view { Some(id.clone()) } else { None };
                    self.web_url = url;
                    self.show(ctx, View::Web(game));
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
            Act::Quick(game, slug) => self.quick(ctx, game, slug),
            Act::Ask(d) => self.dialog = Some(d),
            Act::Copy(text) => {
                ctx.copy_text(text);
                self.say(ctx, "Copied. Send it to a friend.", GOOD);
            }
            Act::Friends(ask) => {
                self.dialog = None;
                self.friends_busy = true;
                if matches!(ask, Ask::Forget) {
                    (self.friends_lost, self.friends_busy, self.circle) = (false, false, None);
                    self.change(ctx, |s| s.friends_key = None);
                }
                if self.ask.send(ask).is_err() {
                    self.friends_busy = false;
                    self.say(ctx, "Friends stopped working. Close GameDock and open it again.", BAD);
                }
            }
            Act::Surprise => {
                let before = if let Some(Dialog::Surprise(id)) = &self.dialog { id.clone() } else { String::new() };
                let list: Vec<&Game> = self.games.iter().filter(|g| self.matches(g, &Filter::All) && normalize(&g.name) != "wallpaperengine").collect();
                let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64);
                match surprise(&list, &before, now(), seed) {
                    Some(id) => self.dialog = Some(Dialog::Surprise(id)),
                    None => self.say(ctx, "There are no games to pick from yet.", DIM),
                }
            }
            Act::Run(program, args) => {
                if let Err(e) = open(&program.display().to_string(), args, program.parent()) {
                    self.say(ctx, format!("Couldn't start it. {e}"), BAD);
                }
            }
            Act::EditGame(id) => {
                let Some(m) = self.saved.manual.iter().find(|m| m.id() == id) else { return };
                self.dialog = Some(Dialog::Edit(Edit { id, name: m.name.clone(), app: m.app.clone(), cover: m.cover.clone(), root: m.root.clone(), list: None, ticket: 0 }));
                self.find_match(ctx);
            }
            Act::FindMatch => self.find_match(ctx),
            Act::Choose(m) => {
                if let Some(Dialog::Edit(e)) = &mut self.dialog {
                    if let Some(m) = &m {
                        e.name = m.name.clone();
                    }
                    e.app = m.map(|m| m.app);
                }
            }
            Act::PickCover | Act::PickRoot if self.picking => {}
            Act::PickRoot => {
                self.picking = true;
                self.background(ctx, || Msg::PickedRoot(rfd::FileDialog::new().set_title("Choose the game's own folder").pick_folder()));
            }
            Act::PickCover => {
                self.picking = true;
                self.background(ctx, || {
                    let ask = rfd::FileDialog::new().set_title("Choose a picture for this game");
                    Msg::PickedCover(ask.add_filter("Pictures", &["png", "jpg", "jpeg", "webp", "gif"]).pick_file())
                });
            }
            Act::NoCover => {
                if let Some(Dialog::Edit(e)) = &mut self.dialog {
                    e.cover = None;
                }
            }
            Act::SaveEdit => {
                let Some(Dialog::Edit(e)) = self.dialog.take() else { return };
                let name = clean_name(&e.name);
                self.edit_manual(ctx, &e.id, |m| {
                    if !name.is_empty() {
                        m.name = name;
                    }
                    (m.app, m.cover, m.root, m.checked) = (e.app, e.cover, e.root, true);
                });
                for kind in ["cover", "wide", "hero", "logo", "icon"] {
                    self.pictures.forget(&format!("{kind}:{}", e.id));
                }
                self.news.remove(&e.id);
                // The page keeps what it knew about the old name, so leave it.
                if self.view == View::Game(e.id.clone()) {
                    self.show(ctx, View::Library);
                }
                self.scan(ctx);
                self.say(ctx, "Saved.", GOOD);
            }
            Act::LoadNews(id) => {
                let Some(g) = self.game(&id).cloned() else { return };
                self.news.insert(id.clone(), None);
                let (net, feeds) = (self.net.clone(), self.feeds.clone());
                self.background(ctx, move || {
                    let n = news::load(&net, &feeds, &g);
                    Msg::News(id, n)
                });
            }
            Act::Preset(id, preset) => {
                let Some(g) = self.game(&id).cloned() else { return };
                self.busy = Some(if preset.is_some() { "Changing the graphics settings" } else { "Putting your settings back" }.into());
                let (data, strong) = (self.data.clone(), self.pc.gpu_memory >= 10 * 1_073_741_824);
                self.background(ctx, move || {
                    let work = || -> Result<String, String> {
                        if friends::is_running(&g) {
                            return Err(format!("Close {} first. It would undo the change when it closes.", g.name));
                        }
                        let s = graphics::find(&g)?;
                        let Some(p) = preset else {
                            graphics::undo(&data, &g.id, &s)?;
                            return Ok(format!("{} has your own settings back.", g.name));
                        };
                        let name = if p == Preset::Fps { "Best FPS" } else { "Best looks" };
                        Ok(match graphics::apply(&data, &g.id, &s, p, strong)? {
                            0 => format!("{} already uses {name}.", g.name),
                            _ => format!("{name} is on. Start {} to see it.", g.name),
                        })
                    };
                    Msg::Graphics(work())
                });
            }
            Act::ForgetSites => {
                let folder = self.data.join("web");
                match std::fs::remove_dir_all(&folder) {
                    Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                        self.say(ctx, "The mod sites are still closing. Wait a few seconds and press it again.", BAD);
                    }
                    _ => self.say(ctx, "You're signed out of the mod sites.", GOOD),
                }
            }
            Act::WebBack => {
                if let Some(w) = &self.web {
                    w.back();
                }
            }
            Act::WebReload => {
                if let Some(w) = &self.web {
                    w.reload();
                }
            }
            Act::InSteam(url) => {
                if let Err(e) = open(&format!("steam://openurl/{url}"), "", None) {
                    self.say(ctx, format!("Couldn't open Steam. {e}"), BAD);
                }
            }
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

    fn sidebar(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        let me = Frame::new().inner_margin(Margin { left: 0, right: 0, top: 10, bottom: 0 });
        egui::Panel::bottom("me").resizable(false).show_separator_line(false).frame(me).show(ui, |ui| self.me_card(ui, acts));
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| self.groups(ui, acts));
    }

    fn me_card(&self, ui: &mut Ui, acts: &mut Vec<Act>) {
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 50.0), Sense::click());
        ui.painter().rect(rect, 8.0, if resp.hovered() { RAISED } else { CARD }, Stroke::new(1.0, LINE), StrokeKind::Inside);
        let spot = pos2(rect.left() + 28.0, rect.center().y);
        ui.painter().circle_filled(spot, 15.0, RAISED);
        let (name, about, color) = match &self.circle {
            Some(c) if self.trouble.is_some() => (c.name.clone(), "Can't reach friends".to_string(), BAD),
            Some(c) if c.hidden => (c.name.clone(), "Appearing offline".into(), DIM),
            Some(c) => match c.friends.iter().filter(|p| p.online).count() {
                0 => (c.name.clone(), "Online".into(), GOOD),
                n => (c.name.clone(), format!("{} online", plural(n, "friend")), GOOD),
            },
            None if self.saved.friends_key.is_some() => ("Friends".into(), "Connecting".into(), DIM),
            None => ("Friends".into(), "Not turned on".into(), DIM),
        };
        match self.circle.as_ref().and_then(|c| c.name.chars().find(|c| c.is_alphanumeric())) {
            Some(letter) => ui.painter().text(spot, Align2::CENTER_CENTER, letter.to_uppercase(), bold(15.0), ACCENT),
            None => ui.painter().text(spot, Align2::CENTER_CENTER, icon::PERSON, icons(14.0), DIM),
        };
        let room = rect.width() - 60.0;
        let name = clipped(ui.painter(), &name, bold(13.5), INK, room, 1);
        ui.painter().galley(pos2(rect.left() + 52.0, rect.top() + 8.0), name, INK);
        let about = clipped(ui.painter(), &about, body(12.0), color, room, 1);
        ui.painter().galley(pos2(rect.left() + 52.0, rect.top() + 26.0), about, color);
        focus_ring(ui, &resp, rect);
        resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Friends"));
        if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            acts.push(Act::Show(View::Friends));
        }
    }

    fn groups(&self, ui: &mut Ui, acts: &mut Vec<Act>) {
        ui.add_space(2.0);
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::hover());
            ui.painter().rect_filled(r, 7.0, FIRE);
            ui.painter().text(r.center(), Align2::CENTER_CENTER, icon::PLAY, icons(14.0), Color32::WHITE);
            ui.label(RichText::new("GAMEDOCK").font(title(21.0)));
        });
        ui.add_space(14.0);
        let on_library = self.view == View::Library;
        let shown = |f: &Filter| self.games.iter().filter(|g| self.matches(g, f)).count();
        let mut row = |ui: &mut Ui, glyph: &str, label: &str, on: bool, act: Act| {
            let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::click());
            if on || resp.hovered() {
                ui.painter().rect_filled(rect, 6.0, if on { RAISED } else { CARD });
            }
            focus_ring(ui, &resp, rect);
            let y = rect.center().y;
            ui.painter().text(pos2(rect.left() + 10.0, y), Align2::LEFT_CENTER, glyph, icons(15.0), if on { ACCENT } else { DIM });
            let text = clipped(ui.painter(), label, if on { bold(14.0) } else { body(14.0) }, INK, rect.width() - 42.0, 1);
            ui.painter().galley(pos2(rect.left() + 36.0, y - text.size().y / 2.0), text, INK);
            let name = label.to_string();
            resp.widget_info(move || WidgetInfo::labeled(Role::Button, true, &name));
            if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                acts.push(act);
            }
        };
        let head = |ui: &mut Ui, text: &str| {
            ui.add_space(9.0);
            let (line, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
            ui.painter().rect_filled(line, 0.0, LINE);
            ui.add_space(7.0);
            ui.label(RichText::new(text).color(DIM).font(bold(11.5)));
        };
        ui.spacing_mut().item_spacing.y = 2.0;
        let lib = |f: &Filter| on_library && self.filter == *f;
        let mut pick = |ui: &mut Ui, glyph: &str, label: &str, f: Filter| {
            row(ui, glyph, &format!("{label} ({})", shown(&f)), lib(&f), Act::Filter(f));
        };
        pick(ui, icon::GRID, "ALL GAMES", Filter::All);
        head(ui, "PLATFORMS");
        let mut stores: Vec<&str> = self.games.iter().map(|g| g.store.as_str()).collect();
        stores.sort();
        stores.dedup();
        for s in stores {
            pick(ui, icon::GAME, s, Filter::Store(s.into()));
        }
        head(ui, "COLLECTIONS");
        pick(ui, icon::STAR, "Favorites", Filter::Favorites);
        pick(ui, icon::MODS, "Modded", Filter::Modded);
        pick(ui, icon::CLOCK, "Not played yet", Filter::Unplayed);
        if shown(&Filter::Hidden) > 0 || self.filter == Filter::Hidden {
            pick(ui, icon::HIDE, "Hidden", Filter::Hidden);
        }
        head(ui, "UTILITIES");
        row(ui, icon::DICE, "Surprise me", false, Act::Surprise);
        for (name, program, args) in &self.utilities {
            row(ui, icon::APP, name, false, Act::Run(program.clone(), args));
        }
        if let Some(u) = &self.update {
            ui.add_space(12.0);
            if button(ui, icon::DOWNLOAD, &format!("Update to {}", u.version), Kind::Primary).clicked() {
                acts.push(Act::AskUpdate);
            }
        }
    }

    /// Tabs, search and GameDock's own footprint.
    fn top_bar(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 3.0;
            let asking = self.circle.as_ref().map_or(0, |c| c.requests.len());
            let friends = if asking > 0 { format!("Friends ({asking} new)") } else { "Friends".into() };
            let on_mods = matches!(self.view, View::Mods | View::Web(None));
            let on_library = matches!(self.view, View::Library | View::Game(_) | View::Web(Some(_)));
            let tabs = [
                (icon::LIBRARY, "Library", on_library, View::Library), (icon::MODS, "Mods", on_mods, View::Mods),
                (icon::FRIENDS, &friends, self.view == View::Friends, View::Friends), (icon::CHART, "System", self.view == View::System, View::System),
                (icon::SETTINGS, "Settings", self.view == View::Settings, View::Settings),
            ];
            for (glyph, label, on, to) in tabs {
                let text = ui.painter().layout_no_wrap(label.into(), bold(13.5), if on { INK } else { DIM });
                let (rect, resp) = ui.allocate_exact_size(vec2(text.size().x + 42.0, 34.0), Sense::click());
                if on || resp.hovered() {
                    ui.painter().rect_filled(rect, 6.0, if on { RAISED } else { CARD });
                }
                ui.painter().text(pos2(rect.left() + 11.0, rect.center().y), Align2::LEFT_CENTER, glyph, icons(14.5), if on { ACCENT } else { DIM });
                ui.painter().galley(pos2(rect.left() + 32.0, rect.center().y - text.size().y / 2.0), text, INK);
                focus_ring(ui, &resp, rect);
                let name = label.to_string();
                resp.widget_info(move || WidgetInfo::labeled(Role::Button, true, &name));
                if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                    acts.push(Act::Show(to));
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let l = self.load.lock().unwrap_or_else(|e| e.into_inner()).clone();
                if ui.available_width() > 420.0 {
                    let text = format!("RAM: {} MB  ·  CPU: {:.1}%", l.my_memory / 1_048_576, l.my_cpu);
                    let text = ui.painter().layout_no_wrap(text, bold(12.0), GOOD);
                    let (rect, resp) = ui.allocate_exact_size(vec2(text.size().x + 20.0, 26.0), Sense::hover());
                    ui.painter().rect(rect, 5.0, GOOD.gamma_multiply(0.12), Stroke::new(1.0, GOOD.gamma_multiply(0.45)), StrokeKind::Inside);
                    ui.painter().galley(rect.center() - text.size() / 2.0, text, GOOD);
                    resp.on_hover_text("What GameDock itself is using right now");
                    ui.add_space(8.0);
                }
                let room = (ui.available_width() - 8.0).clamp(110.0, 320.0);
                let count = self.games.iter().filter(|g| self.matches(g, &Filter::All)).count();
                let hint = if room > 220.0 { format!("Search {} (Ctrl+K)", plural(count, "game")) } else { "Search".into() };
                if look::search_box(ui, "find", &mut self.words, &hint, room).changed() && self.view != View::Library {
                    acts.push(Act::Filter(Filter::All));
                }
            });
        });
    }

    fn status_bar(&self, ui: &mut Ui) {
        ui.horizontal_centered(|ui| {
            let (glyph, color, text) = match () {
                _ if self.scanning => (icon::REFRESH, ACCENT, "Looking for your games".to_string()),
                _ => (icon::DONE, GOOD, format!("Library up to date  ·  {} found", plural(self.games.len(), "game"))),
            };
            ui.label(RichText::new(glyph).font(icons(12.0)).color(color));
            ui.label(RichText::new(text).color(DIM).font(body(12.5)));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let memory = self.load.lock().unwrap_or_else(|e| e.into_inner()).memory_total;
                let parts = [self.pc.cpu.clone(), system::short_gpu(&self.pc.gpu).into(), format!("{} RAM", system::memory_text(memory)), format!("GameDock {}", updater::current())];
                let text = parts.into_iter().filter(|p| !p.is_empty()).collect::<Vec<_>>().join("  ·  ");
                ui.add(Label::new(RichText::new(text).color(DIM).font(body(12.5))).truncate());
            });
        });
    }

    fn system_page(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        let l = self.load.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let gb = |b: u64| b as f64 / 1_073_741_824.0;
        ScrollArea::vertical().id_salt("system").auto_shrink(false).show(ui, |ui| {
            ui.set_max_width((ui.available_width() - 4.0).min(860.0));
            ui.label(RichText::new("Your PC").font(title(26.0)));
            ui.add_space(4.0);
            let card = |ui: &mut Ui, add: &mut dyn FnMut(&mut Ui)| {
                Frame::new().fill(CARD).stroke(Stroke::new(1.0, LINE)).corner_radius(8.0).inner_margin(Margin::symmetric(18, 14)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    add(ui);
                });
            };
            card(ui, &mut |ui| {
                let used = l.memory_used as f32 / l.memory_total.max(1) as f32 * 100.0;
                meter(ui, "Processor", &format!("{:.0}% busy", l.cpu), l.cpu);
                ui.add_space(6.0);
                meter(ui, "Memory", &format!("{:.1} of {} in use", gb(l.memory_used), system::memory_text(l.memory_total)), used);
                ui.add_space(6.0);
                let gpu = if self.pc.gpu_memory > 0 { format!("{} with {} of its own memory", self.pc.gpu, system::memory_text(self.pc.gpu_memory)) } else { self.pc.gpu.clone() };
                for (what, value) in [("Processor", &self.pc.cpu), ("Graphics", &gpu), ("Windows", &self.pc.windows)] {
                    if !value.is_empty() {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(what).color(DIM));
                            ui.add(Label::new(value.as_str()).truncate());
                        });
                    }
                }
            });
            ui.add_space(12.0);
            ui.label(RichText::new("Drives").font(title(20.0)));
            card(ui, &mut |ui| {
                for (i, d) in l.drives.iter().enumerate() {
                    if i > 0 {
                        ui.add_space(6.0);
                    }
                    let used = (d.total - d.free.min(d.total)) as f32 / d.total as f32 * 100.0;
                    meter(ui, &format!("Drive {}", d.name), &format!("{} free of {}", size_text(d.free), size_text(d.total)), used);
                }
            });
            let mut big: Vec<Game> = self.games.iter().filter(|g| g.size > 0).cloned().collect();
            big.sort_by_key(|g| std::cmp::Reverse(g.size));
            if !big.is_empty() {
                ui.add_space(12.0);
                ui.label(RichText::new("Biggest games").font(title(20.0)));
                card(ui, &mut |ui| {
                    let top = big[0].size as f32;
                    for g in big.iter().take(8) {
                        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::click());
                        let y = rect.center().y;
                        let name = clipped(ui.painter(), &g.name, body(14.0), if resp.hovered() { ACCENT } else { INK }, rect.width() * 0.45, 1);
                        ui.painter().galley(pos2(rect.left(), y - name.size().y / 2.0), name, INK);
                        let bar = Rect::from_min_max(pos2(rect.left() + rect.width() * 0.48, y - 4.0), pos2(rect.right() - 80.0, y + 4.0));
                        ui.painter().rect_filled(Rect::from_min_size(bar.min, vec2(bar.width() * g.size as f32 / top, 8.0)), 4.0, ACCENT);
                        ui.painter().text(pos2(rect.right(), y), Align2::RIGHT_CENTER, size_text(g.size), body(13.0), DIM);
                        focus_ring(ui, &resp, rect);
                        let label = g.name.clone();
                        resp.widget_info(move || WidgetInfo::labeled(Role::Button, true, &label));
                        if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                            acts.push(Act::Show(View::Game(g.id.clone())));
                        }
                    }
                });
            }
            ui.add_space(20.0);
        });
    }

    fn settings_page(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        ScrollArea::vertical().id_salt("settings").auto_shrink(false).show(ui, |ui| {
            ui.set_max_width((ui.available_width() - 4.0).min(860.0));
            ui.label(RichText::new("Settings").font(title(26.0)));
            ui.add_space(4.0);
            let line = |ui: &mut Ui, name: &str, about: &str, add: &mut dyn FnMut(&mut Ui)| {
                Frame::new().fill(CARD).stroke(Stroke::new(1.0, LINE)).corner_radius(8.0).inner_margin(Margin::symmetric(18, 12)).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            add(ui);
                            ui.with_layout(Layout::top_down(Align::Min), |ui| {
                                ui.spacing_mut().item_spacing.y = 2.0;
                                ui.label(RichText::new(name).font(bold(14.5)));
                                ui.add(Label::new(RichText::new(about).color(DIM).font(body(13.0))).wrap());
                            });
                        });
                    });
                });
            };
            let about = match &self.update {
                Some(u) => format!("Version {} is ready. You have {}.", u.version, updater::current()),
                None if self.checking => "Checking for a newer version".into(),
                None => format!("You have version {}.", updater::current()),
            };
            line(ui, "Updates", &about, &mut |ui| {
                if self.update.is_some() {
                    if button(ui, icon::DOWNLOAD, "Update", Kind::Primary).clicked() {
                        acts.push(Act::AskUpdate);
                    }
                } else if button(ui, icon::REFRESH, "Check now", Kind::Plain).clicked() {
                    acts.push(Act::CheckUpdate);
                }
            });
            line(ui, "Your library", "Looks through every store again for new or removed games.", &mut |ui| {
                if button(ui, icon::REFRESH, "Rescan", Kind::Plain).clicked() {
                    acts.push(Act::Rescan);
                }
            });
            let friends = if self.saved.friends_key.is_some() { "On. Friends can see when you're here and what you play." } else { "Off. Nothing about you is shared." };
            line(ui, "Friends", friends, &mut |ui| {
                if button(ui, icon::FRIENDS, "Open", Kind::Plain).clicked() {
                    acts.push(Act::Show(View::Friends));
                }
            });
            line(ui, "Mod sites", "Signs you out of Nexus Mods and the other sites inside GameDock, and clears their cookies.", &mut |ui| {
                if button(ui, icon::DELETE, "Sign out", Kind::Plain).clicked() {
                    acts.push(Act::ForgetSites);
                }
            });
            line(ui, "GameDock's folder", "Holds your settings and the original files that mods replaced. Remove your mods before deleting it.", &mut |ui| {
                if button(ui, icon::FOLDER, "Open", Kind::Plain).clicked() {
                    acts.push(Act::Folder(self.data.clone()));
                }
            });
            ui.add_space(20.0);
        });
    }

    fn matches(&self, g: &Game, f: &Filter) -> bool {
        let hidden = self.saved.hidden.contains(&g.id);
        match f {
            Filter::Hidden => hidden,
            Filter::All => !hidden,
            Filter::Favorites => !hidden && self.saved.favorites.contains(&g.id),
            Filter::Store(s) => !hidden && g.store == *s,
            Filter::Modded => !hidden && self.saved.mods.iter().any(|m| m.game_id == g.id),
            Filter::Unplayed => !hidden && g.last_played == 0,
        }
    }

    fn library(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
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
                self.list_bar(ui, acts);
                let text = match () {
                    _ if self.scanning => "Looking for your games",
                    _ if !want.is_empty() => "No games match that search.",
                    _ if self.filter == Filter::Favorites => "No favorites yet. Open a game and press the star.",
                    _ if self.filter == Filter::Hidden => "Nothing is hidden.",
                    _ if self.filter == Filter::Modded => "No game has mods from GameDock yet. Open a game to browse its mods.",
                    _ if self.filter == Filter::Unplayed => "You've played everything here.",
                    _ => "No games found. Install one from a store, or press Add game to pick one yourself.",
                };
                ui.add_space(80.0);
                ui.vertical_centered(|ui| ui.label(RichText::new(text).color(DIM).font(body(16.0))));
                return;
            }
            if want.is_empty() && self.filter == Filter::All {
                let top = list.iter().max_by_key(|g| g.last_played).filter(|g| g.last_played > 0).cloned();
                if let Some(g) = top {
                    self.banner(ui, &g, 262.0, acts, true);
                    ui.add_space(6.0);
                }
            }
            self.list_bar(ui, acts);
            ui.add_space(2.0);
            let (gap, room) = (16.0, ui.available_width() - 4.0);
            let columns = ((room + gap) / (208.0 + gap)).floor().max(1.0);
            let width = (room - gap * (columns - 1.0)) / columns;
            ui.spacing_mut().item_spacing = vec2(gap, 14.0);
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

    fn list_bar(&self, ui: &mut Ui, acts: &mut Vec<Act>) {
        ui.horizontal(|ui| {
            ui.set_min_height(34.0);
            let name = match &self.filter {
                Filter::All => "Installed Library",
                Filter::Favorites => "Favorites",
                Filter::Hidden => "Hidden",
                Filter::Modded => "Modded games",
                Filter::Unplayed => "Not played yet",
                Filter::Store(s) => s,
            };
            ui.label(RichText::new(name).font(bold(16.0)));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(4.0);
                if button(ui, icon::REFRESH, "", Kind::Plain).on_hover_text("Look for newly installed games").clicked() {
                    acts.push(Act::Rescan);
                }
                if button(ui, icon::ADD, "Add game", Kind::Plain).clicked() {
                    acts.push(Act::AddGame);
                }
                ui.add_space(6.0);
                // Laid out from the right, so listed backwards.
                let options = [(Order::Hours, "Most played"), (Order::Name, "Name"), (Order::Recent, "Recent")];
                if let Some(o) = choice(ui, self.order, &options) {
                    acts.push(Act::Order(o));
                }
            });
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

    /// The picture shops use: wide, with the game's name on it.
    fn paint_wide(&mut self, ui: &Ui, g: &Game, rect: Rect) {
        let art = self.pictures.get(&format!("wide:{}", g.id), 640, || {
            let steam = || g.steam_id.clone().map(|id| Source::Steam { id, file: "header.jpg" });
            g.header.clone().map(Source::File).or_else(steam).or_else(|| g.hero.clone().or(g.cover.clone()).map(Source::File))
        });
        let round = CornerRadius { nw: 8, ne: 8, sw: 0, se: 0 };
        if let Some(t) = art {
            return picture(ui, &t, rect, round, 0.5);
        }
        ui.painter().rect_filled(rect, round, RAISED);
        let small = self.pictures.get(&format!("icon:{}", g.id), 300, || g.icon.clone().map(Source::File));
        let spot = Rect::from_center_size(rect.center() - vec2(0.0, 12.0), Vec2::splat(rect.height() * 0.42));
        match small {
            Some(t) => picture(ui, &t, spot, 6, 0.5),
            None => {
                ui.painter().text(spot.center(), Align2::CENTER_CENTER, icon::GAME, icons(rect.height() * 0.3), DIM);
            }
        }
        let name = clipped(ui.painter(), &g.name, title(15.0), INK, rect.width() - 20.0, 1);
        ui.painter().galley(pos2(rect.center().x - name.size().x / 2.0, rect.bottom() - 28.0), name, INK);
    }

    fn card(&mut self, ui: &mut Ui, g: &Game, width: f32, acts: &mut Vec<Act>) {
        let art_height = (width * 0.467).round();
        let (rect, resp) = ui.allocate_exact_size(vec2(width, art_height + 58.0), Sense::click());
        if !ui.is_rect_visible(rect) {
            return;
        }
        ui.painter().rect_filled(rect, 8.0, CARD);
        self.paint_wide(ui, g, Rect::from_min_size(rect.min, vec2(width, art_height)));

        let play = Rect::from_center_size(pos2(rect.right() - 29.0, rect.bottom() - 29.0), Vec2::splat(34.0));
        let play_resp = ui.interact(play, ui.scope_id().with(("play", &g.id)), Sense::click());
        let over = resp.hovered() || play_resp.hovered() || resp.has_focus() || play_resp.has_focus();
        let edge = if over { Stroke::new(1.5, ACCENT) } else { Stroke::new(1.0, LINE) };
        ui.painter().rect_stroke(rect, 8.0, edge, StrokeKind::Inside);
        ui.painter().rect(play, 6.0, if play_resp.hovered() { FIRE } else { RAISED }, Stroke::new(1.0, LINE), StrokeKind::Inside);
        ui.painter().text(play.center(), Align2::CENTER_CENTER, icon::PLAY, icons(13.0), if play_resp.hovered() { Color32::WHITE } else { INK });
        focus_ring(ui, &play_resp, play);

        let left = rect.left() + 12.0;
        let room = play.left() - left - 10.0;
        let name = clipped(ui.painter(), &g.name.to_uppercase(), bold(13.0), INK, room, 1);
        ui.painter().galley(pos2(left, rect.bottom() - 48.0), name, INK);
        let time = if g.minutes > 0 { short_hours(g.minutes) } else { played_text(g) };
        ui.painter().text(pos2(left, rect.bottom() - 19.0), Align2::LEFT_CENTER, icon::GAME, icons(12.0), DIM);
        let line = clipped(ui.painter(), &format!("{}  ·  {time}", g.store), body(12.0), DIM, room - 18.0, 1);
        ui.painter().galley(pos2(left + 18.0, rect.bottom() - 19.0 - line.size().y / 2.0), line, DIM);

        let (label, play_label) = (g.name.clone(), format!("Play {}", g.name));
        resp.widget_info(move || WidgetInfo::labeled(Role::Button, true, &label));
        play_resp.widget_info(move || WidgetInfo::labeled(Role::Button, true, &play_label));
        if play_resp.on_hover_cursor(CursorIcon::PointingHand).on_hover_text("Play").clicked() {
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
        let edge = Stroke::new(1.0, LINE);
        if let Some(t) = &hero {
            picture(ui, t, rect, 10, 0.3);
            let dark = BG.gamma_multiply(0.94);
            let none = Color32::TRANSPARENT;
            let left = Rect::from_min_max(rect.min, pos2(rect.left() + rect.width() * 0.65, rect.bottom()));
            fade(ui.painter(), left, [BG.gamma_multiply(0.6), none, none, BG.gamma_multiply(0.6)]);
            fade(ui.painter(), Rect::from_min_max(pos2(rect.left(), rect.center().y), rect.max), [none, none, dark, dark]);
        }
        ui.painter().rect_stroke(rect, 10.0, edge, StrokeKind::Inside);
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
                let name = clipped(ui.painter(), &g.name.to_uppercase(), title(34.0), INK, rect.width() - 52.0, 2);
                ui.painter().galley(pos2(area.left(), area.bottom() - name.size().y), name, INK);
            }
        }
        let facts: Vec<String> =
            [played_text(g), hours_text(g.minutes), size_text(g.size), g.store.clone()].into_iter().filter(|s| !s.is_empty()).collect();
        ui.painter().text(pos2(rect.left() + 26.0, rect.bottom() - 84.0), Align2::LEFT_CENTER, facts.join("   ·   "), body(13.5), INK);

        let bar = Rect::from_min_max(pos2(rect.left() + 26.0, rect.bottom() - 62.0), pos2(rect.right() - 20.0, rect.bottom() - 18.0));
        // A separate child, so these buttons don't move where the next section starts.
        let mut child = ui.new_child(UiBuilder::new().max_rect(bar).layout(Layout::left_to_right(Align::Center)));
        let ui = &mut child;
        {
            if launch_button(ui).clicked() {
                acts.push(Act::Play(g.id.clone()));
            }
            ui.add_space(4.0);
            if in_library {
                let fav = self.saved.favorites.contains(&g.id);
                let hint = if fav { "Remove from favorites" } else { "Add to favorites" };
                if button(ui, if fav { icon::STAR_ON } else { icon::STAR }, "", Kind::Plain).on_hover_text(hint).clicked() {
                    acts.push(Act::Favorite(g.id.clone()));
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if let Some(dir) = g.dir.as_ref().filter(|d| d.is_dir()) {
                        if button(ui, icon::FOLDER, "Folder", Kind::Plain).clicked() {
                            acts.push(Act::Folder(dir.clone()));
                        }
                    }
                    if button(ui, icon::MODS, "Mods and details", Kind::Plain).clicked() {
                        acts.push(Act::Show(View::Game(g.id.clone())));
                    }
                });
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
            if g.id.starts_with("manual:") && button(ui, icon::EDIT, "Edit", Kind::Plain).on_hover_text("Change the name, picture or which game this is").clicked() {
                acts.push(Act::EditGame(g.id.clone()));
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

            ui.horizontal(|ui| {
                let count = format!("Installed ({})", mine.len());
                if let Some(t) = choice(ui, self.tab, &[(Tab::Browse, "Browse mods"), (Tab::Installed, &count), (Tab::News, "News and leaks"), (Tab::Graphics, "Graphics")]) {
                    acts.push(Act::Tab(t));
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let mods = matches!(self.tab, Tab::Browse | Tab::Installed) && profile.blocked.is_none();
                    if mods && profile.target.is_some() && button(ui, icon::DOWNLOAD, "Install a downloaded mod", Kind::Primary).clicked() {
                        acts.push(Act::PickMod(g.id.clone()));
                    }
                });
            });
            ui.add_space(4.0);
            match self.tab {
                Tab::Installed => self.installed(ui, &mine, acts),
                Tab::Browse => match profile.blocked {
                    Some(why) => note(ui, icon::SHIELD, ACCENT, why),
                    None => self.browse(ui, &profile, acts),
                },
                Tab::News => self.news_tab(ui, &g, acts),
                Tab::Graphics => self.graphics_tab(ui, &g, profile.blocked.is_some(), acts),
            }
            ui.add_space(20.0);
        });
    }

    fn news_tab(&self, ui: &mut Ui, g: &Game, acts: &mut Vec<Act>) {
        let n = match self.news.get(&g.id) {
            Some(Some((when, n))) => {
                if now() > when + REMEMBER {
                    acts.push(Act::LoadNews(g.id.clone()));
                }
                n
            }
            waiting => {
                if waiting.is_none() {
                    acts.push(Act::LoadNews(g.id.clone()));
                }
                ui.add_space(30.0);
                ui.vertical_centered(|ui| ui.add(Spinner::new().size(26.0).color(ACCENT)));
                return;
            }
        };
        let mut part = |ui: &mut Ui, head: &str, about: &str, list: &Result<Vec<news::Item>, String>, none: &str| {
            ui.label(RichText::new(head).font(title(20.0)));
            ui.label(RichText::new(about).color(DIM).font(body(13.0)));
            match list {
                Err(e) => {
                    note(ui, icon::WARNING, BAD, e);
                    if button(ui, icon::REFRESH, "Try again", Kind::Plain).clicked() {
                        acts.push(Act::LoadNews(g.id.clone()));
                    }
                }
                Ok(l) if l.is_empty() => note(ui, icon::NEWS, DIM, none),
                Ok(l) => {
                    for i in l {
                        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 70.0), Sense::click());
                        if !ui.is_rect_visible(rect) {
                            continue;
                        }
                        ui.painter().rect(rect, 8.0, if resp.hovered() { RAISED } else { CARD }, Stroke::new(1.0, LINE), StrokeKind::Inside);
                        let from = ui.painter().layout_no_wrap(format!("{}  ·  {}", i.site, if i.when > 0 { ago(i.when) } else { "recently".into() }), body(12.5), DIM);
                        let (x, room) = (rect.left() + 16.0, rect.width() - 32.0);
                        ui.painter().galley(pos2(rect.right() - 16.0 - from.size().x, rect.top() + 13.0), from.clone(), DIM);
                        let head = clipped(ui.painter(), &i.title, bold(14.5), INK, room - from.size().x - 20.0, 1);
                        ui.painter().galley(pos2(x, rect.top() + 11.0), head, INK);
                        let text = clipped(ui.painter(), &i.summary, body(13.0), DIM, room, 1);
                        ui.painter().galley(pos2(x, rect.top() + 39.0), text, DIM);
                        focus_ring(ui, &resp, rect);
                        let label = i.title.clone();
                        resp.widget_info(move || WidgetInfo::labeled(Role::Link, true, &label));
                        if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                            acts.push(Act::Link(i.url.clone()));
                        }
                    }
                }
            }
            ui.add_space(12.0);
        };
        part(ui, "Updates", "Official news and patch notes from the makers, through Steam.", &n.updates, "This game doesn't post its updates on Steam.");
        let about = "From gaming news sites, about this game or its series. None of it is confirmed, so don't count on it.";
        part(ui, "Leaks and rumors", about, &n.leaks, "No leaks or rumors in the news right now.");
    }

    fn graphics_tab(&self, ui: &mut Ui, g: &Game, blocked: bool, acts: &mut Vec<Act>) {
        if blocked {
            return note(ui, icon::SHIELD, ACCENT, "This is an online game that checks its files, so GameDock doesn't touch its settings. Change them inside the game.");
        }
        let undo = graphics::can_undo(&self.data, &g.id);
        if let Err(why) = graphics::find(g) {
            return note(ui, icon::SETTINGS, DIM, &why);
        }
        let strong = self.pc.gpu_memory >= 10 * 1_073_741_824;
        let cards = [
            (Preset::Fps, icon::SPEED, "Best FPS", "Turns down shadows, reflections and other effects that cost the most speed. The game looks plainer but runs smoother."),
            (Preset::Looks, icon::LOOKS, "Best looks", if strong { "Turns quality up as far as makes sense, with ray tracing where the game has it. It will run slower." } else { "Turns quality up as far as makes sense. It will run slower. Ray tracing stays as you set it, because it's too heavy for this graphics card." }),
        ];
        for (preset, glyph, name, about) in cards {
            Frame::new().fill(CARD).stroke(Stroke::new(1.0, LINE)).corner_radius(8.0).inner_margin(Margin::symmetric(18, 14)).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(glyph).font(icons(24.0)).color(ACCENT));
                    ui.add_space(6.0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if button(ui, icon::DONE, "Use this", Kind::Primary).clicked() {
                            acts.push(Act::Preset(g.id.clone(), Some(preset)));
                        }
                        ui.with_layout(Layout::top_down(Align::Min), |ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            ui.label(RichText::new(name).font(bold(15.5)));
                            ui.add(Label::new(RichText::new(about).color(DIM).font(body(13.0))).wrap());
                        });
                    });
                });
            });
        }
        if undo {
            if button(ui, icon::BACK, "Put my settings back", Kind::Plain).clicked() {
                acts.push(Act::Preset(g.id.clone(), None));
            }
        } else {
            ui.label(RichText::new("GameDock keeps a copy of your settings first, so you can always go back.").color(DIM).font(body(13.0)));
        }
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
            note(ui, icon::SHIELD, ACCENT, text);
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
            ui.label(RichText::new(format!("{count} on {site}. Click one to read about it.")).color(DIM).font(body(13.0)));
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
                        let install = match (&self.view, m.url.strip_prefix("https://modrinth.com/mod/")) {
                            _ if profile.target.is_none() => None,
                            (View::Game(id), Some(slug)) => Some(Act::Quick(id.clone(), slug.into())),
                            // Nexus only lets people start the download themselves, so go straight to its files.
                            _ => Some(Act::Link(format!("{}?tab=files", m.url))),
                        };
                        self.mod_card(ui, m, width, install, acts);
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
                ui.add(Spinner::new().size(26.0).color(ACCENT));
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

    fn mod_card(&mut self, ui: &mut Ui, m: &catalog::Mod, width: f32, install: Option<Act>, acts: &mut Vec<Act>) {
        let (rect, resp) = ui.allocate_exact_size(vec2(width, 134.0), Sense::click());
        if !ui.is_rect_visible(rect) {
            return;
        }
        ui.painter().rect_filled(rect, 8.0, if resp.hovered() { RAISED } else { CARD });
        let art = Rect::from_min_size(rect.min + vec2(8.0, 8.0), vec2(118.0, 118.0));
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
        let about = clipped(ui.painter(), &m.summary, body(12.5), INK, room, 2);
        ui.painter().galley(pos2(x, rect.top() + 50.0), about, INK);
        focus_ring(ui, &resp, rect);
        let label = m.name.clone();
        resp.widget_info(move || WidgetInfo::labeled(Role::Link, true, &label));
        if let Some(act) = install {
            let spot = Rect::from_min_max(pos2(rect.right() - 112.0, rect.bottom() - 42.0), rect.max - vec2(8.0, 8.0));
            let mut child = ui.new_child(UiBuilder::new().max_rect(spot).layout(Layout::right_to_left(Align::Center)));
            if button(&mut child, icon::DOWNLOAD, "Install", Kind::Primary).clicked() {
                acts.push(act);
                return;
            }
        }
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
                    (icon::MODS, ACCENT, "Browse mods".to_string())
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

    // ------------------------------------------------------------ mod sites

    fn web_page(&mut self, ui: &mut Ui, game: Option<String>, acts: &mut Vec<Act>) {
        let site = catalog::page_name(&self.web_url).unwrap_or("");
        let reading = site == "Steam" || catalog::site_for(&self.web_url).is_none();
        let g = game.as_ref().and_then(|id| self.game(id)).cloned();
        ui.horizontal(|ui| {
            let (label, to) = match &g {
                Some(g) => (clip_text(&g.name, 26), View::Game(g.id.clone())),
                None => ("Mods".into(), View::Mods),
            };
            if button(ui, icon::BACK, &label, Kind::Plain).clicked() {
                acts.push(Act::Show(to));
            }
            if button(ui, "\u{E76B}", "", Kind::Plain).on_hover_text("Previous page").clicked() {
                acts.push(Act::WebBack);
            }
            if button(ui, icon::REFRESH, "", Kind::Plain).on_hover_text("Reload").clicked() {
                acts.push(Act::WebReload);
            }
            if site == "Steam Workshop" && button(ui, icon::OPEN, "Open in Steam", Kind::Plain).clicked() {
                acts.push(Act::InSteam(self.web_url.clone()));
            }
            ui.add_space(4.0);
            ui.label(RichText::new(icon::SHIELD).font(icons(14.0)).color(GOOD));
            ui.add(Label::new(RichText::new(site).font(bold(14.0))).truncate());
        });
        ui.horizontal(|ui| {
            let can = g.as_ref().is_some_and(|g| catalog::profile(g).target.is_some());
            let (glyph, color, text) = match (&self.downloading, site) {
                (Some(name), _) => (icon::DOWNLOAD, ACCENT, format!("Downloading {name}. GameDock installs it when it's done.")),
                _ if reading => (icon::NEWS, DIM, "You're reading the news. Nothing can be downloaded from this page.".into()),
                (_, "Steam Workshop") => (icon::DOWNLOAD, DIM, "Press Subscribe and Steam installs it. You may need to sign in, or use Open in Steam.".into()),
                (_, "Nexus Mods") if can => (icon::DOWNLOAD, DIM, "Press Manual download. GameDock checks and installs it for you. Nexus asks you to sign in first.".into()),
                _ if can => (icon::DOWNLOAD, DIM, "Press the site's download button. GameDock checks and installs the mod for you.".into()),
                _ if g.is_some() => (icon::SHIELD, DIM, "Mods for this game can't be installed from GameDock.".into()),
                _ => (icon::SHIELD, DIM, "To install a mod, open this site from a game's page instead.".into()),
            };
            ui.label(RichText::new(glyph).font(icons(14.0)).color(color));
            ui.add(Label::new(RichText::new(text).color(color).font(body(13.0))).truncate());
        });
        let mut room = ui.available_rect_before_wrap();
        room.max.x += 16.0;
        room.min.x -= 24.0;
        ui.painter().rect_filled(room, 0.0, CARD);
        // The site covers everything drawn below it, so leave a strip for messages.
        if self.toast.is_some() {
            room.max.y -= 84.0;
        }
        self.web_room = Some(room);
    }

    fn place_web(&mut self, ctx: &Context, frame: &eframe::Frame) {
        let covered = self.dialog.is_some() || self.busy.is_some();
        let room = self.web_room.take().filter(|_| !covered);
        if self.web.is_none() && room.is_some() && matches!(self.view, View::Web(_)) {
            let (send, wake) = (self.send.clone(), ctx.clone());
            let tell = move |e| {
                let _ = send.send(Msg::Web(e));
                wake.request_repaint();
            };
            match Web::open(frame, &self.data, &self.web_url, tell) {
                Ok(w) => self.web = Some(w),
                Err(e) => {
                    let back = if let View::Web(Some(id)) = &self.view { View::Game(id.clone()) } else { View::Mods };
                    self.show(ctx, back);
                    self.say(ctx, e, BAD);
                }
            }
        }
        if let Some(w) = &mut self.web {
            w.place(room, ctx.pixels_per_point());
            if ctx.input(|i| i.pointer.any_pressed()) {
                w.release_keys();
            }
        }
    }

    // ------------------------------------------------------------ friends

    fn friends_page(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        ScrollArea::vertical().id_salt("friends").auto_shrink(false).show(ui, |ui| {
            ui.set_max_width((ui.available_width() - 4.0).min(860.0));
            ui.label(RichText::new("Friends").font(title(26.0)));
            ui.add_space(4.0);
            if self.friends_lost {
                note(ui, icon::WARNING, BAD, "The friends server doesn't know this copy of GameDock any more. You can set up friends again and get a new code.");
                if button(ui, icon::REFRESH, "Set up again", Kind::Primary).clicked() {
                    acts.push(Act::Friends(Ask::Forget));
                }
                return;
            }
            if self.saved.friends_key.is_none() {
                return self.friends_welcome(ui, acts);
            }
            if let Some(t) = &self.trouble {
                note(ui, icon::WARNING, BAD, &format!("{t} GameDock keeps trying."));
            }
            let Some(c) = self.circle.clone() else {
                if self.trouble.is_none() {
                    ui.add_space(30.0);
                    ui.vertical_centered(|ui| ui.add(Spinner::new().size(26.0).color(ACCENT)));
                }
                return;
            };
            self.friends_me(ui, &c, acts);
            let person = |ui: &mut Ui, p: &Person, about: &str, color: Color32, acts: &mut Vec<Act>, buttons: &[(&str, &str, Kind, Act2)]| {
                Frame::new().fill(CARD).corner_radius(8.0).inner_margin(Margin::symmetric(16, 10)).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            for (glyph, label, kind, make) in buttons.iter().rev() {
                                let small = label.is_empty();
                                let r = button(ui, glyph, label, *kind);
                                let r = if small { r.on_hover_text(if *glyph == icon::BLOCK { "Block" } else { "Remove" }) } else { r };
                                if r.clicked() {
                                    acts.push(make(p));
                                }
                            }
                            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                                let (dot, _) = ui.allocate_exact_size(vec2(12.0, 34.0), Sense::hover());
                                ui.painter().circle_filled(dot.center(), 5.0, color);
                                ui.add(Label::new(RichText::new(&p.name).font(bold(15.0))).truncate());
                                ui.add(Label::new(RichText::new(about).color(if color == GOOD { GOOD } else { DIM }).font(body(13.0))).truncate());
                            });
                        });
                    });
                });
            };
            let head = |ui: &mut Ui, text: String| {
                ui.add_space(14.0);
                ui.label(RichText::new(text).font(title(20.0)));
            };
            if !c.requests.is_empty() {
                head(ui, "Friend requests".into());
                for p in &c.requests {
                    person(ui, p, "wants to be friends", ACCENT, acts, &[
                        (icon::DONE, "Accept", Kind::Primary, |p| send("accept", p, format!("You and {} are friends.", p.name))),
                        ("", "Decline", Kind::Plain, |p| send("remove", p, "Request declined.".into())),
                        (icon::BLOCK, "", Kind::Danger, block),
                    ]);
                }
            }
            let online = c.friends.iter().filter(|p| p.online).count();
            head(ui, if c.friends.is_empty() { "Your friends".into() } else { format!("Your friends ({online} of {} online)", c.friends.len()) });
            if c.friends.is_empty() {
                ui.label(RichText::new("Nobody here yet. Send your code to a friend, or type theirs above.").color(DIM));
            }
            for p in &c.friends {
                let about = match (p.online, p.playing.as_str()) {
                    (false, _) => "Offline".to_string(),
                    (true, "") => "Online".into(),
                    (true, game) => format!("Playing {game}"),
                };
                person(ui, p, &about, if p.online { GOOD } else { LINE }, acts, &[
                    (icon::DELETE, "", Kind::Plain, |p| Act::Ask(Dialog::Sure {
                        title: format!("Remove {}?", p.name),
                        text: "You won't see each other in GameDock any more. You can add each other again later.",
                        yes: "Remove friend",
                        ask: ask_for("remove", p, format!("{} is removed.", p.name)),
                    })),
                    (icon::BLOCK, "", Kind::Danger, block),
                ]);
            }
            if !c.sent.is_empty() {
                head(ui, "Waiting for an answer".into());
                for p in &c.sent {
                    person(ui, p, "hasn't answered yet", LINE, acts, &[("", "Take back", Kind::Plain, |p| send("remove", p, "Request taken back.".into()))]);
                }
            }
            if !c.blocked.is_empty() {
                head(ui, "Blocked".into());
                for p in &c.blocked {
                    person(ui, p, "can't add you", BAD, acts, &[("", "Unblock", Kind::Plain, |p| send("unblock", p, format!("{} is unblocked.", p.name)))]);
                }
            }
            head(ui, "Privacy".into());
            ui.add(Label::new(RichText::new(SHARED).color(DIM)).wrap());
            ui.horizontal(|ui| {
                if button(ui, icon::REFRESH, "Get a new code", Kind::Plain).on_hover_text("Your old code stops working. Your friends stay.").clicked() {
                    acts.push(Act::Friends(Ask::Do { path: "newcode", body: serde_json::json!({}), said: "You have a new code. The old one stopped working.".into() }));
                }
                if button(ui, icon::DELETE, "Turn off friends", Kind::Danger).clicked() {
                    acts.push(Act::Ask(Dialog::Sure {
                        title: "Turn off friends?".into(),
                        text: "This deletes your name, code and friends list from the server. It can't be undone.",
                        yes: "Delete and turn off",
                        ask: Ask::Leave,
                    }));
                }
            });
            ui.add_space(20.0);
        });
    }

    fn friends_welcome(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        ui.add(Label::new("See when your friends are online and what they're playing, whichever store their games come from. You don't need an email or a password.").wrap());
        ui.add_space(8.0);
        if friends::server().is_empty() {
            return note(ui, icon::CLOCK, ACCENT, "Friends isn't switched on yet. It's coming in an update.");
        }
        ui.horizontal(|ui| {
            let resp = look::field(ui, icon::PERSON, "my-name", &mut self.my_name, "Pick a name friends will see", 300.0, 24);
            ui.add_space(8.0);
            let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            let ready = !self.my_name.trim().is_empty() && !self.friends_busy;
            let clicked = ui.add_enabled_ui(ready, |ui| button(ui, icon::FRIENDS, "Turn on friends", Kind::Primary).clicked()).inner;
            if ready && (enter || clicked) {
                acts.push(Act::Friends(Ask::Join(self.my_name.trim().into())));
            }
            if self.friends_busy {
                ui.add(Spinner::new().size(20.0).color(ACCENT));
            }
        });
        ui.add_space(8.0);
        note(ui, icon::SHIELD, GOOD, SHARED);
    }

    /// My name, my code, and the box for adding someone.
    fn friends_me(&mut self, ui: &mut Ui, c: &Circle, acts: &mut Vec<Act>) {
        Frame::new().fill(CARD).corner_radius(8.0).inner_margin(Margin::symmetric(16, 14)).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Your code").color(DIM));
                ui.label(RichText::new(code_text(&c.code)).font(title(24.0)).color(ACCENT));
                if button(ui, icon::COPY, "Copy", Kind::Plain).clicked() {
                    acts.push(Act::Copy(code_text(&c.code)));
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let (glyph, label) = if c.hidden { (icon::SHOW, "Appear online") } else { (icon::HIDE, "Appear offline") };
                    if ui.add_enabled_ui(!self.friends_busy, |ui| button(ui, glyph, label, Kind::Plain).clicked()).inner {
                        let said = if c.hidden { "Friends can see you again." } else { "Friends now see you as offline." };
                        acts.push(Act::Friends(Ask::Do { path: "hide", body: serde_json::json!({ "on": !c.hidden }), said: said.into() }));
                    }
                });
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let resp = look::field(ui, icon::PERSON, "my-name", &mut self.my_name, "Your name", 230.0, 24);
                ui.add_space(8.0);
                let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                let changed = !self.my_name.trim().is_empty() && self.my_name.trim() != c.name;
                if changed && (button(ui, icon::DONE, "Save name", Kind::Plain).clicked() || enter) && !self.friends_busy {
                    acts.push(Act::Friends(Ask::Do { path: "rename", body: serde_json::json!({ "name": self.my_name.trim() }), said: "Your name is changed.".into() }));
                }
            });
            ui.horizontal(|ui| {
                let resp = look::field(ui, icon::ADD, "friend-code", &mut self.their_code, "Friend's code", 230.0, 20);
                ui.add_space(8.0);
                let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                let ready = !self.their_code.trim().is_empty() && !self.friends_busy;
                let clicked = ui.add_enabled_ui(ready, |ui| button(ui, icon::ADD, "Add friend", Kind::Primary).clicked()).inner;
                if ready && (enter || clicked) {
                    let said = "Done. They show up as a friend once you've both said yes.";
                    acts.push(Act::Friends(Ask::Do { path: "add", body: serde_json::json!({ "code": self.their_code.trim() }), said: said.into() }));
                }
            });
        });
        if c.hidden {
            note(ui, icon::HIDE, ACCENT, "You appear offline. Friends can't see that you're here or what you're playing.");
        }
    }

    // ------------------------------------------------------------ games added by hand

    fn edit_dialog(&mut self, ctx: &Context, acts: &mut Vec<Act>) {
        if self.busy.is_some() {
            return;
        }
        let Some(Dialog::Edit(e)) = &mut self.dialog else { return };
        let frame = Frame::new().fill(SIDE).stroke(Stroke::new(1.0, LINE)).corner_radius(12.0).inner_margin(24.0);
        let shown = Modal::new(Id::unique("edit")).frame(frame).backdrop_color(Color32::from_black_alpha(170)).show(ctx, |ui| {
            ui.set_width(480.0);
            ui.label(RichText::new("Which game is this?").font(title(21.0)));
            ui.add(Label::new(RichText::new("Pick the right one to get its artwork, news, mods and graphics presets.").color(DIM)).wrap());
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let resp = look::field(ui, icon::EDIT, "game-name", &mut e.name, "Name of the game", 340.0, 80);
                let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                ui.add_space(8.0);
                if button(ui, icon::SEARCH, "Search", Kind::Plain).clicked() || enter {
                    acts.push(Act::FindMatch);
                }
            });
            ui.add_space(4.0);
            ScrollArea::vertical().max_height(230.0).auto_shrink([false, false]).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                let mut line = |ui: &mut Ui, label: &str, on: bool, act: Act| {
                    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width() - 8.0, 34.0), Sense::click());
                    ui.painter().rect_filled(rect, 6.0, if on || resp.hovered() { RAISED } else { CARD });
                    let y = rect.center().y;
                    if on {
                        ui.painter().text(pos2(rect.left() + 12.0, y), Align2::LEFT_CENTER, icon::DONE, icons(14.0), ACCENT);
                    }
                    let text = clipped(ui.painter(), label, if on { bold(14.0) } else { body(14.0) }, INK, rect.width() - 50.0, 1);
                    ui.painter().galley(pos2(rect.left() + 38.0, y - text.size().y / 2.0), text, INK);
                    focus_ring(ui, &resp, rect);
                    let name = label.to_string();
                    resp.widget_info(move || WidgetInfo::labeled(Role::Button, true, &name));
                    if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                        acts.push(act);
                    }
                };
                match &e.list {
                    None => {
                        ui.add_space(20.0);
                        ui.vertical_centered(|ui| ui.add(Spinner::new().size(24.0).color(ACCENT)));
                    }
                    Some(Err(why)) => note(ui, icon::WARNING, BAD, why),
                    Some(Ok(list)) => {
                        for m in list {
                            line(ui, &m.name, e.app.as_ref() == Some(&m.app), Act::Choose(Some(m.clone())));
                        }
                        line(ui, "None of these, just use the name above", e.app.is_none(), Act::Choose(None));
                    }
                }
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if button(ui, icon::PICTURE, "Use my own picture", Kind::Plain).clicked() {
                    acts.push(Act::PickCover);
                }
                if let Some(c) = &e.cover {
                    if button(ui, icon::DELETE, "", Kind::Plain).on_hover_text("Go back to the normal artwork").clicked() {
                        acts.push(Act::NoCover);
                    }
                    ui.add(Label::new(RichText::new(file_name(c)).color(DIM)).truncate());
                }
            });
            ui.horizontal(|ui| {
                if button(ui, icon::FOLDER, "Game folder", Kind::Plain).on_hover_text("Where mods for this game go").clicked() {
                    acts.push(Act::PickRoot);
                }
                let place = e.root.as_ref().map_or("Not known. Mods can't be installed until you pick it.".into(), |r| r.display().to_string());
                ui.add(Label::new(RichText::new(place).color(DIM)).truncate());
            });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if button(ui, icon::DONE, "Save", Kind::Primary).clicked() {
                    acts.push(Act::SaveEdit);
                }
                if button(ui, "", "Cancel", Kind::Plain).clicked() {
                    acts.push(Act::Close);
                }
            });
        });
        if shown.should_close() && acts.is_empty() {
            acts.push(Act::Close);
        }
    }

    // ------------------------------------------------------------ surprise

    fn surprise_dialog(&mut self, ctx: &Context, acts: &mut Vec<Act>) {
        let Some(Dialog::Surprise(id)) = &self.dialog else { return };
        let Some(g) = self.game(id).cloned() else {
            self.dialog = None;
            return;
        };
        let frame = Frame::new().fill(SIDE).stroke(Stroke::new(1.0, LINE)).corner_radius(12.0).inner_margin(24.0);
        let shown = Modal::new(Id::unique("surprise")).frame(frame).backdrop_color(Color32::from_black_alpha(170)).show(ctx, |ui| {
            ui.set_width(330.0);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new("How about this one?").font(title(21.0)));
                ui.add_space(8.0);
                let (rect, _) = ui.allocate_exact_size(vec2(200.0, 300.0), Sense::hover());
                self.paint_cover(ui, &g, rect, 8);
                ui.add_space(8.0);
                ui.add(Label::new(RichText::new(&g.name).font(bold(16.0))).truncate());
                ui.label(RichText::new(format!("{}  ·  {}", g.store, played_text(&g))).color(DIM).font(body(13.0)));
            });
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if button(ui, icon::PLAY, "Play", Kind::Primary).clicked() {
                    acts.push(Act::Play(g.id.clone()));
                }
                if button(ui, icon::DICE, "Pick another", Kind::Plain).clicked() {
                    acts.push(Act::Surprise);
                }
                if button(ui, "", "Close", Kind::Plain).clicked() {
                    acts.push(Act::Close);
                }
            });
        });
        if shown.should_close() && acts.is_empty() {
            acts.push(Act::Close);
        }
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
                    ui.add(Spinner::new().size(22.0).color(ACCENT));
                    ui.label(RichText::new(text).font(bold(15.0)));
                });
            });
            return;
        }
        let shown = match &self.dialog {
            None | Some(Dialog::Surprise(_) | Dialog::Edit(_)) => return,
            Some(Dialog::Sure { title: head, text, yes, ask }) => modal("sure").show(ctx, |ui| {
                ui.set_width(420.0);
                ui.label(RichText::new(head).font(title(21.0)));
                ui.add(Label::new(*text).wrap());
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if button(ui, "", yes, Kind::Danger).clicked() {
                        acts.push(Act::Friends(ask.clone()));
                    }
                    if button(ui, "", "Cancel", Kind::Plain).clicked() {
                        acts.push(Act::Close);
                    }
                });
            }),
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
                    line(ui, icon::SHIELD, ACCENT, format!("Replaces {}. Copies are kept so you can undo this.", plural(plan.replaces.len(), "existing file")));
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
        let area = Area::new(Id::unique("toast")).order(Order2::Foreground).anchor(Align2::CENTER_BOTTOM, vec2(115.0, -48.0));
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
        if ctx.input(|i| i.modifiers.command && (i.key_pressed(Key::F) || i.key_pressed(Key::K))) {
            let id = match self.view {
                View::Game(_) if ctx.input(|i| i.key_pressed(Key::F)) => "mods",
                _ => "find",
            };
            ctx.memory_mut(|m| m.request_focus(Id::unique(id)));
        }
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect());
        if let Some(file) = dropped.first().cloned() {
            match &self.view {
                View::Game(id) if dropped.len() == 1 => self.check_mod(ctx, id.clone(), file, None),
                View::Game(_) => self.say(ctx, "Drop one mod at a time.", DIM),
                _ => self.say(ctx, "Open a game first, then drop the mod on its page.", DIM),
            }
        }
    }
}

use eframe::egui::Order as Order2;

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.receive(&ctx);
        let mut acts = Vec::new();
        self.keys_and_drops(&ctx, &mut acts);

        // Keeps the readings moving, but only while someone can see them.
        if ctx.input(|i| i.viewport().focused.unwrap_or(true)) {
            ctx.request_repaint_after_secs(2.0);
        }
        let status = Frame::new().fill(SIDE).inner_margin(Margin::symmetric(14, 0));
        egui::Panel::bottom("status").exact_size(28.0).resizable(false).show_separator_line(true).frame(status).show(ui, |ui| self.status_bar(ui));
        let side = Frame::new().fill(SIDE).inner_margin(Margin::symmetric(12, 14));
        egui::Panel::left("side").exact_size(230.0).resizable(false).show_separator_line(true).frame(side).show(ui, |ui| self.sidebar(ui, &mut acts));
        let top = Frame::new().fill(SIDE).inner_margin(Margin::symmetric(16, 11));
        egui::Panel::top("top").exact_size(56.0).resizable(false).show_separator_line(true).frame(top).show(ui, |ui| self.top_bar(ui, &mut acts));
        let main = Frame::new().fill(BG).inner_margin(Margin { left: 24, right: 16, top: 16, bottom: 0 });
        CentralPanel::default().frame(main).show(ui, |ui| match self.view.clone() {
            View::Library => self.library(ui, &mut acts),
            View::Game(id) => self.game_page(ui, &id, &mut acts),
            View::Mods => self.mods_page(ui, &mut acts),
            View::Friends => self.friends_page(ui, &mut acts),
            View::System => self.system_page(ui, &mut acts),
            View::Settings => self.settings_page(ui, &mut acts),
            View::Web(game) => self.web_page(ui, game, &mut acts),
        });
        self.dialogs(&ctx, &mut acts);
        self.surprise_dialog(&ctx, &mut acts);
        self.edit_dialog(&ctx, &mut acts);
        self.toast(&ctx);
        self.place_web(&ctx, frame);
        for a in acts {
            self.act(&ctx, a);
        }
        #[cfg(feature = "shots")]
        self.run_script(&ctx);
    }
}

const SHARED: &str = "Only friends you've accepted see when GameDock is open and which game you're playing. Your name is also shown to people you send a request to, and to anyone who enters your code. Games you hide in your library are never shown. Nothing is sent while friends is off.";

type Act2 = fn(&Person) -> Act;

fn ask_for(path: &'static str, p: &Person, said: String) -> Ask {
    Ask::Do { path, body: serde_json::json!({ "id": p.id }), said }
}
fn send(path: &'static str, p: &Person, said: String) -> Act {
    Act::Friends(ask_for(path, p, said))
}
fn block(p: &Person) -> Act {
    Act::Ask(Dialog::Sure {
        title: format!("Block {}?", p.name),
        text: "They can't see you or send you requests, and they aren't told. You can unblock them later.",
        yes: "Block",
        ask: ask_for("block", p, format!("{} is blocked.", p.name)),
    })
}

fn clip_text(s: &str, max: usize) -> String {
    if s.chars().count() <= max { s.into() } else { s.chars().take(max - 1).collect::<String>().trim_end().to_string() + "…" }
}

/// A random game that hasn't been played for a week, or any other one when there is none.
fn surprise(games: &[&Game], before: &str, now: u64, seed: u64) -> Option<String> {
    let others: Vec<&&Game> = games.iter().filter(|g| g.id != before).collect();
    let rested: Vec<&&Game> = others.iter().filter(|g| g.last_played + 7 * 86_400 < now).copied().collect();
    let pool = if rested.is_empty() { others } else { rested };
    // The clock's last digits move in steps, so mix them before choosing.
    let mixed = (seed ^ (seed >> 29)).wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 32;
    match pool.len() {
        0 => games.first().map(|g| g.id.clone()),
        n => Some(pool[(mixed % n as u64) as usize].id.clone()),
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

    #[test]
    fn surprise_prefers_games_left_alone() {
        let game = |id: &str, last_played| Game { id: id.into(), last_played, ..Default::default() };
        let now = 100 * 86_400;
        let (a, b, c) = (game("today", now), game("old", now - 30 * 86_400), game("never", 0));
        let all = [&a, &b, &c];
        let picks: Vec<String> = (0..200).map(|s| surprise(&all, "", now, s * 100).unwrap()).collect();
        assert!(!picks.contains(&"today".to_string()));
        assert!(picks.iter().filter(|p| *p == "old").count() > 50 && picks.iter().filter(|p| *p == "never").count() > 50);
        assert!((0..50).all(|s| surprise(&all, "old", now, s * 100).unwrap() == "never"));
        assert_eq!(surprise(&[&a], "today", now, 1).as_deref(), Some("today"));
        assert_eq!(surprise(&[], "", now, 1), None);
    }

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
                        self.check_mod(ctx, id, arg.into(), None);
                    }
                    "yes" => match self.dialog.take() {
                        Some(Dialog::Install { game, plan }) => self.act(ctx, Act::Install(game, plan)),
                        Some(Dialog::Remove { id, .. }) => self.act(ctx, Act::Remove(id)),
                        Some(Dialog::Update) => self.act(ctx, Act::Update),
                        Some(Dialog::Sure { ask, .. }) => self.act(ctx, Act::Friends(ask)),
                        Some(Dialog::Surprise(id)) => self.act(ctx, Act::Play(id)),
                        Some(Dialog::Edit(e)) => {
                            self.dialog = Some(Dialog::Edit(e));
                            self.act(ctx, Act::SaveEdit);
                        }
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
                    "friends" => self.act(ctx, Act::Show(View::Friends)),
                    "system" => self.act(ctx, Act::Show(View::System)),
                    "tab" => self.tab = if arg == "news" { Tab::News } else { Tab::Graphics },
                    "preset" => {
                        let View::Game(id) = self.view.clone() else { return };
                        self.act(ctx, Act::Preset(id, match arg.as_str() { "fps" => Some(Preset::Fps), "looks" => Some(Preset::Looks), _ => None }));
                    }
                    "settings" => self.act(ctx, Act::Show(View::Settings)),
                    "join" => self.act(ctx, Act::Friends(Ask::Join(arg))),
                    "add" => {
                        self.their_code = arg.clone();
                        self.act(ctx, Act::Friends(Ask::Do { path: "add", body: serde_json::json!({ "code": arg }), said: "Sent.".into() }));
                    }
                    "accept" => {
                        let p = self.circle.as_ref().unwrap().requests[0].clone();
                        self.act(ctx, send("accept", &p, format!("You and {} are friends.", p.name)));
                    }
                    "block" => {
                        let p = self.circle.as_ref().unwrap().friends[0].clone();
                        self.act(ctx, block(&p));
                    }
                    "web" => self.act(ctx, Act::Link(arg)),
                    "js" => self.web.as_ref().unwrap().run(&arg),
                    "quick" => {
                        let View::Game(id) = self.view.clone() else { return };
                        self.act(ctx, Act::Quick(id, arg));
                    }
                    "surprise" => self.act(ctx, Act::Surprise),
                    "wait" => {}
                    "addgame" => {
                        let _ = self.send.send(Msg::PickedGame(Some(arg.into())));
                    }
                    "open" => {
                        let id = self.games.iter().find(|g| g.id.starts_with("manual:") && g.name == arg).unwrap().id.clone();
                        self.act(ctx, Act::Show(View::Game(id)));
                    }
                    "droptop" => {
                        let View::Game(id) = self.view.clone() else { return };
                        self.check_mod(ctx, id, arg.into(), None);
                    }
                    "edit" => {
                        let View::Game(id) = self.view.clone() else { return };
                        self.act(ctx, Act::EditGame(id));
                    }
                    "choose" => {
                        let m = match &self.dialog {
                            Some(Dialog::Edit(e)) => e.list.as_ref().unwrap().as_ref().unwrap()[arg.parse::<usize>().unwrap()].clone(),
                            _ => return,
                        };
                        self.act(ctx, Act::Choose(Some(m)));
                    }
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
