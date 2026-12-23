//! Mods that need no login anywhere: found, shown and fetched by GameDock itself.
//!
//! Each game has its own places: the Steam Workshop, the official ModHub, GTA5-Mods, Thunderstore,
//! GameBanana, and a short list of well-known mods on their makers' own GitHub pages.

use crate::catalog::{Mod, Page, Sort, host_of, offline, site_for, tidy};
use crate::core::*;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Mutex;

/// How to get a mod without its website.
#[derive(Clone, Debug, PartialEq)]
pub enum Grab {
    /// The maker's page, and how the right file's name starts.
    GitHub { repo: &'static str, starts: &'static str },
    ModHub { id: u64, title: String },
    GameBanana(u64),
    Thunderstore { space: String, name: String },
    /// Steam installs it after Subscribe. People are signed in to Steam already.
    Workshop(String),
}

struct Pick {
    /// How the game's plain name starts.
    game: &'static str,
    name: &'static str,
    author: &'static str,
    about: &'static str,
    repo: &'static str,
    starts: &'static str,
}

const fn pick(game: &'static str, name: &'static str, author: &'static str, repo: &'static str, starts: &'static str, about: &'static str) -> Pick {
    Pick { game, name, author, about, repo, starts }
}

const PICKS: [Pick; 13] = [
    pick("cyberpunk2077", "Cyber Engine Tweaks", "yamashi", "maximegmd/CyberEngineTweaks", "cet_", "Fixes, tweaks and scripting. Many other mods need it."),
    pick("cyberpunk2077", "redscript", "jac3km4", "jac3km4/redscript", "redscript-v", "Lets script mods run. Many other mods need it."),
    pick("cyberpunk2077", "RED4ext", "WopsS", "WopsS/RED4ext", "red4ext-1", "Loads bigger mods. TweakXL, ArchiveXL and Codeware need it."),
    pick("cyberpunk2077", "TweakXL", "psiberx", "psiberx/cp2077-tweak-xl", "TweakXL-", "Lets mods change the game's data. Needs RED4ext."),
    pick("cyberpunk2077", "ArchiveXL", "psiberx", "psiberx/cp2077-archive-xl", "ArchiveXL-", "Lets mods add new items and clothes. Needs RED4ext."),
    pick("cyberpunk2077", "Codeware", "psiberx", "psiberx/cp2077-codeware", "Codeware-", "Extra building blocks for script mods. Needs RED4ext and redscript."),
    pick("cyberpunk2077", "Equipment-EX", "psiberx", "psiberx/cp2077-equipment-ex", "EquipmentEx-", "Wear any clothes over your armor. Needs the five mods above it, from redscript to Codeware."),
    pick("cyberpunk2077", "Let There Be Flight", "jackhumbert", "jackhumbert/let_there_be_flight", "let_there_be_flight_v", "Fly any car. Needs RED4ext, redscript, TweakXL, ArchiveXL and Codeware."),
    pick("grandtheftautov", "Menyoo", "itsjustcurtis", "itsjustcurtis/MenyooSP", "MenyooSP", "Trainer and map editor for story mode. Needs Script Hook V."),
    pick("farmingsimulator25", "Courseplay", "Courseplay team", "Courseplay/Courseplay_FS25", "FS25_Courseplay", "Helpers that drive courses and work your fields."),
    pick("farmingsimulator25", "AutoDrive", "Stephan-S", "Stephan-S/FS25_AutoDrive", "FS25_AutoDrive", "Vehicles drive themselves between places you set."),
    pick("farmingsimulator25", "Universal Autoload", "loki79uk", "loki79uk/FS25_UniversalAutoload", "FS25_UniversalAutoload", "Loads pallets and bales onto trailers for you."),
    pick("grandtheftautovlegacy", "ScriptHookVDotNet", "SHVDN team", "scripthookvdotnet/scripthookvdotnet", "ScriptHookVDotNet", "Runs script mods written in .NET. Needs Script Hook V."),
];

