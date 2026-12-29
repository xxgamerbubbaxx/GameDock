//! Games that tell OneLobby about themselves.
//!
//! A game that no store knows can put itself in the library, with its own pictures, by writing
//! a few values under HKEY_CURRENT_USER\Software\GameDock\Games\<its name>. It may also say
//! how a friend joins it: `Join` is what to add when starting it, with `{code}` where the code
//! goes, and `Code` is the code of the game it hosts right now. The README has the list.
//!
//! This file only reads and checks the words. Reading the registry is in scanner.rs.

use std::path::PathBuf;

pub const KEY: &str = r"Software\GameDock\Games";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Entry {
    /// "own:" and the key's name in small letters. The same on every PC, so it syncs.
    pub id: String,
    pub name: String,
    pub exe: PathBuf,
    /// A folder with cover, header, hero and logo pictures.
    pub pictures: Option<PathBuf>,
    pub join: String,
    /// Empty unless the game hosts something a friend can join.
    pub code: String,
    /// The running game that wrote `code`. A code from a game that has closed doesn't count.
    pub pid: u32,
}

/// One game from its values, or None when something is missing or looks wrong.
pub fn entry(key: &str, value: impl Fn(&str) -> Option<String>) -> Option<Entry> {
    let plain = |s: &String| !s.chars().any(|c| c.is_control() || c == '"');
    let text = |name: &str, most: usize| value(name).map(|s| s.trim().to_string()).filter(|s| !s.is_empty() && s.chars().count() <= most && plain(s));
    if key.is_empty() || key.len() > 40 || !key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') {
        return None;
    }
    let exe = text("Exe", 400).filter(|p| full_path(p) && p.to_ascii_lowercase().ends_with(".exe"))?;
    Some(Entry {
        id: format!("own:{}", key.to_ascii_lowercase()),
        name: text("Name", 80)?,
        exe: exe.into(),
        pictures: text("Pictures", 400).filter(|p| full_path(p)).map(PathBuf::from),
        join: text("Join", 200).filter(|j| j.matches("{code}").count() == 1).unwrap_or_default(),
        code: text("Code", 16).filter(|c| good_code(c)).unwrap_or_default(),
        pid: text("Pid", 10).and_then(|p| p.parse().ok()).unwrap_or(0),
    })
}

/// "C:\Games\x", not a network place and not a path that depends on where OneLobby runs.
fn full_path(p: &str) -> bool {
    let b = p.as_bytes();
    b.len() > 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && b[2] == b'\\' && !p.split('\\').any(|part| part == "..")
}

/// A join code is 4 to 16 letters and digits and nothing else. It comes from another person's
/// PC and ends up on a command line, so this is the only shape that gets through.
pub fn good_code(code: &str) -> bool {
    (4..=16).contains(&code.len()) && code.bytes().all(|b| b.is_ascii_alphanumeric())
}

/// What to start the game with to join a friend. The words come from this PC's own copy of
/// the game. The friend only supplies the code.
pub fn join_args(join: &str, code: &str) -> Option<String> {
    (good_code(code) && join.matches("{code}").count() == 1).then(|| join.replace("{code}", code))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn from<'a>(values: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
        move |name| values.iter().find(|v| v.0 == name).map(|v| v.1.to_string())
    }

    #[test]
    fn a_game_is_read() {
        let e = entry("MyGame", from(&[("Name", " My Game "), ("Exe", r"D:\Games\My\My.exe"), ("Pictures", r"D:\Games\My\art"), ("Join", "-join={code}"), ("Code", "424242"), ("Pid", "77")])).unwrap();
        assert_eq!((e.id.as_str(), e.name.as_str(), e.code.as_str(), e.pid), ("own:mygame", "My Game", "424242", 77));
        assert_eq!(e.exe, PathBuf::from(r"D:\Games\My\My.exe"));
        assert_eq!(e.pictures, Some(PathBuf::from(r"D:\Games\My\art")));
        let bare = entry("a", from(&[("Name", "A"), ("Exe", r"C:\a.exe")])).unwrap();
        assert_eq!((bare.join.as_str(), bare.code.as_str(), bare.pid, bare.pictures), ("", "", 0, None));
    }

    #[test]
    fn odd_values_are_refused() {
        let ok = [("Name", "A"), ("Exe", r"C:\a.exe")];
        assert!(entry("a", from(&ok)).is_some());
        for key in ["", "a b", r"a\b", "é", &"k".repeat(41)] {
            assert!(entry(key, from(&ok)).is_none(), "{key}");
        }
        for exe in ["", "a.exe", r"\\server\share\a.exe", r"C:\a.bat", r"C:\x\..\a.exe", "C:\\a\"b.exe", "C:\\a\n.exe", "https://x/a.exe"] {
            assert!(entry("a", from(&[("Name", "A"), ("Exe", exe)])).is_none(), "{exe}");
        }
        assert!(entry("a", from(&[("Exe", r"C:\a.exe")])).is_none(), "no name");
        assert!(entry("a", from(&[("Name", "\u{7}"), ("Exe", r"C:\a.exe")])).is_none());
        // A bad extra is dropped and the game still shows.
        let e = entry("a", from(&[("Name", "A"), ("Exe", r"C:\a.exe"), ("Join", "-x"), ("Code", "12 34"), ("Pid", "-1"), ("Pictures", "art")])).unwrap();
        assert_eq!((e.join.as_str(), e.code.as_str(), e.pid, e.pictures), ("", "", 0, None));
        assert!(entry("a", from(&[("Name", "A"), ("Exe", r"C:\a.exe"), ("Join", "{code}{code}")])).unwrap().join.is_empty());
    }

    #[test]
    fn only_plain_codes_reach_the_command_line() {
        assert_eq!(join_args("-join={code}", "424242").as_deref(), Some("-join=424242"));
        assert_eq!(join_args("-join={code} -x", "AbC4").as_deref(), Some("-join=AbC4 -x"));
        for code in ["", "123", "12345678901234567", "4242 -exec", "42\"42", "4242&calc", "{code}", "４２４２", "42-42", "42/42", "42\\42", "42%42"] {
            assert!(join_args("-join={code}", code).is_none(), "{code}");
        }
        assert!(join_args("-join", "424242").is_none());
        assert!(join_args("{code}{code}", "424242").is_none());
    }
}
