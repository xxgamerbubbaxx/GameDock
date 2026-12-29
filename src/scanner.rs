//! Finds installed games by reading each store's own records. Never writes to them.

use crate::core::*;
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use winreg::RegKey;
use winreg::enums::*;

/// Steam entries that are support files rather than games.
const STEAM_TOOLS: [&str; 5] = ["228980", "1070560", "1391110", "1628350", "250820"];

pub fn scan(state: &State) -> Vec<Game> {
    let mut games = steam();
    let steam_dirs: Vec<String> = games.iter().filter_map(|g| g.dir.as_deref()).map(dir_key).collect();

    let mut others = Vec::new();
    for find in [xbox, epic, gog, ubisoft, riot, windows_programs, minecraft, roblox, own] {
        others.extend(find());
    }
    // A game that lists itself replaces the same program added by hand.
    let listed: Vec<String> = others.iter().filter(|g| g.id.starts_with("own:")).map(|g| g.launch.to_lowercase()).collect();
    let by_hand = |m: &&ManualGame| !own_twin(&listed, &m.path, m.exe.as_deref());
    // EA, Ubisoft and Rockstar games bought on Steam show up in the other lists too.
    others.retain(|g| {
        let dir = g.dir.as_deref().map(dir_key).unwrap_or_default();
        !steam_dirs.iter().any(|s| dir.starts_with(s.as_str()))
    });
    games.extend(others);
    games.extend(state.manual.iter().filter(by_hand).map(|m| Game {
        id: m.id(),
        name: m.name.clone(),
        store: if state.shop.values().any(|g| g.program == m.path) { "OneLobby store" } else { "Added by you" }.into(),
        launch: m.path.display().to_string(),
        exe: m.exe.clone(),
        dir: m.root.clone(),
        steam_id: m.app.clone(),
        size: m.size,
        minutes: m.minutes,
        cover: m.cover.clone(),
        header: m.cover.clone(),
        ..Default::default()
    }));

    let mut seen = HashSet::new();
    games.retain(|g| seen.insert(g.id.clone()));

    // Another store's copy of a game has no artwork on disk, so share Steam's.
    let art: HashMap<String, Game> =
        games.iter().filter(|g| g.store == "Steam").map(|g| (normalize(&g.name), g.clone())).collect();
    for g in &mut games {
        if let Some(when) = state.played.get(&g.id) {
            g.last_played = g.last_played.max(*when);
        }
        if g.cover.is_none() && g.store != "Steam" {
            if let Some(twin) = art.get(&normalize(&g.name)) {
                (g.cover, g.header, g.hero, g.logo) = (twin.cover.clone(), twin.header.clone(), twin.hero.clone(), twin.logo.clone());
            }
        }
    }
    games.sort_by_key(|g| g.name.to_lowercase());
    games
}

fn dir_key(p: &Path) -> String {
    let s = p.to_string_lossy().replace('/', "\\").to_lowercase();
    format!("{}\\", s.trim_end_matches('\\'))
}

// ---------------------------------------------------------------- Steam

pub fn steam_root() -> Option<PathBuf> {
    reg_text(HKEY_CURRENT_USER, r"Software\Valve\Steam", "SteamPath")
        .or_else(|| reg_text(HKEY_LOCAL_MACHINE, r"SOFTWARE\WOW6432Node\Valve\Steam", "InstallPath"))
        .map(|s| PathBuf::from(s.replace('/', "\\")))
}

