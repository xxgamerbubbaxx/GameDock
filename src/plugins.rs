//! Plugins: small scripts and colour themes that people can switch on.
//!
//! A script can see the library, show its own page, show messages, remember things for itself, and
//! start a game when its button is pressed. That is all. The script engine has no way to reach
//! files, the internet or other programs, and a script that takes too long is stopped.

use crate::core::*;
use crate::friends::{Playable, playing_now};
use crate::look::Theme;
use rhai::{AST, Array, Dynamic, Engine, EvalAltResult, INT, Map, Scope};
use serde::Deserialize;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const SCRIPT_LIMIT: u64 = 256 * 1024;
const MEMORY_LIMIT: usize = 256 * 1024;
const TIME_LIMIT: Duration = Duration::from_millis(500);
const LOOK: Duration = Duration::from_secs(15);

macro_rules! built_in {
    ($($name:literal),*) => { [$((include_str!(concat!("../plugins/", $name, ".json")), include_str!(concat!("../plugins/", $name, ".rhai")))),*] };
}
const BUILT_IN: [(&str, &str); 5] = built_in!("game-stats", "weekly-goal", "break-reminder", "barely-played", "play-journal");
pub const CHRISTMAS: &str = "theme-christmas";
const THEMES: [&str; 6] = [
    include_str!("../plugins/theme-christmas.json"),
    include_str!("../plugins/theme-ocean.json"),
    include_str!("../plugins/theme-forest.json"),
    include_str!("../plugins/theme-violet.json"),
    include_str!("../plugins/theme-rose.json"),
    include_str!("../plugins/theme-black.json"),
];

/// plugin.json
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct About {
    id: String,
    name: String,
    about: String,
    author: String,
    theme: Option<Colors>,
}
#[derive(Clone, Debug, Deserialize)]
struct Colors {
    background: String,
    accent: String,
}

#[derive(Clone, Debug)]
pub struct Plugin {
    pub id: String,
    pub name: String,
    pub about: String,
    pub author: String,
    pub built_in: bool,
    pub theme: Option<Theme>,
    script: String,
}

impl Plugin {
    fn new(json: &str, script: &str, built_in: bool) -> Result<Plugin, String> {
        let a: About = serde_json::from_str(json.trim_start_matches('\u{feff}')).map_err(|e| format!("Its plugin.json can't be read: {e}"))?;
        let fine = (2..=40).contains(&a.id.len()) && a.id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-') && !a.id.starts_with('-');
        if !fine {
            return Err("Its id may only have small letters, numbers and dashes.".into());
        }
        let short = |s: &str, n: usize| clean_name(&s.chars().filter(|c| !c.is_control()).take(n).collect::<String>());
        let theme = match &a.theme {
            Some(c) => Some(Theme::from_hex(&c.background, &c.accent).ok_or("Its theme needs a dark background and an accent colour, written like #1A1F27.")?),
            None => None,
        };
        if theme.is_none() && script.trim().is_empty() {
            return Err("It has no main.rhai script and no theme, so it wouldn't do anything.".into());
        }
        if !script.is_empty() {
            engine(Default::default()).compile(script).map_err(|e| format!("Its script has a mistake: {e}"))?;
        }
        let name = short(&a.name, 40);
        Ok(Plugin {
            name: if name.is_empty() { a.id.clone() } else { name },
            id: a.id,
            about: short(&a.about, 200),
            author: short(&a.author, 40),
            built_in,
            theme,
            script: script.into(),
        })
    }

    pub fn has_script(&self) -> bool {
        !self.script.is_empty()
    }
}

fn folder(data: &Path) -> PathBuf {
    data.join("plugins")
}

/// Built-in plugins first, then the ones people added. Broken ones are left out.
pub fn list(data: &Path) -> Vec<Plugin> {
    let mut all: Vec<Plugin> = BUILT_IN.iter().copied().chain(THEMES.iter().map(|t| (*t, ""))).filter_map(|(j, s)| Plugin::new(j, s, true).ok()).collect();
    let mut added: Vec<Plugin> = fs::read_dir(folder(data))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let read = |name: &str| fs::read_to_string(e.path().join(name)).ok();
            Plugin::new(&read("plugin.json")?, &read("main.rhai").unwrap_or_default(), false).ok()
        })
        .collect();
    added.sort_by_key(|p| p.name.to_lowercase());
    for p in added {
        if !all.iter().any(|a| a.id == p.id) {
            all.push(p);
        }
    }
    all
}

