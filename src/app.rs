//! The window: library, game pages and mods.

use crate::account::Shared;
use crate::catalog::{self, Origin, Page, Profile, Search, Sort};
use crate::core::*;
use crate::fps::{self, Quality, Screen};
use crate::free::{self, Free, Get};
use crate::freely::Grab;
use crate::graphics::{self, Preset};
use crate::identify::{self, Found, Match};
use crate::news::{self, Feeds, News};
use crate::friends::{self, Ask, Circle, Person, Report, code_text};
use crate::installer::{self, Plan, Scan, Staging};
use crate::look::{self, *};
use crate::pad::{self, Pad};
use crate::pictures::{Pictures, Source};
use crate::plugins::{self, Item, Plugin};
use crate::progress::Progress;
use crate::gallery::Shot;
use crate::scanner::{self, file_name};
use crate::setup;
use crate::shop::Item as ShopItem;
use crate::studio::Studio;
use crate::system::{self, Load, Pc};
use crate::switches::Switches;
use crate::updater::{self, Update};
use crate::updates::Newer;
use crate::web::{self, Web};
use eframe::egui::{self, *};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

#[path = "extras.rs"]
mod extras;
#[path = "fans.rs"]
mod fans;
#[path = "lobby.rs"]
mod lobby;
#[path = "more.rs"]
mod more;
#[path = "tv.rs"]
mod tv;
#[cfg(feature = "dev")]
#[path = "release.rs"]
mod release;
#[cfg(feature = "dev")]
#[path = "stock.rs"]
mod stock;

#[derive(Clone, PartialEq)]
enum View {
    Library,
    Game(String),
    Mods,
    Friends,
    /// Friends getting together before a game.
    Lobby,
    /// Full screen, for a controller.
    Tv,
    System,
    Settings,
    Plugins,
    Plugin(String),
    Notes,
    Free,
    Review,
    /// Games people make themselves.
    Maker,
    Shots,
    /// Which games to uninstall when a drive is full.
    Space,
    /// Games from OneLobby's maker.
    Shop,
    /// Fan-made clients for older shooters.
    Clients,
    #[cfg(feature = "dev")]
    Stock,
    #[cfg(feature = "dev")]
    Switches,
    #[cfg(feature = "dev")]
    People,
    /// A mod site, opened from this game's page if there is one.
    Web(Option<String>),
}

#[derive(Clone, PartialEq)]
enum Filter {
    All,
    Favorites,
    Hidden,
    /// Has mods installed by OneLobby.
    Modded,
    Unplayed,
    Store(String),
    /// One of the person's own collections, by name.
    Group(String),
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
    Saves,
    Shots,
    Trophies,
}