fn steam() -> Vec<Game> {
    let Some(root) = steam_root() else { return vec![] };
    let minutes = steam_playtime(&root);

    let mut libraries = vec![root.clone()];
    let folders = Vdf::load(&root.join(r"steamapps\libraryfolders.vdf"));
    for lib in folders.at(&["libraryfolders"]).into_iter().flat_map(|v| v.children.values()) {
        let path = PathBuf::from(lib.text(&["path"]));
        if path.is_absolute() && !libraries.iter().any(|l| dir_key(l) == dir_key(&path)) {
            libraries.push(path);
        }
    }

    let mut games = Vec::new();
    for lib in libraries {
        let apps = lib.join("steamapps");
        for file in list(&apps) {
            let name = file_name(&file);
            if !(name.starts_with("appmanifest_") && name.ends_with(".acf")) {
                continue;
            }
            let v = Vdf::load(&file);
            let (id, title) = (v.text(&["AppState", "appid"]), v.text(&["AppState", "name"]));
            let installed = v.num(&["AppState", "StateFlags"]) & 4 != 0;
            let tool = STEAM_TOOLS.contains(&id)
                || ["Proton ", "Steam Linux Runtime", "Steamworks "].iter().any(|p| title.starts_with(p));
            if id.is_empty() || !id.bytes().all(|b| b.is_ascii_digit()) || title.is_empty() || !installed || tool {
                continue;
            }
            let art = walk(&root.join("appcache").join("librarycache").join(id));
            let find = |names: &[&str]| {
                names.iter().find_map(|n| art.iter().find(|p| file_name(p).eq_ignore_ascii_case(n)).cloned())
            };
            games.push(Game {
                id: format!("steam:{id}"),
                name: clean_name(title),
                store: "Steam".into(),
                steam_id: Some(id.into()),
                dir: Some(apps.join("common").join(v.text(&["AppState", "installdir"]))),
                launch: format!("steam://rungameid/{id}"),
                size: v.num(&["AppState", "SizeOnDisk"]),
                last_played: v.num(&["AppState", "LastPlayed"]),
                minutes: minutes.get(id).copied().unwrap_or(0),
                cover: find(&["library_600x900.jpg", "library_capsule.jpg"]),
                header: find(&["library_header.jpg", "header.jpg"]),
                hero: find(&["library_hero.jpg"]),
                logo: find(&["logo.png"]),
                ..Default::default()
            });
        }
    }
    games
}

fn steam_playtime(root: &Path) -> HashMap<String, u64> {
    let newest = list(&root.join("userdata"))
        .into_iter()
        .map(|d| d.join(r"config\localconfig.vdf"))
        .filter_map(|f| Some((fs::metadata(&f).ok()?.modified().ok()?, f)))
        .max();
    let Some((_, file)) = newest else { return HashMap::new() };
    let v = Vdf::load(&file);
    let apps = v.at(&["UserLocalConfigStore", "Software", "Valve", "Steam", "apps"]);
    apps.into_iter()
        .flat_map(|a| a.children.iter())
        .map(|(id, app)| (id.clone(), app.num(&["Playtime"])))
        .collect()
}

// ---------------------------------------------------------------- Xbox / Game Pass

fn xbox() -> Vec<Game> {
    let mut games = Vec::new();
    for letter in 'C'..='Z' {
        let drive = PathBuf::from(format!("{letter}:\\"));
        let mut root = drive.join("XboxGames");
        // Windows records a custom install folder in this small binary file.
        if let Ok(raw) = fs::read(drive.join(".GamingRoot")) {
            let wide: Vec<u16> = raw
                .get(8..)
                .unwrap_or_default()
                .chunks_exact(2)
                .map(|b| u16::from_le_bytes([b[0], b[1]]))
                .take_while(|c| *c != 0)
                .collect();
            let rel = String::from_utf16_lossy(&wide);
            if !rel.is_empty() {
                root = drive.join(rel);
            }
        }
        for dir in list(&root) {
            let content = dir.join("Content");
            if let Ok(raw) = fs::read(content.join("MicrosoftGame.Config")) {
                games.extend(xbox_game(&String::from_utf8_lossy(&raw), &content, &file_name(&dir)));
            }
        }
    }
    games
}

fn xbox_game(config: &str, content: &Path, folder: &str) -> Option<Game> {
    let package = xml_attr(config, "Identity", "Name")?;
    let publisher = xml_attr(config, "Identity", "Publisher")?;
    // "Game Stub" folders are placeholders for add-ons, not games.
    if normalize(&format!("{package}{folder}")).contains("gamestub") {
        return None;
    }
    let app = xml_attr(config, "Executable", "Id").unwrap_or_else(|| "Game".into());
    let name = xml_attr(config, "ShellVisuals", "DefaultDisplayName")
        .filter(|n| !n.starts_with("ms-resource"))
        .unwrap_or_else(|| folder.into());
    Some(Game {
        id: format!("xbox:{package}"),
        name: clean_name(&name),
        store: "Xbox".into(),
        dir: Some(content.into()),
        launch: "explorer.exe".into(),
        args: format!("shell:AppsFolder\\{package}_{}!{app}", publisher_id(&publisher)),
        icon: xml_attr(config, "ShellVisuals", "Square150x150Logo").map(|l| content.join(l)),
        ..Default::default()
    })
}

