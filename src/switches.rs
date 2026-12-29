//! Lets OneLobby's maker switch a broken feature off for everyone until it is fixed.
//!
//! The list is a small file on GitHub, on a branch of its own. A switch only counts for versions up
//! to the one that had the bug, so a newer version has the feature back by itself. When the list
//! can't be read, the last known one is used, and without that everything is on.

use crate::updater::numbers;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

pub const LIST: &str = "https://raw.githubusercontent.com/xxgamerbubbaxx/GameDock/switches/switches.json";

pub struct Feature {
    pub id: &'static str,
    pub name: &'static str,
    /// What switching it off does. Only OneLobby Dev shows this.
    #[cfg_attr(not(feature = "dev"), allow(dead_code))]
    pub about: &'static str,
}

const fn feature(id: &'static str, name: &'static str, about: &'static str) -> Feature {
    Feature { id, name, about }
}

/// Removing mods and updating OneLobby are left out on purpose: people must always be able to do those.
pub const FEATURES: [Feature; 16] = [
    feature("mods", "Installing mods", "Nobody can install or update mods. Removing them and switching them off still works."),
    feature("sites", "Mod sites", "The mod sites inside OneLobby don't open."),
    feature("alerts", "Mod update alerts", "OneLobby stops looking for newer versions of mods."),
    feature("saves", "Save backups", "No backing up or restoring. Backups people already have are kept."),
    feature("presets", "Graphics presets", "Presets can't be applied. Going back to your own settings still works."),
    feature("news", "News and leaks", "The news doesn't load."),
    feature("free", "Free games", "The Free games page doesn't load."),
    feature("maker", "Make a game", "Nobody can open the game maker. Games people made are kept."),
    feature("shop", "OneLobby store", "The store doesn't load and nothing can be downloaded from it. Games people already have keep working."),
    feature("clients", "Fan clients", "The Fan clients page doesn't load and nobody can set one up. Clients people already have keep working on their own."),
    feature("shots", "Screenshots", "The Screenshots page is empty. The pictures themselves aren't touched."),
    feature("friends", "Friends", "Nobody can add friends or change anything on the Friends page."),
    feature("lobby", "Lobbies", "Nobody can open a lobby or answer an invite."),
    feature("trophies", "Achievements", "The Achievements tab is empty."),
    feature("plugins", "Plugins", "Plugins stop running. Themes too."),
    feature("account", "OneLobby account", "Nobody can make an account or add a PC. PCs that are already connected keep working."),
];

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Off {
    /// The newest version that has the bug.
    pub up_to: String,
    #[serde(default)]
    pub note: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Switches {
    pub off: BTreeMap<String, Off>,
}

impl Switches {
    pub fn parse(text: &str) -> Option<Switches> {
        serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()
    }

    /// Why this feature is off for version `now`, in words for the person using it.
    pub fn off(&self, id: &str, now: &str) -> Option<String> {
        let f = FEATURES.iter().find(|f| f.id == id)?;
        let o = self.off.get(id)?;
        if numbers(now)? > numbers(&o.up_to)? {
            return None;
        }
        let note: String = o.note.chars().filter(|c| !c.is_control()).take(200).collect();
        let text = format!("{} is switched off for now because of a bug. It comes back when it's fixed, or in a newer version of OneLobby.", f.name);
        Some(if note.trim().is_empty() { text } else { format!("{text} {}", note.trim()) })
    }

    pub fn last_known(data: &Path) -> Switches {
        std::fs::read_to_string(data.join("switches.json")).ok().and_then(|t| Switches::parse(&t)).unwrap_or_default()
    }
}

/// The newest list, or None when GitHub can't be reached. No list at all means everything is on.
pub fn fetch(net: &ureq::Agent, data: &Path) -> Option<Switches> {
    let new = match net.get(LIST).call() {
        Ok(mut r) => Switches::parse(&r.body_mut().with_config().limit(100_000).read_to_string().ok()?)?,
        Err(ureq::Error::StatusCode(404)) => Switches::default(),
        Err(_) => return None,
    };
    let _ = std::fs::write(data.join("switches.json"), serde_json::to_string(&new).ok()?);
    Some(new)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_switch_stops_counting_once_the_fix_is_out() {
        let s = Switches::parse(r#"{"off":{"mods":{"up_to":"0.7.0","note":"Fix tomorrow.\u0007"},"made-up":{"up_to":"9.0.0"},"news":{"up_to":"oops"}}}"#).unwrap();
        assert!(s.off("mods", "0.7.0").unwrap().ends_with("OneLobby. Fix tomorrow."));
        assert!(s.off("mods", "0.6.9").is_some());
        for (id, version) in [("mods", "0.7.1"), ("mods", "0.10.0"), ("made-up", "0.7.0"), ("news", "0.7.0"), ("friends", "0.7.0")] {
            assert_eq!(s.off(id, version), None, "{id} {version}");
        }
        assert_eq!(Switches::parse("{}"), Some(Switches::default()));
        assert!(Switches::parse("<html>").is_none());
        assert_eq!(Switches::last_known(Path::new(r"C:\no\such\place")), Switches::default());
    }
}
