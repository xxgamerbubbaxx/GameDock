//! Games that are officially free: giveaways on Epic and Steam, and Steam's free-to-play games.
//!
//! Only the stores' own lists are used. People get each game from its store, with their own account.

use crate::catalog::{host_of, offline};
use crate::core::*;
use serde_json::Value;

#[derive(Clone, Debug, PartialEq)]
pub enum Get {
    /// Steam's own install window.
    SteamInstall(String),
    /// A giveaway has to be added to the account on its store page first.
    SteamPage(String),
    Page(String),
    /// Not out yet.
    Wait,
}

#[derive(Clone, Debug)]
pub struct Free {
    pub title: String,
    pub store: &'static str,
    pub app: Option<String>,
    pub picture: Option<String>,
    /// When it ends, or when it starts if it isn't out yet. 0 when it is always free.
    pub when: u64,
    pub get: Get,
}

#[derive(Clone, Debug, Default)]
pub struct List {
    pub now: Vec<Free>,
    pub soon: Vec<Free>,
    pub always: Vec<Free>,
    /// Stores that didn't answer.
    pub missing: Vec<String>,
}

pub fn load(net: &ureq::Agent) -> List {
    let get = |url: &str, store: &str| -> Result<Value, String> {
        let text = net.get(url).call().and_then(|mut r| r.body_mut().read_to_string()).map_err(|e| offline(store, &e))?;
        serde_json::from_str(&text).map_err(|_| format!("{store} sent an answer I couldn't read."))
    };
    let mut out = List::default();
    match get("https://store-site-backend-static.ak.epicgames.com/freeGamesPromotions?locale=en-US&country=US&allowCountries=US", "Epic Games") {
        Ok(j) => (out.now, out.soon) = epic(&j, now()),
        Err(e) => out.missing.push(e),
    }
    let search = "https://store.steampowered.com/search/results/?query&maxprice=free&category1=998&json=1&cc=US&l=english";
    match (get(&format!("{search}&specials=1"), "Steam"), get(&format!("{search}&filter=topsellers"), "Steam")) {
        (Ok(gifts), Ok(always)) => {
            out.now.extend(steam(&gifts).into_iter().map(|(app, title)| Free { get: Get::SteamPage(app.clone()), ..steam_game(app, title) }));
            out.always = steam(&always).into_iter().filter(|(app, _)| !out.now.iter().any(|n| n.app.as_ref() == Some(app))).take(30).map(|(app, title)| steam_game(app, title)).collect();
        }
        (Err(e), _) | (_, Err(e)) => out.missing.push(e),
    }
    out
}

fn steam_game(app: String, title: String) -> Free {
    Free { title, store: "Steam", picture: None, when: 0, get: Get::SteamInstall(app.clone()), app: Some(app) }
}

/// (number, name) of each game in a page of Steam's search.
fn steam(j: &Value) -> Vec<(String, String)> {
    let one = |i: &Value| {
        // The number only appears inside the picture's address.
        let app: String = i["logo"].as_str()?.split("/apps/").nth(1)?.chars().take_while(char::is_ascii_digit).collect();
        (!app.is_empty()).then_some((app, clean_name(i["name"].as_str()?)))
    };
    j["items"].as_array().into_iter().flatten().filter_map(one).collect()
}

