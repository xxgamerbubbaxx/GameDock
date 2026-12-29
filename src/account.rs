//! An OneLobby account: the same friends and choices on every PC someone adds to it.
//!
//! It has no name, email or password. The first PC makes it, and others join with a code that works
//! once. Nothing here runs without an account. Mods, saves and anything with a path stay on each PC.

use crate::core::*;
use crate::friends::{Client, Trouble};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

/// What travels between PCs.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Shared {
    pub favorites: Vec<String>,
    pub hidden: Vec<String>,
    pub plugins: Vec<String>,
    pub no_christmas: bool,
    pub no_intro: bool,
    pub show_ads: bool,
    pub no_save_backup: bool,
    /// Settings from a newer OneLobby on another PC. Kept as they are.
    #[serde(flatten)]
    pub other: Map<String, Value>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Account {
    pub key: String,
    /// The settings as this PC last agreed on them with the server.
    pub base: Shared,
}

/// Games added by hand are known by their path, which means nothing on another PC.
fn travels(id: &String) -> bool {
    !id.starts_with("manual:")
}

impl Shared {
    pub fn of(s: &State) -> Shared {
        let list = |v: &[String]| v.iter().filter(|i| travels(i)).cloned().collect();
        Shared {
            favorites: list(&s.favorites),
            hidden: list(&s.hidden),
            plugins: s.plugins.clone(),
            no_christmas: s.no_christmas,
            no_intro: s.no_intro,
            show_ads: s.show_ads,
            no_save_backup: s.no_save_backup,
            other: s.account.as_ref().map(|a| a.base.other.clone()).unwrap_or_default(),
        }
    }

    pub fn put(&self, s: &mut State) {
        for (new, old) in [(&self.favorites, &mut s.favorites), (&self.hidden, &mut s.hidden)] {
            let here: Vec<String> = old.iter().filter(|i| !travels(i)).cloned().collect();
            *old = new.iter().cloned().chain(here).collect();
        }
        s.plugins = self.plugins.clone();
        (s.no_christmas, s.no_intro, s.show_ads, s.no_save_backup) = (self.no_christmas, self.no_intro, self.show_ads, self.no_save_backup);
    }

    /// Their settings, with what changed here since `base` on top. So a favorite added on one PC
    /// and another removed on a second PC both count.
    pub fn merge(base: &Shared, mine: &Shared, theirs: &Shared) -> Shared {
        let list = |b: &[String], m: &[String], t: &[String]| -> Vec<String> {
            let mut out: Vec<String> = t.iter().filter(|i| m.contains(i) || !b.contains(i)).cloned().collect();
            out.extend(m.iter().filter(|i| !b.contains(i) && !t.contains(i)).cloned());
            out
        };
        let one = |b: bool, m: bool, t: bool| if m != b { m } else { t };
        Shared {
            favorites: list(&base.favorites, &mine.favorites, &theirs.favorites),
            hidden: list(&base.hidden, &mine.hidden, &theirs.hidden),
            plugins: list(&base.plugins, &mine.plugins, &theirs.plugins),
            no_christmas: one(base.no_christmas, mine.no_christmas, theirs.no_christmas),
            no_intro: one(base.no_intro, mine.no_intro, theirs.no_intro),
            show_ads: one(base.show_ads, mine.show_ads, theirs.show_ads),
            no_save_backup: one(base.no_save_backup, mine.no_save_backup, theirs.no_save_backup),
            other: theirs.other.clone(),
        }
    }
}

/// This PC's own key to the account, and whether friends is on.
#[derive(Clone, Debug)]
pub struct Entry {
    pub key: String,
    pub friends: bool,
    /// Only when the account is new.
    pub recovery: Option<String>,
}

/// Makes an account, or joins one with a code. `friends_key` brings along the friends of this PC.
pub fn enter(code: Option<&str>, friends_key: Option<String>) -> Result<Entry, String> {
    let server = Client::new(friends_key);
    let v = match code {
        Some(c) => server.call("use", &json!({ "code": c })),
        None => server.call("start", &json!({})),
    };
    let v = v.map_err(Trouble::text)?;
    let key = v["key"].as_str().filter(|k| k.len() == 64).ok_or("OneLobby's server sent an answer I couldn't read. Try again.")?;
    Ok(Entry { key: key.into(), friends: v["friends"] == true, recovery: v["recovery"].as_str().map(str::to_string) })
}

