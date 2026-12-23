//! Official updates from Steam, and leaks and rumors from the public feeds of gaming news sites.
//!
//! Leaks are only ever headlines that link to the article. The feeds are the same for every game,
//! so they are fetched once and searched on this PC. The sites never learn which games you own.

use crate::catalog::{offline, page_name};
use crate::core::*;
use serde_json::Value;
use std::sync::Mutex;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Item {
    pub title: String,
    pub summary: String,
    pub url: String,
    pub site: String,
    pub when: u64,
}

#[derive(Clone, Debug)]
pub struct News {
    pub updates: Result<Vec<Item>, String>,
    pub leaks: Result<Vec<Item>, String>,
}

const FEEDS: [&str; 7] = [
    "https://insider-gaming.com/feed/",
    "https://www.videogameschronicle.com/feed/",
    "https://www.eurogamer.net/feed",
    "https://www.pcgamer.com/rss/",
    "https://www.gamespot.com/feeds/news/",
    "https://www.dexerto.com/feed/",
    "https://www.gematsu.com/feed",
];
const KEEP: u64 = 30 * 60;

/// The feeds as last fetched, with the time.
pub type Feeds = Mutex<(u64, Vec<Item>)>;

pub fn load(net: &ureq::Agent, feeds: &Feeds, g: &Game) -> News {
    News { updates: updates(net, g), leaks: all(net, feeds).map(|l| leaks(&l, &g.name)) }
}

// ---------------------------------------------------------------- official updates

fn updates(net: &ureq::Agent, g: &Game) -> Result<Vec<Item>, String> {
    let get = |url: String| -> Result<Value, String> {
        let text = net.get(url).call().and_then(|mut r| r.body_mut().read_to_string()).map_err(|e| offline("Steam", &e))?;
        serde_json::from_str(&text).map_err(|_| "Steam sent an answer I couldn't read.".to_string())
    };
    let id = match &g.steam_id {
        Some(id) => id.clone(),
        // Games from other stores are often on Steam too, under exactly the same name.
        None => {
            let term: String = g.name.bytes().map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else { format!("%{b:02X}") }).collect();
            let found = get(format!("https://store.steampowered.com/api/storesearch/?term={term}&l=english&cc=US"))?;
            let same = found["items"].as_array().into_iter().flatten().find(|i| normalize(i["name"].as_str().unwrap_or("")) == normalize(&g.name));
            match same.and_then(|i| i["id"].as_u64()) {
                Some(id) => id.to_string(),
                None => return Ok(vec![]),
            }
        }
    };
    let j = get(format!("https://api.steampowered.com/ISteamNews/GetNewsForApp/v2/?appid={id}&count=15&maxlength=400&feeds=steam_community_announcements"))?;
    let items = j["appnews"]["newsitems"].as_array().into_iter().flatten().filter_map(|n| {
        let gid = n["gid"].as_str().filter(|g| g.bytes().all(|b| b.is_ascii_digit()))?;
        Some(Item {
            title: plain(n["title"].as_str()?),
            summary: plain(n["contents"].as_str().unwrap_or("")),
            url: format!("https://store.steampowered.com/news/app/{id}/view/{gid}"),
            site: "Steam".into(),
            when: n["date"].as_u64().unwrap_or(0),
        })
    });
    Ok(items.collect())
}

// ---------------------------------------------------------------- leaks and rumors

fn all(net: &ureq::Agent, feeds: &Feeds) -> Result<Vec<Item>, String> {
    let mut kept = feeds.lock().unwrap_or_else(|e| e.into_inner());
    if now() < kept.0 + KEEP && !kept.1.is_empty() {
        return Ok(kept.1.clone());
    }
    let answers: Vec<Option<Vec<Item>>> = std::thread::scope(|s| {
        let jobs: Vec<_> = FEEDS.iter().map(|url| s.spawn(move || net.get(*url).call().ok()?.body_mut().read_to_string().ok().map(|t| rss(&t)))).collect();
        jobs.into_iter().map(|j| j.join().ok().flatten()).collect()
    });
    if answers.iter().all(Option::is_none) {
        return Err("Couldn't reach the news sites. Check your internet connection and try again.".into());
    }
    *kept = (now(), answers.into_iter().flatten().flatten().collect());
    Ok(kept.1.clone())
}

fn leaks(items: &[Item], game: &str) -> Vec<Item> {
    let names = names(game);
    let mut out: Vec<Item> = items.iter().filter(|i| names.iter().any(|n| mentions(&i.title, n)) && is_leak(i)).cloned().collect();
    out.sort_by_key(|i| std::cmp::Reverse(i.when));
    out.dedup_by(|a, b| a.url == b.url);
    out.truncate(12);
    out
}

fn is_leak(i: &Item) -> bool {
    let start: String = i.summary.chars().take(300).collect();
    let words = |t: &str| t.to_lowercase().split(|c: char| !c.is_alphanumeric()).map(str::to_string).collect::<Vec<_>>();
    let sure = ["leak", "leaks", "leaked", "leaker", "rumor", "rumors", "rumour", "rumours", "rumored", "rumoured", "datamine", "datamined", "dataminer", "dataminers"];
    let maybe = ["reportedly", "insider", "insiders", "unannounced"];
    let title = words(&i.title);
    title.iter().any(|w| sure.contains(&w.as_str()) || maybe.contains(&w.as_str())) || words(&start).iter().any(|w| sure.contains(&w.as_str()))
}

