//! Talks to OneLobby's friends server (server/worker.js) from its own thread.
//!
//! Nothing is sent until someone turns friends on. After that the app checks in about once a
//! minute, and friends see a name, whether the person is online, and the game being played.

use crate::core::*;
use serde::Deserialize;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};

/// Where the friends server lives.
const SERVER: &str = "https://gamedock-friends.gamedock-app.workers.dev";
const CHECK_IN: Duration = Duration::from_secs(60);
const LOOK: Duration = Duration::from_secs(15);

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Person {
    pub id: u64,
    pub name: String,
    pub online: bool,
    pub playing: String,
    /// The code of the game they host, when that game takes one.
    pub join: String,
}

/// Everything the Friends tab shows.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Circle {
    pub name: String,
    pub code: String,
    pub hidden: bool,
    /// Others can find this person by name.
    pub find: bool,
    pub friends: Vec<Person>,
    pub requests: Vec<Person>,
    pub sent: Vec<Person>,
    pub blocked: Vec<Person>,
    /// Lobbies friends asked this person into.
    pub invites: Vec<crate::party::Invite>,
}

#[derive(Clone, Debug)]
pub enum Ask {
    /// A name, and the account's key when signed in.
    Join(String, Option<String>),
    /// Friends is on for the account that was just signed in to.
    Use(String),
    /// One server action and what to say when it worked.
    Do { path: &'static str, body: Value, said: String },
    /// Look for people by name. Empty for a few at random.
    Find(String),
    Leave,
    /// Games whose names may be shared while they run.
    Games(Vec<Playable>),
    /// Refresh now instead of at the next turn.
    CheckIn,
    Forget,
}

pub enum Report {
    Joined { key: String, circle: Circle },
    Fresh { circle: Circle, said: Option<String> },
    Found(Result<Vec<Person>, String>),
    Left,
    /// The server has no record of this copy's key.
    Unknown,
    /// Turned off on another PC with the same account.
    Off,
    Failed { text: String, asked: bool },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Playable {
    id: String,
    name: String,
    steam_id: Option<String>,
    exe: Option<String>,
    dir: Option<String>,
}

pub fn server() -> String {
    #[cfg(any(test, feature = "shots"))]
    if let Ok(s) = std::env::var("GAMEDOCK_SERVER") {
        return s;
    }
    SERVER.to_string()
}

/// "ABCD2345" reads better as "ABCD-2345".
pub fn code_text(code: &str) -> String {
    match code.split_at_checked(4) {
        Some((a, b)) => format!("{a}-{b}"),
        None => code.into(),
    }
}

/// `near` is true while the window is in front, when news should come quicker.
pub fn start(key: Option<String>, near: std::sync::Arc<std::sync::atomic::AtomicBool>, report: impl Fn(Report) + Send + 'static) -> Sender<Ask> {
    let (send, asks) = channel();
    std::thread::spawn(move || {
        let mut me = Client::new(key);
        let mut games: Vec<Playable> = vec![];
        let mut told = (String::new(), String::new());
        let mut hidden = true; // until the server says otherwise, don't mention any game
        let mut last: Option<Instant> = None;
        loop {
            let ask = if me.key.is_none() {
                match asks.recv() {
                    Ok(a) => Some(a),
                    Err(_) => return,
                }
            } else {
                let wait = if last.is_none() { Duration::ZERO } else { LOOK };
                match asks.recv_timeout(wait) {
                    Ok(a) => Some(a),
                    Err(RecvTimeoutError::Timeout) => None,
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            };
            let mut asked = true;
            let result = match ask {
                Some(Ask::Games(g)) => {
                    games = g;
                    continue;
                }
                Some(Ask::Forget) => {
                    me.key = None;
                    continue;
                }
                Some(Ask::Use(key)) => {
                    (me.key, last, hidden) = (Some(key), None, true);
                    continue;
                }
                Some(Ask::Find(name)) => match me.call("find", &json!({ "name": name })) {
                    Err(Trouble::Said(text)) => Ok(Report::Found(Err(text))),
                    r => r.map(|v| Report::Found(Ok(people(v)))),
                },
                Some(Ask::Join(name, account)) => me.join(&name, account),
                Some(Ask::Leave) => me.call("leave", &json!({})).map(|_| {
                    me.key = None;
                    Report::Left
                }),
                Some(Ask::Do { path, body, said }) => me.circle(path, &body, Some(said)),
                other => {
                    let playing = if hidden { Default::default() } else { playing_and_code(&games) };
                    asked = false;
                    let pause = if near.load(std::sync::atomic::Ordering::Relaxed) { CHECK_IN / 2 } else { CHECK_IN };
                    if other.is_none() && playing == told && last.is_some_and(|t| t.elapsed() < pause) {
                        continue;
                    }
                    last = Some(Instant::now());
                    let r = me.circle("sync", &json!({ "playing": playing.0, "join": playing.1 }), None);
                    told = playing;
                    r
                }
            };
            report(match result {
                Ok(r) => {
                    if let Report::Joined { circle, .. } | Report::Fresh { circle, .. } = &r {
                        hidden = circle.hidden;
                    }
                    r
                }
                Err(Trouble::Unknown) => {
                    me.key = None;
                    Report::Unknown
                }
                Err(Trouble::Off) => {
                    me.key = None;
                    Report::Off
                }
                Err(Trouble::Said(text)) => Report::Failed { text, asked },
            });
        }
    });
    send
}

#[derive(Debug)]
pub enum Trouble {
    Unknown,
    /// Signed in, but friends is off.
    Off,
    Said(String),
}

impl Trouble {
    pub fn text(self) -> String {
        match self {
            Trouble::Unknown => "You're signed out on this PC. Sign in again.".into(),
            Trouble::Off => "Friends is off.".into(),
            Trouble::Said(t) => t,
        }
    }
}

pub struct Client {
    net: ureq::Agent,
    server: String,
    key: Option<String>,
}

impl Client {
    pub fn new(key: Option<String>) -> Client {
        Client { net: crate::catalog::agent_with(Duration::from_secs(20)), server: server(), key }
    }

    pub fn call(&self, path: &str, body: &Value) -> Result<Value, Trouble> {
        let said = |t: &str| Trouble::Said(t.to_string());
        if self.server.is_empty() {
            return Err(said("Friends isn't switched on yet. It's coming in an update."));
        }
        let mut ask = self.net.post(format!("{}/{path}", self.server)).header("Content-Type", "application/json");
        if let Some(k) = &self.key {
            ask = ask.header("Authorization", format!("Bearer {k}"));
        }
        // Local test servers have no certificate. The real address is always https.
        let local = cfg!(any(test, feature = "shots")) && self.server.starts_with("http://127.0.0.1:");
        let mut answer = ask
            .config()
            .http_status_as_error(false)
            .https_only(!local)
            .build()
            .send(body.to_string())
            .map_err(|_| said("Can't reach the friends server. Check your internet connection."))?;
        let status = answer.status().as_u16();
        let text = answer.body_mut().read_to_string().unwrap_or_default();
        let value: Value = serde_json::from_str(&text).unwrap_or_default();
        match (status, value["error"].as_str()) {
            (200, None) if value.is_object() => Ok(value),
            (401, Some(_)) => Err(Trouble::Unknown),
            (409, Some("Friends is off for this account.")) => Err(Trouble::Off),
            // The app is newer than the server.
            (404, Some("Not found.")) => Err(said("This isn't switched on yet. Try again later.")),
            (_, Some(e)) => Err(said(e)),
            _ => Err(said("The friends server isn't working right now. Try again later.")),
        }
    }

    fn circle(&self, path: &str, body: &Value, said: Option<String>) -> Result<Report, Trouble> {
        let mut circle = read(self.call(path, body)?)?;
        circle.friends.sort_by_key(|p| (!p.online, p.playing.is_empty(), p.name.to_lowercase()));
        Ok(Report::Fresh { circle, said })
    }

    fn join(&mut self, name: &str, account: Option<String>) -> Result<Report, Trouble> {
        self.key = account;
        let v = self.call("join", &json!({ "name": name }))?;
        let key = v["key"].as_str().filter(|k| k.len() == 64).map(str::to_string);
        let key = key.ok_or(Trouble::Said("The friends server sent an answer I couldn't read.".into()))?;
        let circle = read(v)?;
        self.key = Some(key.clone());
        Ok(Report::Joined { key, circle })
    }
}

/// The people in an answer to a search.
pub fn people(mut v: Value) -> Vec<Person> {
    serde_json::from_value(v["people"].take()).unwrap_or_default()
}

fn read(v: Value) -> Result<Circle, Trouble> {
    serde_json::from_value(v).map_err(|_| Trouble::Said("The friends server sent an answer I couldn't read.".into()))
}

// ---------------------------------------------------------------- what is being played

/// Games hidden in the library are never mentioned to friends.
pub fn playables(games: &[Game], hidden: &[String]) -> Vec<Playable> {
    let low = |p: &Path| p.to_string_lossy().to_lowercase();
    let list = games.iter().filter(|g| !hidden.contains(&g.id)).map(|g| {
        let exe = g.exe.clone().or_else(|| Some(PathBuf::from(&g.launch))).filter(|p| p.is_absolute() && p.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe")));
        // The number only means "running through Steam" for games that came from there.
        let steam_id = g.steam_id.clone().filter(|_| g.store == "Steam");
        let dir = g.dir.as_ref().filter(|d| steam_id.is_none() && !crate::identify::is_shared(d));
        Playable { id: g.id.clone(), name: g.name.clone(), steam_id, exe: exe.map(|p| low(&p)), dir: dir.map(|d| low(d) + "\\") }
    });
    list.collect()
}

pub fn playing_now(games: &[Playable]) -> Option<String> {
    running(games).map(|g| g.name.clone())
}

/// The game being played and, when that game hosts for friends and says so, its join code.
fn playing_and_code(games: &[Playable]) -> (String, String) {
    let Some(g) = running(games) else { return Default::default() };
    let code = crate::scanner::registered().into_iter().find(|e| g.id == e.id && !e.code.is_empty() && e.pid != 0);
    // The code only counts while the game that wrote it is still running. That program is the
    // listed one, or one in its folder that it started.
    let code = code.filter(|e| program(e.pid).is_some_and(|p| wrote(&e.exe, &p)));
    (g.name.clone(), code.map(|e| e.code).unwrap_or_default())
}

fn running(games: &[Playable]) -> Option<&Playable> {
    // Steam keeps the running game's number in the registry.
    let steam = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER)
        .open_subkey(r"Software\Valve\Steam")
        .and_then(|k| k.get_value::<u32, _>("RunningAppID"))
        .unwrap_or(0);
    if steam != 0 {
        let id = steam.to_string();
        // A game that isn't on the list may be a hidden one, so say nothing about it.
        return games.iter().find(|g| g.steam_id.as_ref() == Some(&id));
    }
    if games.iter().all(|g| g.exe.is_none() && g.dir.is_none()) {
        return None;
    }
    let running = programs();
    pick(games, &running)
}

fn wrote(exe: &Path, program: &str) -> bool {
    let low = |p: &Path| p.to_string_lossy().to_lowercase();
    low(exe) == program || exe.parent().is_some_and(|d| program.starts_with(&(low(d) + "\\")))
}

/// The path of one running program.
fn program(pid: u32) -> Option<String> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW};
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return None;
        }
        let mut path = [0u16; 1024];
        let mut len = path.len() as u32;
        let ok = QueryFullProcessImageNameW(process, 0, path.as_mut_ptr(), &mut len) != 0;
        CloseHandle(process);
        ok.then(|| String::from_utf16_lossy(&path[..len as usize]).to_lowercase())
    }
}