/// Reads one attribute of the first element with this name. Enough for these flat files.
fn xml_attr(xml: &str, element: &str, attr: &str) -> Option<String> {
    let open = format!("<{element}");
    let start = xml.match_indices(&open).map(|(i, _)| i + open.len()).find(|i| {
        xml[*i..].starts_with(|c: char| c.is_whitespace() || c == '/' || c == '>')
    })?;
    let body = &xml[start..start + xml[start..].find('>')?];
    let key = body.match_indices(attr).map(|(i, _)| i).find(|i| {
        body[..*i].ends_with(char::is_whitespace) && body[i + attr.len()..].trim_start().starts_with('=')
    })?;
    let rest = body[key + attr.len()..].trim_start().strip_prefix('=')?.trim_start();
    let quote = rest.chars().next().filter(|c| matches!(c, '"' | '\''))?;
    let value = rest[1..].split(quote).next()?;
    Some(value.replace("&quot;", "\"").replace("&apos;", "'").replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&"))
}

/// Windows derives the end of an app's package name from its publisher.
pub fn publisher_id(publisher: &str) -> String {
    let bytes: Vec<u8> = publisher.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let hash = Sha256::digest(&bytes);
    let bits = hash.iter().take(8).fold(0u128, |n, b| (n << 8) | *b as u128) << 1;
    let alphabet = b"0123456789abcdefghjkmnpqrstvwxyz";
    (0..13).rev().map(|i| alphabet[(bits >> (i * 5)) as usize & 31] as char).collect()
}

// ---------------------------------------------------------------- Epic, GOG, Ubisoft, Riot

fn epic() -> Vec<Game> {
    let dir = env_path("ProgramData").join(r"Epic\EpicGamesLauncher\Data\Manifests");
    list(&dir).iter().filter(|f| file_name(f).ends_with(".item")).filter_map(|f| epic_game(&fs::read_to_string(f).ok()?)).collect()
}

fn epic_game(manifest: &str) -> Option<Game> {
    let j: serde_json::Value = serde_json::from_str(manifest).ok()?;
    let s = |k: &str| j[k].as_str().unwrap_or("").to_string();
    let (app, main) = (s("AppName"), s("MainGameAppName"));
    let is_game = j["AppCategories"].as_array()?.iter().any(|c| c == "games");
    if app.is_empty() || !is_game || !(main.is_empty() || main == app) {
        return None;
    }
    let link = format!("{}%3A{}%3A{app}", s("CatalogNamespace"), s("CatalogItemId"));
    Some(Game {
        id: format!("epic:{app}"),
        name: clean_name(&s("DisplayName")),
        store: "Epic Games".into(),
        dir: Some(s("InstallLocation").into()),
        launch: format!("com.epicgames.launcher://apps/{link}?action=launch&silent=true"),
        size: j["InstallSize"].as_u64().unwrap_or(0),
        ..Default::default()
    })
}

fn gog() -> Vec<Game> {
    subkeys(HKEY_LOCAL_MACHINE, r"SOFTWARE\WOW6432Node\GOG.com\Games")
        .into_iter()
        .filter_map(|(id, k)| {
            let exe = value(&k, "exe")?;
            if value(&k, "dependsOn").is_some() || !Path::new(&exe).is_file() {
                return None;
            }
            Some(Game {
                id: format!("gog:{id}"),
                name: clean_name(&value(&k, "gameName")?),
                store: "GOG".into(),
                dir: value(&k, "path").map(PathBuf::from),
                launch: exe,
                args: value(&k, "launchParam").unwrap_or_default(),
                ..Default::default()
            })
        })
        .collect()
}

fn ubisoft() -> Vec<Game> {
    subkeys(HKEY_LOCAL_MACHINE, r"SOFTWARE\WOW6432Node\Ubisoft\Launcher\Installs")
        .into_iter()
        .filter_map(|(id, k)| {
            let dir = PathBuf::from(value(&k, "InstallDir")?.replace('/', "\\"));
            dir.is_dir().then(|| Game {
                id: format!("ubisoft:{id}"),
                name: clean_name(&file_name(&dir)),
                store: "Ubisoft".into(),
                dir: Some(dir),
                launch: format!("uplay://launch/{id}/0"),
                ..Default::default()
            })
        })
        .collect()
}

fn riot() -> Vec<Game> {
    let base = env_path("ProgramData").join("Riot Games");
    let client = fs::read_to_string(base.join("RiotClientInstalls.json"))
        .ok()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .and_then(|j| j["rc_default"].as_str().map(str::to_string));
    let Some(client) = client.filter(|c| Path::new(c).is_file()) else { return vec![] };
    [("valorant", "VALORANT"), ("league_of_legends", "League of Legends"), ("bacon", "Legends of Runeterra")]
        .iter()
        .filter_map(|(key, name)| {
            let live = format!("{key}.live");
            let settings = base.join("Metadata").join(&live).join(format!("{live}.product_settings.yaml"));
            let text = fs::read_to_string(settings).ok()?;
            let line = text.lines().find_map(|l| l.trim().strip_prefix("product_install_full_path:"))?;
            let dir = PathBuf::from(line.trim().trim_matches('"').replace('/', "\\"));
            dir.is_dir().then(|| Game {
                id: format!("riot:{key}"),
                name: name.to_string(),
                store: "Riot".into(),
                dir: Some(dir),
                launch: client.clone(),
                args: format!("--launch-product={key} --launch-patchline=live"),
                ..Default::default()
            })
        })
        .collect()
}

// ---------------------------------------------------------------- EA, Battle.net, Rockstar

fn windows_programs() -> Vec<Game> {
    const LIST: &str = r"Microsoft\Windows\CurrentVersion\Uninstall";
    let mut keys = subkeys(HKEY_LOCAL_MACHINE, &format!(r"SOFTWARE\WOW6432Node\{LIST}"));
    keys.extend(subkeys(HKEY_LOCAL_MACHINE, &format!(r"SOFTWARE\{LIST}")));
    keys.extend(subkeys(HKEY_CURRENT_USER, &format!(r"SOFTWARE\{LIST}")));
    keys.into_iter()
        .filter_map(|(id, k)| {
            let (name, publisher) = (value(&k, "DisplayName")?, value(&k, "Publisher")?);
            let store = [("Electronic Arts", "EA"), ("Blizzard", "Battle.net"), ("Rockstar", "Rockstar")]
                .iter()
                .find(|(p, _)| publisher.starts_with(p))?
                .1;
            let lower = name.to_lowercase();
            let support = ["ea app", "ea desktop", "origin", "battle.net", "rockstar games launcher", "rockstar games social club", "rockstar games sdk"];
            if id.starts_with("Steam App") || support.iter().any(|s| lower.starts_with(s)) || lower.contains("redistributable") || lower.contains("anticheat") {
                return None;
            }
            let icon = value(&k, "DisplayIcon").unwrap_or_default();
            let icon = PathBuf::from(icon.rsplit_once(',').map_or(icon.as_str(), |(p, n)| if n.trim().parse::<i32>().is_ok() { p } else { &icon }).trim_matches('"'));
            let dir = value(&k, "InstallLocation").map(|d| PathBuf::from(d.trim_matches('"'))).or_else(|| icon.parent().map(Path::to_path_buf))?;
            if !dir.is_absolute() || !dir.is_dir() {
                return None;
            }
            let exe = if icon.is_file() && is_game_exe(&icon) { icon } else { biggest_exe(&dir)? };
            Some(Game {
                id: format!("{}:{id}", store.to_lowercase()),
                name: clean_name(&name),
                store: store.into(),
                dir: Some(dir),
                launch: exe.display().to_string(),
                ..Default::default()
            })
        })
        .collect()
}

fn is_game_exe(p: &Path) -> bool {
    let n = file_name(p).to_lowercase();
    n.ends_with(".exe") && !["unins", "setup", "cleanup", "crash", "redist"].iter().any(|w| n.contains(w))
}

fn biggest_exe(dir: &Path) -> Option<PathBuf> {
    list(dir).into_iter().filter(|p| is_game_exe(p)).max_by_key(|p| fs::metadata(p).map_or(0, |m| m.len()))
}

// ---------------------------------------------------------------- Minecraft, Roblox

fn minecraft() -> Vec<Game> {
    let modern = env_path("LOCALAPPDATA").join(r"Packages\Microsoft.4297127D64EC6_8wekyb3d8bbwe").is_dir();
    let classic = env_path("ProgramFiles(x86)").join(r"Minecraft Launcher\MinecraftLauncher.exe");
    if !modern && !classic.is_file() {
        return vec![];
    }
    let (launch, args) = if modern {
        ("explorer.exe".into(), r"shell:AppsFolder\Microsoft.4297127D64EC6_8wekyb3d8bbwe!Minecraft".into())
    } else {
        (classic.display().to_string(), String::new())
    };
    vec![Game {
        id: "minecraft:java".into(),
        name: "Minecraft".into(),
        store: "Minecraft".into(),
        dir: Some(env_path("APPDATA").join(".minecraft")),
        launch,
        args,
        ..Default::default()
    }]
}

fn roblox() -> Vec<Game> {
    let versions = env_path("LOCALAPPDATA").join(r"Roblox\Versions");
    let newest = list(&versions)
        .into_iter()
        .map(|d| d.join("RobloxPlayerBeta.exe"))
        .filter_map(|p| Some((fs::metadata(&p).ok()?.modified().ok()?, p)))
        .max();
    newest
        .map(|(_, exe)| Game {
            id: "roblox:player".into(),
            name: "Roblox".into(),
            store: "Roblox".into(),
            dir: Some(versions),
            launch: exe.display().to_string(),
            ..Default::default()
        })
        .into_iter()
        .collect()
}

// ---------------------------------------------------------------- games that list themselves

/// What games wrote about themselves in the registry (see registered.rs).
pub fn registered() -> Vec<crate::registered::Entry> {
    let found = subkeys(HKEY_CURRENT_USER, crate::registered::KEY).into_iter();
    found.filter_map(|(name, key)| crate::registered::entry(&name, |v| value(&key, v))).filter(|e| e.exe.is_file()).collect()
}

fn own() -> Vec<Game> {
    registered().into_iter().map(own_game).collect()
}

fn own_game(e: crate::registered::Entry) -> Game {
    let art = e.pictures.as_deref().map(list).unwrap_or_default();
    let find = |names: &[&str]| names.iter().find_map(|n| art.iter().find(|p| p.is_file() && file_name(p).eq_ignore_ascii_case(n)).cloned());
    Game {
        id: e.id,
        name: clean_name(&e.name),
        store: "Standalone".into(),
        dir: e.exe.parent().map(Path::to_path_buf),
        launch: e.exe.display().to_string(),
        cover: find(&["cover.jpg", "cover.png"]),
        header: find(&["header.jpg", "header.png"]),
        hero: find(&["hero.jpg", "hero.png"]),
        logo: find(&["logo.png"]),
        ..Default::default()
    }
}

fn own_twin(listed: &[String], path: &Path, exe: Option<&Path>) -> bool {
    [Some(path), exe].into_iter().flatten().any(|p| listed.contains(&p.to_string_lossy().to_lowercase()))
}

// ---------------------------------------------------------------- helpers

pub fn file_name(p: &Path) -> String {
    p.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

fn list(dir: &Path) -> Vec<PathBuf> {
    fs::read_dir(dir).map(|d| d.flatten().map(|e| e.path()).collect()).unwrap_or_default()
}

fn walk(dir: &Path) -> Vec<PathBuf> {
    list(dir).into_iter().flat_map(|p| if p.is_dir() { walk(&p) } else { vec![p] }).collect()
}

fn reg_text(hive: winreg::HKEY, path: &str, name: &str) -> Option<String> {
    value(&RegKey::predef(hive).open_subkey(path).ok()?, name)
}

fn value(key: &RegKey, name: &str) -> Option<String> {
    key.get_value::<String, _>(name).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

fn subkeys(hive: winreg::HKEY, path: &str) -> Vec<(String, RegKey)> {
    let Ok(key) = RegKey::predef(hive).open_subkey(path) else { return vec![] };
    key.enum_keys().flatten().filter_map(|n| Some((n.clone(), key.open_subkey(&n).ok()?))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn publisher_id_matches_windows() {
        // Taken from the package Windows itself lists for Call of Duty.
        assert_eq!(publisher_id("CN=07A9AC0F-5502-4D92-BA69-01D5D39D1E92"), "5bkah9njm3e9g");
    }

    #[test]
    fn xbox_config_is_read_and_stubs_are_skipped() {
        let xml = "<Game><Identity\n Name=\"A.B\"\n Publisher=\"CN=X\"/><ShellVisuals DefaultDisplayName=\"Tom &amp; Jerry®\"/>\
                   <ExecutableList><Executable Name=\"a.exe\" Id=\"ship\"/></ExecutableList></Game>";
        let g = xbox_game(xml, Path::new("C:\\X"), "Folder").unwrap();
        assert_eq!(g.name, "Tom & Jerry");
        assert!(g.args.ends_with("!ship") && g.args.starts_with("shell:AppsFolder\\A.B_"));
        assert!(xbox_game(xml, Path::new("C:\\X"), "MW4 Game Stub 01").is_none());
    }

    #[test]
    fn epic_addons_are_skipped() {
        let base = r#"{"AppName":"Fox","DisplayName":"Fox Game","AppCategories":["public","games"],"CatalogNamespace":"n","CatalogItemId":"i","InstallLocation":"C:\\Fox","InstallSize":5,"MainGameAppName":"MAIN"}"#;
        let g = epic_game(&base.replace("MAIN", "Fox")).unwrap();
        assert_eq!(g.launch, "com.epicgames.launcher://apps/n%3Ai%3AFox?action=launch&silent=true");
        assert!(epic_game(&base.replace("MAIN", "Other")).is_none());
        assert!(epic_game("not json").is_none());
    }

    #[test]
    fn a_game_that_lists_itself_shows_with_its_pictures() {
        let dir = std::env::temp_dir().join(format!("gamedock-own-{}", std::process::id()));
        let art = dir.join("art");
        fs::create_dir_all(&art).unwrap();
        for f in ["Cover.PNG", "header.jpg", "logo.png", "notes.txt"] {
            fs::write(art.join(f), b"x").unwrap();
        }
        let exe = dir.join("My.exe");
        let g = own_game(crate::registered::Entry { id: "own:my".into(), name: "My  Game™".into(), exe: exe.clone(), pictures: Some(art.clone()), ..Default::default() });
        assert_eq!((g.id.as_str(), g.name.as_str(), g.store.as_str()), ("own:my", "My Game", "Standalone"));
        assert_eq!((g.launch.as_str(), g.dir.as_deref()), (exe.to_str().unwrap(), Some(dir.as_path())));
        assert_eq!(g.cover, Some(art.join("Cover.PNG")));
        assert_eq!(g.header, Some(art.join("header.jpg")));
        assert_eq!((g.hero, g.logo), (None, Some(art.join("logo.png"))));
        let bare = own_game(crate::registered::Entry { id: "own:b".into(), name: "B".into(), exe: exe.clone(), ..Default::default() });
        assert_eq!((bare.cover, bare.header), (None, None));

        let listed = vec![exe.to_string_lossy().to_lowercase()];
        assert!(own_twin(&listed, &exe, None), "the program itself");
        assert!(own_twin(&listed, &dir.join("My.lnk"), Some(&exe)), "a shortcut to it");
        assert!(!own_twin(&listed, &dir.join("Other.exe"), None));
        fs::remove_dir_all(&dir).unwrap();
    }

    /// Prints what is found on this computer: cargo test --release -- --ignored --nocapture
    #[test]
    #[ignore]
    fn show_my_games() {
        for g in scan(&State::default()) {
            println!("{:<12} {:<40} {:>8} {:>16} {:<18} dir={} cover={} hero={} logo={} {} {}", g.store, g.name, size_text(g.size),
                hours_text(g.minutes), played_text(&g), g.dir.as_ref().is_some_and(|d| d.is_dir()), g.cover.is_some(), g.hero.is_some(), g.logo.is_some(), g.launch, g.args);
        }
    }
}