/// The mod browser of the game page that is open.
struct Browser {
    profile: Profile,
    /// Showing the mods that need no login.
    open: bool,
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
    AddPlugin(PathBuf, Box<Plugin>),
    DropPlugin(String, String),
    Restore { game: String, file: PathBuf, text: String },
    DropSave { game: String, file: PathBuf, text: String },
    Account,
    DropAccount,
    /// Says that people can be found by name, and lets them choose.
    Findable,
    /// Which collections a game is in, and the name typed for a new one.
    Groups { game: String, name: String },
    /// Makes a collection, or changes the one called `old`.
    Group { old: Option<String>, name: String, games: Vec<String>, sure: bool },
    /// A screenshot. `game` is set when it was opened from that game's page.
    Shot { file: PathBuf, game: Option<String> },
    /// Takes a game from OneLobby's store off this PC.
    DropItem { id: String, name: String },
    /// Asks before a fan-made client is downloaded.
    Client(&'static str),
    /// Everything that can be done with one that is set up.
    ManageClient(&'static str),
    DropClient(&'static str),
    /// A client someone just downloaded.
    Arrived(&'static str, PathBuf),
    /// Picks the lobby's game. Holds what is typed in the search box.
    PartyGame(String),
    /// Shown once after an update.
    WhatsNew,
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
    Party(crate::party::Report),
    Tray(crate::tray::Event),
    Wall(String, Option<Vec<crate::trophies::Trophy>>),
    Web(web::Event),
    News(String, News),
    Sites(String, Vec<(String, String)>),
    Free(free::List),
    Inspected { path: PathBuf, fresh: bool, found: Found },
    Matches(u64, Result<Vec<Match>, String>),
    PickedCover(Option<PathBuf>),
    PickedRoot(Option<PathBuf>),
    Played(String),
    PickedPlugin(Option<PathBuf>),
    /// How dark the new background photo should be. None when nothing was picked.
    Photo(Option<Result<u8, String>>),
    Plugins(plugins::Report),
    Graphics(Result<String, String>),
    Saves(Result<String, String>),
    PickedSaves(String, Option<PathBuf>),
    Newer(HashMap<String, Newer>),
    Switches(Option<Switches>),
    Entered(Result<crate::account::Entry, String>),
    /// A code for another PC or for recovery, and how many seconds it lasts.
    Code(Result<(String, Option<f64>), String>),
    OthersOut(Result<(), String>),
    Synced { key: String, mine: Shared, result: Result<(Shared, bool), friends::Trouble> },
    AccountGone(Result<(), String>),
    /// The year in review as a picture.
    Shot(ColorImage),
    Shots(Vec<Shot>),
    PickedShots(Option<PathBuf>),
    CopiedShot(Option<ColorImage>),
    Shop(Result<Vec<ShopItem>, String>),
    GotItem(Box<ShopItem>, Result<ManualGame, String>),
    Clients(crate::clients::Status),
    ClientReady(&'static str, Result<crate::clients::Done, String>),
    ClientsUpdated(Vec<(&'static str, Result<crate::clients::Done, String>)>),
    Hunted(crate::hunt::Places),
    PickedClient(&'static str, Option<PathBuf>),
    Arrived(&'static str, PathBuf),
    Taken(&'static str, Result<crate::hunt::Taken, String>),
    ClientOpened(&'static str, Result<(), String>),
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
    /// One thing to do in the lobby, by its name on the server.
    Party(&'static str, serde_json::Value),
    PartyPlay,
    Alerts(u8),
    Stay(bool),
    WithWindows(bool),
    Discord(bool),
    /// Start my copy of the game a friend hosts, with their code.
    Join(u64),
    Ask(Dialog),
    Copy(String),
    Surprise,
    WebBack,
    WebReload,
    InSteam(String),
    Run(PathBuf, &'static str),
    ForgetSites,
    SetUp,
    DesktopLink,
    LoadNews(String),
    EditGame(String),
    FindMatch,
    Choose(Option<Match>),
    PickCover,
    NoCover,
    PickRoot,
    SaveEdit,
    PickPlugin,
    AddPlugin(PathBuf),
    DropPlugin(String),
    Toggle(String),
    PluginClick(String, String),
    PluginHelp,
    PickPhoto,
    NoPhoto,
    PhotoDark(u8),
    ShowAds(bool),
    /// Opens the page a site wanted in a new window, or forgets it.
    Outside(bool),
    /// Opens what someone typed: a web address, or words to search for.
    Go(String),
    /// Whether others may find this person by name.
    Findable(bool),
    LoadFree,
    #[cfg(feature = "dev")]
    Release,
    GetFree(Get),
    Preset(String, Option<Preset>),
    BackUp(String),
    Restore(String, PathBuf),
    PickSaves(String),
    /// Forgets the save folder someone picked.
    OwnSaves(String),
    DropSave(String, PathBuf),
    SaveBackups(bool),
    ModOn(String, bool),
    GetNewer(String),
    /// Gets a mod without its website and installs it.
    Grab(String, catalog::Mod),
    /// Mods without a login, or the big site that needs one.
    Open(bool),
    /// Joins an OneLobby account with a code, or makes one without.
    Enter(Option<String>),
    NewCode(&'static str),
    SignOut,
    SignOutOthers,
    DropAccount,
    Intro(bool),
    /// Puts a game in a collection, or takes it out.
    InGroup(String, String),
    KeepGroup { old: Option<String>, name: String, games: Vec<String>, stay: bool },
    DropGroup(String),
    Uninstall(String),
    FindShots,
    PickShots,
    DropShots(PathBuf),
    CopyShot(PathBuf),
    ShotAsPhoto(PathBuf),
    ShowFile(PathBuf),
    LoadShop,
    GetItem(Box<ShopItem>),
    Buy(String, String),
    DropItem(String),
    LoadClients,
    SetUpClient(&'static str),
    PlayClient(&'static str),
    UpdateClients(Vec<&'static str>),
    RemoveClient(&'static str),
    /// Shows where a client's program is.
    ClientFolder(&'static str),
    /// Looks through this PC for clients that are on it already.
    Hunt,
    /// Lets someone point to a client.
    PickClient(&'static str),
    ForgetPick(&'static str),
    /// Opens the makers' page and waits for the download.
    Await(&'static str),
    TakeClient(&'static str, PathBuf),
    ClientSite(&'static str),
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
    /// When OneLobby last looked for a newer version by itself.
    looked: f64,
    /// Held while open. Let go before starting the new version, which needs it.
    lock: Option<std::fs::File>,
    ask: Sender<Ask>,
    party: Sender<crate::party::Ask>,
    room: lobby::Room,
    tray: crate::tray::Tray,
    /// The window is in front. Other threads ask the server more often then.
    near: Arc<std::sync::atomic::AtomicBool>,
    /// The window is closed and OneLobby waits by the clock.
    away: bool,
    /// The key the lobby's thread has.
    party_key: Option<String>,
    off_screen: bool,
    quit: bool,
    with_windows: bool,
    tv: tv::Tv,
    wall: tv::Wall,
    discord: Arc<Mutex<crate::discord::Told>>,
    circle: Option<Circle>,
    /// Why the friends list may be out of date.
    trouble: Option<String>,
    friends_lost: bool,
    friends_busy: bool,
    my_name: String,
    their_code: String,
    /// What is typed in the box for finding people, and who was found. None while looking.
    their_name: String,
    found: Option<Result<Vec<Person>, String>>,
    finding: bool,
    /// Games here that can be started with a friend's code.
    joinable: Vec<crate::registered::Entry>,
    /// Runs from the folder the installer uses.
    installed: bool,
    /// What someone picked for the FPS estimate. None until the screen's own size is known.
    screen: Option<Screen>,
    quality: Quality,
    upscale: bool,
    plugins: Vec<Plugin>,
    plug: Sender<plugins::Ask>,
    /// What each plugin's page shows, and when it was last asked for.
    pages: HashMap<String, Result<Vec<Item>, String>>,
    asked_page: f64,
    /// Games added by hand, for the play time clock.
    timed: Arc<Mutex<Vec<friends::Playable>>>,
    /// Minutes that arrived while an install was busy with the saved state.
    minutes: Vec<String>,
    web: Option<Web>,
    web_url: String,
    /// The page a site wanted in a new window: its name and address.
    outside: Option<(String, String)>,
    /// What is typed in the address box.
    address: String,
    /// News per game with the time it arrived. None while it is on its way.
    news: HashMap<String, Option<(u64, News)>>,
    /// Extra mod sites found for a game. Asked once each time OneLobby runs.
    sites: HashMap<String, Vec<(String, String)>>,
    /// Free games with the time they were looked up, and whether they are being looked up.
    free: Option<(u64, free::List)>,
    free_busy: bool,
    /// Where a site was opened from, when that wasn't a game's page.
    web_from: View,
    feeds: Arc<Feeds>,
    pc: Pc,
    load: Arc<Mutex<Load>>,
    utilities: Vec<(&'static str, PathBuf, &'static str)>,
    web_room: Option<Rect>,
    /// What the open site is downloading, by address.
    downloading: Vec<(String, Progress)>,
    #[cfg(feature = "dev")]
    desk: release::Desk,
    #[cfg(feature = "dev")]
    board: release::Board,
    #[cfg(feature = "dev")]
    crowd: release::Crowd,
    /// The download that belongs to `busy`.
    progress: Option<Progress>,
    shelf: Option<extras::Shelf>,
    /// Newer versions of installed mods, by mod id, and when to look next.
    newer: HashMap<String, Newer>,
    newer_at: f64,
    switches: Switches,
    switches_at: f64,
    pad: Pad,
    pad_used: bool,
    /// Where a controller starts on this page: the Launch button.
    pad_home: Option<Id>,
    pad_moves: Vec<pad::Press>,
    /// Frames since the review was asked for as a picture, and its size.
    snap: Option<(u32, Vec2)>,
    snap_from: Pos2,
    studio: Studio,
    more: more::Kept,
    fans: fans::Fans,
    #[cfg(feature = "dev")]
    stock: stock::Stock,
    typed_code: String,
    /// The code on screen, and until when it works. A recovery code doesn't run out.
    shown_code: Option<(String, Option<f64>)>,
    syncing: bool,
    sync_at: f64,
    /// When the startup animation began, and how many frames were drawn before that.
    intro: Option<(f64, u8)>,
    /// Finished downloads waiting for their turn.
    caught: std::collections::VecDeque<(String, PathBuf, Origin)>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, data: PathBuf, state: State, warning: Option<String>, lock: std::fs::File, quiet: bool) -> App {
        look::setup(&cc.egui_ctx);
        let (send, inbox) = channel();
        let (tell, wake) = (send.clone(), cc.egui_ctx.clone());
        let near: Arc<std::sync::atomic::AtomicBool> = Default::default();
        let ask = friends::start(state.friends_key.clone(), near.clone(), move |r| {
            let _ = tell.send(Msg::Friends(r));
            wake.request_repaint();
        });
        let (tell, wake) = (send.clone(), cc.egui_ctx.clone());
        let plug = plugins::start(data.clone(), move |r| {
            let _ = tell.send(Msg::Plugins(r));
            wake.request_repaint();
        });
        let (tell, wake) = (send.clone(), cc.egui_ctx.clone());
        let party = crate::party::start(state.friends_key.clone(), near.clone(), move |r| {
            let _ = tell.send(Msg::Party(r));
            wake.request_repaint();
        });
        let (tell, wake) = (send.clone(), cc.egui_ctx.clone());
        let tray = crate::tray::start(&data, move |e| {
            let _ = tell.send(Msg::Tray(e));
            wake.request_repaint();
        });
        let mut app = App {
            party,
            tray,
            near,
            room: Default::default(),
            away: false,
            party_key: state.friends_key.clone(),
            off_screen: quiet,
            quit: false,
            with_windows: crate::tray::starts_with_windows(),
            tv: Default::default(),
            wall: Default::default(),
            discord: crate::discord::start(),
            pictures: Pictures::new(&cc.egui_ctx, &data),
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
            looked: 0.0,
            lock: Some(lock),
            data: data.clone(),
            ask,
            circle: None,
            trouble: None,
            friends_lost: false,
            friends_busy: false,
            my_name: String::new(),
            their_code: String::new(),
            their_name: String::new(),
            found: None,
            finding: false,
            joinable: vec![],
            installed: setup::is_installed(),
            screen: None,
            quality: Quality::High,
            upscale: false,
            plugins: plugins::list(&data),
            plug,
            pages: HashMap::new(),
            asked_page: 0.0,
            timed: Default::default(),
            minutes: vec![],
            web: None,
            web_url: String::new(),
            outside: None,
            address: String::new(),
            news: HashMap::new(),
            sites: HashMap::new(),
            free: None,
            free_busy: false,
            web_from: View::Mods,
            feeds: Default::default(),
            pc: Pc::read(),
            load: system::watch(),
            utilities: system::utilities(),
            web_room: None,
            downloading: Vec::new(),
            #[cfg(feature = "dev")]
            desk: Default::default(),
            #[cfg(feature = "dev")]
            board: Default::default(),
            #[cfg(feature = "dev")]
            crowd: Default::default(),
            progress: None,
            shelf: None,
            newer: HashMap::new(),
            newer_at: 4.0,
            switches: Switches::last_known(&data),
            switches_at: 0.0,
            pad: {
                let wake = cc.egui_ctx.clone();
                pad::start(move || wake.request_repaint())
            },
            pad_used: false,
            pad_home: None,
            pad_moves: vec![],
            snap: None,
            snap_from: Pos2::ZERO,
            studio: Studio::default(),
            more: Default::default(),
            fans: Default::default(),
            #[cfg(feature = "dev")]
            stock: Default::default(),
            typed_code: String::new(),
            shown_code: None,
            syncing: false,
            sync_at: 1.0,
            intro: None,
            caught: Default::default(),
        };
        if updater::just_updated() && app.toast.is_none() {
            app.say(&cc.egui_ctx, format!("OneLobby is now version {}.", updater::current()), GOOD);
        }
        let (tell, wake) = (app.send.clone(), cc.egui_ctx.clone());
        friends::clock(app.timed.clone(), move |id| {
            let _ = tell.send(Msg::Played(id));
            wake.request_repaint();
        });
        app.use_plugins(&cc.egui_ctx);
        app.share_status();
        if !quiet && !app.saved.no_intro && !cfg!(feature = "shots") && extras::animations_wanted() {
            app.intro = Some((-1.0, 0));
        }
        let version = env!("CARGO_PKG_VERSION");
        if app.saved.seen_version != version {
            // Someone new has nothing to catch up on.
            if app.data.join("state.json").is_file() && app.toast.as_ref().is_none_or(|t| t.1 != BAD) {
                app.dialog = Some(Dialog::WhatsNew);
            }
            app.change(&cc.egui_ctx, |s| s.seen_version = version.into());
        }
        // Games added before OneLobby could recognise them, or while offline.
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
        let (net, data) = (self.net.clone(), self.data.clone());
        self.background(ctx, move || Msg::Checked { asked, result: updater::check(&net, &data) });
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

    /// My own copy of the game a friend hosts, and what to start it with to join them.
    fn join_with(&self, p: &Person) -> Option<(&Game, &Path, String)> {
        let (g, e) = join_target(&self.games, &self.joinable, p)?;
        Some((g, e.exe.as_path(), crate::registered::join_args(&e.join, &p.join)?))
    }

    fn search(&mut self, ctx: &Context, more: bool) {
        let View::Game(id) = &self.view else { return };
        let Some(g) = self.game(id).cloned() else { return };
        self.ticket += 1;
        let ticket = self.ticket;
        let Some(b) = &mut self.browser else { return };
        let Some(how) = (if b.open { Some(Search::Free) } else { b.profile.search }) else { return };
        let asked = (id.clone(), b.words.trim().to_lowercase(), b.sort as u8 + if b.open { 10 } else { 0 });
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
            Msg::Found { ticket, asked, more, result: catalog::search(&net, how, &g, &words, sort, offset) }
        });
    }

    /// `site` is set when OneLobby downloaded the file itself. It then also deletes it afterwards.
    fn check_mod(&mut self, ctx: &Context, game: String, file: PathBuf, site: Option<Origin>) {
        let ours = site.is_some();
        let download = file.parent().filter(|_| ours).map(|d| Staging(d.to_path_buf()));
        if let Some(why) = self.off("mods") {
            return self.say(ctx, why, BAD);
        }
        let Some(target) = self.game(&game).and_then(|g| catalog::profile(g).target) else {
            return self.say(ctx, "Mods can't be installed for this game from here.", BAD);
        };
        self.busy = Some(format!("Checking {} for viruses", file_name(&file)));
        let data = self.data.clone();
        self.background(ctx, move || {
            let result = installer::prepare(&data, &file, &target, site).map(|p| Plan { _download: download, ..p });
            Msg::Planned { game, quick: ours, result }
        });
    }

    /// Fetches a Minecraft mod and everything it needs, then installs them all.
    /// `old` is the installed mod this is a newer version of.
    fn quick(&mut self, ctx: &Context, game: String, slug: String, old: Option<String>) {
        let Some(g) = self.game(&game) else { return };
        let (Some(target), Some(home)) = (catalog::profile(g).target, g.dir.clone()) else { return };
        let Some(loader) = catalog::minecraft_loader(&home) else {
            return self.say(ctx, "Install a mod loader such as Fabric first, and start Minecraft with it once. Then OneLobby knows which version you need.", BAD);
        };
        let have: Vec<String> = self.saved.mods.iter().filter(|m| m.game_id == game && !m.project.is_empty() && Some(&m.id) != old.as_ref()).map(|m| m.project.clone()).collect();
        let (keep, folder) = (self.keep_saves(&game), self.mod_folder(&game));
        let label = self.saved.mods.iter().find(|m| Some(&m.id) == old.as_ref()).map_or(slug.clone(), |m| m.name.clone());
        self.busy = Some(if old.is_some() { format!("Updating {label}") } else { format!("Getting {label} for Minecraft {}", loader.version) });
        let progress = Progress::new(&slug);
        self.progress = Some(progress.clone());
        let (data, state, net) = (self.data.clone(), self.state.clone(), catalog::agent_with(std::time::Duration::from_secs(300)));
        self.background(ctx, move || {
            let work = || -> Result<String, String> {
                let mut plans = Vec::new();
                // Check every file before the first one is installed.
                let list = catalog::modrinth_files(&net, &slug, &loader, &have)?;
                if let (Some(old), Some(new)) = (&old, list.first()) {
                    // Mods from the website don't know their project yet, and that is how the old one is found.
                    let mut s = state.lock().unwrap_or_else(|e| e.into_inner());
                    if let Some(m) = s.mods.iter_mut().find(|m| m.id == *old) {
                        m.project = new.project.clone();
                    }
                }
                for d in list {
                    let dir = web::downloads(&data).join(installer::unique());
                    let download = Some(Staging(dir.clone()));
                    progress.restart(&d.name);
                    let file = catalog::fetch(&net, &d, &dir, &progress)?;
                    let plan = installer::prepare(&data, &file, &target, Some(Origin::Trusted("Modrinth")))?;
                    if let Scan::Skipped(why) = &plan.scan {
                        return Err(format!("{} wasn't checked for viruses, so I didn't install it. {why}.", d.name));
                    }
                    if !plan.replaces.is_empty() && !(plans.is_empty() && old.is_some()) {
                        if plans.is_empty() {
                            return Err(format!("{} is already in your mods folder.", d.name));
                        }
                        continue;
                    }
                    plans.push(Plan { project: d.project, _download: download, ..plan });
                }
                // What the mod needs goes in first, so a failure never leaves it without.
                keep()?;
                for plan in plans.iter().rev() {
                    installer::install_newer(&data, &state, &game, plan, folder.as_deref())?;
                }
                let name = &plans[0].name;
                Ok(match plans.len() - 1 {
                    0 if old.is_some() => format!("{name} is up to date now."),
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
            Report::Found(people) => {
                (self.found, self.finding) = (Some(people), false);
                return;
            }
            Report::Joined { key, circle } => {
                self.change(ctx, |s| s.friends_key = Some(key));
                self.share_status();
                // Someone who said no before stays hidden. The page they turned it on from says the rest.
                if self.saved.find != Some(false) && !circle.find {
                    self.change(ctx, |s| s.find = Some(true));
                    let _ = self.ask.send(findable(true, ""));
                }
                self.my_name = circle.name.clone();
                self.circle = Some(circle);
                self.trouble = None;
                self.say(ctx, "Friends is on. Send your code to a friend.", GOOD);
            }
            Report::Fresh { circle, said } => {
                // Chosen on another PC with the same account.
                if circle.find && self.saved.find.is_none() {
                    self.change(ctx, |s| s.find = Some(true));
                }
                self.friend_alerts(ctx, &circle);
                if self.circle.as_ref().is_none_or(|c| c.name != circle.name) {
                    self.my_name = circle.name.clone();
                }
                // Only looked up when a friend hosts something.
                self.joinable = if circle.friends.iter().any(|p| !p.join.is_empty()) { scanner::registered().into_iter().filter(|e| !e.join.is_empty()).collect() } else { vec![] };
                self.circle = Some(circle);
                self.trouble = None;
                if let Some(text) = said.filter(|t| !t.is_empty()) {
                    self.their_code.clear();
                    self.say(ctx, text, GOOD);
                }
            }
            Report::Left => {
                self.change(ctx, |s| s.friends_key = None);
                self.circle = None;
                self.share_status();
                self.say(ctx, "Friends is off and your friends data is deleted.", GOOD);
            }
            // With an account, the next sync sorts it out.
            Report::Unknown if self.saved.account.is_some() => self.sync_at = 0.0,
            Report::Unknown => self.friends_lost = true,
            Report::Off => {
                self.change(ctx, |s| s.friends_key = None);
                self.circle = None;
                self.share_status();
            }
            Report::Failed { text, asked: true } => self.say(ctx, text, BAD),
            Report::Failed { text, asked: false } => self.trouble = Some(text),
        }
    }

    fn web_news(&mut self, ctx: &Context, event: web::Event) {
        match event {
            web::Event::Moved(url) => {
                // The page also reports itself again after a refused link.
                if url != self.web_url {
                    self.outside = None;
                }
                if catalog::host_of(&url).is_some() {
                    self.web_url = url;
                }
            }
            web::Event::Open(url) => {
                if let Some(w) = &self.web {
                    w.go(&url);
                }
            }
            web::Event::Blocked(what, _) if what == "nxm" => {
                self.say(ctx, "That button is for other mod managers. Press Manual download instead.", accent_color());
            }
            web::Event::Blocked(what, Some(url)) => self.outside = Some((what, url)),
            web::Event::Blocked(what, None) => self.say(ctx, format!("OneLobby doesn't open {what} links."), dim_color()),
            web::Event::Refused(what) => self.say(ctx, format!("OneLobby stopped a download from {what}, because it isn't sent securely."), BAD),
            web::Event::Started { url, progress } => self.downloading.push((url, progress)),
            web::Event::Fetch { url, name, from } => {
                let progress = Progress::new(&name);
                self.downloading.push((url.clone(), progress.clone()));
                let data = self.data.clone();
                self.background(ctx, move || match web::fetch(&data, &url, &name, from, &progress) {
                    Ok((file, from)) => Msg::Web(web::Event::Finished { url, file, from }),
                    Err(_) => Msg::Web(web::Event::Failed(url)),
                });
            }
            web::Event::Failed(url) => {
                self.downloaded(&url);
                self.say(ctx, "The download didn't finish. Try again.", BAD);
            }
            web::Event::Finished { url, file, from } => {
                self.downloaded(&url);
                match &self.view {
                    View::Web(Some(game)) => self.caught.push_back((game.clone(), file, from)),
                    // They left the site before the download finished, so they don't want it any more.
                    v => {
                        let asked = *v == View::Web(None);
                        drop(file.parent().map(|d| Staging(d.to_path_buf())));
                        if asked {
                            self.say(ctx, "Open this site from a game's page, so OneLobby knows which game the mod is for.", BAD);
                        }
                    }
                }
            }
        }
    }

    /// Takes a download that ended off the list.
    fn downloaded(&mut self, url: &str) {
        if let Some(i) = self.downloading.iter().position(|d| d.0 == url) {
            self.downloading.remove(i);
        }
    }

    fn receive(&mut self, ctx: &Context) {
        if self.busy.is_none() {
            self.progress = None;
        }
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
                    let year = today().0;
                    let mut next = self.saved.clone();
                    if extras::count_minutes(&mut next, &games, year, now()) {
                        self.change(ctx, |s| (s.totals, s.diary, s.counting_since) = (next.totals, next.diary, next.counting_since));
                    }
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
                        Ok(()) => {
                            self.quit = true;
                            ctx.send_viewport_cmd(ViewportCommand::Close);
                        }
                        Err(_) => self.say(ctx, "OneLobby is updated. Close it and open it again to use the new version.", GOOD),
                    }
                }
                Msg::Updated(Err(e)) => {
                    self.busy = None;
                    self.say(ctx, e, BAD);
                }
                Msg::Friends(r) => self.friends_news(ctx, r),
                Msg::Party(r) => self.party_news(ctx, r),
                Msg::Tray(e) => self.tray_news(ctx, e),
                Msg::Wall(id, list) if id == self.wall.game => self.wall.list = Some(list),
                Msg::Wall(..) => {}
                Msg::Web(e) => self.web_news(ctx, e),
                Msg::Free(list) => {
                    self.free_busy = false;
                    self.free = Some((now(), list));
                }
                Msg::Sites(id, list) => {
                    if self.view == View::Game(id.clone()) {
                        if let Some(b) = &mut self.browser {
                            b.profile.links.extend(list.iter().cloned());
                        }
                    }
                    self.sites.insert(id, list);
                }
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
                Msg::Plugins(r) => self.plugin_news(ctx, r),
                Msg::Photo(result) => {
                    self.picking = false;
                    match result {
                        Some(Ok(dark)) => {
                            self.pictures.forget("photo");
                            self.change(ctx, |s| s.photo_dark = Some(dark));
                            self.say(ctx, "That's your new background.", GOOD);
                        }
                        Some(Err(e)) => self.say(ctx, e, BAD),
                        None => {}
                    }
                }
                Msg::PickedPlugin(file) => {
                    self.picking = false;
                    if let Some(f) = file {
                        match plugins::open_zip(&f) {
                            Ok(p) => self.dialog = Some(Dialog::AddPlugin(f, Box::new(p))),
                            Err(e) => self.say(ctx, e, BAD),
                        }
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
                    (self.free_busy, self.more.shots_busy, self.more.shop_busy) = (false, false, false);
                    self.progress = None;
                    self.say(ctx, "Something went wrong inside OneLobby. Please try that again.", BAD);
                }
                Msg::PickedGame(None) | Msg::PickedMod(_, None) => self.picking = false,
                Msg::PickedGame(Some(path)) => {
                    self.picking = false;
                    let name = clean_name(&path.file_stem().unwrap_or_default().to_string_lossy());
                    if self.saved.manual.iter().any(|m| m.path == path) {
                        self.say(ctx, format!("{name} is already in your library."), dim_color());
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
                        // The same page with another version is an update, and takes the old one's place.
                        Ok(plan) if self.saved.mods.iter().any(|m| m.game_id == game && m.name == plan.name && (plan.known.page.is_empty() || m.page != plan.known.page || m.version == plan.known.version)) => {
                            self.say(ctx, format!("{} is already installed. To install it again, remove it first.", plan.name), BAD);
                        }
                        Ok(plan) if quick && plan.is_plain() => self.act(ctx, Act::Install(game, Arc::new(plan))),
                        Ok(plan) => self.dialog = Some(Dialog::Install { game, plan: Arc::new(plan) }),
                        Err(e) => self.say(ctx, e, BAD),
                    }
                }
                Msg::Saves(result) => {
                    self.busy = None;
                    if let View::Game(id) = self.view.clone() {
                        self.open_shelf(&id);
                    }
                    match result {
                        Ok(text) => self.say(ctx, text, GOOD),
                        Err(e) => self.say(ctx, e, BAD),
                    }
                }
                Msg::PickedSaves(id, dir) => self.picked_saves(ctx, id, dir),
                Msg::Newer(found) => {
                    let fresh = found.keys().filter(|k| !self.newer.contains_key(*k)).count();
                    self.newer = found;
                    if fresh > 0 && self.toast.is_none() {
                        let text = if fresh == 1 { "A mod you installed has a newer version.".to_string() } else { format!("{fresh} mods you installed have newer versions.") };
                        self.say(ctx, format!("{text} Look on the Mods page."), GOOD);
                    }
                }
                Msg::Switches(list) => {
                    if let Some(s) = list.filter(|s| *s != self.switches) {
                        self.switches = s;
                        self.use_plugins(ctx);
                    }
                }
                Msg::Entered(result) => self.entered(ctx, result),
                Msg::Code(result) => self.code_news(ctx, result),
                Msg::OthersOut(result) => {
                    self.busy = None;
                    match result {
                        Ok(()) => self.say(ctx, "Your other PCs are signed out.", GOOD),
                        Err(e) => self.say(ctx, e, BAD),
                    }
                }
                Msg::Synced { key, mine, result } => self.synced(ctx, key, mine, result),
                Msg::AccountGone(result) => {
                    self.busy = None;
                    match result {
                        Ok(()) => {
                            self.signed_out(ctx);
                            self.say(ctx, "Your account is deleted. What's on this PC stays.", GOOD);
                        }
                        Err(e) => self.say(ctx, e, BAD),
                    }
                }
                Msg::Shot(image) => {
                    ctx.copy_image(image);
                    self.say(ctx, "Copied. Paste it wherever you want to share it.", GOOD);
                }
                Msg::Shots(list) => (self.more.shots, self.more.shots_busy) = (Some(list), false),
                Msg::PickedShots(dir) => {
                    self.picking = false;
                    if let Some(d) = dir.filter(|d| !self.saved.shot_dirs.contains(d)) {
                        self.change(ctx, |s| s.shot_dirs.push(d));
                        self.more.shots = None;
                    }
                }
                Msg::CopiedShot(Some(image)) => {
                    ctx.copy_image(image);
                    self.say(ctx, "Copied. Paste it wherever you want to share it.", GOOD);
                }
                Msg::CopiedShot(None) => self.say(ctx, "That picture can't be read.", BAD),
                Msg::Shop(result) => (self.more.shop, self.more.shop_busy) = (Some((now(), result)), false),
                Msg::GotItem(item, result) => self.got_item(ctx, *item, result),
                Msg::Clients(status) => (self.fans.status, self.fans.busy) = (Some((now(), status)), false),
                Msg::ClientReady(id, result) => self.client_ready(ctx, id, result),
                Msg::Hunted(found) => self.hunted(ctx, found),
                Msg::PickedClient(id, file) => self.picked_client(ctx, id, file),
                Msg::Arrived(id, file) => self.client_arrived(id, file),
                Msg::Taken(id, result) => self.client_taken(ctx, id, result),
                Msg::ClientsUpdated(list) => self.clients_updated(ctx, list),
                Msg::ClientOpened(name, Err(e)) => self.say(ctx, format!("Couldn't start {name}. {e}"), BAD),
                Msg::ClientOpened(_, Ok(())) => {}
                Msg::Finished(result) => {
                    self.busy = None;
                    self.newer_at = self.newer_at.min(ctx.input(|i| i.time) + 3.0);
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

    /// Christmas joins in by itself in December, but never replaces a theme someone picked.
    fn is_on(&self, p: &Plugin) -> bool {
        if self.off("plugins").is_some() {
            return false;
        }
        if p.id != plugins::CHRISTMAS {
            return self.saved.plugins.contains(&p.id);
        }
        let other = self.plugins.iter().any(|o| o.theme.is_some() && self.saved.plugins.contains(&o.id));
        is_christmas(month_and_day()) && !self.saved.no_christmas && !other
    }

    fn festive(&self) -> bool {
        self.plugins.iter().any(|p| p.id == plugins::CHRISTMAS && self.is_on(p))
    }

    /// Applies the theme that is on and starts or stops scripts to match the switches.
    fn use_plugins(&mut self, ctx: &Context) {
        let on: Vec<Plugin> = self.plugins.iter().filter(|p| self.is_on(p)).cloned().collect();
        look::use_theme(ctx, on.iter().find_map(|p| p.theme.as_ref()));
        self.pages.retain(|id, _| on.iter().any(|p| p.id == *id));
        let _ = self.plug.send(plugins::Ask::Use(on));
    }

    fn plugin_news(&mut self, ctx: &Context, report: plugins::Report) {
        match report {
            plugins::Report::Page(id, page) => {
                self.pages.insert(id, page);
            }
            plugins::Report::Say { from, text, alert } => {
                self.say(ctx, format!("{from}: {text}"), if alert { accent_color() } else { GOOD });
                if alert {
                    unsafe { windows_sys::Win32::System::Diagnostics::Debug::MessageBeep(0x40) };
                    ctx.send_viewport_cmd(ViewportCommand::RequestUserAttention(UserAttentionType::Informational));
                }
            }
            plugins::Report::Play(id) => self.act(ctx, Act::Play(id)),
        }
    }

    fn share_games(&mut self) {
        let entry = |g: &Game| plugins::Entry {
            id: g.id.clone(),
            name: g.name.clone(),
            store: g.store.clone(),
            minutes: g.minutes,
            played: g.last_played,
            size: g.size,
            favorite: self.saved.favorites.contains(&g.id),
        };
        let shown = self.games.iter().filter(|g| self.matches(g, &Filter::All)).map(entry).collect();
        let _ = self.plug.send(plugins::Ask::Library(shown, friends::playables(&self.games, &self.saved.hidden)));
        let mine: Vec<Game> = self.games.iter().filter(|g| g.id.starts_with("manual:")).cloned().collect();
        *self.timed.lock().unwrap_or_else(|e| e.into_inner()) = friends::playables(&mine, &[]);
        let _ = self.ask.send(Ask::Games(friends::playables(&self.games, &self.saved.hidden)));
        self.share_status();
    }

    /// Keeps the lobby's key and the Discord status in step with everything else.
    fn share_status(&mut self) {
        if self.party_key != self.saved.friends_key {
            self.party_key = self.saved.friends_key.clone();
            (self.room.party, self.room.busy) = (None, false);
            self.room.invites.clear();
            let _ = self.party.send(crate::party::Ask::Key(self.party_key.clone()));
        }
        let mut told = self.discord.lock().unwrap_or_else(|e| e.into_inner());
        told.on = self.saved.discord;
        told.games = friends::playables(&self.games, &self.saved.hidden);
        told.party = self.room.party.as_ref().map_or(0, |p| p.people.len());
    }

    fn show(&mut self, ctx: &Context, view: View) {
        if self.view == view {
            return;
        }
        self.pictures.forget("web:");
        self.pictures.forget("shot:");
        let from_news = matches!(self.view, View::Web(_)) && self.tab == Tab::News;
        self.browser = None;
        if !matches!(view, View::Web(_)) {
            self.web = None;
            self.downloading.clear();
        }
        if self.studio.playing() {
            self.studio.back();
        }
        if (self.view == View::Tv) != (view == View::Tv) && !cfg!(feature = "shots") {
            ctx.send_viewport_cmd(ViewportCommand::Fullscreen(view == View::Tv));
        }
        self.tv.moves.clear();
        self.wall = Default::default();
        self.view = view;
        self.outside = None;
        self.pad_home = None;
        self.asked_page = 0.0;
        if let View::Plugin(id) = &self.view {
            self.pages.remove(id);
        }
        if matches!(self.view, View::Friends | View::Lobby) && self.saved.friends_key.is_some() {
            let _ = self.ask.send(Ask::CheckIn);
        }
        if let View::Game(id) = &self.view {
            let Some(profile) = self.game(id).map(catalog::profile) else { return };
            let blocked = profile.blocked.is_some();
            self.browser = Some(Browser {
                open: profile.search != Some(Search::Modrinth),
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
            if !blocked {
                let id = if let View::Game(id) = &self.view { id.clone() } else { return };
                match self.sites.get(&id) {
                    Some(list) => {
                        if let Some(b) = &mut self.browser {
                            b.profile.links.extend(list.iter().cloned());
                        }
                    }
                    None => {
                        let (net, name) = (self.net.clone(), self.game(&id).map(|g| g.name.clone()).unwrap_or_default());
                        self.background(ctx, move || Msg::Sites(id, catalog::more_sites(&net, &name)));
                    }
                }
            }
            // Coming back from an article should land on the news again.
            self.tab = if from_news || blocked { Tab::News } else { Tab::Browse };
            self.search(ctx, false);
        }
    }

    fn act(&mut self, ctx: &Context, act: Act) {
        if let Some(why) = App::feature_of(&act).and_then(|f| self.off(f)) {
            // Pages that load by themselves show the reason on the page.
            if !matches!(act, Act::LoadFree | Act::LoadNews(_) | Act::LoadShop | Act::LoadClients | Act::FindShots) {
                self.say(ctx, why, BAD);
            }
            return;
        }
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
                // Test copies never start a real game.
                let started = if cfg!(feature = "shots") { Ok(()) } else { open(&g.launch, &g.args, g.dir.as_deref()) };
                match started {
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
            Act::Favorite(id) => {
                self.change(ctx, |s| toggle(&mut s.favorites, &id));
                self.share_games();
            }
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
                if catalog::host_of(&url).is_some() {
                    let game = if let View::Game(id) = &self.view { Some(id.clone()) } else { None };
                    self.web_from = if matches!(self.view, View::Free | View::Clients) { self.view.clone() } else { View::Mods };
                    self.web_url = url;
                    self.show(ctx, View::Web(game));
                }
            }
            Act::Go(typed) => {
                let Some(url) = web::address(&typed) else { return };
                self.address.clear();
                match (&self.view, &self.web) {
                    (View::Web(_), Some(w)) => w.go(&url),
                    _ => self.act(ctx, Act::Link(url)),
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
            Act::Tab(t) => {
                self.tab = t;
                if let (Tab::Saves, View::Game(id)) = (t, self.view.clone()) {
                    self.open_shelf(&id);
                }
                if let (Tab::Trophies, View::Game(id)) = (t, self.view.clone()) {
                    self.load_wall(ctx, &id);
                }
            }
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
                let (keep, folder) = (self.keep_saves(&game), self.mod_folder(&game));
                self.background(ctx, move || {
                    let done = keep().and_then(|_| installer::install_newer(&data, &state, &game, &plan, folder.as_deref()));
                    Msg::Finished(done.map(|n| format!("{n} is installed.")))
                });
            }
            Act::Remove(id) => {
                self.dialog = None;
                self.busy = Some("Removing the mod".into());
                let (data, state) = (self.data.clone(), self.state.clone());
                let folder = self.saved.mods.iter().find(|m| m.id == id).and_then(|m| self.mod_folder(&m.game_id));
                self.background(ctx, move || {
                    let done = installer::remove(&data, &state, &id, folder.as_deref()).map(|(name, left)| match left.len() {
                        0 => format!("{name} is removed and the original files are back."),
                        n => format!("{name} is removed. I left {} alone because something changed since you installed it.", plural(n, "file")),
                    });
                    Msg::Finished(done)
                });
            }
            Act::InGroup(..) | Act::KeepGroup { .. } | Act::DropGroup(_) | Act::Uninstall(_) | Act::FindShots | Act::PickShots | Act::DropShots(_) | Act::CopyShot(_)
            | Act::ShotAsPhoto(_) | Act::ShowFile(_) | Act::LoadShop | Act::GetItem(_) | Act::Buy(..) | Act::DropItem(_) => self.more_act(ctx, act),
            Act::LoadClients | Act::SetUpClient(_) | Act::PlayClient(_) | Act::ClientSite(_) | Act::UpdateClients(_) | Act::RemoveClient(_) | Act::ClientFolder(_)
            | Act::Hunt | Act::PickClient(_) | Act::ForgetPick(_) | Act::Await(_) | Act::TakeClient(..) => self.fans_act(ctx, act),
            Act::Close => {
                self.pictures.forget("bigshot:");
                self.dialog = None;
                self.shown_code = None;
            }
            Act::Quick(game, slug) => self.quick(ctx, game, slug, None),
            Act::ModOn(id, on) => {
                let Some(m) = self.saved.mods.iter().find(|m| m.id == id) else { return };
                let (g, folder) = (self.game(&m.game_id).cloned(), self.mod_folder(&m.game_id));
                self.busy = Some(format!("Switching {} {}", m.name, if on { "on" } else { "off" }));
                let (data, state) = (self.data.clone(), self.state.clone());
                self.background(ctx, move || {
                    if let Some(g) = g.filter(friends::is_running) {
                        return Msg::Finished(Err(format!("Close {} first.", g.name)));
                    }
                    let done = installer::set_on(&data, &state, &id, on, folder.as_deref());
                    Msg::Finished(done.map(|n| if on { format!("{n} is on again.") } else { format!("{n} is off. The game's own files are back until you switch it on.") }))
                });
            }
            Act::Open(open) => {
                if let Some(b) = &mut self.browser {
                    b.open = open;
                }
                self.search(ctx, false);
            }
            Act::Grab(game, m) => {
                let (Some(grab), Some(target)) = (m.grab, self.game(&game).and_then(|g| catalog::profile(g).target)) else { return };
                self.busy = Some(format!("Getting {}", m.name));
                let progress = Progress::new(&m.name);
                self.progress = Some(progress.clone());
                let (data, net) = (self.data.clone(), self.net.clone());
                self.background(ctx, move || {
                    let work = || -> Result<Plan, String> {
                        let f = crate::freely::file_for(&net, &grab)?;
                        progress.restart(&f.name);
                        let file = web::fetch_file(&data, &f, &progress)?;
                        let download = file.parent().map(|d| Staging(d.to_path_buf()));
                        let plan = installer::prepare(&data, &file, &target, Some(Origin::Trusted(f.site)))?;
                        let known = installer::Known { page: f.page, version: f.version, stamp: 0 };
                        Ok(Plan { name: m.name, known, needs: f.needs, _download: download, ..plan })
                    };
                    Msg::Planned { game, quick: true, result: work() }
                });
            }
            Act::GetNewer(id) => {
                let (Some(n), Some(old)) = (self.newer.get(&id).cloned(), self.saved.mods.iter().find(|m| m.id == id).cloned()) else { return };
                let game = old.game_id.clone();
                if let Some(m) = crate::freely::again(&old) {
                    return self.act(ctx, Act::Grab(game, m));
                }
                match n.url.rsplit('/').next().filter(|_| n.one_click) {
                    Some(project) => self.quick(ctx, game, project.to_string(), Some(id)),
                    None => {
                        self.act(ctx, Act::Link(n.url));
                        self.say(ctx, "Download the newest file here. OneLobby then swaps it with the version you have.", GOOD);
                    }
                }
            }
            a @ (Act::BackUp(_) | Act::Restore(..) | Act::PickSaves(_) | Act::OwnSaves(_) | Act::DropSave(..)) => self.saves_act(ctx, a),
            a @ (Act::Enter(_) | Act::NewCode(_) | Act::SignOut | Act::SignOutOthers | Act::DropAccount) => self.account_act(ctx, a),
            Act::SaveBackups(on) => self.change(ctx, |s| s.no_save_backup = !on),
            Act::Intro(on) => {
                self.change(ctx, |s| s.no_intro = !on);
                if on {
                    self.intro = Some((-1.0, 0));
                }
            }
            Act::Ask(d) => {
                self.shown_code = None;
                self.dialog = Some(d);
            }
            Act::Copy(text) => {
                ctx.copy_text(text);
                self.say(ctx, "Copied. Send it to a friend.", GOOD);
            }
            Act::Join(id) => {
                let friend = self.circle.as_ref().and_then(|c| c.friends.iter().find(|p| p.id == id)).cloned();
                let Some(p) = friend else { return };
                let Some((g, exe, args)) = self.join_with(&p).map(|(g, exe, args)| (g.clone(), exe.to_path_buf(), args)) else {
                    return self.say(ctx, format!("{} isn't hosting any more.", p.name), BAD);
                };
                if friends::is_running(&g) {
                    return self.say(ctx, format!("{} is already open. Close it, then press Join again.", g.name), BAD);
                }
                match open(&exe.display().to_string(), &args, g.dir.as_deref()) {
                    Ok(()) => {
                        self.say(ctx, format!("Joining {} in {}", p.name, g.name), GOOD);
                        self.change(ctx, |s| {
                            s.played.insert(g.id.clone(), now());
                        });
                        if let Some(mine) = self.games.iter_mut().find(|x| x.id == g.id) {
                            mine.last_played = now();
                        }
                    }
                    Err(e) => self.say(ctx, format!("Couldn't start {}. {e}", g.name), BAD),
                }
            }
            Act::Party(..) | Act::PartyPlay => self.lobby_act(ctx, act),
            Act::Alerts(n) => self.change(ctx, |s| s.alerts = n),
            Act::Stay(on) => self.change(ctx, |s| s.stay = on),
            Act::WithWindows(on) => match crate::tray::start_with_windows(on) {
                // Without this, closing the window once would end the alerts.
                Ok(()) if on => self.change(ctx, |s| s.stay = true),
                Ok(()) => {}
                Err(e) => self.say(ctx, e, BAD),
            },
            Act::Discord(on) => {
                self.change(ctx, |s| s.discord = on);
                self.share_status();
            }
            Act::Friends(ask) => {
                self.dialog = None;
                self.friends_busy = true;
                if matches!(ask, Ask::Forget) {
                    (self.friends_lost, self.friends_busy, self.circle) = (false, false, None);
                    self.change(ctx, |s| s.friends_key = None);
                }
                let ask = if let Ask::Join(name, _) = ask { Ask::Join(name, self.saved.account.as_ref().map(|a| a.key.clone())) } else { ask };
                if self.ask.send(ask).is_err() {
                    self.friends_busy = false;
                    self.say(ctx, "Friends stopped working. Close OneLobby and open it again.", BAD);
                }
            }
            Act::Findable(on) => {
                self.dialog = None;
                self.change(ctx, |s| s.find = Some(on));
                if self.saved.friends_key.is_some() {
                    self.act(ctx, Act::Friends(findable(on, if on { "People can find you by name." } else { "People can't find you any more." })));
                }
            }
            Act::Surprise => {
                let before = if let Some(Dialog::Surprise(id)) = &self.dialog { id.clone() } else { String::new() };
                let list: Vec<&Game> = self.games.iter().filter(|g| self.matches(g, &Filter::All) && normalize(&g.name) != "wallpaperengine").collect();
                let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64);
                match surprise(&list, &before, now(), seed) {
                    Some(id) => self.dialog = Some(Dialog::Surprise(id)),
                    None => self.say(ctx, "There are no games to pick from yet.", dim_color()),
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
            Act::PickCover | Act::PickRoot | Act::PickPlugin | Act::PickPhoto if self.picking => {}
            Act::PickPhoto => {
                self.picking = true;
                let to = self.data.join("background.jpg");
                self.background(ctx, move || {
                    let ask = rfd::FileDialog::new().set_title("Choose a background photo").add_filter("Pictures", &["jpg", "jpeg", "png", "webp"]);
                    Msg::Photo(ask.pick_file().map(|f| look::prepare_photo(&f, &to)))
                });
            }
            Act::NoPhoto => {
                self.change(ctx, |s| s.photo_dark = None);
                self.pictures.forget("photo");
                let _ = std::fs::remove_file(self.data.join("background.jpg"));
            }
            Act::PhotoDark(dark) => self.change(ctx, |s| s.photo_dark = Some(dark)),
            #[cfg(feature = "dev")]
            Act::Release => self.desk.show_up(&self.data),
            Act::LoadFree => {
                if !self.free_busy {
                    self.free_busy = true;
                    let net = self.net.clone();
                    self.background(ctx, move || Msg::Free(free::load(&net)));
                }
            }
            Act::GetFree(get) => {
                let (Some(link), Some(page)) = (get.program(), get.page()) else { return };
                let store = if matches!(get, Get::Epic(_)) { "Epic Games" } else { "Steam" };
                // Windows only knows these links when the store's program is installed.
                let known = link.split(':').next().is_some_and(|kind| winreg::RegKey::predef(winreg::enums::HKEY_CLASSES_ROOT).open_subkey(format!(r"{kind}\shell\open\command")).is_ok());
                match open(if known { &link } else { &page }, "", None) {
                    Ok(()) if known => self.say(ctx, format!("{store} opens it. That can take a moment."), GOOD),
                    Ok(()) => self.say(ctx, format!("Opened {store}'s page in your browser. Sign in there to get it."), GOOD),
                    Err(e) => self.say(ctx, format!("Couldn't open {store}. {e}"), BAD),
                }
            }
            Act::Outside(go) => {
                if let (Some((_, url)), Some(w)) = (self.outside.take().filter(|_| go), &self.web) {
                    w.go(&url);
                }
            }
            Act::ShowAds(on) => {
                self.change(ctx, |s| s.show_ads = on);
                // The page engine only reads this when it starts, so start the open site again.
                self.web = None;
                self.say(ctx, if on { "Sites show their ads again." } else { "Ads are blocked." }, GOOD);
            }
            Act::PickPlugin => {
                self.picking = true;
                self.background(ctx, || {
                    let ask = rfd::FileDialog::new().set_title("Choose the plugin's .zip file").set_directory(env_path("USERPROFILE").join("Downloads"));
                    Msg::PickedPlugin(ask.add_filter("Plugins", &["zip"]).pick_file())
                });
            }
            Act::AddPlugin(file) => {
                self.dialog = None;
                match plugins::install(&self.data, &file) {
                    Ok(p) => {
                        self.plugins = plugins::list(&self.data);
                        // Off first, so a newer version of a running plugin really starts over.
                        self.change(ctx, |s| s.plugins.retain(|x| *x != p.id));
                        self.use_plugins(ctx);
                        self.act(ctx, Act::Toggle(p.id));
                        self.say(ctx, format!("{} is added and switched on.", p.name), GOOD);
                    }
                    Err(e) => self.say(ctx, e, BAD),
                }
            }
            Act::DropPlugin(id) => {
                self.dialog = None;
                let Some(p) = self.plugins.iter().find(|p| p.id == id).cloned() else { return };
                self.change(ctx, |s| s.plugins.retain(|x| *x != id));
                self.use_plugins(ctx);
                match plugins::remove(&self.data, &p) {
                    Ok(()) => self.say(ctx, format!("{} is removed.", p.name), GOOD),
                    Err(e) => self.say(ctx, e, BAD),
                }
                self.plugins = plugins::list(&self.data);
            }
            Act::Toggle(id) => {
                let Some(p) = self.plugins.iter().find(|p| p.id == id).cloned() else { return };
                if id == plugins::CHRISTMAS {
                    let on = self.is_on(&p);
                    let themes: Vec<String> = self.plugins.iter().filter(|o| o.theme.is_some()).map(|o| o.id.clone()).collect();
                    self.change(ctx, |s| {
                        s.no_christmas = on;
                        if !on {
                            s.plugins.retain(|x| !themes.contains(x));
                        }
                    });
                    return self.use_plugins(ctx);
                }
                // One theme at a time.
                let themes: Vec<String> = self.plugins.iter().filter(|o| p.theme.is_some() && o.theme.is_some() && o.id != id).map(|o| o.id.clone()).collect();
                self.change(ctx, |s| {
                    s.plugins.retain(|x| !themes.contains(x));
                    toggle(&mut s.plugins, &id);
                });
                self.use_plugins(ctx);
                self.share_games();
            }
            Act::PluginClick(id, action) => {
                let _ = self.plug.send(plugins::Ask::Click(id, action));
            }
            Act::PluginHelp => {
                if let Err(e) = open("https://github.com/xxgamerbubbaxx/GameDock/tree/main/plugins", "", None) {
                    self.say(ctx, format!("Couldn't open your browser. {e}"), BAD);
                }
            }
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
            Act::SetUp => {
                self.busy = Some("Installing OneLobby".into());
                // The installed copy then takes over, the same way as after an update.
                self.background(ctx, || Msg::Updated(setup::install(true, true)));
            }
            Act::DesktopLink => match setup::add_desktop_link() {
                Ok(()) => self.say(ctx, "The shortcut is on your desktop.", GOOD),
                Err(e) => self.say(ctx, e, BAD),
            },
            Act::ForgetSites => {
                let gone = web::FOLDERS.iter().map(|f| std::fs::remove_dir_all(self.data.join(f))).find(|r| !matches!(r, Err(e) if e.kind() == std::io::ErrorKind::NotFound) && r.is_err()).unwrap_or(Ok(()));
                match gone {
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
                self.busy = Some(format!("Downloading OneLobby {}", update.version));
                let progress = Progress::new("OneLobby");
                self.progress = Some(progress.clone());
                self.background(ctx, move || Msg::Updated(updater::install(&update, &progress)));
            }
        }
    }

    // ------------------------------------------------------------ screens

    fn sidebar(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        let me = Frame::new().inner_margin(Margin { left: 0, right: 0, top: 10, bottom: 0 });
        egui::Panel::bottom("me").resizable(false).show_separator_line(false).frame(me).show(ui, |ui| {
            // Kept out of the list above, which can be longer than the window.
            if let Some(u) = &self.update {
                if button(ui, icon::DOWNLOAD, &format!("Update to {}", u.version.split(' ').next().unwrap_or("")), Kind::Primary).clicked() {
                    acts.push(Act::AskUpdate);
                }
                ui.add_space(8.0);
            }
            self.me_card(ui, acts);
        });
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| self.groups(ui, acts));
    }

    fn me_card(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 50.0), Sense::click());
        ui.painter().rect(rect, 8.0, if resp.hovered() { raised_color() } else { card_color() }, Stroke::new(1.0, line_color()), StrokeKind::Inside);
        let spot = pos2(rect.left() + 28.0, rect.center().y);
        ui.painter().circle_filled(spot, 15.0, raised_color());
        let (name, about, color) = match &self.circle {
            Some(c) if self.trouble.is_some() => (c.name.clone(), "Can't reach friends".to_string(), BAD),
            Some(c) if c.hidden => (c.name.clone(), "Appearing offline".into(), dim_color()),
            Some(c) => match c.friends.iter().filter(|p| p.online).count() {
                0 => (c.name.clone(), "Online".into(), GOOD),
                n => (c.name.clone(), format!("{} online", plural(n, "friend")), GOOD),
            },
            None if self.saved.friends_key.is_some() => ("Friends".into(), "Connecting".into(), dim_color()),
            None => ("Friends".into(), "Not turned on".into(), dim_color()),
        };
        match self.circle.as_ref().and_then(|c| c.name.chars().find(|c| c.is_alphanumeric())) {
            Some(letter) => ui.painter().text(spot, Align2::CENTER_CENTER, letter.to_uppercase(), bold(15.0), accent_color()),
            None => ui.painter().text(spot, Align2::CENTER_CENTER, icon::PERSON, icons(14.0), dim_color()),
        };
        let room = rect.width() - 60.0;
        let name = clipped(ui.painter(), &name, bold(13.5), ink_color(), room, 1);
        ui.painter().galley(pos2(rect.left() + 52.0, rect.top() + 8.0), name, ink_color());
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
            ui.painter().rect_filled(r, 7.0, fire_color());
            ui.painter().text(r.center(), Align2::CENTER_CENTER, icon::PLAY, icons(14.0), Color32::WHITE);
            ui.label(RichText::new(APP.to_uppercase()).font(title(if APP.len() > 8 { 18.0 } else { 21.0 })));
        });
        ui.add_space(14.0);
        let on_library = self.view == View::Library;
        let shown = |f: &Filter| self.games.iter().filter(|g| self.matches(g, f)).count();
        let mut row = |ui: &mut Ui, glyph: &str, label: &str, on: bool, act: Act| {
            let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::click());
            if on || resp.hovered() {
                ui.painter().rect_filled(rect, 6.0, if on { raised_color() } else { card_color() });
            }
            focus_ring(ui, &resp, rect);
            let y = rect.center().y;
            ui.painter().text(pos2(rect.left() + 10.0, y), Align2::LEFT_CENTER, glyph, icons(15.0), if on { accent_color() } else { dim_color() });
            let text = clipped(ui.painter(), label, if on { bold(14.0) } else { body(14.0) }, ink_color(), rect.width() - 42.0, 1);
            ui.painter().galley(pos2(rect.left() + 36.0, y - text.size().y / 2.0), text, ink_color());
            let name = label.to_string();
            resp.widget_info(move || WidgetInfo::labeled(Role::Button, true, &name));
            if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                acts.push(act);
            }
        };
        let head = |ui: &mut Ui, text: &str| {
            ui.add_space(9.0);
            let (line, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
            ui.painter().rect_filled(line, 0.0, line_color());
            ui.add_space(7.0);
            ui.label(RichText::new(text).color(dim_color()).font(bold(11.5)));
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
        for g in &self.saved.groups {
            pick(ui, icon::LIBRARY, &g.name, Filter::Group(g.name.clone()));
        }
        row(ui, icon::ADD, "New collection", false, Act::Ask(Dialog::Group { old: None, name: String::new(), games: vec![], sure: false }));
        let mine: Vec<&Plugin> = self.plugins.iter().filter(|p| p.has_script() && self.saved.plugins.contains(&p.id)).collect();
        if !mine.is_empty() {
            head(ui, "PLUGINS");
            for p in mine {
                row(ui, icon::PLUGIN, &p.name, self.view == View::Plugin(p.id.clone()), Act::Show(View::Plugin(p.id.clone())));
            }
        }
        head(ui, "UTILITIES");
        #[cfg(feature = "dev")]
        {
            row(ui, icon::OPEN, "Release this build", self.desk.open, Act::Release);
            row(ui, icon::BLOCK, "Switch features off", self.view == View::Switches, Act::Show(View::Switches));
            row(ui, icon::SHOP, "Your store", self.view == View::Stock, Act::Show(View::Stock));
            row(ui, icon::PERSON, "People's access", self.view == View::People, Act::Show(View::People));
        }
        row(ui, icon::TV, "TV mode", false, Act::Show(View::Tv));
        row(ui, icon::GAME, "Make a game", self.view == View::Maker, Act::Show(View::Maker));
        row(ui, icon::SHOP, "OneLobby store", self.view == View::Shop, Act::Show(View::Shop));
        row(ui, icon::FRIENDS, "Fan clients", self.view == View::Clients, Act::Show(View::Clients));
        row(ui, icon::GIFT, "Free games", self.view == View::Free, Act::Show(View::Free));
        row(ui, icon::CAMERA, "Screenshots", self.view == View::Shots, Act::Show(View::Shots));
        row(ui, icon::DRIVE, "Free up space", self.view == View::Space, Act::Show(View::Space));
        row(ui, icon::CHART, &format!("Your {}", today().0), self.view == View::Review, Act::Show(View::Review));
        row(ui, icon::DICE, "Surprise me", false, Act::Surprise);
        for (name, program, args) in &self.utilities {
            row(ui, icon::APP, name, false, Act::Run(program.clone(), args));
        }
    }

    /// Tabs, search and OneLobby's own footprint.
    fn top_bar(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 3.0;
            let asking = self.circle.as_ref().map_or(0, |c| c.requests.len());
            let friends = if asking > 0 { format!("Friends ({asking} new)") } else { "Friends".into() };
            let news = self.room.invites.len() + self.unread();
            let lobby = if news > 0 { format!("Lobby ({news} new)") } else { "Lobby".into() };
            let on_mods = matches!(self.view, View::Mods | View::Web(None));
            let on_library = matches!(self.view, View::Library | View::Game(_) | View::Web(Some(_)));
            let tabs = [
                (icon::LIBRARY, "Library", on_library, View::Library), (icon::MODS, "Mods", on_mods, View::Mods),
                (icon::FRIENDS, &friends, self.view == View::Friends, View::Friends), (icon::CHAT, &lobby, self.view == View::Lobby, View::Lobby), (icon::CHART, "System", self.view == View::System, View::System),
                (icon::PLUGIN, "Plugins", matches!(self.view, View::Plugins | View::Plugin(_)), View::Plugins),
                (icon::SETTINGS, "Settings", matches!(self.view, View::Settings | View::Notes), View::Settings),
            ];
            let narrow = ui.available_width() < 790.0;
            for (glyph, label, on, to) in tabs {
                let hide = narrow && !on;
                let text = ui.painter().layout_no_wrap(if hide { String::new() } else { label.into() }, bold(13.5), if on { ink_color() } else { dim_color() });
                let (rect, resp) = ui.allocate_exact_size(vec2(if hide { 37.0 } else { text.size().x + 42.0 }, 34.0), Sense::click());
                let resp = if hide { resp.on_hover_text(label) } else { resp };
                if on || resp.hovered() {
                    ui.painter().rect_filled(rect, 6.0, if on { raised_color() } else { card_color() });
                }
                ui.painter().text(pos2(rect.left() + 11.0, rect.center().y), Align2::LEFT_CENTER, glyph, icons(14.5), if on { accent_color() } else { dim_color() });
                ui.painter().galley(pos2(rect.left() + 32.0, rect.center().y - text.size().y / 2.0), text, ink_color());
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
                    resp.on_hover_text("What OneLobby itself is using right now");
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
                _ if self.scanning => (icon::REFRESH, accent_color(), "Looking for your games".to_string()),
                _ => (icon::DONE, GOOD, format!("Library up to date  ·  {} found", plural(self.games.len(), "game"))),
            };
            ui.label(RichText::new(glyph).font(icons(12.0)).color(color));
            ui.label(RichText::new(text).color(dim_color()).font(body(12.5)));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let memory = self.load.lock().unwrap_or_else(|e| e.into_inner()).memory_total;
                let parts = [self.pc.cpu.clone(), system::short_gpu(&self.pc.gpu).into(), format!("{} RAM", system::memory_text(memory)), format!("{APP} {}", updater::current())];
                let help = self.pad_help().map(str::to_string);
                let parts = if let Some(h) = help { vec![h] } else { parts.to_vec() };
                let text = parts.into_iter().filter(|p| !p.is_empty()).collect::<Vec<_>>().join("  ·  ");
                ui.add(Label::new(RichText::new(text).color(dim_color()).font(body(12.5))).truncate());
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
                Frame::new().fill(card_color()).stroke(Stroke::new(1.0, line_color())).corner_radius(8.0).inner_margin(Margin::symmetric(18, 14)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    add(ui);
                });
            };
            card(ui, &mut |ui| {
                let used = l.memory_used as f32 / l.memory_total.max(1) as f32 * 100.0;
                meter(ui, "Processor", &format!("{:.0}% busy", l.cpu), l.cpu, true);
                ui.add_space(6.0);
                meter(ui, "Memory", &format!("{:.1} of {} in use", gb(l.memory_used), system::memory_text(l.memory_total)), used, true);
                ui.add_space(6.0);
                let gpu = if self.pc.gpu_memory > 0 { format!("{} with {} of its own memory", self.pc.gpu, system::memory_text(self.pc.gpu_memory)) } else { self.pc.gpu.clone() };
                for (what, value) in [("Processor", &self.pc.cpu), ("Graphics", &gpu), ("Windows", &self.pc.windows)] {
                    if !value.is_empty() {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(what).color(dim_color()));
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
                    meter(ui, &format!("Drive {}", d.name), &format!("{} free of {}", size_text(d.free), size_text(d.total)), used, true);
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
                        let name = clipped(ui.painter(), &g.name, body(14.0), if resp.hovered() { accent_color() } else { ink_color() }, rect.width() * 0.45, 1);
                        ui.painter().galley(pos2(rect.left(), y - name.size().y / 2.0), name, ink_color());
                        let bar = Rect::from_min_max(pos2(rect.left() + rect.width() * 0.48, y - 4.0), pos2(rect.right() - 80.0, y + 4.0));
                        ui.painter().rect_filled(Rect::from_min_size(bar.min, vec2(bar.width() * g.size as f32 / top, 8.0)), 4.0, accent_color());
                        ui.painter().text(pos2(rect.right(), y), Align2::RIGHT_CENTER, size_text(g.size), body(13.0), dim_color());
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

    fn free_page(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        // Something that failed is tried again soon.
        let old = |f: &(u64, free::List)| now() > f.0 + if f.1.missing.is_empty() { 30 * 60 } else { 60 };
        if self.free.as_ref().is_none_or(old) && !self.free_busy {
            acts.push(Act::LoadFree);
        }
        let mut list = self.free.as_ref().map(|f| f.1.clone());
        if let Some(l) = &mut list {
            // An offer can run out while this page is open.
            l.now.retain(|f| f.when == 0 || f.when > now());
        }
        ScrollArea::vertical().id_salt("free").auto_shrink(false).show(ui, |ui| {
            ui.set_max_width(ui.available_width() - 4.0);
            ui.label(RichText::new("Free games").font(title(26.0)));
            if self.off_note(ui, "free") {
                return;
            }
            ui.add(Label::new(RichText::new("Straight from the stores' own lists. You get each game from its store, with your own account.").color(dim_color())).wrap());
            let Some(list) = list else {
                ui.add_space(40.0);
                ui.vertical_centered(|ui| ui.add(Spinner::new().size(26.0).color(accent_color())));
                return;
            };
            for m in &list.missing {
                note(ui, icon::WARNING, BAD, m);
            }
            if list.missing.is_empty() && list.now.is_empty() && list.soon.is_empty() && list.always.is_empty() {
                note(ui, icon::GIFT, accent_color(), "The stores aren't giving anything away right now. Look again later.");
            }
            ui.horizontal(|ui| {
                if self.free_busy {
                    ui.add(Spinner::new().size(20.0).color(accent_color()));
                    ui.label(RichText::new("Looking for free games").color(dim_color()));
                } else if button(ui, icon::REFRESH, if list.missing.is_empty() { "Look again" } else { "Try again" }, Kind::Plain).clicked() {
                    acts.push(Act::LoadFree);
                }
            });
            for (head, about, games) in [
                ("Free right now", "Normally these cost money. Get them in time and they're yours to keep.", &list.now),
                ("Coming up", "Free soon.", &list.soon),
                ("Always free", "Popular free-to-play games on Steam. Some sell extras inside the game.", &list.always),
            ] {
                if games.is_empty() {
                    continue;
                }
                ui.add_space(12.0);
                ui.label(RichText::new(head).font(title(20.0)));
                ui.label(RichText::new(about).color(dim_color()).font(body(13.0)));
                let (gap, room) = (16.0, ui.available_width());
                let columns = ((room + gap) / (208.0 + gap)).floor().max(1.0);
                let width = (room - gap * (columns - 1.0)) / columns;
                ui.scope(|ui| {
                    ui.spacing_mut().item_spacing = vec2(gap, 14.0);
                    for row in games.chunks(columns as usize) {
                        ui.horizontal(|ui| {
                            for f in row {
                                self.free_card(ui, f, width, acts);
                            }
                        });
                    }
                });
            }
            ui.add_space(20.0);
        });
    }

    fn free_card(&mut self, ui: &mut Ui, f: &Free, width: f32, acts: &mut Vec<Act>) {
        let art_height = (width * 0.467).round();
        let (rect, _) = ui.allocate_exact_size(vec2(width, art_height + 92.0), Sense::hover());
        if !ui.is_rect_visible(rect) {
            return;
        }
        ui.painter().rect(rect, 8.0, card_color(), Stroke::new(1.0, line_color()), StrokeKind::Inside);
        let art = Rect::from_min_size(rect.min, vec2(width, art_height));
        let round = CornerRadius { nw: 8, ne: 8, sw: 0, se: 0 };
        let picture_of = self.pictures.get(&format!("free:{}:{}", f.store, f.title), 640, || {
            let steam = || f.app.clone().map(|id| Source::Steam { id, file: "header.jpg" });
            f.picture.clone().map(Source::Web).or_else(steam)
        });
        match picture_of {
            Some(t) => picture(ui, &t, art, round, 0.4),
            None => {
                ui.painter().rect_filled(art, round, raised_color());
                ui.painter().text(art.center(), Align2::CENTER_CENTER, icon::GIFT, icons(art_height * 0.3), dim_color());
            }
        }
        let (x, room) = (rect.left() + 12.0, width - 24.0);
        let name = clipped(ui.painter(), &f.title, bold(13.5), ink_color(), room, 1);
        ui.painter().galley(pos2(x, art.bottom() + 9.0), name, ink_color());
        let when = match (&f.get, f.when) {
            (_, 0) => String::new(),
            (Get::Wait, t) => format!("  ·  in {}", free::time_left(t, now())),
            (_, t) => format!("  ·  {} left", free::time_left(t, now())),
        };
        let line = clipped(ui.painter(), &format!("{}{when}", f.store), body(12.0), dim_color(), room, 1);
        ui.painter().galley(pos2(x, art.bottom() + 28.0), line, dim_color());
        let spot = Rect::from_min_max(pos2(x, rect.bottom() - 43.0), rect.max - vec2(9.0, 9.0));
        let mut child = ui.new_child(UiBuilder::new().max_rect(spot).layout(Layout::left_to_right(Align::Center)));
        let mine = self.games.iter().find(|g| f.app.is_some() && g.steam_id == f.app && g.store == "Steam" || normalize(&g.name) == normalize(&f.title)).map(|g| g.id.clone());
        match (mine, &f.get) {
            (Some(id), _) => {
                if button(&mut child, icon::DONE, "In your library", Kind::Plain).clicked() {
                    acts.push(Act::Show(View::Game(id)));
                }
            }
            (None, Get::Wait) => {}
            (None, get) => {
                child.spacing_mut().item_spacing.x = 6.0;
                if button(&mut child, icon::GIFT, "Get it free", Kind::Primary).clicked() {
                    acts.push(Act::GetFree(get.clone()));
                }
                if let Some(page) = get.page() && button(&mut child, icon::SHOW, "", Kind::Plain).on_hover_text("Look at its store page here in OneLobby").clicked() {
                    acts.push(Act::Link(page));
                }
            }
        }
    }

    fn notes_page(&self, ui: &mut Ui, acts: &mut Vec<Act>) {
        if button(ui, icon::BACK, "Settings", Kind::Plain).clicked() {
            acts.push(Act::Show(View::Settings));
        }
        ui.add_space(4.0);
        ScrollArea::vertical().id_salt("notes").auto_shrink(false).show(ui, |ui| {
            ui.set_max_width((ui.available_width() - 4.0).min(860.0));
            ui.label(RichText::new("Patch notes").font(title(26.0)));
            ui.add_space(4.0);
            for (version, lines) in patch_notes() {
                Frame::new().fill(card_color()).stroke(Stroke::new(1.0, line_color())).corner_radius(8.0).inner_margin(Margin::symmetric(18, 14)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(version).font(title(20.0)));
                        if version == env!("CARGO_PKG_VERSION") {
                            ui.label(RichText::new("You have this one").color(GOOD).font(body(13.0)));
                        }
                    });
                    note_lines(ui, &lines);
                });
            }
            ui.add_space(20.0);
        });
    }

    fn plugins_page(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        ScrollArea::vertical().id_salt("plugins").auto_shrink(false).show(ui, |ui| {
            ui.set_max_width((ui.available_width() - 4.0).min(860.0));
            ui.horizontal(|ui| {
                ui.label(RichText::new("Plugins").font(title(26.0)));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if button(ui, icon::ADD, "Add a plugin", Kind::Primary).clicked() {
                        acts.push(Act::PickPlugin);
                    }
                    if button(ui, icon::OPEN, "Make your own", Kind::Plain).on_hover_text("Opens the guide on GitHub in your browser").clicked() {
                        acts.push(Act::PluginHelp);
                    }
                });
            });
            ui.add(Label::new(RichText::new("Extras you can switch on. Plugins can see your library and show their own page. They can't reach your files, the internet or other programs.").color(dim_color())).wrap());
            for (head, themes) in [("Extras", false), ("Themes", true)] {
                ui.add_space(10.0);
                ui.label(RichText::new(head).font(title(20.0)));
                if themes {
                    self.photo_card(ui, acts);
                }
                let season = is_christmas(month_and_day());
                for p in self.plugins.iter().filter(|p| p.theme.is_some() == themes && (season || p.id != plugins::CHRISTMAS)) {
                    let on = self.is_on(p);
                    Frame::new().fill(card_color()).stroke(Stroke::new(1.0, line_color())).corner_radius(8.0).inner_margin(Margin::symmetric(18, 12)).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            if let Some(t) = &p.theme {
                                let (spot, _) = ui.allocate_exact_size(vec2(34.0, 34.0), Sense::hover());
                                let (bg, accent) = t.colors();
                                ui.painter().rect(spot, 8.0, bg, Stroke::new(1.0, dim_color()), StrokeKind::Inside);
                                ui.painter().circle_filled(spot.center(), 8.0, accent);
                                ui.add_space(6.0);
                            }
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if switch(ui, on, &p.name) {
                                    acts.push(Act::Toggle(p.id.clone()));
                                }
                                if on && p.has_script() && button(ui, "", "Open", Kind::Plain).clicked() {
                                    acts.push(Act::Show(View::Plugin(p.id.clone())));
                                }
                                if !p.built_in && button(ui, icon::DELETE, "", Kind::Danger).on_hover_text("Remove this plugin").clicked() {
                                    acts.push(Act::Ask(Dialog::DropPlugin(p.id.clone(), p.name.clone())));
                                }
                                ui.with_layout(Layout::top_down(Align::Min), |ui| {
                                    ui.spacing_mut().item_spacing.y = 2.0;
                                    ui.add(Label::new(RichText::new(&p.name).font(bold(14.5))).truncate());
                                    let about = if p.built_in { p.about.clone() } else { format!("{} Made by {}.", p.about, p.author) };
                                    ui.add(Label::new(RichText::new(about.trim()).color(dim_color()).font(body(13.0))).wrap());
                                });
                            });
                        });
                    });
                }
            }
            ui.add_space(20.0);
        });
    }

    fn photo_card(&self, ui: &mut Ui, acts: &mut Vec<Act>) {
        Frame::new().fill(card_color()).stroke(Stroke::new(1.0, line_color())).corner_radius(8.0).inner_margin(Margin::symmetric(18, 12)).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(icon::PICTURE).font(icons(22.0)).color(accent_color()));
                ui.add_space(8.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if self.saved.photo_dark.is_some() && button(ui, icon::DELETE, "", Kind::Plain).on_hover_text("Take the photo away").clicked() {
                        acts.push(Act::NoPhoto);
                    }
                    if button(ui, "", if self.saved.photo_dark.is_some() { "Change" } else { "Choose a photo" }, Kind::Plain).clicked() {
                        acts.push(Act::PickPhoto);
                    }
                    ui.with_layout(Layout::top_down(Align::Min), |ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        ui.label(RichText::new("Your own background photo").font(bold(14.5)));
                        ui.add(Label::new(RichText::new("Goes behind any theme. The photo stays on this PC.").color(dim_color()).font(body(13.0))).wrap());
                    });
                });
            });
            if let Some(now) = self.saved.photo_dark {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Darkness").color(dim_color()));
                    for (dark, name) in [(55u8, "Light"), (70, "Medium"), (82, "Dark"), (92, "Very dark")] {
                        // The suggested value can lie between two steps, so mark the nearest.
                        let near = [55u8, 70, 82, 92].into_iter().min_by_key(|d| d.abs_diff(now)) == Some(dark);
                        if let Some(d) = choice(ui, if near { dark } else { 0 }, &[(dark, name)]) {
                            acts.push(Act::PhotoDark(d));
                        }
                    }
                });
            }
        });
    }

    fn plugin_page(&mut self, ui: &mut Ui, id: &str, acts: &mut Vec<Act>) {
        let time = ui.input(|i| i.time);
        // Asked again every few seconds, so numbers on the page keep moving.
        if !self.pages.contains_key(id) && self.asked_page == 0.0 || time - self.asked_page > 5.0 {
            self.asked_page = time.max(0.001);
            let _ = self.plug.send(plugins::Ask::Page(id.into()));
        }
        if button(ui, icon::BACK, "Plugins", Kind::Plain).clicked() {
            acts.push(Act::Show(View::Plugins));
        }
        ui.add_space(4.0);
        let page = self.pages.get(id).cloned();
        ScrollArea::vertical().id_salt(("plugin", id)).auto_shrink(false).show(ui, |ui| {
            ui.set_max_width((ui.available_width() - 4.0).min(860.0));
            let list = match page {
                None => {
                    ui.vertical_centered(|ui| ui.add(Spinner::new().size(26.0).color(accent_color())));
                    return;
                }
                Some(Err(e)) => return note(ui, icon::WARNING, BAD, &format!("This plugin ran into a problem. {e}")),
                Some(Ok(l)) => l,
            };
            let mut i = 0;
            while i < list.len() {
                match &list[i] {
                    Item::Title(t) => {
                        ui.add_space(if i == 0 { 0.0 } else { 10.0 });
                        ui.label(RichText::new(t).font(title(22.0)));
                    }
                    Item::Text(t) => {
                        ui.add(Label::new(t).wrap());
                    }
                    Item::Meter { label, value, percent } => meter(ui, label, value, *percent, false),
                    Item::Button { .. } => {
                        // Buttons that follow each other share a row.
                        let run = list[i..].iter().take_while(|x| matches!(x, Item::Button { .. })).count();
                        ui.horizontal_wrapped(|ui| {
                            for b in &list[i..i + run] {
                                if let Item::Button { label, action } = b {
                                    if button(ui, "", label, Kind::Plain).clicked() {
                                        acts.push(Act::PluginClick(id.into(), action.clone()));
                                    }
                                }
                            }
                        });
                        i += run;
                        continue;
                    }
                    Item::Game { id: game, note: text } => {
                        if let Some(g) = self.game(game).cloned() {
                            self.plugin_game(ui, &g, text, acts);
                        }
                    }
                }
                i += 1;
            }
            ui.add_space(20.0);
        });
    }

    fn plugin_game(&mut self, ui: &mut Ui, g: &Game, text: &str, acts: &mut Vec<Act>) {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 58.0), Sense::hover());
        if !ui.is_rect_visible(rect) {
            return;
        }
        ui.painter().rect(rect, 8.0, card_color(), Stroke::new(1.0, line_color()), StrokeKind::Inside);
        self.paint_cover(ui, g, Rect::from_min_size(rect.min + vec2(10.0, 6.0), vec2(31.0, 46.0)), 4);
        let mut child = ui.new_child(UiBuilder::new().max_rect(rect.shrink2(vec2(12.0, 12.0))).layout(Layout::right_to_left(Align::Center)));
        if button(&mut child, icon::PLAY, "Play", Kind::Plain).clicked() {
            acts.push(Act::Play(g.id.clone()));
        }
        let room = rect.width() - 170.0;
        let name = clipped(ui.painter(), &g.name, bold(14.5), ink_color(), room, 1);
        ui.painter().galley(rect.min + vec2(54.0, 10.0), name, ink_color());
        let text = clipped(ui.painter(), text, body(12.5), dim_color(), room, 1);
        ui.painter().galley(rect.min + vec2(54.0, 31.0), text, dim_color());
    }

    fn settings_page(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        ScrollArea::vertical().id_salt("settings").auto_shrink(false).show(ui, |ui| {
            ui.set_max_width((ui.available_width() - 4.0).min(860.0));
            ui.label(RichText::new("Settings").font(title(26.0)));
            ui.add_space(4.0);
            let line = |ui: &mut Ui, name: &str, about: &str, add: &mut dyn FnMut(&mut Ui)| {
                Frame::new().fill(card_color()).stroke(Stroke::new(1.0, line_color())).corner_radius(8.0).inner_margin(Margin::symmetric(18, 12)).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            add(ui);
                            ui.with_layout(Layout::top_down(Align::Min), |ui| {
                                ui.spacing_mut().item_spacing.y = 2.0;
                                ui.label(RichText::new(name).font(bold(14.5)));
                                ui.add(Label::new(RichText::new(about).color(dim_color()).font(body(13.0))).wrap());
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
            let about = if cfg!(feature = "dev") { format!("{about} This is your developer copy. It gets new builds before anyone else.") } else { about };
            line(ui, "Updates", &about, &mut |ui| {
                if self.update.is_some() {
                    if button(ui, icon::DOWNLOAD, "Update", Kind::Primary).clicked() {
                        acts.push(Act::AskUpdate);
                    }
                } else if button(ui, icon::REFRESH, "Check now", Kind::Plain).clicked() {
                    acts.push(Act::CheckUpdate);
                }
            });
            if !self.installed {
                line(ui, "Install OneLobby", "Puts it in its own folder with a desktop shortcut and a place in the Start menu. Everything you've set up stays.", &mut |ui| {
                    if button(ui, icon::DOWNLOAD, "Install", Kind::Primary).clicked() {
                        acts.push(Act::SetUp);
                    }
                });
            } else if !setup::has_desktop_link() {
                line(ui, "Desktop shortcut", "Opens OneLobby from your desktop.", &mut |ui| {
                    if button(ui, icon::ADD, "Add", Kind::Plain).clicked() {
                        acts.push(Act::DesktopLink);
                    }
                });
            }
            ui.add_space(12.0);
            ui.label(RichText::new("Privacy").font(title(20.0)));
            let on = self.saved.friends_key.is_some();
            let seen = self.circle.as_ref().map_or(on && self.saved.find == Some(true), |c| c.find);
            let about = match (on, seen) {
                (false, _) => "Nobody can find you while Friends is off.",
                (true, true) => "Anyone on OneLobby can look you up and send you a friend request. They see your OneLobby name and nothing else.",
                (true, false) => "You don't show up when people search. They can only add you with your code.",
            };
            line(ui, "Let people find me", about, &mut |ui| {
                if !on {
                    if button(ui, icon::FRIENDS, "Set up", Kind::Plain).clicked() {
                        acts.push(Act::Show(View::Friends));
                    }
                } else if ui.add_enabled_ui(!self.friends_busy, |ui| switch(ui, seen, "Let people find me")).inner {
                    acts.push(Act::Findable(!seen));
                }
            });
            if let Some(c) = &self.circle {
                line(ui, "Show when I'm online", "Your friends see that OneLobby is open and which game you're playing. Games you hide in your library are never shown.", &mut |ui| {
                    if ui.add_enabled_ui(!self.friends_busy, |ui| switch(ui, !c.hidden, "Show when I'm online")).inner {
                        let said = if c.hidden { "Friends can see you again." } else { "Friends now see you as offline." };
                        acts.push(Act::Friends(Ask::Do { path: "hide", body: serde_json::json!({ "on": !c.hidden }), said: said.into() }));
                    }
                });
            }
            if crate::discord::ready() {
                line(ui, "Show my game on Discord", "Puts the game you're playing on your Discord profile while OneLobby is open, and that you're in a lobby. Games you hide in your library are never shown.", &mut |ui| {
                    if switch(ui, self.saved.discord, "Show my game on Discord") {
                        acts.push(Act::Discord(!self.saved.discord));
                    }
                });
            }
            line(ui, "Friends", if on { "On. You can delete your name, code and friends list there at any time." } else { "Off. Nothing about you is shared." }, &mut |ui| {
                if button(ui, icon::FRIENDS, "Open", Kind::Plain).clicked() {
                    acts.push(Act::Show(View::Friends));
                }
            });
            ui.add_space(12.0);
            ui.label(RichText::new("General").font(title(20.0)));
            line(ui, "Pop-up alerts", "Shows a message by the clock when a friend comes online, starts a game, invites you or writes in your lobby. Windows holds them back during full-screen games and when Do Not Disturb is on.", &mut |ui| {
                ui.allocate_ui_with_layout(vec2(206.0, 36.0), Layout::left_to_right(Align::Center), |ui| {
                    if let Some(n) = choice(ui, self.saved.alerts, &lobby::ALERTS) {
                        acts.push(Act::Alerts(n));
                    }
                });
            });
            let with = self.with_windows;
            line(ui, "Start with Windows", "Opens quietly by the clock when you turn on your PC, so alerts work and friends see you.", &mut |ui| {
                if switch(ui, with, "Start with Windows") {
                    self.with_windows = !with;
                    acts.push(Act::WithWindows(!with));
                }
            });
            line(ui, "Keep running when I close it", "Closing the window leaves OneLobby by the clock. Right-click it there to quit.", &mut |ui| {
                if switch(ui, self.saved.stay, "Keep running when I close it") {
                    acts.push(Act::Stay(!self.saved.stay));
                }
            });
            line(ui, "Patch notes", "See what changed in each version.", &mut |ui| {
                if button(ui, icon::NEWS, "Read", Kind::Plain).clicked() {
                    acts.push(Act::Show(View::Notes));
                }
            });
            line(ui, "Your library", "Looks through every store again for new or removed games.", &mut |ui| {
                if button(ui, icon::REFRESH, "Rescan", Kind::Plain).clicked() {
                    acts.push(Act::Rescan);
                }
            });
            line(ui, "Block ads", "Removes most ads from the sites that open inside OneLobby, but not from Nexus Mods, which halves your download speed without them. Turn it off if a site doesn't work, or to support it.", &mut |ui| {
                if switch(ui, !self.saved.show_ads, "Block ads") {
                    acts.push(Act::ShowAds(!self.saved.show_ads));
                }
            });
            line(ui, "Back up saves", "Copies your saves before OneLobby installs a mod. Find the copies on each game's Saves tab.", &mut |ui| {
                if switch(ui, !self.saved.no_save_backup, "Back up saves") {
                    acts.push(Act::SaveBackups(self.saved.no_save_backup));
                }
            });
            let mine = self.saved.account.is_some();
            let about = if mine { "On. Your friends, favorites, hidden games, theme and plugins are the same on every PC you add." } else { "Off. Set it up to have the same friends, favorites and theme on all your PCs. No email or password." };
            line(ui, "OneLobby account", about, &mut |ui| {
                if button(ui, icon::PERSON, if mine { "Manage" } else { "Set up" }, Kind::Plain).clicked() {
                    acts.push(Act::Ask(Dialog::Account));
                }
            });
            line(ui, "Startup animation", "Plays for a moment when OneLobby opens. Click to skip it.", &mut |ui| {
                if switch(ui, !self.saved.no_intro, "Startup animation") {
                    acts.push(Act::Intro(self.saved.no_intro));
                }
            });
            line(ui, "Mod sites", "Signs you out of Nexus Mods and the other sites inside OneLobby, and clears their cookies.", &mut |ui| {
                if button(ui, icon::DELETE, "Sign out", Kind::Plain).clicked() {
                    acts.push(Act::ForgetSites);
                }
            });
            line(ui, "OneLobby's folder", "Holds your settings and the original files that mods replaced. Remove your mods before deleting it.", &mut |ui| {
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
            Filter::Group(n) => !hidden && self.saved.groups.iter().any(|c| c.name == *n && c.games.contains(&g.id)),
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
                    _ if self.filter == Filter::Modded => "No game has mods from OneLobby yet. Open a game to browse its mods.",
                    _ if self.filter == Filter::Unplayed => "You've played everything here.",
                    _ if matches!(self.filter, Filter::Group(_)) => "This collection is empty. Press Change to put games in it.",
                    _ => "No games found. Install one from a store, or press Add game to pick one yourself.",
                };
                ui.add_space(80.0);
                ui.vertical_centered(|ui| ui.label(RichText::new(text).color(dim_color()).font(body(16.0))));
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
                Filter::Store(s) | Filter::Group(s) => s,
            };
            ui.label(RichText::new(name).font(bold(16.0)));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(4.0);
                if button(ui, icon::REFRESH, "", Kind::Plain).on_hover_text("Look for newly installed games").clicked() {
                    acts.push(Act::Rescan);
                }
                if let Some(g) = self.saved.groups.iter().find(|g| self.filter == Filter::Group(g.name.clone())) {
                    if button(ui, icon::EDIT, "Change", Kind::Plain).on_hover_text("Its name and the games in it").clicked() {
                        acts.push(Act::Ask(Dialog::Group { old: Some(g.name.clone()), name: g.name.clone(), games: g.games.clone(), sure: false }));
                    }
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
        ui.painter().rect_filled(rect, radius, raised_color());
        let art = self.pictures.get(&format!("icon:{}", g.id), 300, || g.icon.clone().map(Source::File));
        let small = rect.width() < 100.0;
        let spot = Rect::from_center_size(rect.center() - vec2(0.0, if small { 0.0 } else { rect.height() * 0.1 }), Vec2::splat(rect.width() * 0.5));
        match art {
            Some(t) => picture(ui, &t, spot, 6, 0.5),
            None => {
                ui.painter().text(spot.center(), Align2::CENTER_CENTER, icon::GAME, icons(rect.width() * 0.3), dim_color());
            }
        }
        if !small {
            let name = clipped(ui.painter(), &g.name, title(17.0), ink_color(), rect.width() - 24.0, 3);
            ui.painter().galley(pos2(rect.center().x - name.size().x / 2.0, rect.bottom() - rect.height() * 0.28), name, ink_color());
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
        ui.painter().rect_filled(rect, round, raised_color());
        let small = self.pictures.get(&format!("icon:{}", g.id), 300, || g.icon.clone().map(Source::File));
        let spot = Rect::from_center_size(rect.center() - vec2(0.0, 12.0), Vec2::splat(rect.height() * 0.42));
        match small {
            Some(t) => picture(ui, &t, spot, 6, 0.5),
            None => {
                ui.painter().text(spot.center(), Align2::CENTER_CENTER, icon::GAME, icons(rect.height() * 0.3), dim_color());
            }
        }
        let name = clipped(ui.painter(), &g.name, title(15.0), ink_color(), rect.width() - 20.0, 1);
        ui.painter().galley(pos2(rect.center().x - name.size().x / 2.0, rect.bottom() - 28.0), name, ink_color());
    }

    fn card(&mut self, ui: &mut Ui, g: &Game, width: f32, acts: &mut Vec<Act>) {
        let art_height = (width * 0.467).round();
        let (rect, resp) = ui.allocate_exact_size(vec2(width, art_height + 58.0), Sense::click());
        if !in_sight(ui, &resp, rect) {
            return;
        }
        ui.painter().rect_filled(rect, 8.0, card_color());
        self.paint_wide(ui, g, Rect::from_min_size(rect.min, vec2(width, art_height)));

        let play = Rect::from_center_size(pos2(rect.right() - 29.0, rect.bottom() - 29.0), Vec2::splat(34.0));
        let play_resp = ui.interact(play, ui.scope_id().with(("play", &g.id)), Sense::click());
        let over = resp.hovered() || play_resp.hovered() || resp.has_focus() || play_resp.has_focus();
        let edge = if over { Stroke::new(1.5, accent_color()) } else { Stroke::new(1.0, line_color()) };
        ui.painter().rect_stroke(rect, 8.0, edge, StrokeKind::Inside);
        ui.painter().rect(play, 6.0, if play_resp.hovered() { fire_color() } else { raised_color() }, Stroke::new(1.0, line_color()), StrokeKind::Inside);
        ui.painter().text(play.center(), Align2::CENTER_CENTER, icon::PLAY, icons(13.0), if play_resp.hovered() { Color32::WHITE } else { ink_color() });
        focus_ring(ui, &play_resp, play);

        let left = rect.left() + 12.0;
        let room = play.left() - left - 10.0;
        let name = clipped(ui.painter(), &g.name.to_uppercase(), bold(13.0), ink_color(), room, 1);
        ui.painter().galley(pos2(left, rect.bottom() - 48.0), name, ink_color());
        let time = if g.minutes > 0 { short_hours(g.minutes) } else { played_text(g) };
        ui.painter().text(pos2(left, rect.bottom() - 19.0), Align2::LEFT_CENTER, icon::GAME, icons(12.0), dim_color());
        let line = clipped(ui.painter(), &format!("{}  ·  {time}", g.store), body(12.0), dim_color(), room - 18.0, 1);
        ui.painter().galley(pos2(left + 18.0, rect.bottom() - 19.0 - line.size().y / 2.0), line, dim_color());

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
        ui.painter().rect_filled(rect, 10.0, card_color());
        let edge = Stroke::new(1.0, line_color());
        if let Some(t) = &hero {
            picture(ui, t, rect, 10, 0.3);
            let dark = bg_color().gamma_multiply(0.94);
            let none = Color32::TRANSPARENT;
            let left = Rect::from_min_max(rect.min, pos2(rect.left() + rect.width() * 0.65, rect.bottom()));
            fade(ui.painter(), left, [bg_color().gamma_multiply(0.6), none, none, bg_color().gamma_multiply(0.6)]);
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
                let name = clipped(ui.painter(), &g.name.to_uppercase(), title(34.0), ink_color(), rect.width() - 52.0, 2);
                ui.painter().galley(pos2(area.left(), area.bottom() - name.size().y), name, ink_color());
            }
        }
        let facts: Vec<String> =
            [played_text(g), hours_text(g.minutes), size_text(g.size), g.store.clone()].into_iter().filter(|s| !s.is_empty()).collect();
        ui.painter().text(pos2(rect.left() + 26.0, rect.bottom() - 84.0), Align2::LEFT_CENTER, facts.join("   ·   "), body(13.5), ink_color());

        let bar = Rect::from_min_max(pos2(rect.left() + 26.0, rect.bottom() - 62.0), pos2(rect.right() - 20.0, rect.bottom() - 18.0));
        // A separate child, so these buttons don't move where the next section starts.
        let mut child = ui.new_child(UiBuilder::new().max_rect(bar).layout(Layout::left_to_right(Align::Center)));
        let ui = &mut child;
        {
            let launch = launch_button(ui);
            self.pad_home = Some(launch.id);
            if launch.clicked() {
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
            if button(ui, icon::LIBRARY, "", Kind::Plain).on_hover_text("Put it in a collection").clicked() {
                acts.push(Act::Ask(Dialog::Groups { game: g.id.clone(), name: String::new() }));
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
                let newer = mine.iter().filter(|m| self.newer.contains_key(&m.id)).count();
                let count = if newer > 0 { format!("Installed ({})  ·  {}", mine.len(), plural(newer, "update")) } else { format!("Installed ({})", mine.len()) };
                if let Some(t) = choice(ui, self.tab, &[(Tab::Browse, "Browse mods"), (Tab::Installed, &count), (Tab::News, "News and leaks"), (Tab::Graphics, "Graphics"), (Tab::Trophies, "Achievements"), (Tab::Saves, "Saves"), (Tab::Shots, "Screenshots")]) {
                    acts.push(Act::Tab(t));
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let mods = matches!(self.tab, Tab::Browse | Tab::Installed) && profile.blocked.is_none();
                    if mods && profile.target.is_some() && button(ui, icon::DOWNLOAD, if ui.available_width() > 230.0 { "Install a downloaded mod" } else { "" }, Kind::Primary).on_hover_text("Install a mod you downloaded").clicked() {
                        acts.push(Act::PickMod(g.id.clone()));
                    }
                });
            });
            ui.add_space(4.0);
            match self.tab {
                Tab::Installed => self.installed(ui, &mine, acts),
                Tab::Saves => self.saves_tab(ui, &g, acts),
                Tab::Trophies => self.trophies_tab(ui, &g),
                Tab::Shots => if !self.off_note(ui, "shots") { self.shot_grid(ui, Some(&g.id), acts) },
                Tab::Browse => match profile.blocked {
                    Some(why) => note(ui, icon::SHIELD, accent_color(), why),
                    None => self.browse(ui, &profile, acts),
                },
                Tab::News => self.news_tab(ui, &g, acts),
                Tab::Graphics => self.graphics_tab(ui, &g, profile.blocked.is_some(), acts),
            }
            ui.add_space(20.0);
        });
    }

    fn news_tab(&self, ui: &mut Ui, g: &Game, acts: &mut Vec<Act>) {
        if self.off_note(ui, "news") {
            return;
        }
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
                ui.vertical_centered(|ui| ui.add(Spinner::new().size(26.0).color(accent_color())));
                return;
            }
        };
        let mut part = |ui: &mut Ui, head: &str, about: &str, list: &Result<Vec<news::Item>, String>, none: &str| {
            ui.label(RichText::new(head).font(title(20.0)));
            ui.label(RichText::new(about).color(dim_color()).font(body(13.0)));
            match list {
                Err(e) => {
                    note(ui, icon::WARNING, BAD, e);
                    if button(ui, icon::REFRESH, "Try again", Kind::Plain).clicked() {
                        acts.push(Act::LoadNews(g.id.clone()));
                    }
                }
                Ok(l) if l.is_empty() => note(ui, icon::NEWS, dim_color(), none),
                Ok(l) => {
                    for i in l {
                        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 70.0), Sense::click());
                        if !in_sight(ui, &resp, rect) {
                            continue;
                        }
                        ui.painter().rect(rect, 8.0, if resp.hovered() { raised_color() } else { card_color() }, Stroke::new(1.0, line_color()), StrokeKind::Inside);
                        let from = ui.painter().layout_no_wrap(format!("{}  ·  {}", i.site, if i.when > 0 { ago(i.when) } else { "recently".into() }), body(12.5), dim_color());
                        let (x, room) = (rect.left() + 16.0, rect.width() - 32.0);
                        ui.painter().galley(pos2(rect.right() - 16.0 - from.size().x, rect.top() + 13.0), from.clone(), dim_color());
                        let head = clipped(ui.painter(), &i.title, bold(14.5), ink_color(), room - from.size().x - 20.0, 1);
                        ui.painter().galley(pos2(x, rect.top() + 11.0), head, ink_color());
                        let text = clipped(ui.painter(), &i.summary, body(13.0), dim_color(), room, 1);
                        ui.painter().galley(pos2(x, rect.top() + 39.0), text, dim_color());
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

    /// Asks for a resolution and quality, and answers with an FPS estimate and the settings to use.
    fn best_settings(&mut self, ui: &mut Ui, g: &Game) {
        let monitor = ui.input(|i| i.viewport().monitor_size).map_or(1080.0, |s| s.y * ui.ctx().pixels_per_point());
        let own = if monitor >= 2000.0 { Screen::Uhd } else if monitor >= 1300.0 { Screen::Qhd } else { Screen::Hd };
        let screen = *self.screen.get_or_insert(own);
        let (gpu, cpu) = (self.pc.gpu.clone(), self.pc.cpu.clone());
        let name = |q: Quality| match q {
            Quality::Low => "Low",
            Quality::Medium => "Medium",
            Quality::High => "High",
            Quality::Ultra => "Highest",
        };
        Frame::new().fill(card_color()).stroke(Stroke::new(1.0, line_color())).corner_radius(8.0).inner_margin(Margin::symmetric(18, 14)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new("Best settings for your PC").font(title(20.0)));
            ui.label(RichText::new(format!("{}  ·  {}", system::short_gpu(&gpu), cpu)).color(dim_color()).font(body(13.0)));
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.allocate_ui_with_layout(vec2(150.0, 34.0), Layout::left_to_right(Align::Center), |ui| {
                    ui.set_min_width(150.0);
                    ui.label("I want to play at");
                });
                if let Some(s) = choice(ui, screen, &[(Screen::Hd, "1080p"), (Screen::Qhd, "1440p"), (Screen::Uhd, "4K")]) {
                    self.screen = Some(s);
                }
            });
            let known = fps::source(&g.name).is_some() && fps::knows_card(&gpu);
            if known {
                ui.horizontal(|ui| {
                    ui.allocate_ui_with_layout(vec2(150.0, 34.0), Layout::left_to_right(Align::Center), |ui| {
                        ui.set_min_width(150.0);
                        ui.label("With settings on");
                    });
                    let list = fps::QUALITIES.map(|q| (q, name(q)));
                    if let Some(q) = choice(ui, self.quality, &list) {
                        self.quality = q;
                    }
                    if fps::can_upscale(&g.name) {
                        ui.add_space(14.0);
                        if switch(ui, self.upscale, "DLSS or FSR") {
                            self.upscale = !self.upscale;
                        }
                        ui.add_space(4.0);
                        ui.label(RichText::new("DLSS or FSR").color(dim_color()));
                    }
                });
            }
            ui.add_space(6.0);
            let screen = self.screen.unwrap_or(screen);
            let up = self.upscale && fps::can_upscale(&g.name);
            match fps::estimate(&g.name, &gpu, &cpu, screen, self.quality, up) {
                Some(e) => {
                    let color = if e.average >= 60 { GOOD } else if e.average >= 40 { accent_color() } else { BAD };
                    ui.horizontal(|ui| {
                        let range = if e.low == e.average { e.average.to_string() } else { format!("{} to {}", e.low, e.average) };
                        let range = if e.at_least { format!("{} FPS or more", e.average) } else { format!("{range} FPS") };
                        ui.label(RichText::new(format!("About {range}")).font(title(30.0)).color(color));
                        ui.add_space(8.0);
                        let feel = match e.average {
                            90.. => "Very smooth",
                            60..90 => "Smooth",
                            40..60 => "Playable",
                            30..40 => "A bit choppy",
                            _ => "Too slow to enjoy",
                        };
                        ui.label(RichText::new(feel).font(bold(15.0)).color(color));
                    });
                    let mut why = vec![if e.measured { "Measured on your exact graphics card." } else { "Worked out from tests of similar graphics cards." }.to_string()];
                    if e.at_least {
                        why.push(if e.rays { "Only the highest settings with ray tracing were tested, so you should get more than this." } else { "Only the highest settings were tested, so this is a careful guess and you may well get more." }.into());
                    } else if e.low < e.average {
                        why.push("The first number is for busy scenes.".into());
                    }
                    if e.capped {
                        why.push(format!("The game stopped at {} FPS in the test.", e.average));
                    }
                    if e.cpu_bound {
                        why.push("Your processor is the limit here, so lower graphics settings won't help much.".into());
                    }
                    if !e.cpu_known {
                        why.push("OneLobby has no tests of your processor, so it could be lower.".into());
                    }
                    why.push("Real FPS changes with game updates, drivers, mods and where you are in the game.".into());
                    ui.add(Label::new(RichText::new(why.join(" ")).color(dim_color()).font(body(13.0))).wrap());
                    if let Some((q, up, b)) = fps::best(&g.name, &gpu, &cpu, screen, 60) {
                        let how = format!("{}{}", name(q), if up { " with DLSS or FSR on Quality" } else { "" });
                        let text = if b.average >= 60 { format!("Best for a smooth 60 FPS: {how}, about {}{} FPS.", b.average, if b.at_least { " or more" } else { "" }) } else if b.at_least { format!("For the most FPS, use {how}: about {} or more. If it's still not smooth, turn on DLSS or FSR.", b.average) } else { format!("60 FPS isn't likely at this resolution. The closest is {how}, about {} FPS. A lower resolution helps most.", b.average) };
                        ui.add_space(4.0);
                        note(ui, icon::DONE, GOOD, &text);
                    }
                }
                None => {
                    let text = if fps::source(&g.name).is_none() { "OneLobby doesn't have FPS tests for this game yet, so there's no estimate. The tips below still help." } else { "OneLobby doesn't have tests of your graphics card yet, so there's no estimate. The tips below still help." };
                    note(ui, icon::SPEED, dim_color(), text);
                }
            }
            ui.add_space(8.0);
            let (own, tips) = fps::tips(&g.name, self.pc.gpu_memory);
            ui.label(RichText::new(if own { "What to set in this game" } else { "General tips. There are none for this game in particular yet." }).font(bold(15.0)));
            for t in tips {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(icon::TIP).font(icons(13.0)).color(accent_color()));
                    let (what, how) = t.split_once(": ").unwrap_or(("", &t));
                    let mut job = text::LayoutJob::default();
                    if !what.is_empty() {
                        job.append(&format!("{what}: "), 0.0, TextFormat { font_id: bold(14.0), color: ink_color(), ..Default::default() });
                    }
                    job.append(how, 0.0, TextFormat { font_id: body(14.0), color: ink_color(), ..Default::default() });
                    ui.add(Label::new(job).wrap());
                });
            }
            if let Some(s) = fps::source(&g.name) {
                ui.add_space(4.0);
                ui.label(RichText::new(format!("Test results: {s}. Graphics card ranking: Tom's Hardware.")).color(dim_color()).font(body(12.0)));
            }
        });
        ui.add_space(8.0);
    }

    fn graphics_tab(&mut self, ui: &mut Ui, g: &Game, blocked: bool, acts: &mut Vec<Act>) {
        self.off_note(ui, "presets");
        self.best_settings(ui, g);
        if blocked {
            return note(ui, icon::SHIELD, accent_color(), "This is an online game that checks its files, so OneLobby doesn't touch its settings. Change them inside the game.");
        }
        ui.label(RichText::new("Set it for me").font(title(20.0)));
        let undo = graphics::can_undo(&self.data, &g.id);
        if let Err(why) = graphics::find(g) {
            return note(ui, icon::SETTINGS, dim_color(), &why);
        }
        let strong = self.pc.gpu_memory >= 10 * 1_073_741_824;
        let cards = [
            (Preset::Fps, icon::SPEED, "Best FPS", "Turns down shadows, reflections and other effects that cost the most speed. The game looks plainer but runs smoother."),
            (Preset::Looks, icon::LOOKS, "Best looks", if strong { "Turns quality up as far as makes sense, with ray tracing where the game has it. It will run slower." } else { "Turns quality up as far as makes sense. It will run slower. Ray tracing stays as you set it, because it's too heavy for this graphics card." }),
        ];
        for (preset, glyph, name, about) in cards {
            Frame::new().fill(card_color()).stroke(Stroke::new(1.0, line_color())).corner_radius(8.0).inner_margin(Margin::symmetric(18, 14)).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(glyph).font(icons(24.0)).color(accent_color()));
                    ui.add_space(6.0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if button(ui, icon::DONE, "Use this", Kind::Primary).clicked() {
                            acts.push(Act::Preset(g.id.clone(), Some(preset)));
                        }
                        ui.with_layout(Layout::top_down(Align::Min), |ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            ui.label(RichText::new(name).font(bold(15.5)));
                            ui.add(Label::new(RichText::new(about).color(dim_color()).font(body(13.0))).wrap());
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
            ui.label(RichText::new("OneLobby keeps a copy of your settings first, so you can always go back.").color(dim_color()).font(body(13.0)));
        }
    }

    fn installed(&self, ui: &mut Ui, mods: &[InstalledMod], acts: &mut Vec<Act>) {
        if mods.is_empty() {
            ui.add_space(30.0);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new("No mods installed from OneLobby yet.").color(dim_color()).font(body(15.0)));
                ui.label(RichText::new("Download one, then drop the file on this window.").color(dim_color()));
            });
        }
        self.off_note(ui, "mods");
        for m in mods.iter().rev() {
            Frame::new().fill(card_color()).corner_radius(8.0).inner_margin(Margin::symmetric(16, 12)).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if button(ui, icon::DELETE, "Remove", Kind::Danger).clicked() {
                            acts.push(Act::AskRemove(m.id.clone(), m.name.clone()));
                        }
                        if button(ui, icon::FOLDER, "", Kind::Plain).on_hover_text("Open the mod's folder").clicked() {
                            acts.push(Act::Folder(m.root.clone()));
                        }
                        if switch(ui, !m.off, &m.name) {
                            acts.push(Act::ModOn(m.id.clone(), m.off));
                        }
                        ui.add_space(4.0);
                        let newer = self.newer.get(&m.id).filter(|_| !m.off);
                        if newer.is_some_and(|_| button(ui, icon::DOWNLOAD, "Update", Kind::Primary).clicked()) {
                            acts.push(Act::GetNewer(m.id.clone()));
                        }
                        ui.with_layout(Layout::top_down(Align::Min), |ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            ui.add(Label::new(RichText::new(&m.name).font(bold(15.0)).color(if m.off { dim_color() } else { ink_color() })).truncate());
                            let files = plural(m.files.len(), "file");
                            ui.label(RichText::new(format!("{}  ·  {files}  ·  installed {}{}", m.source, ago(m.installed_at), if m.off { "  ·  off" } else { "" })).color(dim_color()).font(body(13.0)));
                            if let Some(n) = newer {
                                ui.label(RichText::new(format!("Version {} is out.{}", n.version, if m.version.is_empty() { String::new() } else { format!(" You have {}.", m.version) })).color(GOOD).font(body(13.0)));
                            }
                        });
                    });
                });
            });
        }
    }

    fn browse(&mut self, ui: &mut Ui, profile: &Profile, acts: &mut Vec<Act>) {
        self.off_note(ui, "mods");
        self.off_note(ui, "sites");
        if let Some(text) = profile.note {
            note(ui, icon::SHIELD, accent_color(), text);
        }
        let name = if let View::Game(id) = &self.view { self.game(id).map(|g| g.name.clone()) } else { None };
        if !profile.links.is_empty() || profile.target.is_some() {
            ui.horizontal_wrapped(|ui| {
                for (name, url) in &profile.links {
                    if button(ui, icon::OPEN, &format!("Open {name}"), Kind::Plain).clicked() {
                        acts.push(Act::Link(url.clone()));
                    }
                }
                if let Some(name) = name.filter(|_| profile.target.is_some()) {
                    if button(ui, icon::SEARCH, "Other websites", Kind::Plain).on_hover_text("Search the web for mods, or go to any site").clicked() {
                        acts.push(Act::Go(format!("{name} mods")));
                    }
                }
            });
        }
        let time = ui.input(|i| i.time);
        let Some(b) = &mut self.browser else { return };
        if b.profile.search != Some(Search::Modrinth) {
            let options: &[(bool, &str)] = if profile.search.is_some() { &[(true, "No login needed"), (false, "Nexus Mods (login)")] } else { &[(true, "No login needed")] };
            let picked = ui.horizontal(|ui| choice(ui, b.open, options)).inner;
            if let Some(open) = picked {
                acts.push(Act::Open(open));
            }
        }
        let Some(how) = (if b.open { Some(Search::Free) } else { profile.search }) else { return };
        let site = match how {
            Search::Modrinth => "Modrinth",
            Search::Free => "mods",
            _ => "Nexus Mods",
        };
        if how == Search::Free && !b.loading && b.error.is_none() && b.page.mods.is_empty() && b.words.trim().is_empty() {
            ui.add_space(30.0);
            let text = if profile.links.is_empty() { "I found no mods for this game that work without a login." } else { "Nothing to list here for this game. The sites above need no login either." };
            ui.vertical_centered(|ui| ui.label(RichText::new(text).color(dim_color()).font(body(15.0))));
            return;
        }
        // A game Nexus doesn't know needs one plain sentence, not an empty search form.
        if how == Search::NexusByName && !b.loading && b.error.is_none() && b.page.total == 0 && b.words.trim().is_empty() {
            ui.add_space(30.0);
            ui.vertical_centered(|ui| ui.label(RichText::new(if profile.links.is_empty() { "The sites OneLobby knows have no mods for this game." } else { "Nexus Mods doesn't have this game. Try the sites above." }).color(dim_color()).font(body(15.0))));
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
            let place = if b.page.from.is_empty() { site.to_string() } else { b.page.from.clone() };
            ui.label(RichText::new(format!("{count} on {place}. Click one to read about it.")).color(dim_color()).font(body(13.0)));
        }

        let slow = time - b.asked_at > 4.0;
        let (mods, loading, error, more) = (b.page.mods.clone(), b.loading, b.error.clone(), if b.open { b.page.more } else { b.page.next < b.page.total });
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
                            _ if matches!(m.grab, Some(Grab::Workshop(_))) => Some(Act::InSteam(m.url.clone())),
                            _ if profile.target.is_none() => None,
                            (View::Game(id), _) if m.grab.is_some() => Some(Act::Grab(id.clone(), m.clone())),
                            _ if how == Search::Free => Some(Act::Link(m.url.clone())),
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
                ui.add(Spinner::new().size(26.0).color(accent_color()));
                if slow {
                    ui.label(RichText::new(format!("{site} is slow to answer right now. Still waiting.")).color(dim_color()));
                }
            });
        } else if mods.is_empty() {
            ui.add_space(30.0);
            ui.vertical_centered(|ui| ui.label(RichText::new("No mods match that search.").color(dim_color()).font(body(15.0))));
        } else if more {
            ui.add_space(4.0);
            if button(ui, "", "Show more", Kind::Plain).clicked() {
                acts.push(Act::More);
            }
        }
    }

    fn mod_card(&mut self, ui: &mut Ui, m: &catalog::Mod, width: f32, install: Option<Act>, acts: &mut Vec<Act>) {
        let (rect, resp) = ui.allocate_exact_size(vec2(width, 134.0), Sense::click());
        if !in_sight(ui, &resp, rect) {
            return;
        }
        ui.painter().rect_filled(rect, 8.0, if resp.hovered() { raised_color() } else { card_color() });
        let art = Rect::from_min_size(rect.min + vec2(8.0, 8.0), vec2(118.0, 118.0));
        ui.painter().rect_filled(art, 5.0, raised_color());
        let web = m.image.clone();
        match web.as_ref().and_then(|u| self.pictures.get(&format!("web:{u}"), 300, || Some(Source::Web(u.clone())))) {
            Some(t) => picture(ui, &t, art, 5, 0.5),
            None => {
                ui.painter().text(art.center(), Align2::CENTER_CENTER, icon::MODS, icons(24.0), dim_color());
            }
        }
        let x = art.right() + 12.0;
        let room = rect.right() - x - 12.0;
        let name = clipped(ui.painter(), &m.name, bold(14.5), ink_color(), room, 1);
        ui.painter().galley(pos2(x, rect.top() + 9.0), name, ink_color());
        let line = clipped(ui.painter(), &if m.downloads > 0 { format!("{}  ·  {} downloads", m.author, count_text(m.downloads)) } else { m.author.clone() }, body(12.0), dim_color(), room, 1);
        ui.painter().galley(pos2(x, rect.top() + 30.0), line, dim_color());
        let about = clipped(ui.painter(), &m.summary, body(12.5), ink_color(), room, 2);
        ui.painter().galley(pos2(x, rect.top() + 50.0), about, ink_color());
        focus_ring(ui, &resp, rect);
        let label = m.name.clone();
        resp.widget_info(move || WidgetInfo::labeled(Role::Link, true, &label));
        if let Some(act) = install {
            let spot = Rect::from_min_max(pos2(rect.right() - 170.0, rect.bottom() - 42.0), rect.max - vec2(8.0, 8.0));
            let (glyph, label) = match (&act, &m.grab) {
                (Act::InSteam(_), _) => (icon::OPEN, "Get in Steam"),
                (Act::Link(url), None) if !url.contains("nexusmods.com") => (icon::OPEN, "Open page"),
                _ => (icon::DOWNLOAD, "Install"),
            };
            let mut child = ui.new_child(UiBuilder::new().max_rect(spot).layout(Layout::right_to_left(Align::Center)));
            if button(&mut child, glyph, label, Kind::Primary).clicked() {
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
                if !in_sight(ui, &resp, rect) {
                    continue;
                }
                ui.painter().rect_filled(rect, 8.0, if resp.hovered() { raised_color() } else { card_color() });
                self.paint_cover(ui, g, Rect::from_min_size(rect.min + vec2(10.0, 7.0), vec2(35.0, 52.0)), 4);
                let count = self.saved.mods.iter().filter(|m| m.game_id == g.id).count();
                let (glyph, color, status) = if p.blocked.is_some() {
                    (icon::SHIELD, dim_color(), "Online game, mods are off".to_string())
                } else if count > 0 {
                    (icon::DONE, GOOD, format!("{count} installed"))
                } else {
                    (icon::MODS, accent_color(), "Browse mods".to_string())
                };
                let mut sites: Vec<&str> = p.links.iter().map(|l| l.0.as_str()).collect();
                match p.search {
                    Some(Search::Free) => {}
                    Some(Search::Nexus(_)) => sites.push("Nexus Mods"),
                    Some(Search::Modrinth) => sites.push("Modrinth"),
                    Some(Search::NexusByName) => sites.push("Checks Nexus Mods when opened"),
                    None => {}
                }
                let waiting = self.saved.mods.iter().filter(|m| m.game_id == g.id && self.newer.contains_key(&m.id)).count();
                let (glyph, color, status) = if waiting > 0 { (icon::DOWNLOAD, GOOD, format!("{} waiting", plural(waiting, "update"))) } else { (glyph, color, status) };
                let status = ui.painter().layout_no_wrap(status, bold(13.0), color);
                let sx = rect.right() - 16.0 - status.size().x;
                let room = sx - rect.left() - 100.0;
                let name = clipped(ui.painter(), &g.name, bold(15.0), ink_color(), room, 1);
                ui.painter().galley(rect.min + vec2(58.0, 13.0), name, ink_color());
                let from = if sites.is_empty() { g.store.clone() } else { format!("{}  ·  {}", g.store, sites.join(", ")) };
                let from = clipped(ui.painter(), &from, body(12.5), dim_color(), room, 1);
                ui.painter().galley(rect.min + vec2(58.0, 35.0), from, dim_color());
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
            ui.label(RichText::new("Mod sites").font(title(22.0)));
            ui.add(Label::new(RichText::new("These are well known. You can open any other website too. To install a mod, start from the game's page.").color(dim_color())).wrap());
            self.address_box(ui, 420.0, acts);
            for s in &catalog::SITES {
                Frame::new().fill(card_color()).corner_radius(8.0).inner_margin(Margin::symmetric(16, 10)).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if button(ui, icon::OPEN, "Open", Kind::Plain).clicked() {
                                acts.push(Act::Link(s.url.into()));
                            }
                            ui.with_layout(Layout::top_down(Align::Min), |ui| {
                                ui.spacing_mut().item_spacing.y = 2.0;
                                ui.label(RichText::new(s.name).font(bold(14.5)));
                                ui.add(Label::new(RichText::new(s.about).color(dim_color()).font(body(13.0))).truncate());
                            });
                        });
                    });
                });
            }
            ui.add_space(20.0);
        });
    }

    // ------------------------------------------------------------ mod sites

    fn address_box(&mut self, ui: &mut Ui, width: f32, acts: &mut Vec<Act>) {
        let resp = look::field(ui, icon::SEARCH, "address", &mut self.address, "Search or type a web address", width, 2000);
        if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) && !self.address.trim().is_empty() {
            acts.push(Act::Go(self.address.clone()));
        }
    }

    fn web_page(&mut self, ui: &mut Ui, game: Option<String>, acts: &mut Vec<Act>) {
        let site = catalog::page_name(&self.web_url).unwrap_or("");
        let known = !site.is_empty();
        let reading = known && (site == "Steam" || catalog::site_for(&self.web_url).is_none());
        let g = game.as_ref().and_then(|id| self.game(id)).cloned();
        ui.horizontal(|ui| {
            let (label, to) = match &g {
                Some(g) => (clip_text(&g.name, 26), View::Game(g.id.clone())),
                None if self.web_from == View::Free => ("Free games".into(), View::Free),
                None if self.web_from == View::Clients => ("Fan clients".into(), View::Clients),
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
            if site != "Nexus Mods" && self.downloading.is_empty() {
                let (label, hint) = if self.saved.show_ads { ("Ads shown", "Block ads on these sites") } else { ("Ads blocked", "Site not working? Click to show its ads and load it again") };
                if button(ui, icon::BLOCK, label, Kind::Plain).on_hover_text(hint).clicked() {
                    acts.push(Act::ShowAds(!self.saved.show_ads));
                }
            }
            if site == "Steam Workshop" && button(ui, icon::OPEN, "Open in Steam", Kind::Plain).clicked() {
                acts.push(Act::InSteam(self.web_url.clone()));
            }
            ui.add_space(4.0);
            let width = (ui.available_width() * 0.5).clamp(120.0, 320.0);
            self.address_box(ui, width, acts);
            ui.add_space(6.0);
            if known {
                ui.label(RichText::new(icon::SHIELD).font(icons(14.0)).color(GOOD));
                ui.add(Label::new(RichText::new(site).font(bold(14.0))).truncate());
            } else {
                // The end of an address says whose it is, so that is the part that always stays.
                let host = catalog::host_of(&self.web_url).unwrap_or_default();
                let cut = host.len().saturating_sub(34);
                let shown = if cut > 0 { format!("…{}", &host[cut..]) } else { host };
                ui.label(RichText::new("\u{E774}").font(icons(14.0)).color(dim_color()));
                ui.add(Label::new(RichText::new(shown).font(bold(14.0))).truncate());
            }
        });
        ui.horizontal(|ui| {
            let can = g.as_ref().is_some_and(|g| catalog::profile(g).target.is_some());
            let (glyph, color, text): (_, _, String) = match (self.downloading.is_empty(), site) {
                (false, _) => (icon::DOWNLOAD, accent_color(), "OneLobby checks it when it's done. Stay on this page until then.".into()),
                (_, "Epic Games") => (icon::GIFT, dim_color(), "Sign in with your own Epic account and press Get. The game is then yours to keep.".into()),
                _ if reading => (icon::NEWS, dim_color(), "You're reading the news.".into()),
                (_, "Steam Workshop") => (icon::DOWNLOAD, dim_color(), "Press Subscribe and Steam installs it. You may need to sign in, or use Open in Steam.".into()),
                (_, "Nexus Mods") if can => (icon::DOWNLOAD, dim_color(), "Press Manual download. OneLobby checks and installs it for you. Nexus asks you to sign in first.".into()),
                _ if can && !known => {
                    (icon::WARNING, accent_color(), "OneLobby doesn't know this site, so only download what you trust. It shows you the mod before installing it.".into())
                }
                _ if can && catalog::site_for(&self.web_url).is_some_and(|s| s.ask_first) => {
                    (icon::WARNING, accent_color(), "Press the mod's own download button. Big Download or Install boxes are often ads. OneLobby shows you what the mod changes first.".into())
                }
                _ if can => (icon::DOWNLOAD, dim_color(), "Press the site's download button. OneLobby checks and installs the mod for you.".into()),
                _ if g.is_some() => (icon::SHIELD, dim_color(), "Mods for this game can't be installed from OneLobby.".into()),
                _ => (icon::SHIELD, dim_color(), "To install a mod, open this site from a game's page instead.".into()),
            };
            ui.label(RichText::new(glyph).font(icons(14.0)).color(color));
            ui.add(Label::new(RichText::new(text).color(color).font(body(13.0))).truncate());
        });
        if let Some((what, _)) = &self.outside {
            ui.horizontal(|ui| {
                ui.label(RichText::new(icon::OPEN).font(icons(14.0)).color(accent_color()));
                ui.label(RichText::new(format!("This page wants to open {}. If you didn't click a link to it, it's an ad.", clip_text(what, 40))).font(body(13.0)));
                if button(ui, "", "Open", Kind::Plain).clicked() {
                    acts.push(Act::Outside(true));
                }
                if button(ui, "", "Ignore", Kind::Plain).clicked() {
                    acts.push(Act::Outside(false));
                }
            });
        }
        for (_, p) in &self.downloading {
            download_bar(ui, p);
            ui.add_space(4.0);
        }
        let mut room = ui.available_rect_before_wrap();
        room.max.x += 16.0;
        room.min.x -= 24.0;
        ui.painter().rect_filled(room, 0.0, card_color());
        // The site covers everything drawn below it, so leave a strip for messages.
        if self.toast.is_some() {
            room.max.y -= 84.0;
        }
        self.web_room = Some(room);
    }

    fn place_web(&mut self, ctx: &Context, frame: &eframe::Frame) {
        let covered = self.dialog.is_some() || self.busy.is_some();
        #[cfg(feature = "dev")]
        let covered = covered || self.desk.open;
        let room = self.web_room.take().filter(|_| !covered);
        if self.web.is_none() && room.is_some() && matches!(self.view, View::Web(_)) {
            let (send, wake) = (self.send.clone(), ctx.clone());
            let tell = move |e| {
                let _ = send.send(Msg::Web(e));
                wake.request_repaint();
            };
            match Web::open(frame, &self.data, &self.web_url, !self.saved.show_ads, tell) {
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
            self.off_note(ui, "friends");
            ui.add_space(4.0);
            if self.friends_lost {
                note(ui, icon::WARNING, BAD, "The friends server doesn't know this copy of OneLobby any more. You can set up friends again and get a new code.");
                if button(ui, icon::REFRESH, "Set up again", Kind::Primary).clicked() {
                    acts.push(Act::Friends(Ask::Forget));
                }
                return;
            }
            if self.saved.friends_key.is_none() {
                return self.friends_welcome(ui, acts);
            }
            if let Some(t) = &self.trouble {
                note(ui, icon::WARNING, BAD, &format!("{t} OneLobby keeps trying."));
            }
            let Some(c) = self.circle.clone() else {
                if self.trouble.is_none() {
                    ui.add_space(30.0);
                    ui.vertical_centered(|ui| ui.add(Spinner::new().size(26.0).color(accent_color())));
                }
                return;
            };
            self.friends_me(ui, &c, acts);
            let person = |ui: &mut Ui, p: &Person, about: &str, color: Color32, acts: &mut Vec<Act>, buttons: &[(&str, &str, Kind, Act2)]| {
                Frame::new().fill(card_color()).corner_radius(8.0).inner_margin(Margin::symmetric(16, 10)).show(ui, |ui| {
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
                                ui.add(Label::new(RichText::new(about).color(if color == GOOD { GOOD } else { dim_color() }).font(body(13.0))).truncate());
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
                    person(ui, p, "wants to be friends", accent_color(), acts, &[
                        (icon::DONE, "Accept", Kind::Primary, |p| send("accept", p, format!("You and {} are friends.", p.name))),
                        ("", "Decline", Kind::Plain, |p| send("remove", p, "Request declined.".into())),
                        (icon::BLOCK, "", Kind::Danger, block),
                    ]);
                }
            }
            self.find_people(ui, acts);
            let online = c.friends.iter().filter(|p| p.online).count();
            head(ui, if c.friends.is_empty() { "Your friends".into() } else { format!("Your friends ({online} of {} online)", c.friends.len()) });
            if c.friends.is_empty() {
                ui.label(RichText::new("Nobody here yet. Send your code to a friend, or type theirs above.").color(dim_color()));
            }
            for p in &c.friends {
                let about = match (p.online, p.playing.as_str()) {
                    (false, _) => "Offline".to_string(),
                    (true, "") => "Online".into(),
                    (true, game) => format!("Playing {game}"),
                };
                let mut buttons: Vec<(&str, &str, Kind, Act2)> = vec![
                    (icon::DELETE, "", Kind::Plain, |p| Act::Ask(Dialog::Sure {
                        title: format!("Remove {}?", p.name),
                        text: "You won't see each other in OneLobby any more. You can add each other again later.",
                        yes: "Remove friend",
                        ask: ask_for("remove", p, format!("{} is removed.", p.name)),
                    })),
                    (icon::BLOCK, "", Kind::Danger, block),
                ];
                // Only when this PC has the same game and that game takes a code.
                if self.join_with(p).is_some() {
                    buttons.insert(0, (icon::PLAY, "Join", Kind::Primary, |p| Act::Join(p.id)));
                }
                person(ui, p, &about, if p.online { GOOD } else { line_color() }, acts, &buttons);
            }
            if !c.sent.is_empty() {
                head(ui, "Waiting for an answer".into());
                for p in &c.sent {
                    person(ui, p, "hasn't answered yet", line_color(), acts, &[("", "Take back", Kind::Plain, |p| send("remove", p, "Request taken back.".into()))]);
                }
            }
            if !c.blocked.is_empty() {
                head(ui, "Blocked".into());
                for p in &c.blocked {
                    person(ui, p, "can't add you", BAD, acts, &[("", "Unblock", Kind::Plain, |p| send("unblock", p, format!("{} is unblocked.", p.name)))]);
                }
            }
            head(ui, "Privacy".into());
            ui.add(Label::new(RichText::new(SHARED).color(dim_color())).wrap());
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
            return note(ui, icon::CLOCK, accent_color(), "Friends isn't switched on yet. It's coming in an update.");
        }
        ui.horizontal(|ui| {
            let resp = look::field(ui, icon::PERSON, "my-name", &mut self.my_name, "Pick a name people will see", 300.0, 24);
            ui.add_space(8.0);
            let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            let ready = !self.my_name.trim().is_empty() && !self.friends_busy;
            let clicked = ui.add_enabled_ui(ready, |ui| button(ui, icon::FRIENDS, "Turn on friends", Kind::Primary).clicked()).inner;
            if ready && (enter || clicked) {
                acts.push(Act::Friends(Ask::Join(self.my_name.trim().into(), None)));
            }
            if self.friends_busy {
                ui.add(Spinner::new().size(20.0).color(accent_color()));
            }
        });
        ui.add_space(8.0);
        note(ui, icon::SHIELD, GOOD, SHARED);
    }

    /// My name, my code, and the box for adding someone.
    fn friends_me(&mut self, ui: &mut Ui, c: &Circle, acts: &mut Vec<Act>) {
        Frame::new().fill(card_color()).corner_radius(8.0).inner_margin(Margin::symmetric(16, 14)).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Your code").color(dim_color()));
                ui.label(RichText::new(code_text(&c.code)).font(title(24.0)).color(accent_color()));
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
            note(ui, icon::HIDE, accent_color(), "You appear offline. Friends can't see that you're here or what you're playing.");
        }
    }

    // ------------------------------------------------------------ games added by hand

    fn edit_dialog(&mut self, ctx: &Context, acts: &mut Vec<Act>) {
        if self.busy.is_some() {
            return;
        }
        let Some(Dialog::Edit(e)) = &mut self.dialog else { return };
        let frame = Frame::new().fill(side_color()).stroke(Stroke::new(1.0, line_color())).corner_radius(12.0).inner_margin(24.0);
        let shown = Modal::new(Id::unique("edit")).frame(frame).backdrop_color(Color32::from_black_alpha(170)).show(ctx, |ui| {
            ui.set_width(480.0);
            ui.label(RichText::new("Which game is this?").font(title(21.0)));
            ui.add(Label::new(RichText::new("Pick the right one to get its artwork, news, mods and graphics presets.").color(dim_color())).wrap());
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
                    ui.painter().rect_filled(rect, 6.0, if on || resp.hovered() { raised_color() } else { card_color() });
                    let y = rect.center().y;
                    if on {
                        ui.painter().text(pos2(rect.left() + 12.0, y), Align2::LEFT_CENTER, icon::DONE, icons(14.0), accent_color());
                    }
                    let text = clipped(ui.painter(), label, if on { bold(14.0) } else { body(14.0) }, ink_color(), rect.width() - 50.0, 1);
                    ui.painter().galley(pos2(rect.left() + 38.0, y - text.size().y / 2.0), text, ink_color());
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
                        ui.vertical_centered(|ui| ui.add(Spinner::new().size(24.0).color(accent_color())));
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
                    ui.add(Label::new(RichText::new(file_name(c)).color(dim_color())).truncate());
                }
            });
            ui.horizontal(|ui| {
                if button(ui, icon::FOLDER, "Game folder", Kind::Plain).on_hover_text("Where mods for this game go").clicked() {
                    acts.push(Act::PickRoot);
                }
                let place = e.root.as_ref().map_or("Not known. Mods can't be installed until you pick it.".into(), |r| r.display().to_string());
                ui.add(Label::new(RichText::new(place).color(dim_color())).truncate());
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
        let frame = Frame::new().fill(side_color()).stroke(Stroke::new(1.0, line_color())).corner_radius(12.0).inner_margin(24.0);
        let shown = Modal::new(Id::unique("surprise")).frame(frame).backdrop_color(Color32::from_black_alpha(170)).show(ctx, |ui| {
            ui.set_width(330.0);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new("How about this one?").font(title(21.0)));
                ui.add_space(8.0);
                let (rect, _) = ui.allocate_exact_size(vec2(200.0, 300.0), Sense::hover());
                self.paint_cover(ui, &g, rect, 8);
                ui.add_space(8.0);
                ui.add(Label::new(RichText::new(&g.name).font(bold(16.0))).truncate());
                ui.label(RichText::new(format!("{}  ·  {}", g.store, played_text(&g))).color(dim_color()).font(body(13.0)));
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
                .frame(Frame::new().fill(side_color()).stroke(Stroke::new(1.0, line_color())).corner_radius(12.0).inner_margin(24.0))
                .backdrop_color(Color32::from_black_alpha(170))
        };
        if let Some(text) = &self.busy {
            modal("busy").show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.add(Spinner::new().size(22.0).color(accent_color()));
                    ui.label(RichText::new(text).font(bold(15.0)));
                });
                if let Some(p) = &self.progress {
                    ui.add_space(6.0);
                    ui.set_width(420.0);
                    download_bar(ui, p);
                }
            });
            return;
        }
        let shown = match &self.dialog {
            None | Some(Dialog::Surprise(_) | Dialog::Edit(_) | Dialog::Account | Dialog::Findable | Dialog::Groups { .. } | Dialog::Group { .. } | Dialog::Shot { .. } | Dialog::Client(_) | Dialog::ManageClient(_) | Dialog::DropClient(_) | Dialog::Arrived(..) | Dialog::PartyGame(_)) => return,
            Some(Dialog::DropItem { id, name }) => modal("drop-item").show(ctx, |ui| {
                ui.set_width(420.0);
                ui.label(RichText::new(format!("Take {name} off this PC?")).font(title(21.0)));
                ui.add(Label::new("This deletes the game's own folder, with any saves it keeps in there. You can get the game again from the store, but not those saves.").wrap());
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if button(ui, icon::DELETE, "Delete it", Kind::Danger).clicked() {
                        acts.push(Act::DropItem(id.clone()));
                    }
                    if button(ui, "", "Keep it", Kind::Plain).clicked() {
                        acts.push(Act::Close);
                    }
                });
            }),
            Some(Dialog::WhatsNew) => modal("new").show(ctx, |ui| {
                ui.set_width(480.0);
                let notes = patch_notes();
                let Some((version, lines)) = notes.first() else { return };
                ui.label(RichText::new(format!("What's new in OneLobby {version}")).font(title(21.0)));
                ui.add_space(4.0);
                note_lines(ui, lines);
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if button(ui, icon::DONE, "Got it", Kind::Primary).clicked() {
                        acts.push(Act::Close);
                    }
                    if button(ui, "", "All patch notes", Kind::Plain).clicked() {
                        acts.extend([Act::Close, Act::Show(View::Notes)]);
                    }
                });
            }),
            Some(Dialog::AddPlugin(file, p)) => modal("plugin").show(ctx, |ui| {
                ui.set_width(440.0);
                ui.label(RichText::new(format!("Add {}?", p.name)).font(title(21.0)));
                ui.label(RichText::new(format!("Made by {}", p.author)).color(dim_color()));
                if !p.about.is_empty() {
                    ui.add(Label::new(&p.about).wrap());
                }
                ui.add_space(4.0);
                let able: &[&str] = if p.has_script() { &["See your games and play time", "Show its own page and messages", "Start a game when you press its button"] } else { &["Change OneLobby's colours"] };
                for (glyph, color, lines) in [(icon::DONE, GOOD, able), (icon::SHIELD, dim_color(), &["Can't reach your files, the internet or other programs"][..])] {
                    for l in lines {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(glyph).font(icons(14.0)).color(color));
                            ui.label(*l);
                        });
                    }
                }
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if button(ui, icon::ADD, "Add plugin", Kind::Primary).clicked() {
                        acts.push(Act::AddPlugin(file.clone()));
                    }
                    if button(ui, "", "Cancel", Kind::Plain).clicked() {
                        acts.push(Act::Close);
                    }
                });
            }),
            Some(Dialog::Restore { game, file, text } | Dialog::DropSave { game, file, text }) => modal("save").show(ctx, |ui| {
                let back = matches!(self.dialog, Some(Dialog::Restore { .. }));
                ui.set_width(430.0);
                ui.label(RichText::new(if back { "Restore this backup?" } else { "Delete this backup?" }).font(title(21.0)));
                ui.add(Label::new(text).wrap());
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if back && button(ui, icon::UNDO, "Restore", Kind::Primary).clicked() {
                        acts.push(Act::Restore(game.clone(), file.clone()));
                    }
                    if !back && button(ui, icon::DELETE, "Delete", Kind::Danger).clicked() {
                        acts.push(Act::DropSave(game.clone(), file.clone()));
                    }
                    if button(ui, "", "Cancel", Kind::Plain).clicked() {
                        acts.push(Act::Close);
                    }
                });
            }),
            Some(Dialog::DropAccount) => modal("drop-account").show(ctx, |ui| {
                ui.set_width(440.0);
                ui.label(RichText::new("Delete your account?").font(title(21.0)));
                ui.add(Label::new("OneLobby's server deletes your synced settings, your friend code and your whole friends list, for every PC. This can't be undone. Your games, mods and what's set on this PC stay.").wrap());
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if button(ui, icon::DELETE, "Delete account", Kind::Danger).clicked() {
                        acts.push(Act::DropAccount);
                    }
                    if button(ui, "", "Cancel", Kind::Plain).clicked() {
                        acts.push(Act::Close);
                    }
                });
            }),
            Some(Dialog::DropPlugin(id, name)) => modal("drop-plugin").show(ctx, |ui| {
                ui.set_width(400.0);
                ui.label(RichText::new(format!("Remove {name}?")).font(title(21.0)));
                ui.add(Label::new("Everything it remembered is deleted too.").wrap());
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if button(ui, icon::DELETE, "Remove plugin", Kind::Danger).clicked() {
                        acts.push(Act::DropPlugin(id.clone()));
                    }
                    if button(ui, "", "Cancel", Kind::Plain).clicked() {
                        acts.push(Act::Close);
                    }
                });
            }),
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
                ui.label(RichText::new(format!("Update OneLobby to {}?", u.version)).font(title(21.0)));
                ui.add(Label::new("OneLobby downloads the new version, then closes and reopens by itself. Your games, mods and settings stay as they are.").wrap());
                if !u.notes.is_empty() {
                    ui.add_space(4.0);
                    ui.label(RichText::new("What's new").font(bold(14.0)));
                    ScrollArea::vertical().max_height(180.0).auto_shrink([false, true]).show(ui, |ui| {
                        ui.add(Label::new(RichText::new(&u.notes).color(dim_color())).wrap());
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
                    Origin::Untrusted(host) => line(ui, icon::WARNING, BAD, format!("Downloaded from {}, which OneLobby doesn't know. Only install it if you trust that site.", clip_text(host, 60))),
                    Origin::Unknown => line(ui, icon::WARNING, BAD, "Windows has no record of where this file came from. Only install it if you trust it.".into()),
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
                    line(ui, icon::SHIELD, accent_color(), format!("Replaces {}. Copies are kept so you can undo this.", plural(plan.replaces.len(), "existing file")));
                }
                let extra = if plan.skipped > 0 { format!(". Leaves out {} the game doesn't need", plural(plan.skipped, "file")) } else { String::new() };
                if !plan.needs.is_empty() {
                    line(ui, icon::MODS, accent_color(), format!("Also needs {}. Install {} too.", plan.needs.join(", "), if plan.needs.len() == 1 { "that" } else { "those" }));
                }
                line(ui, icon::FOLDER, dim_color(), format!("Puts {} in {}{extra}", plural(plan.files.len(), "file"), plan.root.display()));
                ScrollArea::vertical().max_height(130.0).auto_shrink([false, true]).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    for (_, rel) in plan.files.iter().take(200) {
                        ui.add(Label::new(RichText::new(rel.display().to_string()).font(body(12.0)).color(dim_color())).truncate());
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
                Frame::new().fill(raised_color()).stroke(Stroke::new(1.0, *color)).corner_radius(8.0).inner_margin(Margin::symmetric(18, 12)).show(ui, |ui| {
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
            if self.view == View::Maker && self.studio.inside() {
                self.studio.back();
            } else {
                acts.push(Act::Show(View::Library));
            }
        }
        if ctx.input(|i| i.key_pressed(Key::F5)) {
            acts.push(Act::Rescan);
        }
        if ctx.input(|i| i.key_pressed(Key::F11)) {
            acts.push(Act::Show(if self.view == View::Tv { View::Library } else { View::Tv }));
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
                View::Game(_) => self.say(ctx, "Drop one mod at a time.", dim_color()),
                _ => self.say(ctx, "Open a game first, then drop the mod on its page.", dim_color()),
            }
        }
    }
}

use eframe::egui::Order as Order2;

impl eframe::App for App {
    fn raw_input_hook(&mut self, ctx: &Context, input: &mut RawInput) {
        #[cfg(feature = "shots")]
        if let Some(events) = self.shots.mouse.pop_front() {
            input.events.extend(events);
            ctx.request_repaint();
        }
        self.feed_pad(ctx, input);
    }

    /// Also runs while the window is closed and OneLobby waits by the clock.
    fn logic(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        self.receive(ctx);
    }

    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let mut acts = Vec::new();
        self.keys_and_drops(&ctx, &mut acts);
        self.put_away(&ctx);
        if self.off_screen && !self.away {
            self.go_away(&ctx);
        }
        let front = ctx.input(|i| i.viewport().focused.unwrap_or(true)) && !self.away;
        self.near.store(front, std::sync::atomic::Ordering::Relaxed);
        // People leave OneLobby open for days. Developer builds come more often, so OneLobby Dev looks more often.
        let time = ctx.input(|i| i.time);
        if time - self.looked > if cfg!(feature = "dev") { 120.0 } else { 3.0 * 3600.0 } && self.busy.is_none() {
            self.looked = time;
            self.check_update(&ctx, false);
        }

        // Keeps the readings moving, but only while someone can see them.
        if ctx.input(|i| i.viewport().focused.unwrap_or(true)) {
            ctx.request_repaint_after_secs(2.0);
        }
        let photo = self.saved.photo_dark.and_then(|_| {
            let file = self.data.join("background.jpg");
            self.pictures.get("photo", 2560, || Some(Source::File(file)))
        });
        look::backdrop(ui, photo.as_ref(), self.saved.photo_dark.unwrap_or(0));
        if self.view != View::Tv {
        let status = Frame::new().fill(surface(side_color(), 0.55)).inner_margin(Margin::symmetric(14, 0));
        egui::Panel::bottom("status").exact_size(28.0).resizable(false).show_separator_line(true).frame(status).show(ui, |ui| self.status_bar(ui));
        let side = Frame::new().fill(surface(side_color(), 0.55)).inner_margin(Margin::symmetric(12, 14));
        egui::Panel::left("side").exact_size(230.0).resizable(false).show_separator_line(true).frame(side).show(ui, |ui| self.sidebar(ui, &mut acts));
        let top = Frame::new().fill(surface(side_color(), 0.55)).inner_margin(Margin::symmetric(16, 11));
        egui::Panel::top("top").exact_size(56.0).resizable(false).show_separator_line(true).frame(top).show(ui, |ui| self.top_bar(ui, &mut acts));
        }
        let main = Frame::new().fill(surface(bg_color(), 0.0)).inner_margin(Margin { left: 24, right: 16, top: 16, bottom: 0 });
        let main = if self.view == View::Tv { Frame::NONE } else { main };
        CentralPanel::default().frame(main).show(ui, |ui| match self.view.clone() {
            View::Library => self.library(ui, &mut acts),
            View::Game(id) => self.game_page(ui, &id, &mut acts),
            View::Mods => self.mods_page(ui, &mut acts),
            View::Friends => self.friends_page(ui, &mut acts),
            View::Lobby => self.lobby_page(ui, &mut acts),
            View::Tv => self.tv_page(ui, &mut acts),
            View::System => self.system_page(ui, &mut acts),
            View::Settings => self.settings_page(ui, &mut acts),
            View::Notes => self.notes_page(ui, &mut acts),
            View::Free => self.free_page(ui, &mut acts),
            View::Review => self.review_page(ui, &mut acts),
            View::Maker => self.maker_page(ui),
            View::Shots => self.shots_page(ui, &mut acts),
            View::Space => self.space_page(ui, &mut acts),
            View::Shop => self.shop_page(ui, &mut acts),
            View::Clients => self.clients_page(ui, &mut acts),
            #[cfg(feature = "dev")]
            View::Stock => self.stock.show(ui, &self.net, &self.data, &mut acts),
            #[cfg(feature = "dev")]
            View::Switches => self.board.show(ui, &self.net, &mut acts),
            #[cfg(feature = "dev")]
            View::People => self.crowd.show(ui, &self.net, self.saved.friends_key.as_deref(), &self.data, &mut acts),
            View::Plugins => self.plugins_page(ui, &mut acts),
            View::Plugin(id) => self.plugin_page(ui, &id, &mut acts),
            View::Web(game) => self.web_page(ui, game, &mut acts),
        });
        if self.festive() && self.view != View::Tv {
            let time = ctx.input(|i| i.time);
            if self.web_room.is_none() {
                look::snow(ui, ctx.content_rect(), time);
            }
            look::lights(&ctx.layer_painter(LayerId::new(Order2::Middle, Id::unique("lights"))), pos2(230.0, 55.0), ctx.content_rect().width() - 230.0, time);
            // Moves only while someone is looking, so it never slows down a game.
            if ctx.input(|i| i.viewport().focused.unwrap_or(false)) {
                ctx.request_repaint_after_secs(0.05);
            }
        }
        self.dialogs(&ctx, &mut acts);
        self.account_dialog(&ctx, &mut acts);
        self.findable_dialog(&ctx, &mut acts);
        #[cfg(feature = "dev")]
        self.desk.show(&ctx, &self.data, self.update.is_some());
        self.surprise_dialog(&ctx, &mut acts);
        self.edit_dialog(&ctx, &mut acts);
        self.groups_dialog(&ctx, &mut acts);
        self.group_dialog(&ctx, &mut acts);
        self.shot_dialog(&ctx, &mut acts);
        self.client_dialog(&ctx, &mut acts);
        self.manage_dialog(&ctx, &mut acts);
        self.arrived_dialog(&ctx, &mut acts);
        self.party_game_dialog(&ctx, &mut acts);
        self.await_client(&ctx);
        self.toast(&ctx);
        self.place_web(&ctx, frame);
        self.pad_acts(&mut acts);
        self.take_picture(&ctx);
        self.intro(&ctx);
        self.chores(&ctx);
        self.account_chores(&ctx);
        for a in acts {
            self.act(&ctx, a);
        }
        #[cfg(feature = "shots")]
        self.run_script(&ctx);
    }
}