fn picks(key: &str, words: &str) -> Vec<Mod> {
    // This one doesn't work with the Enhanced version.
    let fits = |p: &Pick| if p.game == "grandtheftautovlegacy" { key.starts_with("grandtheftautov") && !key.contains("enhanced") } else { key.starts_with(p.game) };
    let want = normalize(words);
    let card = |p: &Pick| Mod {
        name: p.name.into(),
        author: p.author.into(),
        summary: p.about.into(),
        downloads: 0,
        updated: String::new(),
        image: None,
        url: format!("https://github.com/{}", p.repo),
        grab: Some(Grab::GitHub { repo: p.repo, starts: p.starts }),
    };
    PICKS.iter().filter(|p| fits(p) && normalize(p.name).contains(&want)).map(card).collect()
}

/// Pages of the mods listed above may open inside GameDock, for reading.
pub fn knows(url: &str) -> bool {
    PICKS.iter().any(|p| url.strip_prefix("https://github.com/").and_then(|u| u.strip_prefix(p.repo)).is_some_and(|rest| rest.is_empty() || rest.starts_with(['/', '?', '#'])))
}

/// The mod behind an installed one, so its newest version can take its place.
pub fn again(m: &InstalledMod) -> Option<Mod> {
    let (url, grab) = if let Some(repo) = m.page.strip_prefix("github:") {
        let p = PICKS.iter().find(|p| p.repo == repo)?;
        (format!("https://github.com/{repo}"), Grab::GitHub { repo: p.repo, starts: p.starts })
    } else {
        let (space, name) = m.page.strip_prefix("thunderstore:")?.split_once('/')?;
        (format!("https://thunderstore.io/package/{space}/{name}/"), Grab::Thunderstore { space: space.into(), name: name.into() })
    };
    let nothing = String::new;
    Some(Mod { name: m.name.clone(), author: nothing(), summary: nothing(), downloads: 0, updated: nothing(), image: None, url, grab: Some(grab) })
}

/// `page` counts from 0.
pub fn search(net: &ureq::Agent, g: &Game, words: &str, sort: Sort, page: u64) -> Result<Page, String> {
    let (key, words) = (normalize(&g.name), words.trim());
    let mut out = Page::default();
    if page == 0 {
        out.mods = picks(&key, words);
    }
    let own = out.mods.len() as u64;
    let found = if let Some(year) = key.strip_prefix("farmingsimulator").filter(|y| matches!(*y, "19" | "22" | "25")) {
        modhub(net, year, words, sort, page)
    } else if key.starts_with("grandtheftautov") {
        gta(net, words, sort, page)
    } else if let Some(app) = g.steam_id.as_deref().filter(|a| g.store == "Steam" && crate::catalog::WORKSHOP.contains(a)) {
        workshop(net, app, words, sort, page)
    } else {
        community(net, &g.name, words, sort, page)
    };
    match found {
        Ok(p) => {
            out.mods.extend(p.mods);
            // Some lists don't say how long they are. Then no number is better than a wrong one.
            (out.total, out.more, out.next) = (if p.total > 0 { p.total + own } else { 0 }, p.more, page + 1);
            out.from = if p.from.is_empty() { "their makers' own pages".into() } else { p.from };
        }
        // The short list is still worth showing when a site is down.
        Err(e) if out.mods.is_empty() => return Err(e),
        Err(_) => (out.total, out.next) = (own, page + 1),
    }
    Ok(out)
}

fn text(net: &ureq::Agent, url: &str, site: &str) -> Result<String, String> {
    net.get(url).call().and_then(|mut r| r.body_mut().read_to_string()).map_err(|e| offline(site, &e))
}
fn json(net: &ureq::Agent, url: &str, site: &str) -> Result<Value, String> {
    serde_json::from_str(&text(net, url, site)?).map_err(|_| format!("{site} sent an answer I couldn't read."))
}
fn escape(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}
/// What stands between two marks.
fn between<'a>(text: &'a str, from: &str, to: &str) -> Option<&'a str> {
    let rest = &text[text.find(from)? + from.len()..];
    Some(&rest[..rest.find(to)?])
}
fn picture(url: &str) -> Option<String> {
    let url = url.replace("&amp;", "&");
    site_for(&url).is_some().then_some(url)
}
fn number(s: &str) -> u64 {
    s.chars().filter(char::is_ascii_digit).collect::<String>().parse().unwrap_or(0)
}

// ---------------------------------------------------------------- Steam Workshop

