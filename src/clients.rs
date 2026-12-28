//! Fan-made clients that keep older shooters going. Each one works on the person's own copy of
//! the game: GameDock gets the client from its makers' own address and never any game files.

use crate::core::*;
use crate::installer::{self, Scan};
use crate::progress::Progress;
use crate::shop;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

const LIMIT: u64 = 400_000_000;

pub struct Client {
    pub id: &'static str,
    pub game: &'static str,
    /// The client's own name.
    pub name: &'static str,
    /// The game's numbers on Steam. The first one has the poster and the store page. Empty when Steam never had it.
    pub steam: &'static [&'static str],
    pub site: &'static str,
    pub get: Get,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Get {
    /// One program that is kept by GameDock and starts the game: address and file name.
    Keep(&'static str, &'static str),
    /// One program that has to sit in the game's own folder.
    InGame(&'static str, &'static str),
    /// An installer, and what its shortcut in the Start menu is called.
    Setup(&'static str, &'static str, &'static [&'static str]),
    /// An installer that finds the game by itself: address, file name, a file it leaves in the game's folder, and what starts it.
    SetupInGame(&'static str, &'static str, &'static str, &'static str),
    /// Files for the game's folder: addresses, which files to take from them, and what starts it.
    Files(&'static [&'static str], &'static [&'static str], &'static str),
    /// Only its own site has the steps.
    Site,
}

impl Get {
    /// Where it is downloaded from. "{v}" stands for the newest version on that GitHub page.
    pub fn urls(&self) -> Vec<&'static str> {
        match *self {
            Get::Keep(url, _) | Get::InGame(url, _) | Get::Setup(url, ..) | Get::SetupInGame(url, ..) => vec![url],
            Get::Files(urls, ..) => urls.to_vec(),
            Get::Site => vec![],
        }
    }
    /// Whether it changes the game's own folder, so it can't do anything without the game.
    pub fn needs_game(&self) -> bool {
        matches!(self, Get::InGame(..) | Get::SetupInGame(..) | Get::Files(..))
    }
}

/// What GameDock put on this PC for a client.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Got {
    /// Changes when its makers put up a newer one.
    pub stamp: String,
    pub files: Vec<Put>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Put {
    pub path: PathBuf,
    pub sha256: String,
    /// A copy of the game's own file that was there before.
    pub before: Option<PathBuf>,
}

const PLUTONIUM: Get = Get::Keep("https://cdn.plutonium.pw/updater/plutonium.exe", "plutonium.exe");
const ALTERWARE: Get = Get::InGame("https://github.com/alterware/alterware-launcher/releases/latest/download/alterware-launcher.exe", "alterware-launcher.exe");

/// One launcher for Battlefield 1 and V.
const DISPATCH: Get = Get::Keep("https://cdn.marne.io/dispatch/releases/1.0.0/Dispatch.exe", "Dispatch.exe");

