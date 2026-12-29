//! Shared data types, saved state and small text helpers.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Game {
    pub id: String,
    pub name: String,
    pub store: String,
    pub steam_id: Option<String>,
    pub dir: Option<PathBuf>,
    /// The program itself, when `launch` is only a shortcut to it.
    pub exe: Option<PathBuf>,
    /// A program path or a store link such as `steam://rungameid/1`.
    pub launch: String,
    pub args: String,
    pub size: u64,
    /// Unix seconds; 0 means never.
    pub last_played: u64,
    pub minutes: u64,
    pub cover: Option<PathBuf>,
    /// Wide picture with the game's name on it.
    pub header: Option<PathBuf>,
    pub hero: Option<PathBuf>,
    pub logo: Option<PathBuf>,
    pub icon: Option<PathBuf>,
}

/// What this copy calls itself. The developer's copy can sit beside the public one.
pub const APP: &str = if cfg!(feature = "dev") { "OneLobby Dev" } else { "OneLobby" };
/// Its name until 0.12.0. Folders, files and addresses still use it, so that copies from before
/// the new name keep their settings and can still update.
pub const OLD_NAME: &str = if cfg!(feature = "dev") { "GameDock Dev" } else { "GameDock" };

/// Builds made with the GNU tools need this file beside them. Published ones have it inside, and
/// the release check refuses a program that so much as names it.
pub const HELPER: Option<&str> = if cfg!(target_env = "gnu") { Some("WebView2Loader.dll") } else { None };

pub fn env_path(name: &str) -> PathBuf {
    PathBuf::from(std::env::var_os(name).unwrap_or_default())
}

pub fn default_data_dir() -> PathBuf {
    #[cfg(any(test, feature = "shots"))]
    if let Some(dir) = std::env::var_os("GAMEDOCK_DATA") {
        return PathBuf::from(dir);
    }
    env_path("LOCALAPPDATA").join("GameDock")
}

/// One of the person's own folders, which OneDrive often moves.
pub fn shell_folder(name: &str) -> Option<PathBuf> {
    let key = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Shell Folders";
    let path = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER).open_subkey(key).and_then(|k| k.get_value::<String, _>(name));
    path.ok().map(PathBuf::from).filter(|p| p.is_absolute())
}

pub fn documents() -> PathBuf {
    shell_folder("Personal").unwrap_or_else(|| env_path("USERPROFILE").join("Documents"))
}

