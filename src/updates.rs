//! Finds out whether installed mods have a newer version. Modrinth, Nexus Mods and Thunderstore
//! can say so. The other sites can't, so nothing is claimed about mods from there.

use crate::catalog::{self, Search};
use crate::core::*;
use crate::free::iso;
use serde_json::{Value, json};
use std::collections::HashMap;

#[derive(Clone, Debug, PartialEq)]
pub struct Newer {
    pub version: String,
    /// GameDock can fetch it itself. Otherwise the page opens.
    pub one_click: bool,
    pub url: String,
}

/// By mod id. Mods that are switched off or can't be looked up are left out.
pub fn check(net: &ureq::Agent, games: &[(Game, Vec<InstalledMod>)]) -> HashMap<String, Newer> {
    let mut out = HashMap::new();
    for (g, mods) in games {
        let mods: Vec<&InstalledMod> = mods.iter().filter(|m| !m.off).take(80).collect();
        if g.store == "Minecraft" {
            if let Some(loader) = g.dir.as_deref().and_then(catalog::minecraft_loader) {
                out.extend(mods.iter().filter_map(|m| Some((m.id.clone(), modrinth(net, m, &loader)?))));
            }
            continue;
        }
        out.extend(mods.iter().filter_map(|m| Some((m.id.clone(), thunderstore(net, m).or_else(|| github(net, m))?))));
        if mods.iter().any(|m| m.page.starts_with("nexus:")) {
            let section = match catalog::profile(g).search {
                Some(Search::Nexus(s)) => Some(s.to_string()),
                Some(Search::NexusByName) => catalog::nexus_section(net, &g.name).ok().flatten(),
                _ => None,
            };
            out.extend(section.map(|s| nexus(net, &mods, &s)).unwrap_or_default());
        }
    }
    out
}

fn get(net: &ureq::Agent, url: &str) -> Option<Value> {
    serde_json::from_str(&net.get(url).call().ok()?.body_mut().read_to_string().ok()?).ok()
}

fn modrinth(net: &ureq::Agent, m: &InstalledMod, loader: &catalog::Loader) -> Option<Newer> {
    use sha2::Digest;
    let file = m.files.first().filter(|f| m.files.len() == 1 && f.rel.extension().is_some_and(|e| e.eq_ignore_ascii_case("jar")))?;
    let hash: String = sha2::Sha512::digest(std::fs::read(m.root.join(&file.rel)).ok()?).iter().map(|b| format!("{b:02x}")).collect();
    let mine = get(net, &format!("https://api.modrinth.com/v2/version_file/{hash}?algorithm=sha512"))?;
    let best = catalog::newest_for(net, mine["project_id"].as_str()?, loader).ok()?;
    (later(&mine, &best)).then(|| Newer {
        version: best["version_number"].as_str().unwrap_or("").chars().take(30).collect(),
        one_click: true,
        url: format!("https://modrinth.com/mod/{}", mine["project_id"].as_str().unwrap_or("")),
    })
}

/// Someone on a test version shouldn't be told that an older finished one is new.
fn later(mine: &Value, best: &Value) -> bool {
    let when = |v: &Value| v["date_published"].as_str().and_then(iso);
    mine["id"] != best["id"] && when(best) > when(mine) && when(mine).is_some()
}

fn thunderstore(net: &ureq::Agent, m: &InstalledMod) -> Option<Newer> {
    let (space, name) = m.page.strip_prefix("thunderstore:")?.split_once('/')?;
    let j = get(net, &format!("https://thunderstore.io/api/experimental/package/{space}/{name}/"))?;
    let version = j["latest"]["version_number"].as_str()?;
    higher(version, &m.version).then(|| Newer { version: version.into(), one_click: true, url: format!("https://thunderstore.io/package/{space}/{name}/") })
}

fn github(net: &ureq::Agent, m: &InstalledMod) -> Option<Newer> {
    let repo = m.page.strip_prefix("github:")?;
    let j = get(net, &format!("https://api.github.com/repos/{repo}/releases/latest"))?;
    let version = j["tag_name"].as_str()?.trim_start_matches('v');
    higher(version, &m.version).then(|| Newer { version: version.chars().take(30).collect(), one_click: true, url: format!("https://github.com/{repo}") })
}