/// Reads a plugin from a .zip without unpacking anything but the two files a plugin is made of.
pub fn open_zip(file: &Path) -> Result<Plugin, String> {
    let bad = "That file isn't an OneLobby plugin. A plugin is a .zip with a plugin.json inside.";
    let mut zip = zip::ZipArchive::new(fs::File::open(file).map_err(|e| format!("Couldn't open that file: {e}"))?).map_err(|_| bad)?;
    let names: Vec<String> = (0..zip.len().min(2000)).filter_map(|i| zip.by_index(i).ok()?.enclosed_name().map(|n| n.to_string_lossy().replace('\\', "/"))).collect();
    // The files may sit in one folder inside the .zip.
    let inner = names.iter().filter(|n| n.matches('/').count() <= 1).find_map(|n| n.strip_suffix("plugin.json").filter(|p| p.is_empty() || p.ends_with('/'))).ok_or(bad)?.to_string();
    let mut read = |name: &str| -> Result<String, String> {
        let Ok(entry) = zip.by_name(&format!("{inner}{name}")) else { return Ok(String::new()) };
        let mut text = String::new();
        entry.take(SCRIPT_LIMIT + 1).read_to_string(&mut text).map_err(|_| bad.to_string())?;
        if text.len() as u64 > SCRIPT_LIMIT { Err("That plugin is too big.".into()) } else { Ok(text) }
    };
    let (json, script) = (read("plugin.json")?, read("main.rhai")?);
    let mut p = Plugin::new(&json, &script, false)?;
    if BUILT_IN.iter().map(|b| b.0).chain(THEMES).any(|j| Plugin::new(j, "fn page() {}", true).is_ok_and(|b| b.id == p.id)) {
        return Err("A built-in plugin already uses that id.".into());
    }
    if p.author.is_empty() {
        p.author = "someone unknown".into();
    }
    Ok(p)
}

pub fn install(data: &Path, file: &Path) -> Result<Plugin, String> {
    // Read again, so what gets installed is checked even if the file changed meanwhile.
    let p = open_zip(file)?;
    let dir = folder(data).join(&p.id);
    let theme = p.theme.as_ref().map(|t| serde_json::json!({ "background": t.source.0, "accent": t.source.1 }));
    let json = serde_json::json!({ "id": p.id, "name": p.name, "about": p.about, "author": p.author, "theme": theme });
    let saved = fs::create_dir_all(&dir)
        .and_then(|_| fs::write(dir.join("main.rhai"), &p.script))
        .and_then(|_| fs::write(dir.join("plugin.json"), format!("{json:#}")));
    saved.map_err(|e| format!("Couldn't save the plugin: {e}"))?;
    Ok(p)
}

/// Takes out a plugin someone added, with everything it remembered.
pub fn remove(data: &Path, p: &Plugin) -> Result<(), String> {
    if p.built_in {
        return Err("Built-in plugins can only be switched off.".into());
    }
    let _ = fs::remove_file(memory_file(data, &p.id));
    fs::remove_dir_all(folder(data).join(&p.id)).map_err(|e| format!("Couldn't remove it: {e}"))
}

fn memory_file(data: &Path, id: &str) -> PathBuf {
    data.join("plugin-memory").join(format!("{id}.json"))
}

// ---------------------------------------------------------------- what scripts can show

#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    Title(String),
    Text(String),
    Meter { label: String, value: String, percent: f32 },
    Button { label: String, action: String },
    Game { id: String, note: String },
}