/// Epic lists everything that is, was or will be on offer. Returns what is free now and what is next.
fn epic(j: &Value, now: u64) -> (Vec<Free>, Vec<Free>) {
    let (mut free, mut soon) = (vec![], vec![]);
    for e in j["data"]["Catalog"]["searchStore"]["elements"].as_array().into_iter().flatten() {
        let Some(title) = e["title"].as_str().map(clean_name) else { continue };
        // "Percentage" is what is left to pay, so 0 means free.
        let offers = |kind: &str| -> Vec<(u64, u64)> {
            let all = e["promotions"][kind].as_array().into_iter().flatten().flat_map(|p| p["promotionalOffers"].as_array().into_iter().flatten());
            all.filter(|o| o["discountSetting"]["discountPercentage"] == 0)
                .filter_map(|o| Some((iso(o["startDate"].as_str()?)?, iso(o["endDate"].as_str()?)?)))
                .collect()
        };
        let picture = ["OfferImageWide", "DieselStoreFrontWide", "Thumbnail", "OfferImageTall"].iter().find_map(|t| {
            let url = e["keyImages"].as_array()?.iter().find(|k| k["type"] == *t)?["url"].as_str()?;
            host_of(url).is_some_and(|h| h.ends_with(".epicgames.com")).then(|| format!("{url}?w=640&h=360&resize=1"))
        });
        let slug = [&e["offerMappings"][0]["pageSlug"], &e["catalogNs"]["mappings"][0]["pageSlug"], &e["productSlug"]]
            .into_iter()
            .filter_map(|s| s.as_str())
            .map(|s| s.trim_end_matches("/home"))
            .find(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'));
        let page = slug.map_or("https://store.epicgames.com/en-US/free-games".to_string(), |s| format!("https://store.epicgames.com/en-US/p/{s}"));
        let make = |when, get| Free { title: title.clone(), store: "Epic Games", app: None, picture: picture.clone(), when, get };
        if let Some((_, end)) = offers("promotionalOffers").into_iter().find(|(start, end)| *start <= now && now < *end) {
            free.push(make(end, Get::Page(page)));
        } else if let Some((start, _)) = offers("upcomingPromotionalOffers").into_iter().filter(|(start, _)| *start > now).min() {
            soon.push(make(start, Get::Wait));
        }
    }
    soon.sort_by_key(|f| f.when);
    (free, soon)
}

/// "2026-12-24T16:00:00.000Z" as Unix seconds.
pub fn iso(text: &str) -> Option<u64> {
    let n = |a: usize, b: usize| text.get(a..b)?.parse::<i64>().ok();
    let (year, month, day) = (n(0, 4)?, n(5, 7)?, n(8, 10)?);
    // Days since 1970, counting years from March so the leap day comes last.
    let (y, m) = if month > 2 { (year, month - 3) } else { (year - 1, month + 9) };
    let days = y * 365 + y / 4 - y / 100 + y / 400 + (m * 153 + 2) / 5 + day - 1 - 719_468;
    u64::try_from(days * 86_400 + n(11, 13)? * 3600 + n(14, 16)? * 60 + n(17, 19)?).ok()
}

/// "5 hours", "3 days".
pub fn time_left(when: u64, now: u64) -> String {
    let left = when.saturating_sub(now);
    match left {
        0..3600 => "less than an hour".into(),
        3600..172_800 => plural((left / 3600) as usize, "hour"),
        _ => plural((left / 86_400) as usize, "day"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn epic_offers_are_understood() {
        assert_eq!(iso("2026-12-24T16:00:00.000Z"), Some(1_798_128_000));
        assert_eq!(iso("soon"), None);
        assert_eq!(iso("éééééééééééé"), None);
        let offer = |percent: u32, from: &str, to: &str| json!([{ "promotionalOffers": [{ "startDate": from, "endDate": to, "discountSetting": { "discountPercentage": percent } }] }]);
        let (a, b, c) = ("2026-12-20T16:00:00.000Z", "2026-12-24T16:00:00.000Z", "2026-12-28T16:00:00.000Z");
        let game = |title: &str, slug: &str, current: Value, next: Value| json!({ "title": title, "productSlug": slug, "keyImages": [{ "type": "OfferImageWide", "url": "https://cdn1.epicgames.com/a" }], "promotions": { "promotionalOffers": current, "upcomingPromotionalOffers": next } });
        let j = json!({ "data": { "Catalog": { "searchStore": { "elements": [
            game("Free", "free-game", offer(0, a, b), json!([])), game("Half price", "x", offer(50, a, b), json!([])), game("Over", "x", offer(0, a, a), json!([])),
            game("Next", "[]", json!([]), offer(0, b, c)), game("Odd", "../evil", offer(0, a, b), json!([])), { "title": "None", "promotions": null },
        ] } } } });
        let (free, soon) = epic(&j, iso("2026-12-23T18:00:00.000Z").unwrap());
        assert_eq!(free.iter().map(|f| f.title.as_str()).collect::<Vec<_>>(), ["Free", "Odd"]);
        assert_eq!(free[0].get, Get::Page("https://store.epicgames.com/en-US/p/free-game".into()));
        assert_eq!(free[1].get, Get::Page("https://store.epicgames.com/en-US/free-games".into()));
        assert_eq!((soon.len(), soon[0].title.as_str(), &soon[0].get), (1, "Next", &Get::Wait));
        assert_eq!(time_left(100_000, 0), "27 hours");
        assert_eq!(time_left(3 * 86_400, 0), "3 days");
        assert_eq!(time_left(5, 10), "less than an hour");
    }

    #[test]
    fn steam_games_are_read() {
        let j = json!({ "items": [{ "name": "War Thunder", "logo": "https://x/steam/apps/236390/ab/capsule.jpg" }, { "name": "Bundle", "logo": "https://x/steam/subs/1/c.jpg" }] });
        assert_eq!(steam(&j), [("236390".to_string(), "War Thunder".to_string())]);
    }

    #[test]
    #[ignore]
    fn live_free_games_arrive() {
        let l = load(&crate::catalog::agent());
        println!("now {:?}\nsoon {:?}", l.now.iter().map(|f| (&f.title, f.store, time_left(f.when, now()), &f.get)).collect::<Vec<_>>(), l.soon.iter().map(|f| (&f.title, time_left(f.when, now()))).collect::<Vec<_>>());
        println!("always {} {:?}", l.always.len(), l.always.iter().take(5).map(|f| &f.title).collect::<Vec<_>>());
        assert!(l.missing.is_empty() && l.always.len() > 10);
    }
}
