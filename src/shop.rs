//! GameDock's own store: games its maker adds, for everyone to download.
//!
//! The list is a small file on GitHub, beside the one for switched-off features. The games
//! themselves are files of one release called "games". Games that cost money are sold on another
//! site, so GameDock never sees a payment.

use crate::installer;
use crate::progress::Progress;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

const LIST: &str = "https://raw.githubusercontent.com/xxgamerbubbaxx/GameDock/switches/shop.json";
const FILES: &str = "https://github.com/xxgamerbubbaxx/GameDock/releases/download/games/";
/// GitHub takes files up to 2 GB.
pub const LIMIT: u64 = 2_000_000_000;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Item {
    pub id: String,
    pub name: String,
    pub by: String,
    pub about: String,
    pub added: u64,
    /// The name of its picture among the store's files. Empty when it has none.
    pub picture: String,
    /// One of three ways to get it. First: a zip among the store's files, and the program in it.
    pub file: String,
    pub size: u64,
    pub sha256: String,
    pub program: String,
    /// Second: a game made in GameDock, as the code people share.
    pub code: String,
    /// Third: sold on another site, with the price as text.
    pub buy: String,
    pub price: String,
}

/// What this PC has from the store.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Got {
    /// Which version it is: the file's fingerprint, or empty for a game made in GameDock.
    pub sha256: String,
    pub program: PathBuf,
}

/// Names that are safe as a file or folder of their own.
fn plain(name: &str) -> bool {
    (1..=80).contains(&name.len()) && !name.starts_with('.') && !name.contains("..") && name.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
}

impl Item {
    /// Whether everything in it can be used. The id becomes a folder, so nothing else gets through.
    pub fn sound(&self) -> bool {
        let id = plain(&self.id) && !self.id.contains('.');
        let file = plain(&self.file) && self.sha256.len() == 64 && self.size <= LIMIT && installer::safe_relative(Path::new(&self.program));
        let ways = [file && !self.file.is_empty(), !self.code.is_empty(), self.buy.starts_with("https://") && !self.price.is_empty()];
        id && !self.name.trim().is_empty() && (self.picture.is_empty() || plain(&self.picture)) && ways.iter().filter(|w| **w).count() == 1
    }
    pub fn picture_url(&self) -> Option<String> {
        (!self.picture.is_empty()).then(|| format!("{}{}", files(), self.picture))
    }
}

#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
struct Shelves {
    games: Vec<Item>,
}

pub fn parse(text: &str) -> Option<Vec<Item>> {
    let all: Shelves = serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()?;
    Some(all.games.into_iter().filter(Item::sound).collect())
}

#[cfg_attr(not(feature = "dev"), allow(dead_code))]
pub fn to_text(games: &[Item]) -> String {
    serde_json::to_string_pretty(&Shelves { games: games.to_vec() }).unwrap_or_default()
}

/// A test copy can be given a store of its own.
fn elsewhere() -> Option<String> {
    #[cfg(any(test, feature = "shots"))]
    if let Ok(url) = std::env::var("GAMEDOCK_SHOP") {
        return Some(url);
    }
    None
}
fn files() -> String {
    elsewhere().unwrap_or_else(|| FILES.into())
}

/// No list at all means the store is still empty.
pub fn fetch(net: &ureq::Agent) -> Result<Vec<Item>, String> {
    let list = elsewhere().map_or(LIST.to_string(), |u| format!("{u}shop.json"));
    match net.get(list).call() {
        Ok(mut r) => {
            let text = r.body_mut().with_config().limit(3_000_000).read_to_string().map_err(|_| "Couldn't load the store. Try again.")?;
            parse(&text).ok_or("The store's list can't be read right now. Try again later.".into())
        }
        Err(ureq::Error::StatusCode(404)) => Ok(vec![]),
        Err(_) => Err("Couldn't reach the store. Check your internet connection.".into()),
    }
}

fn folder(data: &Path) -> PathBuf {
    data.join("games")
}