/// The game's own name, plus the name of its series: a leak about the next one is interesting too.
fn names(game: &str) -> Vec<String> {
    let mut name = clean_name(game);
    for tail in [" Enhanced", " Definitive Edition", " Remastered", " Edition"] {
        name = name.strip_suffix(tail).unwrap_or(&name).to_string();
    }
    let mut out = vec![name.clone()];
    if let Some((series, sub)) = name.split_once(':') {
        out.extend([series.trim().to_string(), sub.trim().to_string()]);
    }
    let numbered = |w: &str| w.bytes().all(|b| b.is_ascii_digit()) || (w.len() <= 4 && w.bytes().all(|b| b"IVX".contains(&b)));
    for n in out.clone() {
        if let Some((series, _)) = n.rsplit_once(' ').filter(|(_, last)| numbered(last)) {
            out.push(series.to_string());
        }
    }
    if name.starts_with("Grand Theft Auto") {
        out.push("GTA".into());
    }
    // "Granny" or "Modern" alone would match far too much.
    let full = name.clone();
    out.retain(|n| n.contains(' ') || *n == full || n.len() >= 9 || n == "GTA");
    out.dedup();
    out
}

/// Whether the headline holds this name as whole words. One-word names must match capitals too.
fn mentions(title: &str, name: &str) -> bool {
    let words = |t: &str| t.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_string).collect::<Vec<_>>();
    let (t, n) = (words(title), words(name));
    let exact = n.len() == 1;
    !n.is_empty() && t.windows(n.len()).any(|w| w.iter().zip(&n).all(|(a, b)| if exact { a == b } else { a.to_lowercase() == b.to_lowercase() }))
}

// ---------------------------------------------------------------- reading feeds

fn rss(text: &str) -> Vec<Item> {
    let mut out = Vec::new();
    for part in text.split("<item").skip(1) {
        let part = part.split("</item>").next().unwrap_or("");
        let field = |name: &str| -> &str {
            let Some(a) = part.find(&format!("<{name}>")).map(|a| a + name.len() + 2) else { return "" };
            let end = part[a..].find(&format!("</{name}>")).map_or(a, |b| a + b);
            let inner = part[a..end].trim();
            inner.strip_prefix("<![CDATA[").and_then(|s| s.strip_suffix("]]>")).unwrap_or(inner).trim()
        };
        let url = decode(field("link"));
        // Only links that GameDock would open anyway.
        let Some(site) = page_name(&url) else { continue };
        let title = plain(field("title"));
        if !title.is_empty() {
            out.push(Item { title, summary: plain(field("description")).chars().take(400).collect(), site: site.into(), when: date(field("pubDate")), url });
        }
    }
    out
}

/// "Wed, 23 Dec 2026 11:15:00 +0000" as Unix seconds, or 0.
fn date(text: &str) -> u64 {
    let read = || -> Option<i64> {
        let text = text.split_once(',').map_or(text, |p| p.1);
        let mut p = text.split_whitespace();
        let day: i64 = p.next()?.parse().ok()?;
        let month = "janfebmaraprmayjunjulaugsepoctnovdec".find(&p.next()?.get(..3)?.to_lowercase())? as i64 / 3 + 1;
        let year: i64 = p.next()?.parse().ok()?;
        let time: Vec<i64> = p.next()?.split(':').filter_map(|n| n.parse().ok()).collect();
        let zone = p.next().unwrap_or("+0000");
        let ahead = match zone {
            "EST" => -5 * 3600,
            "EDT" => -4 * 3600,
            "PST" => -8 * 3600,
            "PDT" => -7 * 3600,
            _ => zone.parse::<i64>().map_or(0, |z| (z / 100) * 3600 + (z % 100) * 60),
        };
        // Days since 1970, counting years from March so the leap day comes last.
        let (y, m) = if month > 2 { (year, month - 3) } else { (year - 1, month + 9) };
        let days = y * 365 + y / 4 - y / 100 + y / 400 + (m * 153 + 2) / 5 + day - 1 - 719_468;
        Some(days * 86_400 + time.first()? * 3600 + time.get(1)? * 60 + time.get(2).unwrap_or(&0) - ahead)
    };
    read().filter(|t| *t > 0).unwrap_or(0) as u64
}

/// Readable text without web formatting, on one line.
fn plain(text: &str) -> String {
    let (mut out, mut tag) = (String::new(), None);
    // Feeds often wrap already-coded text once more, so tags only show up after decoding.
    for c in decode(text).chars() {
        match (c, tag) {
            ('<', None) => tag = Some('>'),
            ('[', None) => tag = Some(']'),
            (c, Some(end)) if c == end => {
                tag = None;
                out.push(' ');
            }
            (_, Some(_)) => {}
            (c, None) => out.push(if c.is_control() { ' ' } else { c }),
        }
    }
    decode(&out).split_whitespace().collect::<Vec<_>>().join(" ")
}