pub fn is_running(g: &Game) -> bool {
    playing_now(&playables(std::slice::from_ref(g), &[])).is_some()
}

/// Counts play time for games added by hand, which no store does. Reports each full minute.
pub fn clock(games: std::sync::Arc<std::sync::Mutex<Vec<Playable>>>, report: impl Fn(String) + Send + 'static) {
    std::thread::spawn(move || {
        let mut halves: std::collections::HashMap<String, u32> = Default::default();
        loop {
            std::thread::sleep(Duration::from_secs(30));
            let list = games.lock().unwrap_or_else(|e| e.into_inner()).clone();
            if list.is_empty() {
                continue;
            }
            let running = programs();
            for g in list.iter().filter(|g| pick(std::slice::from_ref(g), &running).is_some()) {
                let n = halves.entry(g.id.clone()).or_default();
                *n += 1;
                if *n % 2 == 0 {
                    report(g.id.clone());
                }
            }
        }
    });
}

fn pick<'a>(games: &'a [Playable], running: &[String]) -> Option<&'a Playable> {
    let exact = games.iter().find(|g| g.exe.as_ref().is_some_and(|e| running.contains(e)));
    let inside = || games.iter().find(|g| g.dir.as_ref().is_some_and(|d| running.iter().any(|r| r.starts_with(d.as_str()))));
    exact.or_else(inside)
}

