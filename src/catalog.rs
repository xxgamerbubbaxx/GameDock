//! Which mod sites are trusted, which games they serve, and searching them.

use crate::core::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::time::Duration;

pub struct Site {
    pub name: &'static str,
    pub url: &'static str,
    pub about: &'static str,
    /// Downloads must come from one of these domains (or below them).
    pub domains: &'static [&'static str],
    /// Show what a mod changes before installing it, because less is known about how uploads are checked.
    pub ask_first: bool,
}

pub const SITES: [Site; 10] = [
    Site {
        name: "Nexus Mods",
        url: "https://www.nexusmods.com/",
        about: "The largest mod site. Scans uploads for viruses.",
        domains: &["nexusmods.com", "nexus-cdn.com"],
        ask_first: false,
    },
    Site {
        name: "Steam Workshop",
        url: "https://steamcommunity.com/workshop/",
        about: "Built into Steam. Subscribe and Steam installs the mod.",
        domains: &["steamcommunity.com", "steampowered.com", "steamusercontent.com"],
        ask_first: false,
    },
    Site {
        name: "Farming Simulator ModHub",
        url: "https://www.farming-simulator.com/mods.php",
        about: "Run by the makers of Farming Simulator, who test each mod.",
        domains: &["farming-simulator.com", "giants-software.com"],
        ask_first: false,
    },
    Site {
        name: "Modrinth",
        url: "https://modrinth.com/",
        about: "Open-source Minecraft mod site.",
        domains: &["modrinth.com"],
        ask_first: false,
    },
    Site {
        name: "CurseForge",
        url: "https://www.curseforge.com/",
        about: "Long-running site for Minecraft and other games.",
        domains: &["curseforge.com", "forgecdn.net"],
        ask_first: false,
    },
    Site {
        name: "GTA5-Mods.com",
        url: "https://www.gta5-mods.com/",
        about: "The biggest collection of GTA V mods.",
        domains: &["gta5-mods.com"],
        ask_first: true,
    },
    Site {
        name: "Thunderstore",
        url: "https://thunderstore.io/",
        about: "Mods for Lethal Company, Valheim, R.E.P.O. and many other games.",
        domains: &["thunderstore.io"],
        ask_first: true,
    },
    Site {
        name: "GameBanana",
        url: "https://gamebanana.com/",
        about: "Skins, maps and mods for hundreds of games since 2001.",
        domains: &["gamebanana.com"],
        ask_first: true,
    },
    Site {
        name: "mod.io",
        url: "https://mod.io/g",
        about: "Used by game makers for official mod support.",
        domains: &["mod.io", "modcdn.io", "modapi.io"],
        ask_first: true,
    },
    Site {
        name: "Mod DB",
        url: "https://www.moddb.com/mods",
        about: "Home of big mods and total conversions since 2002.",
        domains: &["moddb.com", "dbolical.com"],
        ask_first: true,
    },
];

/// The trusted site that owns this link, if any.
pub fn site_for(url: &str) -> Option<&'static Site> {
    let host = host_of(url)?;
    SITES.iter().find(|s| s.domains.iter().any(|d| host == *d || host.ends_with(&format!(".{d}"))))
}

/// News sites open for reading only. Nothing can be downloaded from them.
const NEWS_SITES: [(&str, &str); 7] = [
    ("Insider Gaming", "insider-gaming.com"), ("VGC", "videogameschronicle.com"), ("Eurogamer", "eurogamer.net"), ("PC Gamer", "pcgamer.com"),
    ("GameSpot", "gamespot.com"), ("Dexerto", "dexerto.com"), ("Gematsu", "gematsu.com"),
];

/// The name of a site that may be shown inside OneLobby: a trusted mod site or a news site.
pub fn page_name(url: &str) -> Option<&'static str> {
    let host = host_of(url)?;
    if host == "github.com" && crate::freely::knows(url) {
        return Some("GitHub");
    }
    if host == "store.steampowered.com" {
        return Some("Steam");
    }
    // For free games: the store and its sign-in page.
    if ["store.epicgames.com", "www.epicgames.com", "epicgames.com", "accounts.epicgames.com"].contains(&host.as_str()) {
        return Some("Epic Games");
    }
    let news = NEWS_SITES.iter().find(|(_, d)| host == *d || host.ends_with(&format!(".{d}"))).map(|n| n.0);
    news.or_else(|| site_for(url).map(|s| s.name))
}

/// Host of a plain https link. Anything unusual is refused rather than guessed at.
pub fn host_of(url: &str) -> Option<String> {
    let rest = url.trim().strip_prefix("https://")?;
    let host = rest.split(['/', '?', '#', '\\']).next()?.to_lowercase();
    let plain = !host.is_empty() && host.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-');
    plain.then_some(host)
}

