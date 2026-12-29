//! Steam achievements, read from the files Steam keeps on this PC. Nothing is asked online, so it
//! works without signing in anywhere and with a private profile.

use std::collections::HashMap;
use std::path::Path;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Trophy {
    pub id: String,
    pub name: String,
    pub about: String,
    /// The picture's file name on Steam's server.
    pub icon: String,
    /// Steam keeps what it's for a secret until it is unlocked.
    pub secret: bool,
    pub done: bool,
    /// When it was unlocked, if Steam wrote that down.
    pub at: u64,
    /// How far, and how far to go.
    pub part: Option<(f32, f32)>,
    /// How many percent of players have it. Only known for some.
    pub rare: Option<f32>,
}

impl Trophy {
    /// 0 to 1.
    pub fn share(&self) -> f32 {
        self.part.map_or(0.0, |(now, all)| (now / all).clamp(0.0, 1.0))
    }
}

/// Steam's binary format: named values in named groups.
#[derive(Clone, Debug)]
enum Node {
    Group(Vec<(String, Node)>),
    Text(String),
    Int(i32),
    Float(f32),
    Long,
}

impl Node {
    fn read(bytes: &[u8]) -> Option<Node> {
        let mut at = 0;
        Node::group(bytes, &mut at, 0)
    }
    fn group(b: &[u8], at: &mut usize, depth: usize) -> Option<Node> {
        if depth > 32 {
            return None;
        }
        let mut list = Vec::new();
        while let Some(kind) = b.get(*at).copied() {
            *at += 1;
            if kind == 8 {
                break;
            }
            let name = text(b, at)?;
            let four = |at: &mut usize| -> Option<[u8; 4]> {
                let v = b.get(*at..*at + 4)?.try_into().ok()?;
                *at += 4;
                Some(v)
            };
            let node = match kind {
                0 => Node::group(b, at, depth + 1)?,
                1 => Node::Text(text(b, at)?),
                2 | 4 | 6 => Node::Int(i32::from_le_bytes(four(at)?)),
                3 => Node::Float(f32::from_le_bytes(four(at)?)),
                7 | 10 => {
                    b.get(*at..*at + 8)?;
                    *at += 8;
                    Node::Long
                }
                _ => return None,
            };
            list.push((name, node));
        }
        Some(Node::Group(list))
    }
    fn all(&self) -> &[(String, Node)] {
        if let Node::Group(l) = self { l } else { &[] }
    }
    fn at(&self, path: &[&str]) -> Option<&Node> {
        path.iter().try_fold(self, |n, key| n.all().iter().find(|(k, _)| k.eq_ignore_ascii_case(key)).map(|(_, v)| v))
    }
    fn words(&self) -> String {
        match self {
            Node::Text(t) => t.trim().to_string(),
            Node::Int(i) => i.to_string(),
            // One text per language.
            Node::Group(l) => self.at(&["english"]).or(l.first().map(|(_, n)| n)).filter(|n| matches!(n, Node::Text(_))).map_or(String::new(), Node::words),
            _ => String::new(),
        }
    }
    fn number(&self) -> Option<f32> {
        match self {
            Node::Int(i) => Some(*i as f32),
            Node::Float(f) => Some(*f),
            Node::Text(t) => t.trim().parse().ok(),
            _ => None,
        }
    }
}

fn text(b: &[u8], at: &mut usize) -> Option<String> {
    let end = *at + b.get(*at..)?.iter().position(|c| *c == 0)?;
    let s = String::from_utf8_lossy(&b[*at..end]).into_owned();
    *at = end + 1;
    Some(s)
}