const SHARED: &str = "Only friends you've accepted see when OneLobby is open and which game you're playing. Your name is also shown to people you send a request to, to anyone who enters your code, and to people who search for it. You can switch being found off in Settings under Privacy. Games you hide in your library are never shown. When a game you host gives OneLobby a join code, your friends get it while you play, so they can join you. Nothing is sent while friends is off.";

/// The game in this library that a friend hosts, when it says how to join with a code.
fn join_target<'a>(games: &'a [Game], joinable: &'a [crate::registered::Entry], p: &Person) -> Option<(&'a Game, &'a crate::registered::Entry)> {
    if !p.online || !crate::registered::good_code(&p.join) {
        return None;
    }
    joinable.iter().find_map(|e| Some((games.iter().find(|g| g.id == e.id && normalize(&g.name) == normalize(&p.playing))?, e)))
}

type Act2 = fn(&Person) -> Act;

fn ask_for(path: &'static str, p: &Person, said: String) -> Ask {
    Ask::Do { path, body: serde_json::json!({ "id": p.id }), said }
}
fn findable(on: bool, said: &str) -> Ask {
    Ask::Do { path: "findable", body: serde_json::json!({ "on": on }), said: said.into() }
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

/// One download: its name, a bar, and how far it is.
fn download_bar(ui: &mut Ui, progress: &Progress) {
    let s = progress.state();
    ui.horizontal(|ui| {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let part = s.part().map_or(String::new(), |p| format!("{:.0}%", (p * 100.0).floor()));
            ui.label(RichText::new(part).font(bold(13.0)));
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.add(Label::new(RichText::new(&s.name).font(bold(13.0))).truncate());
            });
        });
    });
    progress_bar(ui, s.part());
    let text = if s.done() { "Downloaded. Checking it now.".into() } else { s.text() };
    ui.label(RichText::new(text).color(dim_color()).font(body(12.5)));
    // The count changes on another thread, so look again soon.
    ui.ctx().request_repaint_after(std::time::Duration::from_millis(if s.part().is_some() { 100 } else { 33 }));
}