fn items(answer: Dynamic) -> Result<Vec<Item>, String> {
    let list = answer.into_typed_array::<Map>().map_err(|_| "Its page() has to give back a list, like [title(\"Hi\")].".to_string())?;
    let read = |m: &Map, key: &str, max: usize| m.get(key).map(|v| v.to_string().chars().take(max).collect::<String>()).unwrap_or_default();
    let make = |m: Map| match read(&m, "kind", 10).as_str() {
        "title" => Some(Item::Title(read(&m, "text", 100))),
        "text" => Some(Item::Text(read(&m, "text", 2000))),
        "meter" => {
            let p = m.get("percent").and_then(|p| p.as_float().ok().or_else(|| p.as_int().ok().map(|i| i as f64))).unwrap_or(0.0);
            Some(Item::Meter { label: read(&m, "text", 100), value: read(&m, "value", 60), percent: if p.is_finite() { p.clamp(0.0, 100.0) as f32 } else { 0.0 } })
        }
        "button" => Some(Item::Button { label: read(&m, "text", 60), action: read(&m, "action", 200) }),
        "game" => Some(Item::Game { id: read(&m, "id", 500), note: read(&m, "note", 100) }),
        _ => None,
    };
    Ok(list.into_iter().take(200).filter_map(make).collect())
}

// ---------------------------------------------------------------- what scripts can do

#[derive(Clone, Debug, Default)]
pub struct Entry {
    pub id: String,
    pub name: String,
    pub store: String,
    pub minutes: u64,
    pub played: u64,
    pub size: u64,
    pub favorite: bool,
}

#[derive(Default)]
struct Desk {
    library: Vec<Entry>,
    playing: String,
    memory: BTreeMap<String, Value>,
    changed: bool,
    /// Games only start while a person's click is being handled.
    may_play: bool,
    out: Vec<Say>,
}
enum Say {
    Message(String),
    Alert(String),
    Play(String),
}

fn hours(minutes: INT) -> String {
    match minutes {
        ..60 => format!("{} min", minutes.max(0)),
        60..600 => format!("{:.1} hours", minutes as f64 / 60.0),
        _ => format!("{} hours", minutes / 60),
    }
}

type Answer<T> = Result<T, Box<EvalAltResult>>;