/// Paths of the programs running now, the same list Task Manager shows.
fn programs() -> Vec<String> {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::*;
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW};
    let mut out = Vec::new();
    unsafe {
        let list = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if list == INVALID_HANDLE_VALUE {
            return out;
        }
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let mut more = Process32FirstW(list, &mut entry);
        while more != 0 {
            let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, entry.th32ProcessID);
            if !process.is_null() {
                let mut path = [0u16; 1024];
                let mut len = path.len() as u32;
                if QueryFullProcessImageNameW(process, 0, path.as_mut_ptr(), &mut len) != 0 {
                    out.push(String::from_utf16_lossy(&path[..len as usize]).to_lowercase());
                }
                CloseHandle(process);
            }
            more = Process32NextW(list, &mut entry);
        }
        CloseHandle(list);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game(id: &str, name: &str, dir: &str, launch: &str) -> Game {
        Game { id: id.into(), name: name.into(), dir: Some(dir.into()), launch: launch.into(), ..Default::default() }
    }

    #[test]
    fn running_games_are_recognised() {
        let games = [
            game("epic:1", "Epic Game", r"D:\Epic\Games\One", "com.epicgames.launcher://x"),
            Game { dir: None, ..game("manual:x", "Mine", "", r"C:\Users\Me\Desktop\Mine.exe") },
            game("epic:2", "Secret", r"D:\Epic\Games\Two", "x"),
            game("epic:3", "Whole drive", r"D:\", "x"),
            Game { exe: Some(r"E:\G\Real\bin\Real.exe".into()), ..game("manual:y", "Shortcut", r"E:\G\Real", r"C:\Users\Me\Desktop\Real.lnk") },
        ];
        let list = playables(&games, &["epic:2".into()]);
        let on = |p: &str| pick(&list, &[p.to_lowercase()]).map(|g| g.name.clone());
        assert_eq!(on(r"D:\Epic\Games\One\Bin\Game.exe").as_deref(), Some("Epic Game"));
        assert_eq!(on(r"C:\Users\Me\Desktop\Mine.exe").as_deref(), Some("Mine"));
        assert_eq!(on(r"C:\Users\Me\Desktop\Other.exe"), None);
        assert_eq!(on(r"E:\G\Real\bin\Real.exe").as_deref(), Some("Shortcut"));
        assert_eq!(on(r"E:\G\Real\bin\Child.exe").as_deref(), Some("Shortcut"), "started by its launcher");
        assert_eq!(on(r"D:\Epic\Games\One More\Game.exe"), None);
        assert_eq!(on(r"D:\Epic\Games\Two\Secret.exe"), None, "hidden games stay private");
    }

    #[test]
    fn this_test_shows_up_as_running() {
        let me = std::env::current_exe().unwrap().to_string_lossy().to_lowercase();
        assert!(programs().contains(&me));
        assert_eq!(program(std::process::id()), Some(me));
        assert_eq!(program(0), None);
    }

    #[test]
    fn a_code_counts_only_from_the_game_itself() {
        let exe = Path::new(r"D:\Games\My\My.exe");
        assert!(wrote(exe, r"d:\games\my\my.exe"));
        assert!(wrote(exe, r"d:\games\my\bin\my-win64.exe"), "started by its launcher");
        assert!(!wrote(exe, r"d:\games\my other\my.exe"));
        assert!(!wrote(exe, r"c:\windows\notepad.exe"));
    }

    #[test]
    fn codes_are_easy_to_read() {
        assert_eq!(code_text("ABCD2345"), "ABCD-2345");
        assert_eq!(code_text(""), "");
        assert_eq!(code_text("é"), "é");
    }
}