/// Downloads a game, checks it and puts it in GameDock's own folder. Returns the program to start.
/// A newer version goes over the old one, so saves the game keeps beside itself stay.
pub fn install(data: &Path, item: &Item, progress: &Progress) -> Result<PathBuf, String> {
    if !item.sound() || item.file.is_empty() {
        return Err("The store has something wrong with this game. Try again later.".into());
    }
    let (home, dir) = (folder(data), folder(data).join(&item.id));
    let program = dir.join(&item.program);
    if program.is_file() && fs::OpenOptions::new().append(true).open(&program).is_err() {
        return Err(format!("Close {} first, then try again.", item.name));
    }
    fs::create_dir_all(&home).map_err(|e| format!("Couldn't create a folder for your games: {e}"))?;
    // Both disappear at the end, however this goes.
    let temp = installer::Staging(home.join(format!("{}.new", item.id)));
    let _ = fs::remove_dir_all(&temp.0);
    let fresh = temp.0.join("game");
    fs::create_dir_all(&fresh).map_err(|e| format!("Couldn't create a temporary folder: {e}"))?;
    let zip = temp.0.join("game.zip");

    let net = crate::catalog::agent_with(std::time::Duration::from_secs(3 * 3600));
    let failed = "The download didn't finish. Try again.";
    let mut answer = net.get(format!("{}{}", files(), item.file)).call().map_err(|_| failed)?;
    let hash = save(&mut answer.body_mut().with_config().limit(LIMIT + 1).reader(), &zip, item.size, progress).map_err(|e| match e.raw_os_error() {
        Some(112) => "Your drive is full. Free up some space and try again.".to_string(),
        _ => failed.into(),
    })?;
    if hash != item.sha256.to_lowercase() {
        return Err("The download was damaged on the way, so I didn't install it. Try again.".into());
    }
    // A threat stops here.
    installer::antivirus(&zip)?;
    installer::unzip(&zip, &fresh)?;
    if !fresh.join(&item.program).is_file() {
        return Err("The download doesn't have the game's program in it, so I didn't install it.".into());
    }
    let list = installer::files_in(&fresh)?;
    let put = |e: std::io::Error| format!("Couldn't put the game in place: {e}. If it's open, close it and try again.");
    if !dir.exists() {
        fs::rename(&fresh, &dir).map_err(put)?;
    } else {
        for rel in list {
            let to = dir.join(&rel);
            to.parent().map_or(Ok(()), fs::create_dir_all).and_then(|_| fs::rename(fresh.join(&rel), &to)).map_err(put)?;
        }
    }
    Ok(program)
}