/// A code for one more PC ("pair") or a new recovery code ("recovery"), with how long it lasts.
pub fn code(key: &str, what: &'static str) -> Result<(String, Option<f64>), Trouble> {
    let v = Client::new(Some(key.to_string())).call(what, &json!({}))?;
    match v["code"].as_str() {
        Some(c) => Ok((c.to_string(), v["seconds"].as_f64())),
        None => Err(Trouble::Said("OneLobby's server sent an answer I couldn't read. Try again.".into())),
    }
}

/// "ABCD-2345", or five groups for a recovery code.
pub fn spaced(code: &str) -> String {
    code.as_bytes().chunks(4).map(|c| String::from_utf8_lossy(c).into_owned()).collect::<Vec<_>>().join("-")
}

/// Brings this PC and the account to the same settings. Also says whether friends is on.
pub fn sync(key: &str, base: &Shared, mine: &Shared) -> Result<(Shared, bool), Trouble> {
    let server = Client::new(Some(key.to_string()));
    let mut now = server.call("settings", &json!({}))?;
    for _ in 0..5 {
        let theirs: Shared = serde_json::from_value(now["data"].clone()).unwrap_or_default();
        let merged = Shared::merge(base, mine, &theirs);
        if merged == theirs || now["saved"] == true {
            return Ok((merged, now["friends"] == true));
        }
        // Another PC may have been first. Then the answer holds what it saved, and we try again.
        let sent = server.call("settings", &json!({ "data": merged, "version": now["version"] }))?;
        if sent["saved"] == true {
            return Ok((merged, sent["friends"] == true));
        }
        now = sent;
    }
    Err(Trouble::Said("Another PC keeps changing your settings. OneLobby tries again later.".into()))
}

/// "signout" for this PC, "others" for all the others, "forget" to delete the account.
pub fn end(key: &str, how: &'static str) -> Result<(), String> {
    match Client::new(Some(key.to_string())).call(how, &json!({})) {
        // Not known any more is just as gone.
        Ok(_) | Err(Trouble::Unknown) => Ok(()),
        Err(t) => Err(t.text()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with(favorites: &[&str], plugins: &[&str], no_intro: bool) -> Shared {
        let list = |l: &[&str]| l.iter().map(|s| s.to_string()).collect();
        Shared { favorites: list(favorites), plugins: list(plugins), no_intro, ..Default::default() }
    }

    #[test]
    fn codes_are_easy_to_copy_by_hand() {
        assert_eq!((spaced("ABCD2345"), spaced(&"X".repeat(20)), spaced("")), ("ABCD-2345".into(), "XXXX-XXXX-XXXX-XXXX-XXXX".into(), String::new()));
    }

    #[test]
    fn changes_from_two_pcs_both_count() {
        let base = with(&["a", "b"], &["theme-ocean"], false);
        let mine = with(&["b", "c"], &["theme-rose"], false);
        let theirs = with(&["a", "b", "d"], &["theme-ocean", "game-stats"], true);
        assert_eq!(Shared::merge(&base, &mine, &theirs), with(&["b", "d", "c"], &["game-stats", "theme-rose"], true));
        assert_eq!(Shared::merge(&base, &base, &theirs), theirs, "nothing changed here");
        assert_eq!(Shared::merge(&base, &mine, &base), with(&["b", "c"], &["theme-rose"], false), "nothing changed there");
        // The first time on a PC nothing is lost from either side.
        assert_eq!(Shared::merge(&Shared::default(), &with(&["x"], &[], false), &with(&["y"], &[], true)), with(&["y", "x"], &[], true));
    }

    #[test]
    fn only_what_makes_sense_elsewhere_travels() {
        let mut s = State { favorites: vec!["manual:c:\\x.exe".into(), "steam:1".into()], ..Default::default() };
        assert_eq!(Shared::of(&s).favorites, ["steam:1"]);
        with(&["steam:2"], &[], true).put(&mut s);
        assert_eq!((s.favorites.clone(), s.no_intro), (vec!["steam:2".to_string(), "manual:c:\\x.exe".into()], true));
        // Writing it down and reading it back is steady, or two PCs would keep correcting each other.
        assert_eq!(Shared::of(&s), with(&["steam:2"], &[], true));
        let text = r#"{"favorites":["a"],"from_the_future":{"x":1}}"#;
        let new: Shared = serde_json::from_str(text).unwrap();
        s.account = Some(Account { key: "k".into(), base: new.clone() });
        assert_eq!(Shared::merge(&new, &Shared::of(&s), &new).other["from_the_future"]["x"], 1);
        assert!(serde_json::to_string(&new).unwrap().contains("from_the_future"));
    }
}