const fn client(id: &'static str, game: &'static str, name: &'static str, steam: &'static [&'static str], site: &'static str, get: Get) -> Client {
    Client { id, game, name, steam, site, get }
}

/// Left out on purpose: clients whose makers can't be traced, ones that hand out the game's own files
/// or need a copied one, and ones that switch off an anti-cheat.
pub const CLIENTS: [Client; 25] = [
    client("cod1", "Call of Duty", "CoDExtended", &["2620"], "https://github.com/xtnded/codextended-client", Get::Site),
    client("uo", "Call of Duty: United Offensive", "CoDUO+", &["2640"], "https://github.com/coduoplus/coduoplus", Get::SetupInGame("https://github.com/coduoplus/coduoplus/releases/latest/download/CoDUOPlus-Setup.exe", "CoDUOPlus-Setup.exe", "coduoplus.ini", "CoDUOMP.exe")),
    client("cod2", "Call of Duty 2", "CoD2x", &["2630"], "https://cod2x.me/", Get::Files(&["https://github.com/callofduty2x/CoD2x/releases/download/v{v}/CoD2x_{v}_windows.zip"], &["mss32.dll", "mss32_original.dll"], "CoD2MP_s.exe")),
    client("cod4", "Call of Duty 4: Modern Warfare", "CoD4x", &["7940"], "https://cod4x.ovh/", Get::Site),
    client("waw", "Call of Duty: World at War", "Plutonium", &["10090"], "https://plutonium.pw/", PLUTONIUM),
    client("mw2cr", "Call of Duty: Modern Warfare 2 Campaign Remastered", "H2-Mod", &[], "https://github.com/alicealys/h2-mod", Get::InGame("https://h2-mod.alicent.cat/data/h2-mod.exe", "h2-mod.exe")),
    client("mw2", "Call of Duty: Modern Warfare 2", "IW4x", &["10180", "10190"], "https://iw4x.io/", Get::Setup("https://cdn.iw4x.io/xi/win/xi-win-Setup.exe", "iw4x-setup.exe", &["iw4x"])),
    client("bo1", "Call of Duty: Black Ops", "Plutonium", &["42700", "42710"], "https://plutonium.pw/", PLUTONIUM),
    client("bf3", "Battlefield 3", "Venice Unleashed", &["1238820"], "https://veniceunleashed.net/", Get::Setup("https://veniceunleashed.net/files/vu.exe", "vu-setup.exe", &["venice unleashed", "vu"])),
    client("mw3", "Call of Duty: Modern Warfare 3", "Plutonium", &["42680", "42690"], "https://plutonium.pw/", PLUTONIUM),
    client("bo2", "Call of Duty: Black Ops II", "Plutonium", &["202970", "202990", "212910"], "https://plutonium.pw/", PLUTONIUM),
    client("bf4", "Battlefield 4", "Warsaw Revamped", &["1238860"], "https://warsaw.gg/", Get::Site),
    client("bo2sp", "Call of Duty: Black Ops II", "T6SP-Mod, for the campaign", &["202970", "202990", "212910"], "https://github.com/Rattpak/T6SP-Mod-Release", Get::Files(&["https://github.com/Rattpak/T6SP-Mod-Release/releases/latest/download/T6SP-Mod.exe", "https://github.com/Rattpak/T6SP-Mod-Release/releases/latest/download/t6sp-mod.dll"], &["T6SP-Mod.exe", "t6sp-mod.dll"], "T6SP-Mod.exe")),
    client("ghosts", "Call of Duty: Ghosts", "AlterWare", &["209160", "209170"], "https://alterware.dev/", ALTERWARE),
    client("aw", "Call of Duty: Advanced Warfare", "AlterWare", &["209650", "209660"], "https://alterware.dev/", ALTERWARE),
    client("bo3", "Call of Duty: Black Ops III", "T7x", &["311210"], "https://alterware.dev/", Get::InGame("https://master.bo3.eu/t7x/t7x.exe", "t7x.exe")),
    client("bf1", "Battlefield 1", "Marne", &["1238840"], "https://marne.io/", DISPATCH),
    client("iw", "Call of Duty: Infinite Warfare", "IW7-Mod", &["292730", "292880"], "https://auroramod.dev/", Get::InGame("https://github.com/auroramod/iw7-mod/releases/latest/download/iw7-mod.exe", "iw7-mod.exe")),
    client("mwr", "Call of Duty: Modern Warfare Remastered", "H1-Mod", &["393080", "393100"], "https://auroramod.dev/", Get::InGame("https://github.com/auroramod/h1-mod/releases/latest/download/h1-mod.exe", "h1-mod.exe")),
    client("hmw", "Call of Duty: Modern Warfare Remastered", "HorizonMW", &["393080", "393100"], "https://horizonmw.org/", Get::Site),
    client("wwii", "Call of Duty: WWII", "S2x", &["476600", "476620"], "https://s2x.dev/", Get::InGame("https://updater.s2x.dev/s2x/s2x.exe", "s2x.exe")),
    client("swbf2", "STAR WARS Battlefront II", "KYBER", &["1237950"], "https://kyber.gg/", Get::Setup("https://api.prod.kyber.gg/download/kyber-installer-win64.zip", "KyberLauncherInstaller.exe", &["kyber launcher", "kyber"])),
    client("bfv", "Battlefield V", "Tonga", &["1238810"], "https://marne.io/", DISPATCH),
    client("bo7", "Call of Duty: Black Ops 7", "Kronos", &["3606480"], "https://discord.gg/kronosmod", Get::Site),
    client("xdefiant", "XDefiant", "BattleCat", &[], "https://github.com/BattleCat-Team", Get::Site),
];

impl Client {
    /// The game's name without the part that most of them share.
    pub fn short(&self) -> &'static str {
        self.game.strip_prefix("Call of Duty: ").unwrap_or(self.game)
    }

    /// What people should know about this one before they get it.
    pub fn warning(&self) -> Option<&'static str> {
        Some(match self.id {
            "ghosts" | "aw" => "Its makers closed the launcher's project in September 2026, so problems in it may never be fixed.",
            "cod2" => "It needs version 1.3 of the game, which is the one Steam has. The game may ask to run as administrator.",
            "wwii" => "It's an early test version, so expect crashes.",
            "uo" => "It's still in development, so expect bugs.",
            "xdefiant" => "It only came out in December 2026, so expect bugs. Its makers' Discord has the download.",
            "bo7" => "Its makers share it on their Discord. Only use it with a copy you own, and never give your Steam password to someone there. Changing a game that's still online can get your account banned.",
            _ => return None,
        })
    }
}

pub fn by_id(id: &str) -> Option<&'static Client> {
    CLIENTS.iter().find(|c| c.id == id)
}

/// What the page shows for each client, by id.
#[derive(Clone, Default)]
pub struct Status {
    /// How many people are playing right now, where its makers say.
    pub players: HashMap<&'static str, u64>,
    /// The game's id in the library, for games on this PC.
    pub own: HashMap<&'static str, String>,
    /// What starts the client, once it is set up.
    pub ready: HashMap<&'static str, PathBuf>,
    /// Set up by GameDock, and its makers have a newer one.
    pub newer: HashSet<&'static str>,
}