fn workshop(net: &ureq::Agent, app: &str, words: &str, sort: Sort, page: u64) -> Result<Page, String> {
    let by = match sort {
        _ if !words.is_empty() => "textsearch",
        Sort::Popular => "trend",
        Sort::Downloads => "totaluniquesubscribers",
        Sort::Updated => "mostrecent",
    };
    let url = format!("https://steamcommunity.com/workshop/browse/?appid={app}&browsesort={by}&section=readytouseitems&days=-1&numperpage=30&p={}&searchtext={}", page + 1, escape(words));
    let found = workshop_page(&text(net, &url, "The Steam Workshop")?, page);
    // For a search Steam still counts everything, with the best matches first.
    Ok(Page { total: if words.is_empty() { found.total } else { 0 }, ..found })
}

fn workshop_page(html: &str, page: u64) -> Page {
    let mut mods: Vec<Mod> = Vec::new();
    for part in html.split("sharedfiles/filedetails/?id=").skip(1) {
        let id: String = part.chars().take_while(char::is_ascii_digit).collect();
        // Every mod is linked twice. Only the link with the picture carries its name.
        let head = &part[..part.find("</a>").unwrap_or(0)];
        let (Some(image), Some(name)) = (between(head, "<img src=\"", "\""), between(head, "alt=\"", "\"")) else { continue };
        if id.is_empty() || mods.iter().any(|m| m.url.ends_with(&format!("={id}"))) {
            continue;
        }
        mods.push(Mod {
            name: tidy(name),
            author: "Steam Workshop".into(),
            summary: "Opens in Steam. Press Subscribe there and Steam installs it.".into(),
            downloads: 0,
            updated: String::new(),
            image: picture(image),
            url: format!("https://steamcommunity.com/sharedfiles/filedetails/?id={id}"),
            grab: Some(Grab::Workshop(id)),
        });
    }
    let total = between(html, "\"total\\\":", ",").or(between(html, "\"total\\\\\\\":", ",")).map_or(mods.len() as u64, number);
    Page { more: !mods.is_empty() && (page + 1) * 30 < total, total, next: 0, from: "the Steam Workshop".into(), mods }
}

// ---------------------------------------------------------------- Farming Simulator ModHub

fn modhub(net: &ureq::Agent, year: &str, words: &str, sort: Sort, page: u64) -> Result<Page, String> {
    let title = format!("fs20{year}");
    let filter = if sort == Sort::Updated { "latest" } else { "mostDownloaded" };
    let one = |n: u64| -> Result<Page, String> {
        Ok(modhub_page(&text(net, &format!("https://www.farming-simulator.com/mods.php?title={title}&filter={filter}&page={n}"), "The ModHub")?, &title, n))
    };
    if words.is_empty() {
        return one(page);
    }
    // The ModHub asks programs not to use its search, so look through its first pages instead.
    let want = normalize(words);
    let mut out = Page { from: "the first pages of the official ModHub".into(), ..Default::default() };
    for n in 0..if page == 0 { 6 } else { 0 } {
        out.mods.extend(one(n)?.mods.into_iter().filter(|m| normalize(&m.name).contains(&want) || normalize(&m.author).contains(&want)));
    }
    out.total = out.mods.len() as u64;
    Ok(out)
}

fn modhub_page(html: &str, title: &str, page: u64) -> Page {
    let card = |part: &str| -> Option<Mod> {
        let id = number(between(part, "mod_id=", "&")?);
        Some(Mod {
            name: tidy(between(part, "<h4>", "</h4>")?),
            author: tidy(between(part, "By: ", "</span>").unwrap_or("")),
            summary: format!("Rated {} by players. Tested by the makers of the game.", tidy(&between(part, "rating-num\">", "</div>").unwrap_or("").replace("&nbsp;", " "))),
            downloads: 0,
            updated: String::new(),
            image: between(part, "<img src=\"", "\"").and_then(picture),
            url: format!("https://www.farming-simulator.com/mod.php?mod_id={id}&title={title}"),
            grab: Some(Grab::ModHub { id, title: title.into() }),
        })
    };
    let mods: Vec<Mod> = html.split("<div class=\"mod-item\">").skip(1).filter_map(card).collect();
    let last = html.split("page=").skip(1).map(|p| number(p.split(|c: char| !c.is_ascii_digit()).next().unwrap_or(""))).max().unwrap_or(0);
    Page { more: !mods.is_empty() && page < last, total: (last + 1) * mods.len() as u64, next: 0, from: "the official ModHub".into(), mods }
}

// ---------------------------------------------------------------- GTA5-Mods