fn decode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let end = rest.char_indices().take(10).find(|(_, c)| *c == ';').map(|(e, _)| e);
        let known = end.and_then(|e| {
            let c = match &rest[1..e] {
                "amp" => '&',
                "lt" => '<',
                "gt" => '>',
                "quot" => '"',
                "apos" => '\'',
                "nbsp" => ' ',
                "rsquo" => '’',
                "lsquo" => '‘',
                "ndash" | "mdash" => '-',
                "hellip" => '…',
                code => {
                    let code = code.strip_prefix('#')?;
                    let n = match code.strip_prefix(['x', 'X']) {
                        Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                        None => code.parse().ok()?,
                    };
                    char::from_u32(n)?
                }
            };
            Some((c, e + 1))
        });
        match known {
            Some((c, len)) => {
                out.push(c);
                rest = &rest[len..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out + rest
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(title: &str, summary: &str) -> Item {
        Item { title: title.into(), summary: summary.into(), url: title.into(), when: 1, ..Default::default() }
    }

    #[test]
    fn feeds_are_read() {
        let text = r#"<rss><channel><title>X</title><item><title><![CDATA[GTA 6 &#8216;leak&#8217; &amp; more]]></title><link>https://www.eurogamer.net/a?x=1&amp;y=2</link>
            <pubDate>Wed, 23 Dec 2026 11:15:00 +0100</pubDate><description>&lt;p&gt;Some &lt;b&gt;bold&lt;/b&gt; text&lt;/p&gt;</description></item>
            <item><title>Bad</title><link>https://evil.example/a</link></item><item><title>No end"#;
        let l = rss(text);
        assert_eq!(l.len(), 1);
        assert_eq!((l[0].title.as_str(), l[0].summary.as_str()), ("GTA 6 ‘leak’ & more", "Some bold text"));
        assert_eq!((l[0].url.as_str(), l[0].site.as_str(), l[0].when), ("https://www.eurogamer.net/a?x=1&y=2", "Eurogamer", 1_798_020_900));
        assert_eq!(date("Thu, 01 Jan 1970 00:00:10 GMT"), 10);
        assert_eq!(date("Sat, 29 Feb 2020 12:00:00 +0000"), 1_582_977_600);
        for bad in ["", "yesterday", "Wed, 23", "Wed, 23 Foo 2026 1:1:1", "é, é é é é"] {
            assert_eq!(date(bad), 0, "{bad}");
        }
        assert_eq!(decode("a & b &nope; &#x41; &#99999999; &"), "a & b &nope; A &#99999999; &");
    }

    #[test]
    fn leaks_match_the_right_game() {
        let hit = |title: &str, game: &str| !leaks(&[item(title, "")], game).is_empty();
        assert!(hit("GTA 6 map leaked", "Grand Theft Auto V Enhanced"));
        assert!(hit("Next Call of Duty: big rumour", "Call of Duty®: Black Ops 6"));
        assert!(hit("Farming Simulator 28 reportedly in the works", "Farming Simulator 25"));
        assert!(hit("Cyberpunk 2 leak shows city", "Cyberpunk 2077"));
        assert!(!hit("Cyberpunk 2077 patch is out", "Cyberpunk 2077"), "an update isn't a leak");
        assert!(!hit("My granny leaked this", "Granny 3"));
        assert!(!hit("Insider talks about rust on cars, leak found", "Rust"));
        assert!(!hit("Bleak new game", "Bleak"));
        assert!(!leaks(&[item("Cyberpunk 2077 sequel", "A datamine shows more.")], "Cyberpunk 2077").is_empty());
    }

    #[test]
    #[ignore]
    fn live_news_arrives() {
        let net = crate::catalog::agent();
        let feeds = Feeds::default();
        for (name, id) in [("Cyberpunk 2077", Some("1091500")), ("Call of Duty", None), ("Grand Theft Auto V Enhanced", Some("3240220")), ("Granny 3", None)] {
            let n = load(&net, &feeds, &Game { name: name.into(), steam_id: id.map(str::to_string), ..Default::default() });
            println!("== {name}\n  updates: {:?}", n.updates.as_ref().map(|l| l.iter().take(2).map(|i| (&i.title, ago(i.when))).collect::<Vec<_>>()));
            println!("  leaks: {:?}", n.leaks.as_ref().map(|l| l.iter().map(|i| (&i.title, &i.site, ago(i.when))).collect::<Vec<_>>()));
            assert!(n.updates.is_ok() && n.leaks.is_ok());
        }
        let all = feeds.lock().unwrap();
        let sites: std::collections::BTreeSet<&str> = all.1.iter().map(|i| i.site.as_str()).collect();
        println!("{} headlines from {sites:?}, {} are leaks", all.1.len(), all.1.iter().filter(|i| is_leak(i)).count());
        assert!(sites.len() >= 5 && all.1.iter().all(|i| i.when > 0));
    }
}