fn nexus(net: &ureq::Agent, mods: &[&InstalledMod], section: &str) -> Vec<(String, Newer)> {
    let number = |m: &InstalledMod| m.page.strip_prefix("nexus:").and_then(|n| n.parse::<u64>().ok());
    let ids: Vec<Value> = mods.iter().filter_map(|m| number(m)).map(|n| json!({ "gameDomain": section, "modId": n })).collect();
    let asked = catalog::graphql(net, "query($i:[CompositeDomainWithIdInput!]!){legacyModsByDomain(ids:$i){nodes{modId version updatedAt}}}", json!({ "i": ids }));
    let Ok(data) = asked else { return vec![] };
    let nodes = data["legacyModsByDomain"]["nodes"].as_array().cloned().unwrap_or_default();
    let look = |m: &&InstalledMod| {
        let n = number(m)?;
        let node = nodes.iter().find(|v| v["modId"].as_u64() == Some(n))?;
        let version = node["version"].as_str()?;
        // The time in the file's name is when it was uploaded. A page can only be newer than its file.
        (higher(version, &m.version) && node["updatedAt"].as_str().and_then(iso)? > m.stamp)
            .then(|| (m.id.clone(), Newer { version: version.chars().take(30).collect(), one_click: false, url: format!("https://www.nexusmods.com/{section}/mods/{n}?tab=files") }))
    };
    mods.iter().filter_map(look).collect()
}

/// "1.10.0" is higher than "1.9". Anything without numbers is never higher.
fn higher(new: &str, old: &str) -> bool {
    let numbers = |s: &str| -> Vec<u64> {
        let mut v: Vec<u64> = s.split(|c: char| !c.is_ascii_digit()).filter_map(|p| p.parse().ok()).collect();
        while v.last() == Some(&0) {
            v.pop();
        }
        v
    };
    let (new, old) = (numbers(new), numbers(old));
    !old.is_empty() && new > old
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_by_number() {
        for (new, old) in [("1.10.0", "1.9"), ("v2.1", "2.0.9"), ("1.39.2", "1.39.1"), ("5.4.2360", "5.4.2333")] {
            assert!(higher(new, old) && !higher(old, new), "{new} {old}");
        }
        for (a, b) in [("1.0", "1"), ("1.0.0", "v1"), ("final", "1.0"), ("2.0", ""), ("2.0", "beta")] {
            assert!(!higher(a, b), "{a} {b}");
        }
    }

    #[test]
    fn a_test_version_is_not_replaced_by_an_older_one() {
        let v = |id: &str, when: &str| json!({ "id": id, "date_published": when });
        let (old, new) = (v("a", "2026-09-24T19:00:03.395718Z"), v("b", "2026-12-01T10:00:00Z"));
        assert!(later(&old, &new) && !later(&new, &old) && !later(&new, &new) && !later(&json!({}), &new));
    }

    #[test]
    #[ignore]
    fn live_old_mods_have_newer_versions() {
        let net = catalog::agent();
        let of = |page: &str, version: &str| InstalledMod { id: page.into(), page: page.into(), version: version.into(), stamp: 1_600_000_000, ..Default::default() };
        let g = Game { name: "Cyberpunk 2077".into(), store: "Steam".into(), ..Default::default() };
        let v = Game { name: "Valheim".into(), store: "Steam".into(), ..Default::default() };
        let found = check(&net, &[(g, vec![of("nexus:107", "1.0.0"), of("nexus:1511", "99.0")]), (v, vec![of("thunderstore:denikson/BepInExPack_Valheim", "5.4.1")])]);
        println!("{found:?}");
        assert_eq!(found.len(), 2);
        let loader = catalog::Loader { name: "fabric", version: "1.21.1".into() };
        assert!(catalog::newest_for(&net, "modmenu", &loader).unwrap()["version_number"].is_string());
    }
}