/// The site asks programs to leave its download buttons alone, so these cards open its page.
fn gta(net: &ureq::Agent, words: &str, sort: Sort, page: u64) -> Result<Page, String> {
    let by = match sort {
        Sort::Popular => "most-liked",
        Sort::Downloads => "most-downloaded",
        Sort::Updated => "latest-uploads",
    };
    let one = |n: u64| Ok::<Page, String>(gta_page(&text(net, &format!("https://www.gta5-mods.com/all/{by}/{}", n + 1), "GTA5-Mods")?));
    if words.is_empty() {
        return one(page);
    }
    let want = normalize(words);
    let mut out = Page { from: "the first pages of GTA5-Mods".into(), ..Default::default() };
    for n in 0..if page == 0 { 5 } else { 0 } {
        out.mods.extend(one(n)?.mods.into_iter().filter(|m| normalize(&m.name).contains(&want) || normalize(&m.summary).contains(&want)));
    }
    out.total = out.mods.len() as u64;
    Ok(out)
}

fn gta_page(html: &str) -> Page {
    let card = |part: &str| -> Option<Mod> {
        let path = between(part, "<a href=\"", "\"").filter(|p| p.starts_with('/') && !p.contains(['?', '\\']) && !p.contains("//"))?;
        let tags: Vec<String> = part.split("<li>").skip(1).filter_map(|l| Some(tidy(l.split("</li>").next()?))).take(4).collect();
        Some(Mod {
            name: tidy(between(part, "title=\"", "\"")?),
            author: tidy(part.split("bottom-by").nth(1).and_then(|p| between(p, "title=\"", "\"")).unwrap_or("")),
            summary: tags.join(", "),
            downloads: part.split(" Downloads\"").next().and_then(|p| p.rsplit('"').next()).map_or(0, number),
            updated: String::new(),
            image: part.split("<img").nth(1).and_then(|p| between(p, "src=\"", "\"")).and_then(picture),
            url: format!("https://www.gta5-mods.com{path}"),
            grab: None,
        })
    };
    let mods: Vec<Mod> = html.split("<div class=\"file-list-obj\">").skip(1).filter_map(card).collect();
    Page { more: !mods.is_empty(), total: 0, next: 0, from: "GTA5-Mods".into(), mods }
}

// ---------------------------------------------------------------- Thunderstore and GameBanana

type Places = (Option<String>, Option<u64>);