pub fn owned<'a>(c: &Client, games: &'a [Game]) -> Option<&'a Game> {
    let name = |n: &str| normalize(&clean_name(n));
    // Today's Call of Duty app has the same name as the first game, so that one is known by its program.
    let first = |g: &Game| c.id != "cod1" || g.dir.as_ref().is_some_and(|d| d.join("CoDMP.exe").is_file());
    // Clients can't work with the copies Xbox installs.
    let by_name = |g: &&Game| g.steam_id.is_none() && g.store != "Xbox" && name(&g.name) == name(c.game) && first(g);
    games
        .iter()
        .find(|g| g.steam_id.as_deref().is_some_and(|s| c.steam.contains(&s)))
        // Two games are called Battlefront II and Modern Warfare 2 and 3 have remakes, so Steam's number wins when there is one.
        .or_else(|| games.iter().find(by_name))
}

fn folder(data: &Path) -> PathBuf {
    data.join("clients")
}

/// Where the client's program is, if it is there.
fn find(data: &Path, c: &Client, game: Option<&Game>, links: &[PathBuf]) -> Option<PathBuf> {
    let file = match c.get {
        Get::Keep(_, file) => folder(data).join(file),
        Get::InGame(_, file) => game?.dir.as_ref()?.join(file),
        Get::Setup(_, _, names) => {
            return links.iter().find(|l| l.file_stem().is_some_and(|s| names.contains(&s.to_string_lossy().to_lowercase().as_str()))).cloned();
        }
        Get::SetupInGame(_, _, marker, play) => {
            let dir = game?.dir.as_ref()?;
            return (dir.join(marker).is_file() && dir.join(play).is_file()).then(|| dir.join(play));
        }
        Get::Files(_, files, play) => {
            let dir = game?.dir.as_ref()?;
            return (files.iter().all(|f| dir.join(f).is_file()) && dir.join(play).is_file()).then(|| dir.join(play));
        }
        Get::Site => return None,
    };
    file.is_file().then_some(file)
}

pub fn shortcuts() -> Vec<PathBuf> {
    let mut out = vec![];
    let mut dirs: Vec<(PathBuf, u8)> =
        ["APPDATA", "PROGRAMDATA"].iter().filter_map(std::env::var_os).map(|d| (PathBuf::from(d).join(r"Microsoft\Windows\Start Menu\Programs"), 0)).collect();
    while let Some((dir, deep)) = dirs.pop() {
        for e in fs::read_dir(dir).into_iter().flatten().flatten() {
            let p = e.path();
            if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("lnk")) {
                out.push(p);
            } else if deep < 3 && e.file_type().is_ok_and(|t| t.is_dir()) {
                dirs.push((p, deep + 1));
            }
        }
    }
    out
}

/// `picks` are chosen by the person and `hunted` were found on this PC. `newer` is what was found
/// last time, and is looked up again when `check` is set.
#[allow(clippy::too_many_arguments)]
pub fn look(net: &ureq::Agent, data: &Path, games: &[Game], got: &HashMap<String, Got>, picks: &HashMap<String, PathBuf>, hunted: &HashMap<&'static str, PathBuf>, newer: HashSet<&'static str>, check: bool) -> Status {
    let links = shortcuts();
    let mut s = Status { players: players(net), ..Default::default() };
    for c in &CLIENTS {
        let game = owned(c, games);
        // What someone picked goes first, then what GameDock set up, then what was there already.
        let picked = picks.get(c.id).filter(|p| p.is_file()).cloned();
        let hunted = || hunted.get(c.id).filter(|p| p.is_file()).cloned();
        if let Some(p) = picked.or_else(|| find(data, c, game, &links)).or_else(hunted) {
            s.ready.insert(c.id, p);
        }
        if let Some(g) = game {
            s.own.insert(c.id, g.id.clone());
        }
    }
    s.newer = if check { find_newer(net, got, &s.ready) } else { newer };
    s.newer.retain(|id| s.ready.contains_key(id));
    s
}