// ---------------------------------------------------------------- saved state

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    pub favorites: Vec<String>,
    pub hidden: Vec<String>,
    pub played: HashMap<String, u64>,
    pub manual: Vec<ManualGame>,
    pub mods: Vec<InstalledMod>,
    /// Proves to the friends server that this is the same person. None while friends is off.
    pub friends_key: Option<String>,
    /// Ids of the plugins that are switched on.
    pub plugins: Vec<String>,
    /// The Christmas theme comes on by itself, unless someone switched it off.
    pub no_christmas: bool,
    /// The version whose patch notes were last shown.
    pub seen_version: String,
    /// 0 to 100: how much the background photo is darkened. None when there is no photo.
    pub photo_dark: Option<u8>,
    pub show_ads: bool,
    /// Saves are copied before a mod goes in, unless someone switched that off.
    pub no_save_backup: bool,
    /// Save folders that people picked themselves, by game.
    pub save_dirs: HashMap<String, PathBuf>,
    /// Play time as the stores last reported it, to notice what was added since.
    pub totals: HashMap<String, u64>,
    /// Minutes played per year and game, counted by OneLobby itself.
    pub diary: BTreeMap<u16, HashMap<String, u64>>,
    pub counting_since: u64,
    pub no_intro: bool,
    /// Whether others may find this person by name. None until they have been asked.
    pub find: Option<bool>,
    /// The person's own collections.
    pub groups: Vec<Group>,
    /// More folders with screenshots.
    pub shot_dirs: Vec<PathBuf>,
    /// What came from OneLobby's own store, by its id there.
    pub shop: HashMap<String, crate::shop::Got>,
    /// Fan-made clients that OneLobby put on this PC, by id.
    pub clients: HashMap<String, crate::clients::Got>,
    /// Where other clients are, for ones people pointed to or downloaded themselves.
    pub client_picks: HashMap<String, PathBuf>,
    /// Set once this PC is part of an OneLobby account. Then `friends_key` is that account's key too.
    pub account: Option<crate::account::Account>,
    /// Which alerts pop up by the clock: 0 all, 1 only invites, 2 none.
    pub alerts: u8,
    /// Closing the window leaves OneLobby running by the clock.
    pub stay: bool,
    pub told_stay: bool,
    /// Shows on Discord what is being played.
    pub discord: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Group {
    pub name: String,
    pub games: Vec<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ManualGame {
    pub name: String,
    pub path: PathBuf,
    /// The rest is found out by identify.rs or chosen by the person.
    pub exe: Option<PathBuf>,
    pub root: Option<PathBuf>,
    pub size: u64,
    /// The same game's number on Steam, used for artwork and news.
    pub app: Option<String>,
    pub cover: Option<PathBuf>,
    pub minutes: u64,
    pub checked: bool,
}

impl ManualGame {
    pub fn id(&self) -> String {
        format!("manual:{}", self.path.display()).to_lowercase()
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct InstalledMod {
    pub id: String,
    pub game_id: String,
    pub name: String,
    pub source: String,
    pub root: PathBuf,
    pub installed_at: u64,
    pub files: Vec<ModFile>,
    /// Folders that did not exist before this mod, outermost first.
    #[serde(default)]
    pub new_dirs: Vec<PathBuf>,
    /// Which Modrinth project this is, so it isn't installed twice.
    #[serde(default)]
    pub project: String,
    /// Switched off: its files wait in OneLobby's own folder.
    #[serde(default)]
    pub off: bool,
    /// The mod's page, such as "nexus:107", with the version and upload time from the file's name.
    #[serde(default)]
    pub page: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub stamp: u64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ModFile {
    pub rel: PathBuf,
    pub hash: String,
    pub had_original: bool,
}

impl State {
    /// Returns the state plus a warning if the saved file could not be read.
    pub fn load(data: &Path) -> io::Result<(State, Option<String>)> {
        let file = data.join("state.json");
        let text = match std::fs::read_to_string(&file) {
            Ok(t) => t,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok((State::default(), None)),
            Err(e) => return Err(e),
        };
        match serde_json::from_str(&text) {
            Ok(s) => Ok((s, None)),
            Err(_) => {
                // Keep the damaged file: it is the only record of installed mods.
                let kept = data.join(format!("state-damaged-{}.json", now()));
                std::fs::copy(&file, &kept)?;
                let msg = format!("Your saved settings were damaged. A copy was kept at {}", kept.display());
                Ok((State::default(), Some(msg)))
            }
        }
    }

    pub fn save(&self, data: &Path) -> io::Result<()> {
        std::fs::create_dir_all(data)?;
        let tmp = data.join("state.json.tmp");
        std::fs::write(&tmp, serde_json::to_string_pretty(self)?)?;
        std::fs::rename(&tmp, data.join("state.json"))
    }
}

// ---------------------------------------------------------------- Valve's text format

#[derive(Debug, Default)]
pub struct Vdf {
    pub value: String,
    pub children: HashMap<String, Vdf>,
}

impl Vdf {
    pub fn load(file: &Path) -> Vdf {
        std::fs::read(file).map(|b| Vdf::parse(&String::from_utf8_lossy(&b))).unwrap_or_default()
    }

    pub fn parse(text: &str) -> Vdf {
        let mut stack = vec![(String::new(), Vdf::default())];
        let mut key: Option<String> = None;
        let mut chars = text.chars().peekable();
        while let Some(c) = chars.next() {
            match c {
                '"' => {
                    let mut s = String::new();
                    while let Some(c) = chars.next() {
                        match c {
                            '"' => break,
                            '\\' => s.extend(chars.next()),
                            _ => s.push(c),
                        }
                    }
                    match key.take() {
                        None => key = Some(s.to_lowercase()),
                        Some(k) => {
                            let leaf = Vdf { value: s, ..Default::default() };
                            stack.last_mut().unwrap().1.children.insert(k, leaf);
                        }
                    }
                }
                '{' => stack.push((key.take().unwrap_or_default(), Vdf::default())),
                '}' if stack.len() > 1 => {
                    let (k, node) = stack.pop().unwrap();
                    stack.last_mut().unwrap().1.children.insert(k, node);
                    key = None;
                }
                '/' if chars.peek() == Some(&'/') => {
                    for c in chars.by_ref() {
                        if c == '\n' {
                            break;
                        }
                    }
                }
                _ => {}
            }
        }
        while stack.len() > 1 {
            let (k, node) = stack.pop().unwrap();
            stack.last_mut().unwrap().1.children.insert(k, node);
        }
        stack.pop().unwrap().1
    }

    pub fn at(&self, path: &[&str]) -> Option<&Vdf> {
        path.iter().try_fold(self, |node, key| node.children.get(&key.to_lowercase()))
    }
    pub fn text(&self, path: &[&str]) -> &str {
        self.at(path).map_or("", |v| &v.value)
    }
    pub fn num(&self, path: &[&str]) -> u64 {
        self.text(path).parse().unwrap_or(0)
    }
}

// ---------------------------------------------------------------- text helpers

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// CHANGELOG.md as (version, lines), newest first.
pub fn patch_notes() -> Vec<(&'static str, Vec<&'static str>)> {
    let mut out: Vec<(&str, Vec<&str>)> = Vec::new();
    for line in include_str!("../CHANGELOG.md").lines().map(str::trim) {
        if let Some(version) = line.strip_prefix("## ") {
            out.push((version, vec![]));
        } else if let (Some(text), Some(last)) = (line.strip_prefix("- "), out.last_mut()) {
            last.1.push(text);
        }
    }
    out
}

const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub fn to_base64(bytes: &[u8]) -> String {
    let mut out = String::new();
    for c in bytes.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            out.push(if i <= c.len() { LETTERS[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
        }
    }
    out
}

pub fn from_base64(text: &str) -> Option<Vec<u8>> {
    let (mut out, mut bits, mut have) = (Vec::new(), 0u32, 0);
    for b in text.bytes().filter(|b| !b.is_ascii_whitespace() && *b != b'=') {
        bits = bits << 6 | LETTERS.iter().position(|l| *l == b)? as u32;
        have += 6;
        if have >= 8 {
            have -= 8;
            out.push((bits >> have) as u8);
            bits &= (1 << have) - 1;
        }
    }
    Some(out)
}

/// Month and day on this PC's own calendar.
pub fn month_and_day() -> (u16, u16) {
    #[cfg(feature = "shots")]
    if let Some(d) = std::env::var("GAMEDOCK_DATE").ok().and_then(|d| d.parse::<u16>().ok()) {
        return (d / 100, d % 100);
    }
    let (_, month, day) = today();
    (month, day)
}

pub fn today() -> (u16, u16, u16) {
    let mut t = unsafe { std::mem::zeroed() };
    unsafe { windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut t) };
    (t.wYear, t.wMonth, t.wDay)
}

/// The time on this PC, the way its clock shows it.
pub fn clock_text() -> String {
    use windows_sys::Win32::Globalization::{GetTimeFormatEx, TIME_NOSECONDS};
    let mut out = [0u16; 40];
    let n = unsafe { GetTimeFormatEx(std::ptr::null(), TIME_NOSECONDS, std::ptr::null(), std::ptr::null(), out.as_mut_ptr(), out.len() as i32) };
    String::from_utf16_lossy(&out[..(n.max(1) - 1) as usize])
}

/// Text the way Windows takes it.
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

pub fn is_christmas((month, day): (u16, u16)) -> bool {
    month == 12 && day <= 26
}

/// Letters and digits only, for comparing names from different places.
pub fn normalize(name: &str) -> String {
    name.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

pub fn clean_name(name: &str) -> String {
    let s: String = name.chars().filter(|c| !matches!(c, '®' | '™' | '©')).collect();
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn size_text(bytes: u64) -> String {
    let gb = bytes as f64 / 1_073_741_824.0;
    match bytes {
        0 => String::new(),
        _ if gb >= 100.0 => format!("{gb:.0} GB"),
        _ if gb >= 1.0 => format!("{gb:.1} GB"),
        _ => format!("{:.0} MB", (bytes as f64 / 1_048_576.0).max(1.0)),
    }
}

pub fn ago(when: u64) -> String {
    let secs = now().saturating_sub(when);
    let (n, unit) = match secs {
        0..=3599 => return "just now".into(),
        3600..=86_399 => (secs / 3600, "hour"),
        86_400..=2_591_999 => (secs / 86_400, "day"),
        2_592_000..=31_535_999 => (secs / 2_592_000, "month"),
        _ => (secs / 31_536_000, "year"),
    };
    format!("{n} {unit}{} ago", if n == 1 { "" } else { "s" })
}

pub fn played_text(g: &Game) -> String {
    if g.last_played == 0 { "Not played yet".into() } else { format!("Played {}", ago(g.last_played)) }
}

pub fn hours_text(minutes: u64) -> String {
    match minutes {
        0 => String::new(),
        1..=59 => format!("{minutes} min played"),
        _ => format!("{} h played", minutes / 60),
    }
}

/// "14.2 hrs", for tight spots.
pub fn short_hours(minutes: u64) -> String {
    match minutes {
        0..=59 => format!("{minutes} min"),
        60..=5999 => format!("{:.1} hrs", minutes as f64 / 60.0),
        _ => format!("{} hrs", minutes / 60),
    }
}

/// "1 file", "3 files".
pub fn plural(n: usize, word: &str) -> String {
    format!("{n} {word}{}", if n == 1 { "" } else { "s" })
}

pub fn count_text(n: u64) -> String {
    match n {
        1_000_000.. => format!("{:.1}M", n as f64 / 1e6),
        1_000.. => format!("{:.1}K", n as f64 / 1e3),
        _ => n.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vdf_reads_nested_values_and_escapes() {
        let v = Vdf::parse(r#""Root" { "path" "D:\\Games" "apps" { "10" { "Playtime" "42" } } "after" "x" }"#);
        assert_eq!(v.text(&["root", "PATH"]), r"D:\Games");
        assert_eq!(v.num(&["Root", "apps", "10", "playtime"]), 42);
        assert_eq!(v.text(&["Root", "after"]), "x");
    }

    #[test]
    fn vdf_survives_broken_files() {
        for bad in ["", "}", "{{{", "\"a", "\"a\" \"b", "\"a\" { \"b\" \"c\""] {
            Vdf::parse(bad);
        }
        assert_eq!(Vdf::parse("\"a\" { \"b\" \"c\"").text(&["a", "b"]), "c");
    }

    #[test]
    fn names_and_numbers_read_well() {
        assert_eq!(clean_name("Call of Duty®: Modern Warfare®"), "Call of Duty: Modern Warfare");
        assert_eq!(normalize("Call of Duty®"), normalize("call of  duty"));
        assert_eq!(size_text(66_826_221_133), "62.2 GB");
        assert_eq!(ago(now() - 86_400), "1 day ago");
        assert_eq!(count_text(21_316_474), "21.3M");
        for (date, on) in [((11, 30), false), ((12, 1), true), ((12, 26), true), ((12, 27), false), ((1, 1), false)] {
            assert_eq!(is_christmas(date), on, "{date:?}");
        }
    }

    #[test]
    fn this_version_has_patch_notes() {
        let notes = patch_notes();
        assert_eq!(notes[0].0, env!("CARGO_PKG_VERSION"), "write the notes for this version in CHANGELOG.md");
        assert!(notes.iter().all(|n| !n.1.is_empty()) && notes.last().unwrap().0 == "0.1.0");
    }

    #[test]
    fn damaged_state_is_kept_not_lost() {
        let dir = std::env::temp_dir().join(format!("gamedock-state-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("state.json"), "{ nope").unwrap();
        let (state, warning) = State::load(&dir).unwrap();
        assert!(state.mods.is_empty() && warning.is_some());
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