fn engine(desk: Arc<Mutex<Desk>>) -> Engine {
    let mut e = Engine::new();
    e.set_max_operations(3_000_000);
    e.set_max_call_levels(24);
    e.set_max_expr_depths(64, 32);
    e.set_max_string_size(100_000);
    e.set_max_array_size(20_000);
    e.set_max_map_size(5_000);
    e.set_max_variables(500);
    e.disable_symbol("eval");
    e.on_print(|_| {});
    e.on_debug(|_, _, _| {});
    // Built into the language, but it would hold up every other plugin.
    e.register_fn("sleep", |_: INT| -> Answer<()> { Err("plugins can't sleep, use minute() instead".into()) });
    e.register_fn("sleep", |_: f64| -> Answer<()> { Err("plugins can't sleep, use minute() instead".into()) });

    let item = |kind: &str, fields: &[(&str, Dynamic)]| {
        let mut m = Map::new();
        m.insert("kind".into(), kind.to_string().into());
        for (k, v) in fields {
            m.insert((*k).into(), v.clone());
        }
        m
    };
    e.register_fn("title", move |t: &str| item("title", &[("text", t.to_string().into())]));
    e.register_fn("text", move |t: &str| item("text", &[("text", t.to_string().into())]));
    e.register_fn("button", move |t: &str, a: &str| item("button", &[("text", t.to_string().into()), ("action", a.to_string().into())]));
    e.register_fn("meter", move |t: &str, v: &str, p: Dynamic| item("meter", &[("text", t.to_string().into()), ("value", v.to_string().into()), ("percent", p)]));
    e.register_fn("game", move |id: &str, note: &str| item("game", &[("id", id.to_string().into()), ("note", note.to_string().into())]));
    e.register_fn("hours", hours);
    e.register_fn("now", || now() as INT);

    let d = desk.clone();
    e.register_fn("games", move || -> Array {
        let desk = d.lock().unwrap_or_else(|e| e.into_inner());
        let one = |g: &Entry| {
            let mut m = Map::new();
            m.insert("id".into(), g.id.clone().into());
            m.insert("name".into(), g.name.clone().into());
            m.insert("store".into(), g.store.clone().into());
            m.insert("minutes".into(), (g.minutes as INT).into());
            m.insert("played".into(), (g.played as INT).into());
            m.insert("size".into(), (g.size as INT).into());
            m.insert("favorite".into(), g.favorite.into());
            Dynamic::from_map(m)
        };
        desk.library.iter().take(5000).map(one).collect()
    });
    let d = desk.clone();
    e.register_fn("playing", move || d.lock().unwrap_or_else(|e| e.into_inner()).playing.clone());
    let d = desk.clone();
    e.register_fn("load", move |key: &str| -> Dynamic {
        let desk = d.lock().unwrap_or_else(|e| e.into_inner());
        desk.memory.get(key).and_then(|v| rhai::serde::to_dynamic(v).ok()).unwrap_or(Dynamic::UNIT)
    });
    let d = desk.clone();
    e.register_fn("save", move |key: &str, value: Dynamic| -> Answer<()> {
        let mut desk = d.lock().unwrap_or_else(|e| e.into_inner());
        if value.is_unit() {
            desk.memory.remove(key);
        } else {
            let value: Value = rhai::serde::from_dynamic(&value)?;
            let old = desk.memory.insert(key.chars().take(100).collect(), value);
            if serde_json::to_string(&desk.memory).map_or(0, |t| t.len()) > MEMORY_LIMIT {
                match old {
                    Some(o) => desk.memory.insert(key.into(), o),
                    None => desk.memory.remove(key),
                };
                return Err("this plugin is trying to remember too much".into());
            }
        }
        desk.changed = true;
        Ok(())
    });
    for (name, alert) in [("say", false), ("alert", true)] {
        let d = desk.clone();
        e.register_fn(name, move |text: &str| {
            let text: String = text.chars().filter(|c| !c.is_control()).take(200).collect();
            let mut desk = d.lock().unwrap_or_else(|e| e.into_inner());
            if desk.out.len() < 3 {
                desk.out.push(if alert { Say::Alert(text) } else { Say::Message(text) });
            }
        });
    }
    let d = desk;
    e.register_fn("play", move |id: &str| -> Answer<()> {
        let mut desk = d.lock().unwrap_or_else(|e| e.into_inner());
        if !desk.may_play {
            return Err("a game can only be started from a button".into());
        }
        desk.may_play = false;
        desk.out.push(Say::Play(id.into()));
        Ok(())
    });
    e
}

struct Running {
    id: String,
    engine: Engine,
    ast: AST,
    desk: Arc<Mutex<Desk>>,
    memory: PathBuf,
}

impl Running {
    fn start(data: &Path, p: &Plugin) -> Result<Running, String> {
        let desk = Arc::new(Mutex::new(Desk::default()));
        let engine = engine(desk.clone());
        let ast = engine.compile(&p.script).map_err(|e| e.to_string())?;
        let memory = memory_file(data, &p.id);
        desk.lock().unwrap().memory = fs::read_to_string(&memory).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        Ok(Running { id: p.id.clone(), engine, ast, desk, memory })
    }

    /// Runs one of the script's functions if it has it.
    fn call(&mut self, name: &str, args: Vec<Dynamic>) -> Result<Option<Dynamic>, String> {
        if !self.ast.iter_functions().any(|f| f.name == name && f.params.len() == args.len()) {
            return Ok(None);
        }
        let end = Instant::now() + TIME_LIMIT;
        self.engine.on_progress(move |_| (Instant::now() > end).then(|| "took too long".into()));
        // The script's own functions only; anything outside them is never run.
        let options = rhai::CallFnOptions::new().eval_ast(false).rewind_scope(true);
        let answer = self.engine.call_fn_with_options::<Dynamic>(options, &mut Scope::new(), &self.ast, name, args);
        let mut desk = self.desk.lock().unwrap_or_else(|e| e.into_inner());
        if std::mem::take(&mut desk.changed) {
            let text = serde_json::to_string(&desk.memory).unwrap_or_default();
            let _ = self.memory.parent().map(fs::create_dir_all);
            let _ = fs::write(&self.memory, text);
        }
        answer.map(Some).map_err(|e| match *e {
            EvalAltResult::ErrorTerminated(..) | EvalAltResult::ErrorTooManyOperations(..) => "It took too long, so OneLobby stopped it.".into(),
            other => other.to_string(),
        })
    }
}

