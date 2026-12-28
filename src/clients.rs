//! Fan-made clients that keep older shooters going. Each one works on the person's own copy of
//! the game: GameDock gets the client from its makers' own address and never any game files.

use crate::core::*;
use crate::installer::{self, Scan};
use crate::progress::Progress;
use crate::shop;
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
    /// Only its own site has the steps.
    Site,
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
    client("uo", "Call of Duty: United Offensive", "CoDUO+", &["2640"], "https://github.com/coduoplus/coduoplus", Get::Site),
    client("cod2", "Call of Duty 2", "CoD2x", &["2630"], "https://cod2x.me/", Get::Site),
    client("cod4", "Call of Duty 4: Modern Warfare", "CoD4x", &["7940"], "https://cod4x.ovh/", Get::Site),
    client("waw", "Call of Duty: World at War", "Plutonium", &["10090"], "https://plutonium.pw/", PLUTONIUM),
    client("mw2cr", "Call of Duty: Modern Warfare 2 Campaign Remastered", "H2-Mod", &[], "https://github.com/alicealys/h2-mod", Get::InGame("https://h2-mod.alicent.cat/data/h2-mod.exe", "h2-mod.exe")),
    client("mw2", "Call of Duty: Modern Warfare 2", "IW4x", &["10180", "10190"], "https://iw4x.io/", Get::Setup("https://cdn.iw4x.io/xi/win/xi-win-Setup.exe", "iw4x-setup.exe", &["iw4x"])),
    client("bo1", "Call of Duty: Black Ops", "Plutonium", &["42700", "42710"], "https://plutonium.pw/", PLUTONIUM),
    client("bf3", "Battlefield 3", "Venice Unleashed", &["1238820"], "https://veniceunleashed.net/", Get::Setup("https://veniceunleashed.net/files/vu.exe", "vu-setup.exe", &["venice unleashed", "vu"])),
    client("mw3", "Call of Duty: Modern Warfare 3", "Plutonium", &["42680", "42690"], "https://plutonium.pw/", PLUTONIUM),
    client("bo2", "Call of Duty: Black Ops II", "Plutonium", &["202970", "202990", "212910"], "https://plutonium.pw/", PLUTONIUM),
    client("bf4", "Battlefield 4", "Warsaw Revamped", &["1238860"], "https://warsaw.gg/", Get::Site),
    client("bo2sp", "Call of Duty: Black Ops II", "T6SP-Mod, for the campaign", &["202970", "202990", "212910"], "https://github.com/Rattpak/T6SP-Mod-Release", Get::Site),
    client("ghosts", "Call of Duty: Ghosts", "AlterWare", &["209160", "209170"], "https://alterware.dev/", ALTERWARE),
    client("aw", "Call of Duty: Advanced Warfare", "AlterWare", &["209650", "209660"], "https://alterware.dev/", ALTERWARE),
    client("bo3", "Call of Duty: Black Ops III", "T7x", &["311210"], "https://alterware.dev/", Get::InGame("https://master.bo3.eu/t7x/t7x.exe", "t7x.exe")),
    client("bf1", "Battlefield 1", "Marne", &["1238840"], "https://marne.io/", DISPATCH),
    client("iw", "Call of Duty: Infinite Warfare", "IW7-Mod", &["292730", "292880"], "https://auroramod.dev/", Get::InGame("https://github.com/auroramod/iw7-mod/releases/latest/download/iw7-mod.exe", "iw7-mod.exe")),
    client("mwr", "Call of Duty: Modern Warfare Remastered", "H1-Mod", &["393080", "393100"], "https://auroramod.dev/", Get::InGame("https://github.com/auroramod/h1-mod/releases/latest/download/h1-mod.exe", "h1-mod.exe")),
    client("hmw", "Call of Duty: Modern Warfare Remastered", "HorizonMW", &["393080", "393100"], "https://horizonmw.org/", Get::Site),
    client("wwii", "Call of Duty: WWII", "S2x", &["476600", "476620"], "https://s2x.dev/", Get::InGame("https://updater.s2x.dev/s2x/s2x.exe", "s2x.exe")),
    client("swbf2", "STAR WARS Battlefront II", "KYBER", &["1237950"], "https://kyber.gg/", Get::Site),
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
}

fn owned<'a>(c: &Client, games: &'a [Game]) -> Option<&'a Game> {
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
        Get::Site => return None,
    };
    file.is_file().then_some(file)
}