/// A game's achievements. None when Steam has no list of them on this PC.
pub fn load(steam: &Path, app: &str) -> Option<Vec<Trophy>> {
    let stats = steam.join(r"appcache\stats");
    let schema = std::fs::read(stats.join(format!("UserGameStatsSchema_{app}.bin"))).ok()?;
    // More people can use Steam on one PC. The newest file belongs to who played last.
    let mine = std::fs::read_dir(&stats).ok()?.flatten().filter(|e| {
        let name = e.file_name().to_string_lossy().into_owned();
        name.strip_prefix("UserGameStats_").and_then(|n| n.strip_suffix(&format!("_{app}.bin"))).is_some_and(|who| !who.is_empty() && who.bytes().all(|b| b.is_ascii_digit()))
    });
    let mine = mine.filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e))).max_by_key(|(when, _)| *when).map(|(_, e)| e);
    let progress = mine.as_ref().and_then(|e| std::fs::read(e.path()).ok());
    let who = mine.and_then(|e| e.file_name().to_string_lossy().split('_').nth(1).map(str::to_string));
    let mut list = list(&schema, progress.as_deref())?;
    let rare = who.map(|w| rarity(&steam.join("userdata").join(w).join(r"config\librarycache").join(format!("{app}.json")))).unwrap_or_default();
    for t in &mut list {
        t.rare = rare.get(&t.id).copied();
    }
    Some(list)
}

fn list(schema: &[u8], progress: Option<&[u8]>) -> Option<Vec<Trophy>> {
    let schema = Node::read(schema)?;
    let stats = schema.all().first()?.1.at(&["stats"])?.clone();
    let mine = progress.and_then(Node::read);
    let cache = mine.as_ref().and_then(|m| m.at(&["cache"]));
    let data = |stat: &str| cache.and_then(|c| c.at(&[stat, "data"]));
    // A stat's value by its name, for the ones that count towards something.
    let value = |name: &str| -> Option<f32> {
        let (key, node) = stats.all().iter().find(|(_, s)| s.at(&["name"]).is_some_and(|n| n.words() == name))?;
        let float = node.at(&["type"]).is_some_and(|t| matches!(t.words().to_ascii_uppercase().as_str(), "FLOAT" | "AVGRATE" | "2" | "3"));
        match data(key) {
            Some(Node::Int(i)) if float => Some(f32::from_bits(*i as u32)).filter(|f| f.is_finite()),
            Some(n) => n.number(),
            None => node.at(&["default"]).and_then(Node::number).or(Some(0.0)),
        }
    };
    let mut out = Vec::new();
    for (key, stat) in stats.all() {
        let Some(bits) = stat.at(&["bits"]) else { continue };
        let set = match data(key) {
            Some(Node::Int(i)) => *i as u32,
            _ => 0,
        };
        for (bit, a) in bits.all() {
            let Some(n) = bit.parse::<u32>().ok().filter(|n| *n < 32) else { continue };
            let show = |k: &str| a.at(&["display", k]).map(Node::words).unwrap_or_default();
            let done = set >> n & 1 == 1;
            let at = cache.and_then(|c| c.at(&[key, "AchievementTimes", bit]));
            let goal = || {
                let p = a.at(&["progress"])?;
                let most = p.at(&["max_val"])?.number().filter(|m| *m > 1.0)?;
                let stat = p.at(&["value", "operand1"])?.words();
                Some((value(&stat)?.clamp(0.0, most), most))
            };
            let id = a.at(&["name"]).map(Node::words).unwrap_or_default();
            let name = Some(show("name")).filter(|n| !n.is_empty()).unwrap_or(id.clone());
            out.push(Trophy {
                name,
                about: show("desc"),
                icon: show("icon"),
                secret: matches!(show("hidden").as_str(), "1" | "true"),
                done,
                at: if let Some(Node::Int(t)) = at { *t as u32 as u64 } else { 0 },
                part: if done { None } else { goal() },
                rare: None,
                id,
            });
        }
    }
    Some(out)
}

/// Steam's library page remembers how rare some of them are.
fn rarity(file: &Path) -> HashMap<String, f32> {
    let read = || serde_json::from_slice::<serde_json::Value>(&std::fs::read(file).ok()?).ok();
    let Some(page) = read() else { return HashMap::new() };
    let parts = page.as_array().into_iter().flatten().filter(|p| p[0] == "achievements");
    let lists = parts.flat_map(|p| ["vecHighlight", "vecUnachieved", "vecAchievedHidden"].map(|l| p[1]["data"][l].as_array().cloned().unwrap_or_default()));
    lists.flatten().filter_map(|a| Some((a["strID"].as_str()?.to_string(), a["flAchieved"].as_f64().filter(|f| *f > 0.0)? as f32))).collect()
}