// ---------------------------------------------------------------- per-game rules

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Search {
    Nexus(&'static str),
    /// Everything that needs no login. See freely.rs.
    Free,
    /// Ask Nexus whether it has a section with exactly this game's name.
    NexusByName,
    Modrinth,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    /// Mod files are unpacked over the game folder.
    GameFolder {
        dir: PathBuf,
        /// Folders the game recognises. Empty means "must already exist in the game".
        roots: &'static [&'static str],
        /// Loose files with these endings go into `loose_dir`.
        loose: &'static [&'static str],
        loose_dir: &'static str,
    },
    /// Each mod is a single file dropped into one folder.
    DropIn {
        dir: PathBuf,
        /// The game creates this on first start; refuse to install before then.
        needs: PathBuf,
        ext: &'static [&'static str],
        /// A zip holding this file is itself the mod and stays zipped.
        marker: Option<&'static str>,
        /// The game only accepts letters, digits and underscores in file names.
        strict_names: bool,
    },
}

#[derive(Clone, Debug, Default)]
pub struct Profile {
    /// Why mods are switched off for this game.
    pub blocked: Option<&'static str>,
    pub note: Option<&'static str>,
    pub search: Option<Search>,
    pub links: Vec<(String, String)>,
    pub target: Option<Target>,
}

pub const WORKSHOP: [&str; 29] = [
    "1643320",
    "431960", "270880", "227300", "4000", "550", "620", "107410", "108600", "211820", "221100", "236850", "244850", "250900",
    "255710", "281990", "289070", "294100", "311210", "322330", "362890", "394360", "440", "646570", "730", "1142710",
    "1158310", "1281930", "268500",
];

const ONLINE: [&str; 23] = [
    "fortnite", "valorant", "leagueoflegends", "apexlegends", "pubg", "pubgbattlegrounds", "destiny2", "overwatch", "rainbowsix", "tomclancysrainbowsix", "battlefield2042",
    "battlefield6", "roblox", "genshinimpact", "thefinals", "rust", "escapefromtarkov", "marvelrivals", "deltaforce",
    "arcraiders", "helldivers", "seaofthieves", "honkai",
];