/// Writes a download to a file without holding it in memory. Returns its fingerprint.
pub fn save(from: &mut impl Read, to: &Path, total: u64, progress: &Progress) -> std::io::Result<String> {
    let (mut out, mut hash, mut got, mut part) = (File::create(to)?, Sha256::new(), 0, vec![0; 256 * 1024]);
    progress.set(0, total);
    loop {
        let n = match from.read(&mut part) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        };
        out.write_all(&part[..n])?;
        hash.update(&part[..n]);
        got += n as u64;
        progress.set(got, total);
    }
    Ok(hash.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// Deletes a game that came from the store. Only ever its own folder.
pub fn remove(data: &Path, id: &str) -> Result<(), String> {
    if !plain(id) || id.contains('.') {
        return Err("That isn't a game from the store.".into());
    }
    let dir = folder(data).join(id);
    if !dir.exists() {
        return Ok(());
    }
    // Moved aside first, so a game that is open stays whole.
    let gone = folder(data).join(format!("{id}.old"));
    let _ = fs::remove_dir_all(&gone);
    fs::rename(&dir, &gone).map_err(|_| "Couldn't remove it. Close the game and any window that shows its folder, then try again.".to_string())?;
    fs::remove_dir_all(&gone).map_err(|e| format!("Some of its files couldn't be deleted: {e}. They are in {}", gone.display()))
}

#[cfg(feature = "dev")]
pub use maker::*;

/// What only the store's maker needs.
#[cfg(feature = "dev")]
mod maker {
    use super::*;

    pub fn hash_file(file: &Path) -> std::io::Result<String> {
        let (mut f, mut hash, mut part) = (File::open(file)?, Sha256::new(), vec![0; 256 * 1024]);
        loop {
            match f.read(&mut part)? {
                0 => return Ok(hash.finalize().iter().map(|b| format!("{b:02x}")).collect()),
                n => hash.update(&part[..n]),
            }
        }
    }

    /// Packs a game's folder into one file.
    pub fn pack(dir: &Path, to: &Path) -> Result<(), String> {
        let bad = |e: std::io::Error| format!("Couldn't pack that folder: {e}");
        let files = installer::files_in(dir)?;
        let _ = to.parent().map(fs::create_dir_all);
        let mut z = zip::ZipWriter::new(File::create(to).map_err(bad)?);
        for rel in files {
            let how = zip::write::SimpleFileOptions::default().large_file(true);
            z.start_file(rel.to_string_lossy().replace('\\', "/"), how).map_err(|e| format!("Couldn't pack that folder: {e}"))?;
            std::io::copy(&mut File::open(dir.join(&rel)).map_err(bad)?, &mut z).map_err(bad)?;
            if to.metadata().map_or(0, |m| m.len()) > LIMIT {
                return Err("That game is bigger than 2 GB, which is the most GitHub takes. Sell or share it on another site and add its link instead.".into());
            }
        }
        z.finish().map(|_| ()).map_err(|e| format!("Couldn't pack that folder: {e}"))
    }

    /// The programs in a zip, most likely the game first.
    pub fn programs(zip: &Path) -> Result<Vec<String>, String> {
        let bad = |_| "That file can't be read. Pick a .zip file.".to_string();
        let mut z = zip::ZipArchive::new(File::open(zip).map_err(|e| format!("Couldn't open that file: {e}"))?).map_err(bad)?;
        let mut all = vec![];
        for i in 0..z.len() {
            let f = z.by_index_raw(i).map_err(bad)?;
            let Some(rel) = f.enclosed_name().filter(|p| installer::safe_relative(p)) else { return Err("That zip has files that point outside it, so it can't be used.".into()) };
            if rel.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe")) {
                let name = rel.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
                let helper = ["unins", "crash", "setup", "redist", "update", "report"].iter().any(|h| name.contains(h));
                all.push((helper, rel.components().count(), std::cmp::Reverse(f.size()), rel.to_string_lossy().replace('\\', "/")));
            }
        }
        all.sort();
        if all.is_empty() {
            return Err("There's no program (.exe) in there. Pick the folder or zip that has the finished game in it.".into());
        }
        Ok(all.into_iter().map(|a| a.3).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item() -> Item {
        Item { id: "my-game-1".into(), name: "My game".into(), file: "my-game-1-5.zip".into(), size: 3, sha256: "a".repeat(64), program: "bin/game.exe".into(), ..Default::default() }
    }

    #[test]
    fn only_sound_games_are_listed() {
        assert!(item().sound());
        let made = Item { file: String::new(), code: "GDG1-x".into(), ..item() };
        let sold = Item { file: String::new(), buy: "https://x.itch.io/y".into(), price: "$5".into(), ..item() };
        assert!(made.sound() && sold.sound());
        let odd: [fn(&mut Item); 13] = [
            |i| i.id = "..".into(), |i| i.id = "a/b".into(), |i| i.id = r"C:\x".into(), |i| i.id = String::new(), |i| i.id = "a.new".into(), |i| i.name = " ".into(),
            |i| i.program = "../x.exe".into(), |i| i.program = r"C:\Windows\x.exe".into(), |i| i.program = String::new(), |i| i.file = "../dev/x.zip".into(), |i| i.sha256 = "ab".into(),
            |i| i.picture = "a?b".into(), |i| i.code = "GDG1-x".into(),
        ];
        for (n, change) in odd.iter().enumerate() {
            let mut i = item();
            change(&mut i);
            assert!(!i.sound(), "{n}");
        }
        assert!(!Item { buy: "http://x".into(), ..sold.clone() }.sound() && !Item { price: String::new(), ..sold.clone() }.sound());
        let text = to_text(&[item(), Item { id: "..".into(), ..item() }, sold.clone()]);
        assert_eq!(parse(&text), Some(vec![item(), sold]));
        assert_eq!(parse("{}"), Some(vec![]));
        assert_eq!(parse("<html>"), None);
    }

    /// One test for all of it, because the address of the store is shared by the whole program.
    #[test]
    fn a_game_is_downloaded_updated_and_removed() {
        use std::collections::HashMap;
        use std::sync::{Arc, Mutex};
        let data = std::env::temp_dir().join(format!("gamedock-shop-{}", std::process::id()));
        let _ = fs::remove_dir_all(&data);
        let pack = |files: &[(&str, &str)]| {
            let mut z = zip::ZipWriter::new(std::io::Cursor::new(vec![]));
            for (name, text) in files {
                z.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
                z.write_all(text.as_bytes()).unwrap();
            }
            z.finish().unwrap().into_inner()
        };
        let served: Arc<Mutex<HashMap<String, Vec<u8>>>> = Default::default();
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        // SAFETY: no other test reads this name.
        unsafe { std::env::set_var("GAMEDOCK_SHOP", format!("http://{}/", server.local_addr().unwrap())) };
        let shelf = served.clone();
        std::thread::spawn(move || {
            for s in server.incoming() {
                let (mut s, mut asked) = (s.unwrap(), vec![0; 4096]);
                let n = s.read(&mut asked).unwrap();
                let path = String::from_utf8_lossy(&asked[..n]).split(' ').nth(1).unwrap_or("/")[1..].to_string();
                let body = shelf.lock().unwrap().get(&path).cloned();
                let _ = write!(s, "HTTP/1.1 {} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", if body.is_some() { 200 } else { 404 }, body.as_ref().map_or(0, |b| b.len()));
                let _ = s.write_all(&body.unwrap_or_default());
            }
        });
        let net = crate::catalog::agent();
        assert_eq!(fetch(&net), Ok(vec![]), "a store that doesn't exist yet is empty");
        let offer = |name: &str, zip: Vec<u8>| {
            let i = Item { file: name.into(), size: zip.len() as u64, sha256: crate::updater::hash_of(&zip), ..item() };
            served.lock().unwrap().insert(name.into(), zip);
            i
        };
        let one = offer("one.zip", pack(&[("bin/game.exe", "MZ one"), ("readme.txt", "old")]));
        served.lock().unwrap().insert("shop.json".into(), to_text(&[one.clone()]).into_bytes());
        assert_eq!(fetch(&net), Ok(vec![one.clone()]));
        let p = Progress::new("x");
        let program = install(&data, &one, &p).unwrap();
        assert!(program == data.join("games").join("my-game-1").join("bin/game.exe") && fs::read_to_string(&program).unwrap() == "MZ one" && p.state().done());
        // A newer version keeps what the game saved beside itself.
        let save = data.join(r"games\my-game-1\bin\save.dat");
        fs::write(&save, "level 9").unwrap();
        let two = offer("two.zip", pack(&[("bin/game.exe", "MZ two"), ("new/more.txt", "x")]));
        install(&data, &two, &p).unwrap();
        assert_eq!((fs::read_to_string(&program).unwrap().as_str(), fs::read_to_string(&save).unwrap().as_str()), ("MZ two", "level 9"));
        // Anything wrong leaves the working version alone.
        let open = fs::OpenOptions::new().read(true).open(&program).unwrap();
        drop(open);
        for (bad, says) in [
            (Item { sha256: "b".repeat(64), ..two.clone() }, "damaged"), (Item { file: "gone.zip".into(), ..two.clone() }, "didn't finish"),
            (offer("empty.zip", pack(&[("other.txt", "x")])), "doesn't have"), (offer("evil.zip", pack(&[("bin/game.exe", "x"), ("../../evil.txt", "x")])), "outside"),
        ] {
            let e = install(&data, &bad, &p).unwrap_err();
            assert!(e.contains(says), "{e}");
            assert_eq!(fs::read_to_string(&program).unwrap(), "MZ two");
        }
        assert!(!data.join("evil.txt").exists() && fs::read_dir(data.join("games")).unwrap().count() == 1, "nothing is left lying around");
        for id in ["..", "", "a/b", "my-game-1.new"] {
            assert!(remove(&data, id).is_err(), "{id}");
        }
        remove(&data, "my-game-1").unwrap();
        assert!(!program.exists() && fs::read_dir(data.join("games")).unwrap().count() == 0);
        remove(&data, "never-there").unwrap();

        #[cfg(feature = "dev")]
        {
            let game = data.join("built");
            fs::create_dir_all(game.join("Engine")).unwrap();
            for (f, size) in [("Play.exe", 5), ("UnityCrashHandler64.exe", 50), (r"Engine\big.exe", 90), ("data.bin", 10)] {
                fs::write(game.join(f), vec![7; size]).unwrap();
            }
            let zip = data.join("packed").join("g.zip");
            super::pack(&game, &zip).unwrap();
            assert_eq!(programs(&zip).unwrap(), ["Play.exe", "Engine/big.exe", "UnityCrashHandler64.exe"]);
            assert_eq!(hash_file(&zip).unwrap(), crate::updater::hash_of(&fs::read(&zip).unwrap()));
            fs::write(game.join("x.zip"), "no").unwrap();
            assert!(programs(&game.join("x.zip")).is_err());
        }
        fs::remove_dir_all(&data).unwrap();
    }
}