fn shortcuts() -> Vec<PathBuf> {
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

pub fn look(net: &ureq::Agent, data: &Path, games: &[Game]) -> Status {
    let links = shortcuts();
    let mut s = Status { players: players(net), ..Default::default() };
    for c in &CLIENTS {
        let game = owned(c, games);
        if let Some(p) = find(data, c, game, &links) {
            s.ready.insert(c.id, p);
        }
        if let Some(g) = game {
            s.own.insert(c.id, g.id.clone());
        }
    }
    s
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

/// Downloads a client from its makers, has it scanned and puts it in its place.
/// Returns the program to open and whether the scan was skipped.
pub fn fetch(net: &ureq::Agent, data: &Path, c: &Client, game: Option<&Game>, progress: &Progress) -> Result<(PathBuf, bool), String> {
    let (url, to) = match c.get {
        Get::Keep(url, file) | Get::Setup(url, file, _) => (url, folder(data).join(file)),
        Get::InGame(url, file) => match game.and_then(|g| g.dir.as_ref()).filter(|d| d.is_dir()) {
            Some(dir) => (url, dir.join(file)),
            None => return Err(format!("I can't find the folder of {}. Rescan your library and try again.", c.game)),
        },
        Get::Site => return Err(format!("{} is only on its own site.", c.name)),
    };
    get(net, data, url, &to, c.name, progress)
}

fn get(net: &ureq::Agent, data: &Path, url: &str, to: &Path, name: &str, progress: &Progress) -> Result<(PathBuf, bool), String> {
    let home = folder(data);
    let temp = installer::Staging(home.join(format!("new-{}", installer::unique())));
    fs::create_dir_all(&temp.0).map_err(|e| format!("Couldn't create a folder for {name}: {e}"))?;
    let fresh = temp.0.join(to.file_name().ok_or("That file has no name.")?);
    let failed = |_| format!("Couldn't download {name}. Its site may be down, so try again later.");
    let mut answer = net.get(url).call().map_err(|e| failed(e.to_string()))?;
    let size = answer.body().content_length().unwrap_or(0);
    shop::save(&mut answer.body_mut().with_config().limit(LIMIT).reader(), &fresh, size, progress).map_err(|e| failed(e.to_string()))?;
    // A page that says "not found" is no program.
    let start = fs::File::open(&fresh).and_then(|mut f| {
        let mut b = [0; 2];
        std::io::Read::read_exact(&mut f, &mut b).map(|_| b)
    });
    if start.ok() != Some(*b"MZ") {
        return Err(format!("{name}'s site sent something that isn't a program, so I didn't use it. Try again later."));
    }
    // A threat stops here.
    let skipped = matches!(installer::antivirus(&fresh)?, Scan::Skipped(_));
    // Marks it as downloaded, so Windows checks it as well before it runs.
    let _ = fs::write(format!("{}:Zone.Identifier", fresh.display()), "[ZoneTransfer]\r\nZoneId=3\r\n");
    let put = fs::rename(&fresh, to).or_else(|_| {
        // The game can be on another drive. The mark goes along.
        fs::copy(&fresh, to).map(drop)
    });
    put.map_err(|e| format!("Couldn't put {name} in place: {e}. If it's open, close it and try again."))?;
    Ok((to.to_path_buf(), skipped))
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
            if let Get::Keep(url, file) | Get::InGame(url, file) | Get::Setup(url, file, _) = c.get {
                assert!(url.starts_with("https://") && file.ends_with(".exe") && !file.contains(['/', '\\']), "{}", c.id);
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

    #[test]
    fn only_programs_are_put_in_place() {
        let data = std::env::temp_dir().join(format!("gamedock-clients-{}", installer::unique()));
        let dir = data.join("game");
        fs::create_dir_all(&dir).unwrap();
        let (net, to, p) = (crate::catalog::agent(), dir.join("t7x.exe"), Progress::new("T7x"));
        fs::write(&to, "old").unwrap();
        for url in [serve("404 Not Found", b"MZ".to_vec()), serve("200 OK", b"<html>moved</html>".to_vec()), serve("200 OK", vec![])] {
            assert!(get(&net, &data, &url, &to, "T7x", &p).is_err());
            assert_eq!(fs::read(&to).unwrap(), b"old", "the old one stays");
        }
        let (at, _) = get(&net, &data, &serve("200 OK", b"MZ harmless".to_vec()), &to, "T7x", &p).unwrap();
        assert_eq!((at.as_path(), fs::read(&to).unwrap()), (to.as_path(), b"MZ harmless".to_vec()));
        assert!(fs::read_to_string(format!("{}:Zone.Identifier", to.display())).unwrap().contains("ZoneId=3"));
        assert_eq!(fs::read_dir(folder(&data)).unwrap().count(), 0, "nothing is left behind");
        let g = Game { dir: Some(dir), ..Default::default() };
        assert_eq!(find(&data, by_id("bo3").unwrap(), Some(&g), &[]), Some(to));
        assert_eq!(find(&data, by_id("bo2").unwrap(), Some(&g), &[]), None);
        let links = [PathBuf::from(r"C:\x\Uninstall IW4x.lnk"), PathBuf::from(r"C:\x\IW4x.lnk")];
        assert_eq!(find(&data, by_id("mw2").unwrap(), None, &links), Some(links[1].clone()));
        fs::remove_dir_all(data).unwrap();
    }

    #[test]
    #[ignore = "asks the real sites"]
    fn live_player_counts() {
        let p = players(&crate::catalog::agent());
        println!("{p:?}");
        assert_eq!(p.len(), 11);
    }
}