pub fn profile(g: &Game) -> Profile {
    let key = normalize(&g.name);
    // Workshop mods only work for people who have the game on Steam.
    let steam = g.steam_id.as_deref().filter(|_| g.store == "Steam").unwrap_or("");
    let mut p = Profile::default();

    // Call of Duty titles that share the modern anti-cheat. The older ones do allow mods.
    let old_cod = ["blackopsiii", "worldatwar", "callofduty2", "callofduty4", "modernwarfare2", "modernwarfare3"];
    if key.starts_with("callofduty") && !old_cod.iter().any(|o| key.contains(o)) {
        p.blocked = Some("Call of Duty's anti-cheat bans accounts for modified files, so mods are off for this game.");
        return p;
    }
    if key.starts_with("thecrew") {
        p.blocked = Some("This game only runs online and checks its files, so mods are off to protect your account.");
        return p;
    }
    if ONLINE.iter().any(|o| key == *o || (o.len() > 4 && key.starts_with(o))) {
        p.blocked = Some("This is an online game with anti-cheat. Modding it can get you banned, so mods are off.");
        return p;
    }

    if WORKSHOP.contains(&steam) {
        p.links.push(("Steam Workshop".into(), format!("https://steamcommunity.com/app/{steam}/workshop/")));
    }
    let docs = documents();
    let game_folder = |roots, loose, loose_dir| {
        g.dir.clone().map(|dir| Target::GameFolder { dir, roots, loose, loose_dir })
    };
    if ["730", "440"].contains(&steam) {
        p.note = Some("Only use mods from the Steam Workshop here. Changing the game's files can get you banned.");
        return p;
    }

    if key == "wallpaperengine" {
        p.note = Some("Get wallpapers from the Steam Workshop. Steam installs them for you.");
    } else if key.starts_with("cyberpunk2077") {
        p.search = Some(Search::Nexus("cyberpunk2077"));
        p.note = Some("Many mods need Cyber Engine Tweaks or redscript. Install those first.");
        p.target = game_folder(
            &["archive", "bin", "engine", "mods", "r6", "red4ext", "tools"],
            &["archive", "xl"],
            r"archive\pc\mod",
        );
        // A game added by hand points at bin\x64, but mods belong at the top of the game folder.
        if let Some(Target::GameFolder { dir, .. }) = &mut p.target {
            match dir.ancestors().take(4).find(|d| d.join("archive").is_dir()).map(Path::to_path_buf) {
                Some(top) => *dir = top,
                None => p.target = None,
            }
        }
    } else if key.starts_with("grandtheftautov") {
        let enhanced = key.contains("enhanced");
        p.search = Some(Search::Nexus(if enhanced { "gta5enhanced" } else { "gta5" }));
        p.links.push(("GTA5-Mods.com".into(), "https://www.gta5-mods.com/".into()));
        p.note = Some("Story mode only. Going into GTA Online with mods installed can get you banned.");
        p.target = game_folder(&["scripts", "mods", "plugins", "menyoostuff"], &["asi", "dll", "ini"], "");
    } else if key.starts_with("americantrucksimulator") || key.starts_with("eurotrucksimulator2") {
        let ats = key.starts_with("american");
        p.search = Some(Search::Nexus(if ats { "americantrucksimulator" } else { "eurotrucksimulator2" }));
        p.note = Some("Turn mods on in the game's Mod Manager after installing them here.");
        let home = docs.join(if ats { "American Truck Simulator" } else { "Euro Truck Simulator 2" });
        p.target = Some(Target::DropIn {
            dir: home.join("mod"), needs: home, ext: &["scs"], marker: Some("manifest.sii"), strict_names: false,
        });
    } else if let Some(year) = key.strip_prefix("farmingsimulator").filter(|y| matches!(*y, "19" | "22" | "25")) {
        p.links.push(("Official ModHub".into(), format!("https://www.farming-simulator.com/mods.php?title=fs20{year}")));
        p.search = Some(Search::Nexus(match year {
            "25" => "farmingsimulator25",
            "22" => "farmingsimulator22",
            _ => "farmingsimulator19",
        }));
        p.note = Some("The official ModHub is the safest choice. Its mods are tested by the makers of the game.");
        let home = docs.join("My Games").join(format!("FarmingSimulator20{year}"));
        p.target = Some(Target::DropIn {
            dir: home.join("mods"), needs: home, ext: &[], marker: Some("modDesc.xml"), strict_names: true,
        });
    } else if key.starts_with("stalker2") {
        p.search = Some(Search::Nexus("stalker2heartofchornobyl"));
        p.links.push(("Mod DB".into(), "https://www.moddb.com/games/stalker-2/mods".into()));
        p.links.push(("mod.io".into(), "https://mod.io/g/stalker2".into()));
        p.note = Some("Big game updates can break older mods. If the game crashes, switch the newest mod off first.");
        // The Xbox app puts everything one folder deeper.
        let top = g.dir.iter().flat_map(|d| [d.clone(), d.join("Content")]).find(|d| d.join("Stalker2").is_dir());
        p.target = top.map(|dir| Target::GameFolder { dir, roots: &["Stalker2"], loose: &["pak", "ucas", "utoc", "sig"], loose_dir: r"Stalker2\Content\Paks\~mods" });
    } else if g.store == "Minecraft" {
        p.search = Some(Search::Modrinth);
        p.links.push(("CurseForge".into(), "https://www.curseforge.com/minecraft/search?class=mc-mods".into()));
        p.note = Some("You need a mod loader such as Fabric or NeoForge, and mods made for your Minecraft version.");
        let home = g.dir.clone().unwrap_or_default();
        p.target = Some(Target::DropIn { dir: home.join("mods"), needs: home, ext: &["jar"], marker: None, strict_names: false });
    } else {
        p.search = Some(Search::NexusByName);
        // Xbox keeps most game folders locked, so do not promise installs there.
        if g.store != "Xbox" {
            p.target = game_folder(&[], &[], "");
        }
    }
    p
}

// ---------------------------------------------------------------- searching

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Sort {
    Popular,
    Downloads,
    Updated,
}

#[derive(Clone, Debug)]
pub struct Mod {
    pub name: String,
    pub author: String,
    pub summary: String,
    pub downloads: u64,
    pub updated: String,
    pub image: Option<String>,
    pub url: String,
    /// Set when OneLobby can get it without its website.
    pub grab: Option<crate::freely::Grab>,
}

#[derive(Clone, Debug, Default)]
pub struct Page {
    pub mods: Vec<Mod>,
    pub total: u64,
    /// Results consumed so far, including any that were skipped.
    pub next: u64,
    /// Only for lists without a login, which don't count one by one.
    pub more: bool,
    /// Where the list is from, in words.
    pub from: String,
}

pub const PAGE: u64 = 24;

pub fn agent() -> ureq::Agent {
    agent_with(Duration::from_secs(45))
}

pub fn agent_with(limit: Duration) -> ureq::Agent {
    use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
    ureq::Agent::config_builder()
        // Tests talk to a pretend server on this PC. Published builds never do without encryption.
        .https_only(!cfg!(any(test, feature = "shots")))
        .timeout_global(Some(limit))
        .user_agent(concat!("OneLobby/", env!("CARGO_PKG_VERSION")))
        .tls_config(TlsConfig::builder().provider(TlsProvider::NativeTls).root_certs(RootCerts::PlatformVerifier).build())
        .build()
        .new_agent()
}