/// The address of an achievement's picture, if its name looks like one.
pub fn picture(app: &str, icon: &str) -> Option<String> {
    let name = icon.strip_suffix(".jpg").unwrap_or(icon);
    let good = name.len() == 40 && name.bytes().all(|b| b.is_ascii_hexdigit()) && app.bytes().all(|b| b.is_ascii_digit());
    good.then(|| format!("https://cdn.cloudflare.steamstatic.com/steamcommunity/public/images/apps/{app}/{name}.jpg"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Writes Steam's format, for tests.
    fn group(name: &str, inner: &[Vec<u8>]) -> Vec<u8> {
        [&[0][..], name.as_bytes(), &[0], &inner.concat(), &[8]].concat()
    }
    fn word(name: &str, value: &str) -> Vec<u8> {
        [&[1][..], name.as_bytes(), &[0], value.as_bytes(), &[0]].concat()
    }
    fn int(name: &str, value: i32) -> Vec<u8> {
        [&[2][..], name.as_bytes(), &[0], &value.to_le_bytes()].concat()
    }

    #[test]
    fn achievements_are_read_with_progress() {
        let trophy = |bit: &str, id: &str, more: Vec<u8>| group(bit, &[word("name", id), group("display", &[group("name", &[word("german", "Nein"), word("english", "Yes")]), word("desc", "Do it"), word("hidden", if id == "c" { "1" } else { "0" })]), more]);
        let goal = group("progress", &[int("min_val", 0), int("max_val", 10), group("value", &[word("operation", "statvalue"), word("operand1", "wins")])]);
        let schema = group("77", &[group("stats", &[
            group("1", &[word("type", "INT"), word("name", "wins")]),
            group("2", &[word("type", "ACHIEVEMENTS"), group("bits", &[trophy("0", "a", vec![]), trophy("1", "b", goal), trophy("31", "c", vec![])])]),
        ])]);
        let mine = group("cache", &[int("crc", 5), group("1", &[int("data", 7)]), group("2", &[int("data", 1), group("AchievementTimes", &[int("0", 1700000000)])])]);
        let l = list(&schema, Some(&mine)).unwrap();
        assert_eq!(l.iter().map(|t| (t.name.as_str(), t.done, t.at, t.secret)).collect::<Vec<_>>(), [("Yes", true, 1700000000, false), ("Yes", false, 0, false), ("Yes", false, 0, true)]);
        assert_eq!((l[1].part, l[1].share()), (Some((7.0, 10.0)), 0.7));
        assert!(list(&schema, None).unwrap().iter().all(|t| !t.done), "never played");
    }

    #[test]
    fn broken_files_give_nothing() {
        for bad in [&b""[..], b"\0", b"\x01a", b"\x02a\0\x01", b"\x63a\0", &[0u8; 5000], &[0, b'a', 0].repeat(4000)] {
            assert!(list(bad, Some(bad)).is_none_or(|l| l.is_empty()));
        }
        assert!(load(Path::new(r"C:\no\such"), "10").is_none());
    }

    #[test]
    fn only_real_picture_names_become_addresses() {
        assert!(picture("10", &"a".repeat(40)).unwrap().ends_with("/10/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa.jpg"));
        assert!(picture("10", &format!("{}.jpg", "b".repeat(40))).is_some());
        assert_eq!(picture("10", "../../x"), None);
    }

    #[test]
    #[ignore = "reads this PC's own Steam"]
    fn show_my_achievements() {
        let steam = crate::scanner::steam_root().unwrap();
        for f in std::fs::read_dir(steam.join(r"appcache\stats")).unwrap().flatten() {
            let name = f.file_name().to_string_lossy().into_owned();
            let Some(app) = name.strip_prefix("UserGameStatsSchema_").and_then(|n| n.strip_suffix(".bin")) else { continue };
            let l = load(&steam, app).unwrap();
            let near = l.iter().filter(|t| !t.done && t.share() > 0.0).map(|t| format!("{} {:?}", t.name, t.part)).collect::<Vec<_>>();
            println!("{app}: {} of {}, {} with a picture, {} with rarity, close: {near:?}", l.iter().filter(|t| t.done).count(), l.len(), l.iter().filter(|t| picture(app, &t.icon).is_some()).count(), l.iter().filter(|t| t.rare.is_some()).count());
        }
    }
}