// ---------------------------------------------------------------- the thread they run on

pub enum Ask {
    /// The plugins that are switched on.
    Use(Vec<Plugin>),
    Library(Vec<Entry>, Vec<Playable>),
    Page(String),
    Click(String, String),
}

pub enum Report {
    Page(String, Result<Vec<Item>, String>),
    Say { from: String, text: String, alert: bool },
    Play(String),
}

pub fn start(data: PathBuf, report: impl Fn(Report) + Send + 'static) -> Sender<Ask> {
    let (send, asks) = channel();
    std::thread::spawn(move || {
        let mut on: Vec<Running> = vec![];
        let mut names: HashMap<String, String> = HashMap::new();
        let (mut library, mut watch): (Vec<Entry>, Vec<Playable>) = (vec![], vec![]);
        let mut session: Option<(String, Instant)> = None;
        let mut looked = Instant::now();
        let mut minute = Instant::now();
        loop {
            let ask = if on.is_empty() {
                match asks.recv() {
                    Ok(a) => Some(a),
                    Err(_) => return,
                }
            } else {
                match asks.recv_timeout(LOOK.saturating_sub(looked.elapsed())) {
                    Ok(a) => Some(a),
                    Err(RecvTimeoutError::Timeout) => None,
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            };
            let tell = |r: &Running, names: &HashMap<String, String>| {
                let out = std::mem::take(&mut r.desk.lock().unwrap_or_else(|e| e.into_inner()).out);
                let from = names.get(&r.id).cloned().unwrap_or_default();
                for o in out {
                    report(match o {
                        Say::Message(text) => Report::Say { from: from.clone(), text, alert: false },
                        Say::Alert(text) => Report::Say { from: from.clone(), text, alert: true },
                        Say::Play(id) => Report::Play(id),
                    });
                }
            };
            match ask {
                Some(Ask::Use(list)) => {
                    names = list.iter().map(|p| (p.id.clone(), p.name.clone())).collect();
                    on.retain(|r| names.contains_key(&r.id));
                    for p in list.iter().filter(|p| p.has_script()) {
                        if on.iter().any(|r| r.id == p.id) {
                            continue;
                        }
                        match Running::start(&data, p) {
                            Ok(r) => {
                                r.desk.lock().unwrap().library = library.clone();
                                r.desk.lock().unwrap().playing = session.as_ref().map(|s| s.0.clone()).unwrap_or_default();
                                on.push(r);
                            }
                            Err(e) => report(Report::Page(p.id.clone(), Err(e))),
                        }
                    }
                }
                Some(Ask::Library(l, w)) => {
                    (library, watch) = (l, w);
                    for r in &on {
                        r.desk.lock().unwrap_or_else(|e| e.into_inner()).library = library.clone();
                    }
                }
                Some(Ask::Page(id)) => {
                    if let Some(r) = on.iter_mut().find(|r| r.id == id) {
                        let page = r.call("page", vec![]).and_then(|a| a.map_or(Ok(vec![]), items));
                        tell(r, &names);
                        report(Report::Page(id, page));
                    }
                }
                Some(Ask::Click(id, action)) => {
                    if let Some(r) = on.iter_mut().find(|r| r.id == id) {
                        r.desk.lock().unwrap_or_else(|e| e.into_inner()).may_play = true;
                        let done = r.call("click", vec![action.into()]);
                        r.desk.lock().unwrap_or_else(|e| e.into_inner()).may_play = false;
                        tell(r, &names);
                        let page = done.and_then(|_| r.call("page", vec![])).and_then(|a| a.map_or(Ok(vec![]), items));
                        report(Report::Page(id, page));
                    }
                }
                None => {
                    looked = Instant::now();
                    let playing = playing_now(&watch);
                    let before = session.as_ref().map(|s| s.0.clone());
                    if playing != before {
                        let ended = session.take();
                        session = playing.clone().map(|p| (p, Instant::now()));
                        for r in &mut on {
                            r.desk.lock().unwrap_or_else(|e| e.into_inner()).playing = playing.clone().unwrap_or_default();
                            if let Some((name, since)) = &ended {
                                let _ = r.call("stopped", vec![name.clone().into(), ((since.elapsed().as_secs() / 60) as INT).into()]);
                            }
                            if let Some(name) = &playing {
                                let _ = r.call("started", vec![name.clone().into()]);
                            }
                            tell(r, &names);
                        }
                    }
                    if minute.elapsed() >= Duration::from_secs(60) {
                        minute = Instant::now();
                        for r in &mut on {
                            let _ = r.call("minute", vec![]);
                            tell(r, &names);
                        }
                    }
                }
            }
        }
    });
    send
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn lab(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("gamedock-plug-{tag}-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }
    fn run(data: &Path, script: &str) -> Running {
        let p = Plugin::new(r#"{"id":"test"}"#, script, false).unwrap();
        let r = Running::start(data, &p).unwrap();
        let entry = |name: &str, minutes, played| Entry { id: format!("x:{name}"), name: name.into(), store: "Steam".into(), minutes, played, ..Default::default() };
        r.desk.lock().unwrap().library = vec![entry("Alpha", 600, 5), entry("Beta", 10, 9), entry("Gamma", 0, 0)];
        r
    }
    fn page(r: &mut Running) -> Result<Vec<Item>, String> {
        r.call("page", vec![]).and_then(|a| items(a.unwrap()))
    }

    #[test]
    fn every_built_in_plugin_works() {
        let dir = lab("built");
        let all = list(&dir);
        assert_eq!(all.len(), BUILT_IN.len() + THEMES.len());
        assert_eq!(all.iter().filter(|p| p.theme.is_some()).count(), 6);
        for p in all.iter().filter(|p| p.has_script()) {
            let mut r = Running::start(&dir, p).unwrap();
            for library in [vec![], run(&dir, "fn page() {}").desk.lock().unwrap().library.clone()] {
                r.desk.lock().unwrap().library = library;
                for (name, args) in [("started", vec!["Alpha".into()]), ("minute", vec![]), ("stopped", vec!["Alpha".into(), Dynamic::from(75 as INT)])] {
                    r.desk.lock().unwrap().playing = "Alpha".into();
                    r.call(name, args).unwrap_or_else(|e| panic!("{} {name}: {e}", p.id));
                }
                let items = page(&mut r).unwrap_or_else(|e| panic!("{} page: {e}", p.id));
                assert!(items.len() > 1, "{}", p.id);
                for i in &items {
                    if let Item::Button { action, .. } = i {
                        r.desk.lock().unwrap().may_play = true;
                        r.call("click", vec![action.clone().into()]).unwrap_or_else(|e| panic!("{} click {action}: {e}", p.id));
                    }
                }
                page(&mut r).unwrap();
            }
        }
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_break_reminder_speaks_up_once() {
        let dir = lab("break");
        let mut r = Running::start(&dir, &list(&dir).into_iter().find(|p| p.id == "break-reminder").unwrap()).unwrap();
        r.desk.lock().unwrap().playing = "Alpha".into();
        r.call("started", vec!["Alpha".into()]).unwrap();
        r.call("minute", vec![]).unwrap();
        assert!(r.desk.lock().unwrap().out.is_empty());
        r.desk.lock().unwrap().memory.insert("since".into(), (now() - 95 * 60).into());
        r.call("minute", vec![]).unwrap();
        r.call("minute", vec![]).unwrap();
        assert_eq!(r.desk.lock().unwrap().out.len(), 1);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn nasty_scripts_are_stopped() {
        let dir = lab("nasty");
        for bad in [
            "loop {}", "let a = []; loop { a.push(a); }", "let s = \"x\"; loop { s += s; }", "page()", "sleep(60)", "sleep(60.0)", "play(\"x:Alpha\")",
            "let m = #{}; let i = 0; loop { m[`k${i}`] = \"yyyyyyyyyyyyyyyyyyyyyyyyyy\"; i += 1; }", "save(\"a\", \"y\".pad_x())", "open_file(\"C:/Windows/win.ini\")", "system(\"calc\")",
        ] {
            let started = Instant::now();
            let mut r = run(&dir, &format!("fn page() {{ {bad} }}"));
            assert!(page(&mut r).is_err(), "{bad}");
            assert!(started.elapsed() < Duration::from_secs(3), "{bad} took {:?}", started.elapsed());
        }
        for bad in ["import \"x\" as y; fn page() {}", "fn page() { eval(\"1\") }", "fn page( {"] {
            assert!(Plugin::new(r#"{"id":"test"}"#, bad, false).is_err(), "{bad}");
        }
        // Too much to remember, and nothing outside functions runs.
        let mut r = run(&dir, "say(\"hi\"); fn page() { let s = \"\"; for i in 0..9000 { s += \"0123456789\"; } save(\"a\", s); save(\"b\", s); save(\"c\", s); [] }");
        assert!(page(&mut r).unwrap_err().contains("remember"));
        assert!(r.desk.lock().unwrap().out.is_empty());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn plugins_remember_and_start_games_only_on_a_click() {
        let dir = lab("memory");
        let script = "fn page() { let n = load(\"n\"); [text(`${if n == () { 0 } else { n }}`)] } fn click(a) { let n = load(\"n\"); save(\"n\", if n == () { 1 } else { n + 1 }); play(\"x:Alpha\"); }";
        let mut r = run(&dir, script);
        assert_eq!(page(&mut r).unwrap(), [Item::Text("0".into())]);
        assert!(r.call("click", vec!["go".into()]).is_err());
        r.desk.lock().unwrap().may_play = true;
        r.call("click", vec!["go".into()]).unwrap();
        assert!(matches!(r.desk.lock().unwrap().out[0], Say::Play(_)));
        assert_eq!(page(&mut run(&dir, script)).unwrap(), [Item::Text("2".into())], "remembered after a restart");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn plugin_files_are_checked() {
        let dir = lab("zip");
        let zip = |name: &str, files: &[(&str, &str)]| {
            let path = dir.join(name);
            let mut z = zip::ZipWriter::new(fs::File::create(&path).unwrap());
            for (n, body) in files {
                z.start_file(*n, zip::write::SimpleFileOptions::default()).unwrap();
                z.write_all(body.as_bytes()).unwrap();
            }
            z.finish().unwrap();
            path
        };
        let good = zip("good.zip", &[("my-plugin/plugin.json", r#"{"id":"my-plugin","name":"Mine"}"#), ("my-plugin/main.rhai", "fn page() { [] }"), ("my-plugin/evil.exe", "MZ")]);
        assert_eq!(install(&dir, &good).unwrap().name, "Mine");
        assert_eq!(fs::read_dir(dir.join(r"plugins\my-plugin")).unwrap().count(), 2, "nothing else is unpacked");
        let mine = list(&dir).into_iter().find(|p| p.id == "my-plugin").unwrap();
        remove(&dir, &mine).unwrap();
        assert!(!dir.join(r"plugins\my-plugin").exists());
        let theme = zip("t.zip", &[("plugin.json", r##"{"id":"t1","theme":{"background":"#102030","accent":"#40A0FF"}}"##)]);
        install(&dir, &theme).unwrap();
        assert!(list(&dir).iter().any(|p| p.id == "t1" && p.theme.is_some()));
        for (json, script) in [
            (r#"{"id":"../x"}"#, "fn page() {}"), (r#"{"id":"game-stats"}"#, "fn page() {}"), (r#"{"id":"con ok"}"#, "fn page() {}"), ("{", "fn page() {}"), (r#"{"id":"empty"}"#, ""),
            (r##"{"id":"white","theme":{"background":"#FFFFFF","accent":"#40A0FF"}}"##, ""), (r#"{"id":"odd","theme":{"background":"blue","accent":"é"}}"#, ""),
        ] {
            assert!(open_zip(&zip("bad.zip", &[("plugin.json", json), ("main.rhai", script)])).is_err(), "{json}");
        }
        assert!(open_zip(&zip("none.zip", &[("readme.txt", "x")])).is_err());
        fs::write(dir.join("no.zip"), "x").unwrap();
        assert!(open_zip(&dir.join("no.zip")).is_err());
        fs::remove_dir_all(&dir).unwrap();
    }
}