pub fn search(net: &ureq::Agent, how: Search, game: &Game, words: &str, sort: Sort, offset: u64) -> Result<Page, String> {
    match how {
        Search::Free => crate::freely::search(net, game, words, sort, offset),
        Search::Modrinth => modrinth(net, words, sort, offset),
        Search::Nexus(section) => nexus(net, section, words, sort, offset),
        Search::NexusByName => match nexus_section(net, &game.name)? {
            Some(section) => nexus(net, &section, words, sort, offset),
            None => Ok(Page::default()),
        },
    }
}

pub fn graphql(net: &ureq::Agent, query: &str, variables: Value) -> Result<Value, String> {
    let body = json!({ "query": query, "variables": variables }).to_string();
    let text = net
        .post("https://api.nexusmods.com/v2/graphql")
        .header("Content-Type", "application/json")
        .send(body.as_str())
        .and_then(|mut r| r.body_mut().read_to_string())
        .map_err(|e| offline("Nexus Mods", &e))?;
    let j: Value = serde_json::from_str(&text).map_err(|_| "Nexus Mods sent an answer I couldn't read.".to_string())?;
    match j["errors"][0]["message"].as_str() {
        Some(m) => Err(format!("Nexus Mods reported a problem: {m}")),
        None => Ok(j["data"].clone()),
    }
}

pub fn offline(site: &str, e: &ureq::Error) -> String {
    match e {
        ureq::Error::StatusCode(429) => format!("{site} is getting too many requests. Wait a minute and try again."),
        ureq::Error::StatusCode(c) => format!("{site} isn't working right now (error {c}). Try again later."),
        ureq::Error::Timeout(_) => format!("{site} is taking too long to answer. Try again in a minute."),
        _ => format!("Couldn't reach {site}. Check your internet connection and try again."),
    }
}

pub fn nexus_section(net: &ureq::Agent, game: &str) -> Result<Option<String>, String> {
    let data = graphql(
        net,
        "query($f:GamesSearchFilter){games(filter:$f,count:50){nodes{name domainName}}}",
        json!({ "f": { "name": [{ "value": game, "op": "WILDCARD" }] } }),
    )?;
    let want = normalize(game);
    let nodes = data["games"]["nodes"].as_array().cloned().unwrap_or_default();
    let hit = nodes.iter().find(|n| normalize(n["name"].as_str().unwrap_or("")) == want);
    Ok(hit.and_then(|n| n["domainName"].as_str()).map(str::to_string))
}

fn nexus(net: &ureq::Agent, section: &str, words: &str, sort: Sort, offset: u64) -> Result<Page, String> {
    let mut filter = json!({
        "gameDomainName": [{ "value": section, "op": "EQUALS" }],
        "adultContent": [{ "value": false, "op": "EQUALS" }],
    });
    if !words.trim().is_empty() {
        filter["name"] = json!([{ "value": words.trim(), "op": "WILDCARD" }]);
    }
    let by = match sort {
        Sort::Popular => "endorsements",
        Sort::Downloads => "downloads",
        Sort::Updated => "updatedAt",
    };
    let data = graphql(
        net,
        "query($f:ModsFilter,$s:[ModsSort!],$o:Int,$c:Int){mods(filter:$f,sort:$s,offset:$o,count:$c){totalCount \
         nodes{modId name summary downloads updatedAt thumbnailUrl uploader{name} game{domainName}}}}",
        json!({ "f": filter, "s": [{ by: { "direction": "DESC" } }], "o": offset, "c": PAGE }),
    )?;
    let nodes = data["mods"]["nodes"].as_array().cloned().unwrap_or_default();
    let mods = nodes
        .iter()
        .filter_map(|n| {
            let domain = n["game"]["domainName"].as_str()?;
            Some(Mod {
                name: tidy(n["name"].as_str()?),
                author: tidy(n["uploader"]["name"].as_str().unwrap_or("")),
                summary: tidy(n["summary"].as_str().unwrap_or("")),
                downloads: n["downloads"].as_u64().unwrap_or(0),
                updated: day(&n["updatedAt"]),
                image: trusted_image(&n["thumbnailUrl"]),
                url: format!("https://www.nexusmods.com/{domain}/mods/{}", n["modId"].as_u64()?),
                grab: None,
            })
        })
        .collect();
    Ok(Page { mods, total: data["mods"]["totalCount"].as_u64().unwrap_or(0), next: offset + nodes.len() as u64, ..Default::default() })
}