/// Which of the two know this game. Asked once per game while GameDock runs.
fn places(net: &ureq::Agent, game: &str) -> Places {
    static KNOWN: Mutex<Option<HashMap<String, Places>>> = Mutex::new(None);
    let key = normalize(game);
    if let Some(p) = KNOWN.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|k| k.get(&key).cloned()) {
        return p;
    }
    let same = |v: &Value| v.as_str().is_some_and(|n| normalize(n) == key);
    let thunder = json(net, &format!("https://thunderstore.io/api/cyberstorm/community/?search={}", escape(game)), "Thunderstore");
    let banana = json(net, &format!("https://gamebanana.com/apiv11/Util/Search/Results?_sModelName=Game&_sOrder=best_match&_sSearchString={}", escape(game)), "GameBanana");
    let a = thunder.as_ref().ok().and_then(|j| j["results"].as_array()?.iter().find(|c| same(&c["name"]))?["identifier"].as_str().map(str::to_string));
    let b = banana.as_ref().ok().and_then(|j| j["_aRecords"].as_array()?.iter().find(|g| same(&g["_sName"]))?["_idRow"].as_u64());
    let found = (a.filter(|i| i.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')), b);
    if thunder.is_ok() && banana.is_ok() {
        KNOWN.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default().insert(key, found.clone());
    }
    found
}

fn community(net: &ureq::Agent, game: &str, words: &str, sort: Sort, page: u64) -> Result<Page, String> {
    let (thunder, banana) = places(net, game);
    let mut out = Page::default();
    let mut from = Vec::new();
    let mut trouble = None;
    if let Some(id) = thunder {
        let by = match sort {
            Sort::Popular => "top-rated",
            Sort::Downloads => "most-downloaded",
            Sort::Updated => "last-updated",
        };
        match json(net, &format!("https://thunderstore.io/api/cyberstorm/listing/{id}/?ordering={by}&page={}&q={}", page + 1, escape(words)), "Thunderstore") {
            Ok(j) => {
                out.total += j["count"].as_u64().unwrap_or(0);
                out.more |= j["next"].is_string();
                out.mods.extend(j["results"].as_array().into_iter().flatten().filter_map(thunder_card));
                from.push("Thunderstore");
            }
            Err(e) => trouble = Some(e),
        }
    }
    if let Some(id) = banana {
        let by = match sort {
            Sort::Popular => "Generic_MostLiked",
            Sort::Downloads => "Generic_MostDownloaded",
            Sort::Updated => "Generic_NewAndUpdated",
        };
        let named = if words.is_empty() { String::new() } else { format!("&_aFilters%5BGeneric_Name%5D=contains%2C{}", escape(words)) };
        match json(net, &format!("https://gamebanana.com/apiv11/Mod/Index?_nPerpage=20&_nPage={}&_aFilters%5BGeneric_Game%5D={id}&_sSort={by}{named}", page + 1), "GameBanana") {
            Ok(j) => {
                let count = j["_aMetadata"]["_nRecordCount"].as_u64().unwrap_or(0);
                out.total += count;
                out.more |= (page + 1) * 20 < count;
                out.mods.extend(j["_aRecords"].as_array().into_iter().flatten().filter_map(banana_card));
                from.push("GameBanana");
            }
            Err(e) => trouble = Some(e),
        }
    }
    out.from = from.join(" and ");
    match trouble {
        Some(e) if out.mods.is_empty() => Err(e),
        _ => Ok(out),
    }
}

fn thunder_card(p: &Value) -> Option<Mod> {
    let (space, name) = (p["namespace"].as_str()?, p["name"].as_str()?);
    let plain = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b));
    // Other mod managers are listed there as well. They can't go into a game.
    let manager = ["r2modman", "GaleModManager", "ThunderstoreCLI", "Thunderstore_Mod_Manager"].contains(&name);
    if manager || !plain(space) || !plain(name) || p["is_nsfw"] == true || p["is_deprecated"] == true {
        return None;
    }
    Some(Mod {
        name: name.replace('_', " "),
        author: space.into(),
        summary: tidy(p["description"].as_str().unwrap_or("")),
        downloads: p["download_count"].as_u64().unwrap_or(0),
        updated: p["last_updated"].as_str().unwrap_or("").chars().take(10).collect(),
        image: p["icon_url"].as_str().and_then(picture),
        url: format!("https://thunderstore.io/package/{space}/{name}/"),
        grab: Some(Grab::Thunderstore { space: space.into(), name: name.into() }),
    })
}

fn banana_card(r: &Value) -> Option<Mod> {
    if r["_sInitialVisibility"] != "show" || r["_bHasFiles"] != true {
        return None;
    }
    let id = r["_idRow"].as_u64()?;
    let shot = &r["_aPreviewMedia"]["_aImages"][0];
    let file = shot["_sFile220"].as_str().or(shot["_sFile"].as_str());
    Some(Mod {
        name: tidy(r["_sName"].as_str()?),
        author: tidy(r["_aSubmitter"]["_sName"].as_str().unwrap_or("")),
        summary: r["_aRootCategory"]["_sName"].as_str().map(tidy).unwrap_or_default(),
        downloads: 0,
        updated: String::new(),
        image: file.zip(shot["_sBaseUrl"].as_str()).and_then(|(f, b)| picture(&format!("{b}/{f}"))),
        url: format!("https://gamebanana.com/mods/{id}"),
        grab: Some(Grab::GameBanana(id)),
    })
}

// ---------------------------------------------------------------- getting one

/// Where to download a mod right now.
#[derive(Debug, PartialEq)]
pub struct File {
    pub url: String,
    pub name: String,
    pub site: &'static str,
    /// Its page and version, so a newer one can take its place later.
    pub page: String,
    pub version: String,
    /// GitHub says what the file has to be, down to the last byte.
    pub sha256: Option<String>,
    /// Other mods it can't run without.
    pub needs: Vec<String>,
}