fn find_newer(net: &ureq::Agent, got: &HashMap<String, Got>, ready: &HashMap<&'static str, PathBuf>) -> HashSet<&'static str> {
    let asked: Vec<_> = CLIENTS
        .iter()
        .filter(|c| ready.contains_key(c.id))
        .filter_map(|c| Some((c, got.get(c.id)?.clone())))
        .map(|(c, g)| {
            let net = net.clone();
            // Most of them update themselves when they start. Then the file isn't the one GameDock got, and there is nothing to do.
            std::thread::spawn(move || (!g.stamp.is_empty() && untouched(&g) && newest_stamp(&net, &c.get.urls()).is_some_and(|s| s != g.stamp)).then_some(c.id))
        })
        .collect();
    asked.into_iter().filter_map(|t| t.join().ok().flatten()).collect()
}

fn untouched(g: &Got) -> bool {
    !g.files.is_empty() && g.files.iter().all(|f| shop::hash_file(&f.path).is_ok_and(|h| h == f.sha256))
}

/// The stamps of all its downloads together, or None when one can't be found out.
fn newest_stamp(net: &ureq::Agent, urls: &[&str]) -> Option<String> {
    let all: Option<Vec<String>> = urls
        .iter()
        .map(|u| {
            let url = address(net, u).ok()?;
            let r = net.head(&url).config().timeout_global(Some(std::time::Duration::from_secs(15))).build().call().ok()?;
            Some(stamp(&url, r.headers())).filter(|s| !s.is_empty())
        })
        .collect();
    all.map(|s| s.join("|"))
}

/// Tells two versions of a download apart. Empty when its site gives nothing to go by.
fn stamp(url: &str, headers: &ureq::http::HeaderMap) -> String {
    let text = |name: &str| headers.get(name).and_then(|v| v.to_str().ok()).unwrap_or("");
    let tag = match text("etag").trim_start_matches("W/") {
        "" => text("last-modified"),
        tag => tag,
    };
    if tag.is_empty() { String::new() } else { format!("{url} {tag}") }
}

/// Fills in the newest version where an address needs it.
fn address(net: &ureq::Agent, url: &str) -> Result<String, String> {
    use ureq::ResponseExt;
    let Some((page, _)) = url.split_once("/releases/").filter(|_| url.contains("{v}")) else { return Ok(url.into()) };
    let failed = "Couldn't find out what the newest version is. Try again later.";
    // GitHub sends this address on to the newest version's own page.
    let r = net.get(format!("{page}/releases/latest")).call().map_err(|_| failed)?;
    with_version(url, r.get_uri().path()).ok_or(failed.into())
}

fn with_version(url: &str, page: &str) -> Option<String> {
    let v = page.rsplit_once("/tag/")?.1.trim_start_matches('v');
    (!v.is_empty() && v.len() < 30 && v.bytes().all(|b| b.is_ascii_digit() || b == b'.')).then(|| url.replace("{v}", v))
}

// ---------------------------------------------------------------- who is playing

type Read = fn(&Value) -> Vec<(&'static str, u64)>;
/// Asked at the same time. One that doesn't answer only leaves its own numbers out.
const COUNTS: [(&str, Read); 5] = [
    ("https://plutonium.pw/api/stats", plutonium),
    ("https://master.iw4x.io/v1/servers/iw4x?protocol=153", iw4x),
    ("https://alterware.dev/assets/stats.json", alterware),
    ("https://master.cod2x.me/api/master-server.json", cod2x),
    ("https://s2x.dev/servers", s2x),
];

fn players(net: &ureq::Agent) -> HashMap<&'static str, u64> {
    let asked = COUNTS.map(|(url, read)| {
        let net = net.clone();
        std::thread::spawn(move || {
            let text = net.get(url).config().timeout_global(Some(std::time::Duration::from_secs(12))).build().call().ok()?.body_mut().with_config().limit(12_000_000).read_to_string().ok()?;
            Some(read(&serde_json::from_str(list_in(&text)).ok()?))
        })
    });
    asked.into_iter().filter_map(|t| t.join().ok().flatten()).flatten().collect()
}

/// S2x keeps its list inside its web page. The others send only the list.
fn list_in(text: &str) -> &str {
    let inside = text.split_once("id=\"server-snapshot\">").and_then(|(_, rest)| rest.split_once("</script>"));
    inside.map_or(text, |(list, _)| list)
}

fn s2x(j: &Value) -> Vec<(&'static str, u64)> {
    let Some(list) = j["servers"].as_array() else { return vec![] };
    vec![("wwii", list.iter().filter_map(|s| s["humans"].as_u64()).map(|n| n.min(64)).sum())]
}

fn plutonium(j: &Value) -> Vec<(&'static str, u64)> {
    let sum = |keys: &[&str]| keys.iter().map(|k| j["players"][k].as_u64()).collect::<Option<Vec<_>>>().map(|n| n.iter().sum());
    [("waw", &["t4mp", "t4sp"][..]), ("bo1", &["t5mp", "t5sp"]), ("bo2", &["t6mp", "t6zm"]), ("mw3", &["iw5mp"])]
        .into_iter()
        .filter_map(|(id, keys)| Some((id, sum(keys)?)))
        .collect()
}

fn iw4x(j: &Value) -> Vec<(&'static str, u64)> {
    let Some(list) = j["servers"].as_array() else { return vec![] };
    vec![("mw2", list.iter().filter_map(|s| s["clients"].as_u64()).map(|n| n.min(64)).sum())]
}

fn alterware(j: &Value) -> Vec<(&'static str, u64)> {
    [("ghosts", "iw6"), ("aw", "s1"), ("iw", "iw7"), ("bo3", "t7")].into_iter().filter_map(|(id, key)| Some((id, j[key]["players"].as_u64()?))).collect()
}

/// Bots and stuck connections are in this list too. Their delay is 0, 999, or the same for all of
/// them on a server, so each delay counts once. A few servers are listed more than once.
fn cod2x(j: &Value) -> Vec<(&'static str, u64)> {
    let Some(list) = j["servers"].as_array() else { return vec![] };
    let delay = |p: &Value| p["ping"].as_str().and_then(|n| n.parse::<u64>().ok()).or(p["ping"].as_u64()).filter(|n| (1..999).contains(n));
    let mut seen = HashSet::new();
    let servers = list.iter().filter_map(|s| s["players"].as_array()).filter(|p| p.len() < 2 || seen.insert(p.iter().map(|p| p["name"].to_string()).collect::<Vec<_>>()));
    vec![("cod2", servers.map(|p| p.iter().filter_map(delay).collect::<HashSet<_>>().len() as u64).sum())]
}

// ---------------------------------------------------------------- setting one up

/// How setting one up went.
pub struct Done {
    /// The program to open now, for clients that finish the rest themselves.
    pub open: Option<PathBuf>,
    /// Windows Defender couldn't look at it.
    pub skipped: bool,
    /// None for an installer: what it leaves behind is its own business.
    pub got: Option<Got>,
}

/// Downloads a client from its makers, has it scanned and puts it in its place. Also gets a newer one.
pub fn fetch(net: &ureq::Agent, data: &Path, c: &Client, game: Option<&Game>, old: &Got, progress: &Progress) -> Result<Done, String> {
    let dir = match c.get {
        Get::Site => return Err(format!("{} is only on its own site.", c.name)),
        Get::InGame(..) | Get::Files(..) => {
            game.and_then(|g| g.dir.clone()).filter(|d| d.is_dir()).ok_or_else(|| format!("I can't find the folder of {}. Rescan your library and try again.", c.game))?
        }
        _ => folder(data),
    };
    let names: Vec<&str> = match c.get {
        Get::Keep(_, file) | Get::InGame(_, file) | Get::Setup(_, file, _) | Get::SetupInGame(_, file, ..) => vec![file],
        Get::Files(_, files, _) => files.to_vec(),
        Get::Site => vec![],
    };
    let (mut done, first) = get(net, data, c, &c.get.urls(), &names, &dir, old, progress)?;
    match c.get {
        Get::Files(..) => done.open = None,
        Get::Setup(..) | Get::SetupInGame(..) => (done.open, done.got) = (Some(first), None),
        _ => done.open = Some(first),
    }
    Ok(done)
}

#[allow(clippy::too_many_arguments)]
fn get(net: &ureq::Agent, data: &Path, c: &Client, urls: &[&str], names: &[&str], dir: &Path, old: &Got, progress: &Progress) -> Result<(Done, PathBuf), String> {
    let name = c.name;
    let temp = installer::Staging(folder(data).join(format!("new-{}", installer::unique())));
    let fresh = temp.0.join("files");
    fs::create_dir_all(&fresh).map_err(|e| format!("Couldn't create a folder for {name}: {e}"))?;
    let failed = || format!("Couldn't download {name}. Its site may be down, so try again later.");
    let (mut stamps, mut skipped) = (vec![], false);
    for (i, url) in urls.iter().enumerate() {
        let url = address(net, url)?;
        let mut answer = net.get(&url).call().map_err(|_| failed())?;
        stamps.push(stamp(&url, answer.headers()));
        let size = answer.body().content_length().unwrap_or(0);
        let zipped = url.ends_with(".zip");
        let file = if zipped { temp.0.join(format!("{i}.zip")) } else { fresh.join(names.get(i).ok_or_else(failed)?) };
        shop::save(&mut answer.body_mut().with_config().limit(LIMIT).reader(), &file, size, progress).map_err(|_| failed())?;
        // A page that says "not found" is no program.
        if !starts_with(&file, if zipped { b"PK" } else { b"MZ" }) {
            return Err(format!("{name}'s site sent something that isn't a program, so I didn't use it. Try again later."));
        }
        // A threat stops here.
        skipped |= matches!(installer::antivirus(&file)?, Scan::Skipped(_));
        if zipped {
            installer::unzip(&file, &fresh)?;
        }
    }
    let mut items = vec![];
    for n in names {
        let from = fresh.join(n);
        if !starts_with(&from, b"MZ") {
            return Err(format!("{name}'s download has changed and {n} isn't in it, so I didn't install it. Its own site has the steps."));
        }
        if n.ends_with(".exe") {
            // Marks it as downloaded, so Windows checks it as well before it runs.
            let _ = fs::write(format!("{}:Zone.Identifier", from.display()), "[ZoneTransfer]\r\nZoneId=3\r\n");
        }
        items.push((from, dir.join(n)));
    }
    let files = put_all(data, c.id, name, &items, old)?;
    let stamp = if stamps.iter().any(String::is_empty) { String::new() } else { stamps.join("|") };
    Ok((Done { open: None, skipped, got: Some(Got { stamp, files }) }, items[0].1.clone()))
}

fn starts_with(file: &Path, what: &[u8; 2]) -> bool {
    let mut b = [0; 2];
    fs::File::open(file).and_then(|mut f| std::io::Read::read_exact(&mut f, &mut b)).is_ok() && b == *what
}

fn aside(p: &Path) -> PathBuf {
    let mut n = p.as_os_str().to_os_string();
    n.push(".gamedock-old");
    n.into()
}

/// Moves files out of the way, or none of them when one is in use.
fn move_aside(files: &[&Path]) -> std::io::Result<()> {
    for (i, f) in files.iter().enumerate() {
        let _ = fs::remove_file(aside(f));
        if let Err(e) = if f.exists() { fs::rename(f, aside(f)) } else { Ok(()) } {
            move_back(&files[..i]);
            return Err(e);
        }
    }
    Ok(())
}

fn move_back(files: &[&Path]) {
    for f in files.iter().filter(|f| aside(f).exists()) {
        let _ = fs::remove_file(f);
        let _ = fs::rename(aside(f), f);
    }
}

fn put_all(data: &Path, id: &str, name: &str, items: &[(PathBuf, PathBuf)], old: &Got) -> Result<Vec<Put>, String> {
    let sorry = |e: std::io::Error| format!("Couldn't put {name} in place: {e}. If it or the game is open, close it and try again.");
    let keep = folder(data).join("originals").join(id);
    let mut out = vec![];
    for (from, to) in items {
        // The game's own file is copied once. A newer version goes over GameDock's file, not the game's.
        let before = match old.files.iter().find(|p| p.path == *to) {
            Some(p) => p.before.clone(),
            None if to.exists() && !to.starts_with(folder(data)) => {
                let copy = keep.join(to.file_name().unwrap_or_default());
                fs::create_dir_all(&keep).and_then(|_| fs::copy(to, &copy)).map_err(sorry)?;
                Some(copy)
            }
            None => None,
        };
        out.push(Put { path: to.clone(), sha256: shop::hash_file(from).map_err(sorry)?, before });
    }
    let places: Vec<&Path> = items.iter().map(|i| i.1.as_path()).collect();
    move_aside(&places).map_err(sorry)?;
    for (from, to) in items {
        // The game can be on another drive, where only copying works. The mark goes along.
        if let Err(e) = fs::rename(from, to).or_else(|_| fs::copy(from, to).map(drop)) {
            for p in &places {
                let _ = fs::remove_file(p);
            }
            move_back(&places);
            return Err(sorry(e));
        }
    }
    for p in places {
        let _ = fs::remove_file(aside(p));
    }
    Ok(out)
}

/// What GameDock can take away again. Installers have their own way out.
pub fn removable(data: &Path, c: &Client, got: Option<&Got>) -> Option<Got> {
    match (c.get, got) {
        (Get::Keep(_, file), _) if folder(data).join(file).is_file() => Some(Got { files: vec![Put { path: folder(data).join(file), ..Default::default() }], ..Default::default() }),
        (Get::InGame(..) | Get::Files(..), Some(g)) if !g.files.is_empty() => Some(g.clone()),
        _ => None,
    }
}

/// Takes a client's files away and puts the game's own files back.
pub fn remove(data: &Path, c: &Client, got: &Got) -> Result<(), String> {
    let sorry = |e: std::io::Error| format!("Couldn't remove {}: {e}. If it or the game is open, close it and try again.", c.name);
    let missing = got.files.iter().any(|f| f.before.as_ref().is_some_and(|b| !b.is_file()));
    if missing {
        return Err("The copy of the game's own file is gone, so I left everything as it is. Use Verify integrity in Steam to repair the game.".into());
    }
    let places: Vec<&Path> = got.files.iter().map(|f| f.path.as_path()).collect();
    move_aside(&places).map_err(sorry)?;
    for f in got.files.iter().filter(|f| f.path.parent().is_some_and(Path::is_dir)) {
        if let Some(Err(e)) = f.before.as_ref().map(|b| fs::copy(b, &f.path)) {
            for p in got.files.iter().filter(|p| p.before.is_some()) {
                let _ = fs::remove_file(&p.path);
            }
            move_back(&places);
            return Err(sorry(e));
        }
    }
    for p in places {
        let _ = fs::remove_file(aside(p));
    }
    let _ = fs::remove_dir_all(folder(data).join("originals").join(c.id));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::io::{Read, Write};

    fn game(id: &str, name: &str, steam: Option<&str>) -> Game {
        Game { id: id.into(), name: name.into(), steam_id: steam.map(str::to_string), ..Default::default() }
    }

    #[test]
    fn every_client_is_complete() {
        for (i, c) in CLIENTS.iter().enumerate() {
            assert!(CLIENTS[..i].iter().all(|o| o.id != c.id) && c.site.starts_with("https://"));
            for url in c.get.urls() {
                assert!(url.starts_with("https://") && (url.ends_with(".exe") || url.ends_with(".dll") || url.ends_with(".zip")), "{}", c.id);
            }
            if let Get::Files(_, files, _) = c.get {
                assert!(files.iter().all(|f| !f.contains(['/', '\\'])));
            }
        }
    }

    #[test]
    fn only_the_right_game_counts_as_owned() {
        let mw2 = by_id("mw2").unwrap();
        let games = [game("steam:3595230", "Call of Duty®: Modern Warfare® 2", Some("3595230")), game("manual:a", "Call of Duty: Modern Warfare 2", None)];
        assert_eq!(owned(mw2, &games[..1]).map(|g| &g.id), None, "the newer game with the same name");
        assert_eq!(owned(mw2, &games).unwrap().id, "manual:a");
        assert_eq!(owned(mw2, &[game("steam:10190", "MW2 Multiplayer", Some("10190"))]).unwrap().id, "steam:10190");
        let cod1 = by_id("cod1").unwrap();
        assert!(owned(cod1, &[game("x", "Call of Duty®", None)]).is_none(), "today's app, not the first game");
        assert!(owned(cod1, &[game("steam:2620", "Call of Duty® (2003)", Some("2620"))]).is_some());
        let dir = std::env::temp_dir().join(format!("gamedock-cod1-{}", installer::unique()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("CoDMP.exe"), "MZ").unwrap();
        assert!(owned(cod1, &[Game { dir: Some(dir.clone()), ..game("x", "Call of Duty", None) }]).is_some());
        fs::remove_dir_all(dir).unwrap();
        assert!(owned(by_id("iw").unwrap(), &[Game { store: "Xbox".into(), ..game("x", "Call of Duty: Infinite Warfare", None) }]).is_none());
        let mw2cr = [game("x", "Call of Duty®: Modern Warfare® 2 Campaign Remastered", None)];
        assert!(owned(by_id("mw2cr").unwrap(), &mw2cr).is_some() && owned(mw2, &mw2cr).is_none());
        assert!(owned(by_id("bf3").unwrap(), &[game("x", "Battlefield™ 3", None)]).is_some());
    }

    #[test]
    fn players_are_counted_without_bots() {
        let p = plutonium(&json!({"players": {"t6zm": 829, "t6mp": 383, "t4sp": 90, "t4mp": 37, "iw5mp": "?"}}));
        assert_eq!(p, [("waw", 127), ("bo2", 1212)]);
        assert_eq!(iw4x(&json!({"servers": [{"clients": 3, "bots": 9}, {"clients": 0}, {"clients": 9999}]})), [("mw2", 67)]);
        assert_eq!(alterware(&json!({"iw6": {"players": 4}, "t7": {"players": 17}})), [("ghosts", 4), ("bo3", 17)]);
        let full = json!({"players": [{"name": "a", "ping": "0"}, {"name": "b", "ping": "53"}, {"name": "c", "ping": 20}, {"name": "d", "ping": "999"}, {"name": "e", "ping": "31"}, {"name": "f", "ping": "31"}]});
        assert_eq!(cod2x(&json!({"servers": [full, full, {}, {"players": [{"name": "a", "ping": "40"}]}]})), [("cod2", 4)]);
        let page = r#"<p>x</p><script type="application/json" id="server-snapshot">{"servers":[{"clients":18,"bots":17,"humans":1},{"clients":0,"humans":0}]}</script><p>"#;
        assert_eq!(s2x(&serde_json::from_str(list_in(page)).unwrap()), [("wwii", 1)]);
        assert_eq!(list_in("{}"), "{}");
        for read in [plutonium, iw4x, alterware, cod2x, s2x] {
            assert!(read(&json!({"error": "down"})).is_empty());
        }
    }

    /// Serves one answer on this PC.
    fn serve(status: &'static str, body: Vec<u8>) -> String {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let at = format!("http://{}/file.exe", l.local_addr().unwrap());
        std::thread::spawn(move || {
            let (mut s, _) = l.accept().unwrap();
            let _ = s.read(&mut [0; 4096]);
            let _ = s.write_all(format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).as_bytes());
            let _ = s.write_all(&body);
        });
        at
    }

    fn lab() -> (PathBuf, PathBuf) {
        let data = std::env::temp_dir().join(format!("gamedock-clients-{}", installer::unique()));
        fs::create_dir_all(data.join("game")).unwrap();
        (data.clone(), data.join("game"))
    }

    #[test]
    fn only_programs_are_put_in_place() {
        let (data, dir) = lab();
        let (net, p, c) = (crate::catalog::agent(), Progress::new("T7x"), by_id("bo3").unwrap());
        let to = dir.join("t7x.exe");
        fs::write(&to, "old").unwrap();
        let get = |url: String, old: &Got| get(&net, &data, c, &[&url], &["t7x.exe"], &dir, old, &p);
        for url in [serve("404 Not Found", b"MZ".to_vec()), serve("200 OK", b"<html>moved</html>".to_vec()), serve("200 OK", vec![])] {
            assert!(get(url, &Got::default()).is_err());
            assert_eq!(fs::read(&to).unwrap(), b"old", "the old one stays");
        }
        let (done, at) = get(serve("200 OK", b"MZ harmless".to_vec()), &Got::default()).unwrap();
        let got = done.got.unwrap();
        assert_eq!((at.as_path(), fs::read(&to).unwrap()), (to.as_path(), b"MZ harmless".to_vec()));
        assert!(fs::read_to_string(format!("{}:Zone.Identifier", to.display())).unwrap().contains("ZoneId=3"));
        assert!(untouched(&got) && got.files[0].before.is_some());
        // A newer one doesn't take GameDock's own file for the game's.
        let newer = get(serve("200 OK", b"MZ harmless two".to_vec()), &got).unwrap().0.got.unwrap();
        assert!(!untouched(&got) && untouched(&newer));
        assert_eq!(fs::read_dir(folder(&data)).unwrap().count(), 1, "only the original is kept");
        let g = Game { dir: Some(dir.clone()), ..Default::default() };
        assert_eq!(find(&data, c, Some(&g), &[]), Some(to.clone()));
        assert_eq!(find(&data, by_id("bo2").unwrap(), Some(&g), &[]), None);
        remove(&data, c, &newer).unwrap();
        assert_eq!(fs::read(&to).unwrap(), b"old", "back as it was");
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        let links = [PathBuf::from(r"C:\x\Uninstall IW4x.lnk"), PathBuf::from(r"C:\x\IW4x.lnk")];
        assert_eq!(find(&data, by_id("mw2").unwrap(), None, &links), Some(links[1].clone()));
        fs::remove_dir_all(data).unwrap();
    }

    fn zip(files: &[(&str, &str)]) -> Vec<u8> {
        let mut z = zip::ZipWriter::new(std::io::Cursor::new(vec![]));
        for (n, text) in files {
            z.start_file(*n, zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(text.as_bytes()).unwrap();
        }
        z.finish().unwrap().into_inner()
    }

    #[test]
    fn a_client_made_of_game_files_goes_in_and_out() {
        let (data, dir) = lab();
        let (net, p, c) = (crate::catalog::agent(), Progress::new("CoD2x"), by_id("cod2").unwrap());
        let Get::Files(_, names, play) = c.get else { panic!() };
        fs::write(dir.join("mss32.dll"), "MZ the game's").unwrap();
        fs::write(dir.join(play), "MZ game").unwrap();
        let g = Game { dir: Some(dir.clone()), ..Default::default() };
        assert_eq!(find(&data, c, Some(&g), &[]), None);
        let get = |body: Vec<u8>, old: &Got| {
            let url = serve("200 OK", body).replace("file.exe", "file.zip");
            get(&net, &data, c, &[&url], names, &dir, old, &p)
        };
        assert!(get(zip(&[("mss32.dll", "MZ new")]), &Got::default()).is_err(), "a file is missing");
        assert_eq!(fs::read(dir.join("mss32.dll")).unwrap(), b"MZ the game's");
        let got = get(zip(&[("mss32.dll", "MZ new"), ("mss32_original.dll", "MZ copy"), ("manual.txt", "hi")]), &Got::default()).unwrap().0.got.unwrap();
        assert_eq!(find(&data, c, Some(&g), &[]), Some(dir.join(play)));
        assert!(!dir.join("manual.txt").exists());
        // While the game runs nothing changes.
        let held = fs::OpenOptions::new().read(true).share_mode_none().open(dir.join("mss32_original.dll")).unwrap();
        assert!(remove(&data, c, &got).is_err());
        assert!(get(zip(&[("mss32.dll", "MZ 2"), ("mss32_original.dll", "MZ 2")]), &got).is_err());
        drop(held);
        assert!(untouched(&got));
        remove(&data, c, &got).unwrap();
        assert_eq!(fs::read(dir.join("mss32.dll")).unwrap(), b"MZ the game's");
        assert!(!dir.join("mss32_original.dll").exists());
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 2, "nothing is left behind");
        fs::remove_dir_all(data).unwrap();
    }

    trait Lock {
        fn share_mode_none(&mut self) -> &mut Self;
    }
    impl Lock for fs::OpenOptions {
        fn share_mode_none(&mut self) -> &mut Self {
            std::os::windows::fs::OpenOptionsExt::share_mode(self, 0)
        }
    }

    #[test]
    fn the_newest_version_is_filled_in() {
        let url = "https://github.com/a/b/releases/download/v{v}/b_{v}.zip";
        assert_eq!(with_version(url, "/a/b/releases/tag/v1.4.6.8").as_deref(), Some("https://github.com/a/b/releases/download/v1.4.6.8/b_1.4.6.8.zip"));
        for page in ["/a/b/releases", "/a/b/releases/tag/", "/a/b/releases/tag/v1/../../x", "/login"] {
            assert_eq!(with_version(url, page), None);
        }
    }

    #[test]
    fn only_what_gamedock_put_there_can_be_removed() {
        let data = Path::new(r"C:\d");
        let got = Got { files: vec![Put::default()], ..Default::default() };
        assert!(removable(data, by_id("bo2").unwrap(), None).is_none(), "someone else put it on this PC");
        assert!(removable(data, by_id("bo3").unwrap(), None).is_none() && removable(data, by_id("bo3").unwrap(), Some(&got)).is_some());
        assert!(removable(data, by_id("mw2").unwrap(), Some(&got)).is_none(), "its installer has its own way out");
    }

    /// Reads only what each site says about its download, not the download itself.
    #[test]
    #[ignore = "asks the real sites"]
    fn live_downloads_are_there() {
        let net = crate::catalog::agent();
        for c in CLIENTS.iter().filter(|c| c.get != Get::Site) {
            println!("{}: {:?}", c.id, newest_stamp(&net, &c.get.urls()));
        }
    }

    #[test]
    #[ignore = "asks the real sites"]
    fn live_player_counts() {
        let p = players(&crate::catalog::agent());
        println!("{p:?}");
        assert_eq!(p.len(), 11);
    }
}