fn modrinth(net: &ureq::Agent, words: &str, sort: Sort, offset: u64) -> Result<Page, String> {
    let by = match sort {
        Sort::Popular => "follows",
        Sort::Downloads => "downloads",
        Sort::Updated => "updated",
    };
    let text = net
        .get("https://api.modrinth.com/v2/search")
        .query("query", words.trim())
        .query("facets", r#"[["project_type:mod"]]"#)
        .query("index", by)
        .query("offset", offset.to_string())
        .query("limit", PAGE.to_string())
        .call()
        .and_then(|mut r| r.body_mut().read_to_string())
        .map_err(|e| offline("Modrinth", &e))?;
    let j: Value = serde_json::from_str(&text).map_err(|_| "Modrinth sent an answer I couldn't read.".to_string())?;
    let hits = j["hits"].as_array().cloned().unwrap_or_default();
    let mods = hits
        .iter()
        .filter_map(|n| {
            let slug = n["slug"].as_str()?;
            Some(Mod {
                name: tidy(n["title"].as_str()?),
                author: tidy(n["author"].as_str().unwrap_or("")),
                summary: tidy(n["description"].as_str().unwrap_or("")),
                downloads: n["downloads"].as_u64().unwrap_or(0),
                updated: day(&n["date_modified"]),
                image: trusted_image(&n["icon_url"]),
                url: format!("https://modrinth.com/mod/{slug}"),
                grab: None,
            })
        })
        .collect();
    Ok(Page { mods, total: j["total_hits"].as_u64().unwrap_or(0), next: offset + hits.len() as u64, ..Default::default() })
}

fn trusted_image(v: &Value) -> Option<String> {
    v.as_str().filter(|u| site_for(u).is_some()).map(str::to_string)
}
fn day(v: &Value) -> String {
    v.as_str().unwrap_or("").chars().take(10).collect()
}
/// Site text can hold line breaks and web formatting; the cards show one plain paragraph.
pub fn tidy(s: &str) -> String {
    let mut out = String::new();
    let mut tag = false;
    for c in s.chars() {
        match c {
            '<' => tag = true,
            '>' if tag => {
                tag = false;
                out.push(' ');
            }
            _ if tag => {}
            _ => out.push(if c.is_control() { ' ' } else { c }),
        }
    }
    // A lone "<" is ordinary text, not the start of a tag.
    let out = if tag { s.replace(char::is_control, " ") } else { out };
    let out = out.replace("&amp;", "&").replace("&quot;", "\"").replace("&#39;", "'").replace("&#x27;", "'").replace("&#039;", "'").replace("&nbsp;", " ").replace("&lt;", "<").replace("&gt;", ">");
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Pages for this game on the sites that can say whether they have it. Only exact names count.
pub fn more_sites(net: &ureq::Agent, game: &str) -> Vec<(String, String)> {
    let get = |url: String| -> Option<Value> { serde_json::from_str(&net.get(url).call().ok()?.body_mut().read_to_string().ok()?).ok() };
    let want = normalize(game);
    let same = |v: &Value| v.as_str().is_some_and(|n| normalize(n) == want);
    let mut out = Vec::new();

    let words: String = game.bytes().map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else { format!("%{b:02X}") }).collect();
    let found = get(format!("https://thunderstore.io/api/cyberstorm/community/?search={words}"));
    let hit = found.as_ref().and_then(|j| j["results"].as_array()?.iter().find(|c| same(&c["name"]))?["identifier"].as_str());
    if let Some(id) = hit.filter(|i| i.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')) {
        out.push(("Thunderstore".into(), format!("https://thunderstore.io/c/{id}/")));
    }
    let found = get(format!("https://gamebanana.com/apiv11/Util/Search/Results?_sModelName=Game&_sOrder=best_match&_sSearchString={words}"));
    let hit = found.as_ref().and_then(|j| j["_aRecords"].as_array()?.iter().find(|g| same(&g["_sName"]))?["_idRow"].as_u64());
    if let Some(id) = hit {
        out.push(("GameBanana".into(), format!("https://gamebanana.com/games/{id}")));
    }
    out
}

// ---------------------------------------------------------------- one-click Minecraft mods

/// The mod loader and Minecraft version someone plays with.
#[derive(Clone, Debug, PartialEq)]
pub struct Loader {
    pub name: &'static str,
    pub version: String,
}

/// Reads the Minecraft launcher's own files to find the modded setup that was used last.
pub fn minecraft_loader(home: &Path) -> Option<Loader> {
    let read = |p: PathBuf| std::fs::read_to_string(p).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok());
    let mut setups: Vec<(String, String)> = Vec::new();
    for file in ["launcher_profiles.json", "launcher_profiles_microsoft_store.json"] {
        let Some(j) = read(home.join(file)) else { continue };
        for p in j["profiles"].as_object().into_iter().flat_map(|m| m.values()) {
            if let Some(id) = p["lastVersionId"].as_str() {
                setups.push((p["lastUsed"].as_str().unwrap_or("").into(), id.into()));
            }
        }
    }
    setups.sort();
    setups.iter().rev().find_map(|(_, id)| {
        // NeoForge's name contains Forge's, so it has to be looked for first.
        let name = ["neoforge", "fabric", "quilt", "forge"].into_iter().find(|n| id.to_lowercase().contains(n))?;
        let version = read(home.join("versions").join(id).join(format!("{id}.json")))?["inheritsFrom"].as_str()?.to_string();
        Some(Loader { name, version })
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct Download {
    pub project: String,
    pub name: String,
    url: String,
    sha512: String,
}

/// The newest fitting version of a mod, followed by everything it can't run without.
pub fn modrinth_files(net: &ureq::Agent, slug: &str, loader: &Loader, have: &[String]) -> Result<Vec<Download>, String> {
    let get = |url: String| -> Result<Value, String> {
        let text = net.get(url).call().and_then(|mut r| r.body_mut().read_to_string()).map_err(|e| offline("Modrinth", &e))?;
        serde_json::from_str(&text).map_err(|_| "Modrinth sent an answer I couldn't read.".to_string())
    };
    let plain = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.!@$()`+,\"".contains(&b));
    let mut out: Vec<Download> = Vec::new();
    let mut todo = vec![(slug.to_string(), None::<String>)];
    while let Some((project, exact)) = todo.pop() {
        if out.len() > 25 {
            return Err("This mod needs too many other mods for one-click install.".into());
        }
        if !plain(&project) || out.iter().any(|d| d.project == project) || (!out.is_empty() && have.contains(&project)) {
            continue;
        }
        let version = match exact.filter(|v| plain(v)) {
            Some(v) => get(format!("https://api.modrinth.com/v2/version/{v}"))?,
            None => match newest_for(net, &project, loader)? {
                Value::Null => {
                    return Err(match out.first() {
                        None => format!("There's no version of this mod for Minecraft {} with {}.", loader.version, loader_label(loader.name)),
                        Some(first) => format!("{} needs another mod that isn't out for Minecraft {} yet.", first.name, loader.version),
                    });
                }
                v => v,
            },
        };
        let file = main_file(&version).ok_or("Modrinth has no file OneLobby can install for this mod.")?;
        // Modrinth's own number for the project. The link uses a readable name instead.
        let id = version["project_id"].as_str().unwrap_or(&project).to_string();
        if out.iter().any(|d| d.project == id) || (!out.is_empty() && have.contains(&id)) {
            continue;
        }
        if have.contains(&id) {
            return Err("That mod is already installed. To update it, remove it first.".into());
        }
        out.push(Download { project: id, ..file });
        for d in version["dependencies"].as_array().into_iter().flatten().filter(|d| d["dependency_type"] == "required") {
            if let Some(p) = d["project_id"].as_str() {
                todo.push((p.into(), d["version_id"].as_str().map(str::to_string)));
            }
        }
    }
    Ok(out)
}

/// The best version of a Modrinth project for this setup. Null when there is none.
pub fn newest_for(net: &ureq::Agent, project: &str, loader: &Loader) -> Result<Value, String> {
    let loaders = if loader.name == "quilt" { "%22quilt%22,%22fabric%22".to_string() } else { format!("%22{}%22", loader.name) };
    let game = loader.version.replace(' ', "%20");
    let url = format!("https://api.modrinth.com/v2/project/{project}/version?loaders=%5B{loaders}%5D&game_versions=%5B%22{game}%22%5D&include_changelog=false");
    let text = net.get(url).call().and_then(|mut r| r.body_mut().read_to_string()).map_err(|e| offline("Modrinth", &e))?;
    let list: Value = serde_json::from_str(&text).map_err(|_| "Modrinth sent an answer I couldn't read.".to_string())?;
    Ok(best_version(&list).unwrap_or(Value::Null))
}

pub fn loader_label(name: &str) -> &'static str {
    match name {
        "neoforge" => "NeoForge",
        "fabric" => "Fabric",
        "quilt" => "Quilt",
        _ => "Forge",
    }
}

/// Modrinth lists the newest first. Finished versions beat test versions.
fn best_version(list: &Value) -> Option<Value> {
    let list = list.as_array()?;
    list.iter().find(|v| v["version_type"] == "release").or(list.first()).cloned()
}

fn main_file(version: &Value) -> Option<Download> {
    let files = version["files"].as_array()?;
    let f = files.iter().find(|f| f["primary"] == true).or(files.first())?;
    let name = f["filename"].as_str().filter(|n| {
        n.to_lowercase().ends_with(".jar") && !n.contains(['/', '\\', ':']) && !n.starts_with('.')
    })?;
    let url = f["url"].as_str().filter(|u| host_of(u).as_deref() == Some("cdn.modrinth.com"))?;
    let sha512 = f["hashes"]["sha512"].as_str().filter(|h| h.len() == 128)?;
    Some(Download { project: String::new(), name: name.into(), url: url.into(), sha512: sha512.to_lowercase() })
}

/// Downloads into `dir` and checks the file against Modrinth's fingerprint.
pub fn fetch(net: &ureq::Agent, d: &Download, dir: &Path, progress: &crate::progress::Progress) -> Result<PathBuf, String> {
    use sha2::Digest;
    let bytes = net
        .get(&d.url)
        .call()
        .and_then(|mut r| progress.read(&mut r, 500_000_000))
        .map_err(|e| offline("Modrinth", &e))?;
    let hash: String = sha2::Sha512::digest(&bytes).iter().map(|b| format!("{b:02x}")).collect();
    if hash != d.sha512 {
        return Err(format!("{} was damaged on the way, so I didn't install it. Try again.", d.name));
    }
    let file = dir.join(&d.name);
    std::fs::create_dir_all(dir).and_then(|_| std::fs::write(&file, bytes)).map_err(|e| format!("Couldn't save the download: {e}"))?;
    Ok(file)
}

// ---------------------------------------------------------------- where a download came from

#[derive(Clone, Debug, PartialEq)]
pub enum Origin {
    Trusted(&'static str),
    /// A site OneLobby doesn't know. Its mods are always shown before they are installed.
    Untrusted(String),
    Unknown,
}

/// Browsers attach the download address to each file. Windows calls it the Zone.Identifier.
pub fn origin_of(file: &Path) -> Origin {
    let mut stream = file.as_os_str().to_os_string();
    stream.push(":Zone.Identifier");
    std::fs::read(stream).map_or(Origin::Unknown, |b| origin_from(&String::from_utf8_lossy(&b)))
}

fn origin_from(zone: &str) -> Origin {
    let url = zone.lines().find_map(|l| l.trim().strip_prefix("HostUrl=")).unwrap_or("");
    if let Some(site) = site_for(url) {
        return Origin::Trusted(site.name);
    }
    // Only the address the file really came from counts. A trusted page can link elsewhere.
    match url.split_once("://") {
        Some((_, rest)) => Origin::Untrusted(rest.split(['/', '?', '#']).next().unwrap_or("").to_string()),
        None => Origin::Unknown,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game(name: &str, steam: &str) -> Game {
        Game { name: name.into(), steam_id: Some(steam.into()), store: "Steam".into(), dir: Some("C:\\G".into()), ..Default::default() }
    }

    #[test]
    fn lookalike_sites_are_not_trusted() {
        assert_eq!(site_for("https://www.nexusmods.com/x").unwrap().name, "Nexus Mods");
        for bad in [
            "http://www.nexusmods.com/x", "https://nexusmods.com.evil.io/", "https://notnexusmods.com/", "https://evil.io/nexusmods.com",
            "https://nexusmods.com@evil.io/", "https://evil.io\\.nexusmods.com/", "https://evil.io#.nexusmods.com", "", "https://",
        ] {
            assert!(site_for(bad).is_none() && page_name(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn news_sites_are_for_reading_only() {
        let url = "https://www.eurogamer.net/a";
        assert_eq!(page_name(url), Some("Eurogamer"));
        assert!(site_for(url).is_none(), "nothing may be downloaded from there");
        assert!(page_name("https://eurogamer.net.evil.io/").is_none());
    }

    #[test]
    fn download_origin_uses_the_real_host() {
        let zone = |h: &str| origin_from(&format!("[ZoneTransfer]\r\nZoneId=3\r\nReferrerUrl=https://www.nexusmods.com/\r\nHostUrl={h}\r\n"));
        assert_eq!(zone("https://supporter-files.nexus-cdn.com/a.zip"), Origin::Trusted("Nexus Mods"));
        assert_eq!(zone("https://evil.io/a.zip"), Origin::Untrusted("evil.io".into()));
        assert_eq!(zone("about:internet"), Origin::Unknown);
        assert_eq!(origin_from(""), Origin::Unknown);
    }

    #[test]
    fn online_games_are_blocked_and_others_are_not() {
        for n in ["PUBG: BATTLEGROUNDS", "Tom Clancy's Rainbow Six Siege", "Call of Duty", "Call of Duty: Black Ops 6", "Call of Duty: Modern Warfare", "The Crew Motorfest", "VALORANT", "Rust"] {
            assert!(profile(&game(n, "1")).blocked.is_some(), "{n}");
        }
        for n in ["Cyberpunk 2077", "Grand Theft Auto V Enhanced", "Granny 3", "Rusty Lake Hotel", "Call of Duty: Black Ops III"] {
            assert!(profile(&game(n, "1")).blocked.is_none(), "{n}");
        }
        assert!(profile(&game("American Truck Simulator", "270880")).links.iter().any(|l| l.1.contains("270880")));
    }

    #[test]
    fn minecraft_setups_are_found() {
        let home = std::env::temp_dir().join(format!("gamedock-mc-{}", std::process::id()));
        let put = |id: &str, from: &str| {
            std::fs::create_dir_all(home.join("versions").join(id)).unwrap();
            std::fs::write(home.join("versions").join(id).join(format!("{id}.json")), json!({ "inheritsFrom": from }).to_string()).unwrap();
        };
        put("neoforge-21.1.90", "1.21.1");
        put("1.20.1-forge-47.3.0", "1.20.1");
        assert_eq!(minecraft_loader(&home), None);
        let profiles = json!({ "profiles": {
            "a": { "lastUsed": "2026-01-01T00:00:00Z", "lastVersionId": "1.20.1-forge-47.3.0" },
            "b": { "lastUsed": "2026-05-01T00:00:00Z", "lastVersionId": "neoforge-21.1.90" },
            "c": { "lastUsed": "2026-09-01T00:00:00Z", "lastVersionId": "latest-release" },
            "d": { "lastUsed": "2026-10-01T00:00:00Z", "lastVersionId": "fabric-loader-deleted" },
        } });
        std::fs::write(home.join("launcher_profiles.json"), profiles.to_string()).unwrap();
        assert_eq!(minecraft_loader(&home), Some(Loader { name: "neoforge", version: "1.21.1".into() }));
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn odd_modrinth_files_are_refused() {
        let v = |name: &str, url: &str| json!({ "files": [{ "filename": name, "url": url, "hashes": { "sha512": "a".repeat(128) } }] });
        let cdn = "https://cdn.modrinth.com/data/x.jar";
        assert!(main_file(&v("mod.jar", cdn)).is_some());
        for (n, u) in [("..\\..\\mod.jar", cdn), ("a/mod.jar", cdn), ("mod.exe", cdn), ("mod.jar", "https://evil.example/x.jar"), ("mod.jar", "http://cdn.modrinth.com/x.jar"), ("mod.jar:x.jar", cdn)] {
            assert!(main_file(&v(n, u)).is_none(), "{n} {u}");
        }
    }

    #[test]
    #[ignore]
    fn live_one_click_finds_what_a_mod_needs() {
        let net = agent();
        let loader = Loader { name: "fabric", version: "1.21.1".into() };
        let files = modrinth_files(&net, "modmenu", &loader, &[]).unwrap();
        println!("{files:?}");
        assert!(files.len() >= 2 && files.iter().any(|f| f.name.starts_with("fabric-api")));
        assert!(modrinth_files(&net, "modmenu", &loader, &[files[0].project.clone()]).unwrap_err().contains("already"));
        assert!(modrinth_files(&net, "modmenu", &Loader { name: "fabric", version: "1.0".into() }, &[]).unwrap_err().contains("no version"));
        let dir = std::env::temp_dir().join(format!("gamedock-fetch-{}", std::process::id()));
        assert!(fetch(&net, &files[0], &dir, &crate::progress::Progress::new("")).unwrap().is_file());
        let wrong = Download { sha512: "0".repeat(128), ..files[0].clone() };
        assert!(fetch(&net, &wrong, &dir, &crate::progress::Progress::new("")).unwrap_err().contains("damaged"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn site_text_is_flattened() {
        assert_eq!(tidy("A<br />b\n c &amp; d"), "A b c & d");
        assert_eq!(tidy("speed < 5"), "speed < 5");
    }

    #[test]
    #[ignore]
    fn live_more_sites_are_found() {
        let net = agent();
        for (game, sites) in [("Valheim", vec!["Thunderstore", "GameBanana"]), ("Lethal Company", vec!["Thunderstore"]), ("Counter-Strike 2", vec!["GameBanana"]), ("No Such Game 12345", vec![])] {
            let found = more_sites(&net, game);
            println!("{game}: {found:?}");
            for s in sites {
                assert!(found.iter().any(|f| f.0 == s), "{game} on {s}");
            }
            assert!(found.iter().all(|f| site_for(&f.1).is_some()));
            assert!(game != "No Such Game 12345" || found.is_empty());
        }
    }

    #[test]
    #[ignore]
    fn live_search_works() {
        let net = agent();
        for (how, game, words) in [
            (Search::Nexus("cyberpunk2077"), "", ""), (Search::Nexus("gta5enhanced"), "", "trainer"),
            (Search::Nexus("americantrucksimulator"), "", ""), (Search::Nexus("farmingsimulator25"), "", ""),
            (Search::NexusByName, "Elden Ring", ""), (Search::Modrinth, "", "sodium"),
        ] {
            let p = search(&net, how, &Game { name: game.into(), ..Default::default() }, words, Sort::Popular, 0).unwrap();
            println!("{how:?} total={} first={:?}", p.total, p.mods.first());
            assert!(!p.mods.is_empty() && p.mods.iter().all(|m| site_for(&m.url).is_some()));
            assert!(p.mods.iter().any(|m| m.image.is_some()), "no trusted pictures for {how:?}");
        }
        assert_eq!(search(&net, Search::NexusByName, &Game { name: "Granny 3".into(), ..Default::default() }, "", Sort::Popular, 0).unwrap().total, 0);
    }
}