pub fn file_for(net: &ureq::Agent, grab: &Grab) -> Result<File, String> {
    let gone = || "That mod has no file GameDock can install. Open its page instead.".to_string();
    match grab {
        Grab::GitHub { repo, starts } => github_file(&json(net, &format!("https://api.github.com/repos/{repo}/releases/latest"), "GitHub")?, repo, starts).ok_or_else(gone),
        Grab::ModHub { id, title } => {
            let page = text(net, &format!("https://www.farming-simulator.com/mod.php?mod_id={id}&title={title}"), "The ModHub")?;
            modhub_file(&page, *id).ok_or_else(gone)
        }
        Grab::GameBanana(id) => banana_file(&json(net, &format!("https://gamebanana.com/apiv11/Mod/{id}/DownloadPage"), "GameBanana")?, *id).ok_or_else(gone),
        Grab::Thunderstore { space, name } => thunder_file(&json(net, &format!("https://thunderstore.io/api/experimental/package/{space}/{name}/"), "Thunderstore")?, space, name).ok_or_else(gone),
        Grab::Workshop(_) => Err("Steam installs that one.".into()),
    }
}

fn safe_name(name: &str) -> Option<String> {
    let ok = !name.is_empty() && name.len() < 150 && !name.starts_with('.') && !name.contains(['/', '\\', ':', '"', '<', '>', '|', '?', '*']) && !name.chars().any(char::is_control);
    ok.then(|| name.to_string())
}

fn github_file(j: &Value, repo: &str, starts: &str) -> Option<File> {
    let fits = |a: &&Value| a["name"].as_str().is_some_and(|n| {
        let low = n.to_lowercase();
        n.starts_with(starts) && low.ends_with(".zip") && !["pdb", "symbols", "macos", "linux", "debug", "source"].iter().any(|w| low.contains(w))
    });
    let a = j["assets"].as_array()?.iter().find(fits)?;
    let url = a["browser_download_url"].as_str().filter(|u| u.to_lowercase().starts_with(&format!("https://github.com/{repo}/releases/download/").to_lowercase()))?;
    Some(File {
        url: url.into(),
        name: safe_name(a["name"].as_str()?)?,
        site: "GitHub",
        page: format!("github:{repo}"),
        version: j["tag_name"].as_str()?.trim_start_matches('v').chars().take(30).collect(),
        sha256: a["digest"].as_str().and_then(|d| d.strip_prefix("sha256:")).map(str::to_lowercase),
        needs: vec![],
    })
}

fn modhub_file(html: &str, id: u64) -> Option<File> {
    let inside = format!("/modHub/storage/{id:08}/");
    let url = html.split('"').find(|u| u.starts_with("https://") && u.ends_with(".zip") && u.contains(&inside) && host_of(u).is_some_and(|h| h.ends_with(".giants-software.com")))?;
    Some(File { url: url.into(), name: safe_name(url.rsplit('/').next()?)?, site: "Farming Simulator ModHub", page: String::new(), version: String::new(), sha256: None, needs: vec![] })
}

fn banana_file(j: &Value, id: u64) -> Option<File> {
    let good = |f: &&Value| {
        let name = f["_sFile"].as_str().unwrap_or("").to_lowercase();
        f["_bIsArchived"] != true && f["_sAvResult"] == "clean" && [".zip", ".7z", ".rar"].iter().any(|e| name.ends_with(e))
    };
    let f = j["_aFiles"].as_array()?.iter().filter(good).max_by_key(|f| f["_tsDateAdded"].as_u64())?;
    let url = f["_sDownloadUrl"].as_str().filter(|u| u.starts_with("https://gamebanana.com/dl/"))?;
    Some(File { url: url.into(), name: safe_name(f["_sFile"].as_str()?)?, site: "GameBanana", page: format!("gamebanana:{id}"), version: f["_idRow"].to_string(), sha256: None, needs: vec![] })
}

fn thunder_file(j: &Value, space: &str, name: &str) -> Option<File> {
    let l = &j["latest"];
    let version = l["version_number"].as_str()?;
    let url = l["download_url"].as_str().filter(|u| u.starts_with(&format!("https://thunderstore.io/package/download/{space}/{name}/")))?;
    let need = |d: &Value| d.as_str().and_then(|d| d.split('-').nth(1)).map(|n| n.replace('_', " "));
    Some(File {
        url: url.into(),
        name: safe_name(&format!("{space}-{name}-{version}.zip"))?,
        site: "Thunderstore",
        page: format!("thunderstore:{space}/{name}"),
        version: version.into(),
        sha256: None,
        needs: l["dependencies"].as_array()?.iter().filter_map(need).collect(),
    })
}