fn note_lines(ui: &mut Ui, lines: &[&str]) {
    for l in lines {
        ui.horizontal(|ui| {
            ui.label(RichText::new("•").color(accent_color()).font(bold(14.0)));
            ui.add(Label::new(*l).wrap());
        });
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

    #[test]
    fn join_shows_only_for_a_game_i_have_that_takes_codes() {
        let entry = |id: &str, join: &str| crate::registered::Entry { id: id.into(), name: "x".into(), exe: r"C:\G\g.exe".into(), join: join.into(), ..Default::default() };
        let game = |id: &str, name: &str| Game { id: id.into(), name: name.into(), ..Default::default() };
        let friend = |playing: &str, join: &str| Person { id: 7, name: "Sam".into(), online: true, playing: playing.into(), join: join.into() };
        let games = [game("own:mygame", "My Game"), game("steam:1", "Other Game")];
        let joinable = [entry("own:mygame", "-join={code}")];
        let found = join_target(&games, &joinable, &friend("my game", "424242")).unwrap();
        assert_eq!((found.0.id.as_str(), crate::registered::join_args(&found.1.join, "424242").as_deref()), ("own:mygame", Some("-join=424242")));
        assert!(join_target(&games, &joinable, &friend("My Game", "")).is_none(), "not hosting");
        assert!(join_target(&games, &joinable, &friend("My Game", "42 -x")).is_none(), "an odd code");
        assert!(join_target(&games, &joinable, &friend("Other Game", "424242")).is_none(), "a game that takes no code");
        assert!(join_target(&games, &joinable, &friend("Game I Lack", "424242")).is_none());
        assert!(join_target(&games[1..], &joinable, &friend("My Game", "424242")).is_none(), "not in my library");
        assert!(join_target(&games, &joinable, &Person { online: false, ..friend("My Game", "424242") }).is_none());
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
        /// Mouse events, one list per frame.
        pub mouse: std::collections::VecDeque<Vec<Event>>,
    }
    impl Script {
        /// GAMEDOCK_SHOTS = "command|argument|picture.png|seconds" separated by ";"
        pub fn from_env() -> Script {
            let text = std::env::var("GAMEDOCK_SHOTS").unwrap_or_default();
            let steps = text.split(';').filter(|s| !s.is_empty()).map(|s| s.split('|').map(str::to_string).collect()).rev().collect();
            Script { steps, started: None, asked: false, saved: Default::default(), mouse: Default::default() }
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
                        Some(Dialog::AddPlugin(f, _)) => self.act(ctx, Act::AddPlugin(f)),
                        Some(Dialog::DropPlugin(id, _)) => self.act(ctx, Act::DropPlugin(id)),
                        Some(Dialog::Edit(e)) => {
                            self.dialog = Some(Dialog::Edit(e));
                            self.act(ctx, Act::SaveEdit);
                        }
                        Some(Dialog::WhatsNew | Dialog::Groups { .. } | Dialog::Shot { .. }) => {}
                        Some(Dialog::DropItem { id, .. }) => self.act(ctx, Act::DropItem(id)),
                        Some(Dialog::Client(id)) => self.act(ctx, Act::SetUpClient(id)),
                        Some(Dialog::DropClient(id)) => self.act(ctx, Act::RemoveClient(id)),
                        Some(Dialog::ManageClient(_)) => {}
                        Some(Dialog::Arrived(id, file)) => self.act(ctx, Act::TakeClient(id, file)),
                        Some(Dialog::Group { old, name, games, .. }) => {
                            self.act(ctx, Act::KeepGroup { old, name, games, stay: false });
                        }
                        Some(Dialog::Restore { game, file, .. }) => self.act(ctx, Act::Restore(game, file)),
                        Some(Dialog::Account | Dialog::PartyGame(_)) => {}
                        Some(Dialog::Findable) => self.act(ctx, Act::Findable(true)),
                        Some(Dialog::DropAccount) => self.act(ctx, Act::DropAccount),
                        Some(Dialog::DropSave { game, file, .. }) => self.act(ctx, Act::DropSave(game, file)),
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
                    #[cfg(feature = "dev")]
                    "release" => self.act(ctx, Act::Release),
                    #[cfg(feature = "dev")]
                    "paste" => self.desk.paste(ctx),
                    "copy" => ctx.copy_text(arg),
                    "friends" => self.act(ctx, Act::Show(View::Friends)),
                    "system" => self.act(ctx, Act::Show(View::System)),
                    "tab" => {
                        let tab = match arg.as_str() { "news" => Tab::News, "saves" => Tab::Saves, "installed" => Tab::Installed, "trophies" => Tab::Trophies, "shots" => Tab::Shots, _ => Tab::Graphics };
                        self.act(ctx, Act::Tab(tab));
                    }
                    "enter" => self.act(ctx, Act::Enter(Some(arg).filter(|a| !a.is_empty()))),
                    // Trades codes between two test copies through a file.
                    "tell" => std::fs::write(arg, &self.shown_code.as_ref().unwrap().0).unwrap(),
                    "enter-from" => self.act(ctx, Act::Enter(Some(std::fs::read_to_string(arg).unwrap()))),
                    "newcode" => self.act(ctx, Act::NewCode(if arg == "pair" { "pair" } else { "recovery" })),
                    "fav" => self.act(ctx, Act::Favorite(arg)),
                    "plug" => self.act(ctx, Act::Toggle(arg)),
                    "signout" => self.act(ctx, Act::SignOut),
                    "ask" => self.act(ctx, Act::Ask(if arg == "drop" { Dialog::DropAccount } else { Dialog::Account })),
                    "open" if arg == "nexus" => self.act(ctx, Act::Open(false)),
                    "grab" => {
                        let View::Game(id) = self.view.clone() else { return };
                        let m = self.browser.as_ref().unwrap().page.mods.iter().find(|m| m.name.contains(&arg)).unwrap().clone();
                        self.act(ctx, Act::Grab(id, m));
                    }
                    "review" => self.act(ctx, Act::Show(View::Review)),
                    "tv" => self.act(ctx, Act::Show(View::Tv)),
                    "lobby" => self.act(ctx, Act::Show(View::Lobby)),
                    // "partymake,{json}"
                    "party" => {
                        let (path, body) = arg.split_once(',').unwrap();
                        let path = ["partymake", "partyready", "partygame", "partystart", "partysay", "partyleave"].into_iter().find(|p| *p == path).unwrap();
                        self.act(ctx, Act::Party(path, serde_json::from_str(body).unwrap()));
                    }
                    "party-invite" => {
                        let id = self.circle.as_ref().unwrap().friends.iter().find(|p| p.name == arg).unwrap().id;
                        self.act(ctx, Act::Party("partyinvite", serde_json::json!({ "id": id })));
                    }
                    "party-join" => {
                        let id = self.room.invites[0].id;
                        self.act(ctx, Act::Party("partyjoin", serde_json::json!({ "id": id })));
                    }
                    "party-pick" => self.dialog = Some(Dialog::PartyGame(arg)),
                    "alert" => self.tray.alert(&arg, "This is a test."),
                    "hide" => self.go_away(ctx),
                    "maker" => self.act(ctx, Act::Show(View::Maker)),
                    "screens" => self.act(ctx, Act::Show(View::Shots)),
                    "space" => self.act(ctx, Act::Show(View::Space)),
                    "shop" => self.act(ctx, Act::Show(View::Shop)),
                    "clients" => self.act(ctx, Act::Show(View::Clients)),
                    "await" => self.fans.wait_for(crate::clients::by_id(&arg).unwrap().id, ctx.input(|i| i.time)),
                    "manage" => self.dialog = Some(Dialog::ManageClient(crate::clients::by_id(&arg).unwrap().id)),
                    "drop-client" => self.dialog = Some(Dialog::DropClient(crate::clients::by_id(&arg).unwrap().id)),
                    "client" => self.dialog = Some(Dialog::Client(crate::clients::by_id(&arg).unwrap().id)),
                    #[cfg(feature = "dev")]
                    "stock" => self.act(ctx, Act::Show(View::Stock)),
                    #[cfg(feature = "dev")]
                    "stock-do" => self.stock.test(ctx, &self.net, &self.data, &arg),
                    // "Horror,steam:10,steam:20", or nothing for the window to make one in.
                    "group" => {
                        let mut all = arg.split(',').map(str::to_string);
                        let name = all.next().unwrap_or_default();
                        self.dialog = Some(Dialog::Group { old: None, name, games: all.collect(), sure: false });
                    }
                    "groups" => self.dialog = Some(Dialog::Groups { game: arg, name: String::new() }),
                    "group-filter" => self.act(ctx, Act::Filter(Filter::Group(arg))),
                    "shot" => {
                        let s = self.more.shots.as_ref().unwrap()[arg.parse::<usize>().unwrap()].clone();
                        self.dialog = Some(Dialog::Shot { file: s.file, game: None });
                    }
                    "get" | "drop-item" => {
                        let list = self.more.shop.as_ref().unwrap().1.as_ref().unwrap();
                        let i = list.iter().find(|i| i.name == arg).unwrap().clone();
                        self.act(ctx, if step[0] == "get" { Act::GetItem(Box::new(i)) } else { Act::Ask(Dialog::DropItem { id: i.id, name: i.name }) });
                    }
                    // "left,100,100,300,100" presses at the first spot and lets go at the last.
                    "mouse" => {
                        let (which, spots) = arg.split_once(',').unwrap();
                        let button = if which == "right" { PointerButton::Secondary } else { PointerButton::Primary };
                        let n: Vec<f32> = spots.split(',').map(|n| n.parse().unwrap()).collect();
                        let spots: Vec<Pos2> = n.chunks(2).map(|c| pos2(c[0], c[1])).collect();
                        let press = |pos, pressed| Event::PointerButton { pos, button, pressed, modifiers: Modifiers::NONE };
                        self.shots.mouse.push_back(vec![Event::PointerMoved(spots[0])]);
                        self.shots.mouse.push_back(vec![press(spots[0], true)]);
                        self.shots.mouse.extend(spots.iter().map(|p| vec![Event::PointerMoved(*p)]));
                        self.shots.mouse.push_back(vec![press(*spots.last().unwrap(), false)]);
                        self.shots.mouse.push_back(vec![]);
                    }
                    "findable" => self.dialog = Some(Dialog::Findable),
                    #[cfg(feature = "dev")]
                    "people" => self.act(ctx, Act::Show(View::People)),
                    "studio" => {
                        let data = self.data.clone();
                        self.studio.test(&arg, &data);
                    }
                    "picture" => self.snap = Some((0, vec2(900.0, 560.0))),
                    "intro" => self.intro = Some((-1.0, 0)),
                    "backup" => if let View::Game(id) = self.view.clone() { self.act(ctx, Act::BackUp(id)) },
                    "restore" => {
                        let View::Game(id) = self.view.clone() else { return };
                        let b = crate::saves::list(&self.data, &id).last().unwrap().clone();
                        self.dialog = Some(Dialog::Restore { game: id, file: b.file, text: "test".into() });
                    }
                    "off" | "on" => {
                        let id = self.saved.mods.iter().find(|m| m.name.contains(&arg)).unwrap().id.clone();
                        self.act(ctx, Act::ModOn(id, step[0] == "on"));
                    }
                    "newer" => {
                        let id = self.saved.mods.iter().find(|m| m.name.contains(&arg)).unwrap().id.clone();
                        self.act(ctx, Act::GetNewer(id));
                    }
                    "pad" => {
                        use pad::Press::*;
                        for p in arg.split(',') {
                            let p = match p { "up" => Up, "down" => Down, "left" => Left, "right" => Right, "a" => Select, "b" => Back, "start" => Play, "lb" => Previous, _ => Next };
                            let _ = self.pad.fake.send(p);
                        }
                        self.pad.connected.store(true, std::sync::atomic::Ordering::Relaxed);
                    }
                    #[cfg(feature = "dev")]
                    "switches" => self.act(ctx, Act::Show(View::Switches)),
                    "preset" => {
                        let View::Game(id) = self.view.clone() else { return };
                        self.act(ctx, Act::Preset(id, match arg.as_str() { "fps" => Some(Preset::Fps), "looks" => Some(Preset::Looks), _ => None }));
                    }
                    "settings" => self.act(ctx, Act::Show(View::Settings)),
                    "join" => self.act(ctx, Act::Friends(Ask::Join(arg, None))),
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
                    "plugins" => self.act(ctx, Act::Show(View::Plugins)),
                    "notes" => self.act(ctx, Act::Show(View::Notes)),
                    "free" => self.act(ctx, Act::Show(View::Free)),
                    "photo" => {
                        let done = look::prepare_photo(Path::new(&arg), &self.data.join("background.jpg"));
                        let _ = self.send.send(Msg::Photo(Some(done)));
                    }
                    "close" => self.act(ctx, Act::Close),
                    "plugin" => self.act(ctx, Act::Show(View::Plugin(arg))),
                    "toggle" => self.act(ctx, Act::Toggle(arg)),
                    "click" => {
                        let View::Plugin(id) = self.view.clone() else { return };
                        self.act(ctx, Act::PluginClick(id, arg));
                    }
                    "plugzip" => {
                        let _ = self.send.send(Msg::PickedPlugin(Some(arg.into())));
                    }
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