/// Files may only come from the site itself or where it is known to keep them.
pub fn may_come_from(site: &str, url: &str) -> bool {
    match site {
        "GitHub" => host_of(url).is_some_and(|h| ["github.com", "objects.githubusercontent.com", "release-assets.githubusercontent.com"].contains(&h.as_str())),
        _ => site_for(url).is_some_and(|s| s.name == site),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn lists_are_read() {
        let html = r#"x"total\":766,y<a href="https://steamcommunity.com/sharedfiles/filedetails/?id=35" class="a"><img src="https://images.steamusercontent.com/ugc/1/?a=1&amp;b=2" alt="Calm &amp; Clear" loading="lazy"/></a> <a href="https://steamcommunity.com/sharedfiles/filedetails/?id=35">Calm</a>"#;
        let p = workshop_page(html, 0);
        assert_eq!((p.total, p.more, p.mods.len(), p.mods[0].name.as_str()), (766, true, 1, "Calm & Clear"));
        assert_eq!(p.mods[0].image.as_deref(), Some("https://images.steamusercontent.com/ugc/1/?a=1&b=2"));
        assert!(!workshop_page(html, 25).more && workshop_page("", 0).mods.is_empty());

        let html = r#"<div class="mod-item"><a href="mod.php?mod_id=301283&title=fs2025"><img src="https://cdn40.giants-software.com/modHub/storage/00301283/iconBig.jpg"></a><h4> Subsidy</h4><p><span>By: Realismus</span></p><div class="mod-item__rating-num">4.5&nbsp;(10K+)
</div> <a href="mods.php?page=297">"#;
        let p = modhub_page(html, "fs2025", 0);
        assert_eq!((p.mods[0].name.as_str(), p.mods[0].author.as_str(), p.more), ("Subsidy", "Realismus", true));
        assert!(p.mods[0].summary.contains("4.5 (10K+)") && p.mods[0].image.is_some());

        let html = r#"<div class="file-list-obj"> <a href="/scripts/menyoo-pc-sp" title="Menyoo PC" class="preview"><img title="Menyoo PC" src="https://img.gta5-mods.com/a.jpg" /><li>Trainer</li><li>Asi</li><span title="16,501,480 Downloads"></a><span class="bottom-by">By</span> <a href="/users/M" title="MAFINS">"#;
        let m = &gta_page(html).mods[0];
        assert_eq!((m.name.as_str(), m.author.as_str(), m.summary.as_str(), m.downloads, m.url.as_str()), ("Menyoo PC", "MAFINS", "Trainer, Asi", 16_501_480, "https://www.gta5-mods.com/scripts/menyoo-pc-sp"));
        assert!(gta_page(r#"<div class="file-list-obj"><a href="//evil.io/x" title="x">"#).mods.is_empty());
    }

    #[test]
    fn only_the_right_file_is_picked() {
        let asset = |n: &str| json!({ "name": n, "browser_download_url": format!("https://github.com/a/b/releases/download/v1/{n}"), "digest": "sha256:AB" });
        let j = json!({ "tag_name": "v1.13.1", "assets": [asset("TweakXL-1.13.1-pdb.zip"), asset("TweakXL-1.13.1.zip")] });
        let f = github_file(&j, "a/b", "TweakXL-").unwrap();
        assert_eq!((f.name.as_str(), f.version.as_str(), f.sha256.as_deref()), ("TweakXL-1.13.1.zip", "1.13.1", Some("ab")));
        assert!(github_file(&j, "other/repo", "TweakXL-").is_none());

        let html = r#"<a href="https://cdn26.giants-software.com/modHub/storage/00000009/other.zip"><a href="https://evil.io/modHub/storage/00316538/x.zip"><a href="https://cdn26.giants-software.com/modHub/storage/00316538/FS25_claas.zip">"#;
        assert_eq!(modhub_file(html, 316538).unwrap().name, "FS25_claas.zip");

        let file = |n: &str, av: &str, when: u64| json!({ "_idRow": when, "_sFile": n, "_sAvResult": av, "_tsDateAdded": when, "_sDownloadUrl": "https://gamebanana.com/dl/1" });
        let j = json!({ "_aFiles": [file("old.zip", "clean", 1), file("new.zip", "clean", 5), file("bad.zip", "infected", 9), file("setup.exe", "clean", 8)] });
        assert_eq!(banana_file(&j, 3).unwrap().name, "new.zip");

        let j = json!({ "latest": { "version_number": "1.2.3", "download_url": "https://thunderstore.io/package/download/me/My_Mod/1.2.3/", "dependencies": ["denikson-BepInExPack_Valheim-5.4.2"] } });
        let f = thunder_file(&j, "me", "My_Mod").unwrap();
        assert_eq!((f.name.as_str(), f.needs), ("me-My_Mod-1.2.3.zip", vec!["BepInExPack Valheim".to_string()]));
        for bad in ["", "../x.zip", "a:b", ".hidden", "a\u{7}"] {
            assert_eq!(safe_name(bad), None);
        }
    }

    #[test]
    fn files_come_from_where_they_should() {
        for (site, url) in [("GitHub", "https://release-assets.githubusercontent.com/x"), ("Farming Simulator ModHub", "https://cdn26.giants-software.com/a.zip"), ("GameBanana", "https://files.gamebanana.com/a.zip")] {
            assert!(may_come_from(site, url), "{url}");
        }
        for (site, url) in [("GitHub", "https://raw.githubusercontent.com/x"), ("GameBanana", "https://www.nexusmods.com/x"), ("GitHub", "http://github.com/x")] {
            assert!(!may_come_from(site, url), "{url}");
        }
    }

    #[test]
    fn games_get_their_own_picks() {
        assert_eq!(picks("cyberpunk2077", "").len(), 8);
        assert_eq!(picks("cyberpunk2077", "tweak").len(), 2);
        assert_eq!((picks("grandtheftautovenhanced", "").len(), picks("grandtheftautov", "").len()), (1, 2));
        assert!(picks("stalker2heartofchornobyl", "").is_empty());
        assert!(knows("https://github.com/WopsS/RED4ext/releases") && !knows("https://github.com/WopsS/RED4extra") && !knows("https://github.com/evil/x"));
        let old = InstalledMod { name: "redscript".into(), page: "github:jac3km4/redscript".into(), ..Default::default() };
        assert!(matches!(again(&old).unwrap().grab, Some(Grab::GitHub { repo: "jac3km4/redscript", .. })));
        assert!(again(&InstalledMod { page: "github:evil/x".into(), ..Default::default() }).is_none());
    }

    #[test]
    #[ignore]
    fn live_lists_and_files() {
        let net = crate::catalog::agent();
        let g = |name: &str, id: &str| Game { name: name.into(), store: "Steam".into(), steam_id: Some(id.into()), ..Default::default() };
        for (game, words) in [(g("S.T.A.L.K.E.R. 2: Heart of Chornobyl", "1643320"), ""), (g("S.T.A.L.K.E.R. 2: Heart of Chornobyl", "1643320"), "weather"), (g("American Truck Simulator", "270880"), ""), (g("Farming Simulator 25", "2300320"), ""), (g("Farming Simulator 25", "2300320"), "claas"), (g("Grand Theft Auto V Enhanced", "3240220"), ""), (g("Cyberpunk 2077", "1091500"), ""), (g("Valheim", "892970"), "map")] {
            let p = search(&net, &game, words, Sort::Downloads, 0).unwrap();
            println!("{} '{words}': {} of {} from {}, more {}, pictures {} | {}", game.name, p.mods.len(), p.total, p.from, p.more, p.mods.iter().filter(|m| m.image.is_some()).count(), p.mods.iter().take(4).map(|m| m.name.clone()).collect::<Vec<_>>().join(", "));
            assert!(!p.mods.is_empty());
            let next = search(&net, &game, words, Sort::Downloads, 1).unwrap();
            assert!(!p.more || next.mods.iter().any(|m| !p.mods.iter().any(|o| o.url == m.url)), "the next page is different");
            if let Some(grab) = p.mods.iter().find_map(|m| m.grab.clone().filter(|g| !matches!(g, Grab::Workshop(_)))) {
                println!("   {:?}", file_for(&net, &grab).unwrap());
            }
        }
        let mut bad = 0;
        for p in &PICKS {
            if let Err(e) = file_for(&net, &Grab::GitHub { repo: p.repo, starts: p.starts }) { println!(" from {} {e}", p.repo); bad += 1; }
        }
        assert_eq!(bad, 0);
    }
}
