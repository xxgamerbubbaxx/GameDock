//! Finds fan-made clients that OneLobby didn't install: ones from before it, and ones that were
//! just downloaded. Only looks at the names of files, and nothing it sees leaves this PC.

use crate::clients::{self, CLIENTS, Client};
use crate::core::*;
use crate::installer::{self, Scan};
use std::collections::{HashMap, HashSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

pub type Places = HashMap<&'static str, PathBuf>;

/// How a client is recognised by a file.
struct Sign {
    ids: &'static [&'static str],
    /// In small letters.
    file: &'static str,
    /// Started instead, from the same folder. Without that file it doesn't count.
    play: &'static str,
    /// A folder beside it that shows it is set up for real, and not only a loose copy.
    near: &'static str,
}

const fn sign(ids: &'static [&'static str], file: &'static str) -> Sign {
    Sign { ids, file, play: "", near: "" }
}

const PLUTONIUM: &[&str] = &["waw", "bo1", "mw3", "bo2"];
const SIGNS: [Sign; 28] = [
    sign(PLUTONIUM, "plutonium.exe"),
    sign(PLUTONIUM, "plutonium-launcher-win32.exe"),
    Sign { play: "CoDMP.exe", ..sign(&["cod1"], "cod1x.dll") },
    Sign { play: "CoDUOMP.exe", ..sign(&["uo"], "coduoplus.ini") },
    Sign { play: "CoD2MP_s.exe", ..sign(&["cod2"], "mss32_original.dll") },
    sign(&["mw2"], "iw4x.exe"),
    sign(&["mw2"], "iw4x-launcher.exe"),
    sign(&["mw2cr"], "h2-mod.exe"),
    sign(&["bf3"], "vu.exe"),
    sign(&["bo2sp"], "t6sp-mod.exe"),
    sign(&["bf4"], "warsaw.exe"),
    sign(&["bf4"], "warsawlauncher.exe"),
    sign(&["ghosts"], "iw6-mod.exe"),
    sign(&["ghosts"], "iw6x.exe"),
    sign(&["aw"], "s1-mod.exe"),
    sign(&["aw"], "s1x.exe"),
    sign(&["bo3"], "t7x.exe"),
    sign(&["bo3"], "boiii.exe"),
    sign(&["iw"], "iw7-mod.exe"),
    sign(&["mwr"], "h1-mod.exe"),
    sign(&["hmw"], "hmw-mod.exe"),
    sign(&["hmw"], "horizonmw.exe"),
    sign(&["wwii"], "s2x.exe"),
    sign(&["wwii"], "s2mp-mod.exe"),
    sign(&["swbf2"], "kyber launcher.exe"),
    Sign { near: "cod25", ..sign(&["bo7"], "kronoslauncher.exe") },
    sign(&["xdefiant"], "battlecat.exe"),
    sign(&["xdefiant"], "battlecatlauncher.exe"),
];

/// Words in the names of a client's shortcuts and downloads.
fn words(id: &str) -> &'static [&'static str] {
    match id {
        "cod1" => &["codextended", "cod1x"],
        "uo" => &["coduoplus", "coduo+"],
        "cod2" => &["cod2x"],
        "cod4" => &["cod4x"],
        "waw" | "bo1" | "mw3" | "bo2" => &["plutonium"],
        "mw2" => &["iw4x"],
        "mw2cr" => &["h2-mod"],
        "bf3" => &["venice unleashed"],
        "bo2sp" => &["t6sp-mod"],
        "bf4" => &["warsaw"],
        "ghosts" => &["iw6-mod", "iw6x"],
        "aw" => &["s1-mod", "s1x"],
        "bo3" => &["t7x", "boiii"],
        "bf1" => &["marne"],
        "iw" => &["iw7-mod"],
        "mwr" => &["h1-mod"],
        "hmw" => &["hmw", "horizonmw", "horizon mw"],
        "wwii" => &["s2x", "s2mp-mod"],
        "swbf2" => &["kyber"],
        "bfv" => &["tonga"],
        "bo7" => &["kronos"],
        "xdefiant" => &["battlecat"],
        _ => &[],
    }
}

/// Whether a file's name says it is this client. "s2x" shouldn't turn up in the middle of another word.
fn is_named(id: &str, stem: &str) -> bool {
    let stem = stem.to_lowercase();
    words(id).iter().any(|w| {
        stem.match_indices(w).any(|(i, _)| !stem[..i].chars().next_back().is_some_and(char::is_alphanumeric))
    })
}

const SKIP: [&str; 12] =
    ["windows", "windowsapps", "programdata", "system volume information", "appdata", "users", "recovery", "perflogs", "node_modules", "windows.old", "xboxgames", "modifiablewindowsapps"];

/// Where to look, and how many folders deep.
fn places(games: &[Game]) -> Vec<(PathBuf, u8)> {
    let home = env_path("USERPROFILE");
    let mut out: Vec<(PathBuf, u8)> = vec![(env_path("LOCALAPPDATA").join(r"Plutonium\bin"), 0)];
    out.extend(games.iter().filter_map(|g| g.dir.clone()).map(|d| (d, 0)));
    for (dir, deep) in [("Desktop", 3), (r"OneDrive\Desktop", 3), ("Documents", 2), (r"OneDrive\Documents", 2), ("Games", 3), (r"AppData\Local\Programs", 2)] {
        out.push((home.join(dir), deep));
    }
    out.extend(downloads().map(|d| (d, 2)));
    // Games that Steam no longer lists can still have a client in their folder.
    let shared: HashSet<PathBuf> = games.iter().filter_map(|g| g.dir.as_ref()?.parent()).filter(|p| p.ends_with("common")).map(Path::to_path_buf).collect();
    out.extend(shared.into_iter().map(|d| (d, 1)));
    out.extend(drives().into_iter().map(|d| (d, 3)));
    out
}

/// Drives inside this PC or plugged into it, but not ones on a network.
fn drives() -> Vec<PathBuf> {
    use windows_sys::Win32::Storage::FileSystem::GetDriveTypeW;
    const FIXED: u32 = 3;
    (b'A'..=b'Z')
        .map(|c| format!("{}:\\", c as char))
        .filter(|d| {
            let wide: Vec<u16> = d.encode_utf16().chain([0]).collect();
            unsafe { GetDriveTypeW(wide.as_ptr()) == FIXED }
        })
        .map(PathBuf::from)
        .collect()
}

/// Looks through this PC. Gives up on the rest after a while, so a huge drive never keeps it busy.
pub fn hunt(games: &[Game]) -> Places {
    let mut out = walk(places(games), Duration::from_secs(25));
    // Shortcuts with a client's name, for programs with a name of their own.
    for link in clients::shortcuts() {
        let Some(stem) = link.file_stem().map(|s| s.to_string_lossy().to_lowercase()) else { continue };
        if stem.contains("uninstall") || stem.contains("website") {
            continue;
        }
        for c in CLIENTS.iter().filter(|c| is_named(c.id, &stem)) {
            out.entry(c.id).or_insert_with(|| link.clone());
        }
    }
    // CoD4x keeps itself apart from the game, and the game starts it.
    let cod4x = fs::read_dir(env_path("LOCALAPPDATA").join(r"CallofDuty4MW\bin")).into_iter().flatten().flatten().any(|e| e.file_name().to_string_lossy().starts_with("cod4x_"));
    let game = clients::by_id("cod4").and_then(|c| clients::owned(c, games)?.dir.as_ref()).map(|d| d.join("iw3mp.exe"));
    if let Some(play) = game.filter(|p| cod4x && p.is_file()) {
        out.insert("cod4", play);
    }
    out
}

fn walk(places: Vec<(PathBuf, u8)>, most: Duration) -> Places {
    let (start, mut seen, mut best) = (Instant::now(), HashSet::new(), HashMap::<&'static str, ((bool, SystemTime), PathBuf)>::new());
    let mut next: VecDeque<(PathBuf, u8)> = places.into();
    while let Some((dir, deep)) = next.pop_front() {
        if start.elapsed() > most {
            break;
        }
        // A folder can be reached twice, the second time with more depth left.
        if !seen.insert((dir.to_string_lossy().to_lowercase(), deep)) {
            continue;
        }
        for e in fs::read_dir(&dir).into_iter().flatten().flatten() {
            let (name, Ok(kind)) = (e.file_name().to_string_lossy().to_lowercase(), e.file_type()) else { continue };
            if kind.is_dir() {
                if deep > 0 && !name.starts_with(['$', '.']) && !SKIP.contains(&name.as_str()) {
                    next.push_back((e.path(), deep - 1));
                }
                continue;
            }
            for s in SIGNS.iter().filter(|s| s.file == name) {
                let path = if s.play.is_empty() { e.path() } else { dir.join(s.play) };
                if !path.is_file() {
                    continue;
                }
                let rank = (!s.near.is_empty() && dir.join(s.near).is_dir(), e.metadata().and_then(|m| m.modified()).unwrap_or(SystemTime::UNIX_EPOCH));
                for id in s.ids {
                    if best.get(id).is_none_or(|b| rank > b.0) {
                        best.insert(id, (rank, path.clone()));
                    }
                }
            }
        }
    }
    best.into_iter().map(|(id, (_, path))| (id, path)).collect()
}

// ---------------------------------------------------------------- the Downloads folder

/// Where browsers put downloads. People can move that folder, and Windows knows where to.
pub fn downloads() -> Option<PathBuf> {
    #[cfg(any(test, feature = "shots"))]
    if let Ok(d) = std::env::var("GAMEDOCK_DOWNLOADS") {
        return Some(d.into());
    }
    let key = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER).open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Explorer\User Shell Folders").ok()?;
    let home = env_path("USERPROFILE");
    let dir = key.get_value::<String, _>("{374DE290-123F-4565-9164-39C4925E467B}").map(|d| d.replace("%USERPROFILE%", &home.to_string_lossy())).map(PathBuf::from);
    Some(dir.ok().filter(|d| d.is_dir()).unwrap_or(home.join("Downloads"))).filter(|d| d.is_dir())
}

/// The client's file that arrived after `since` and is complete.
pub fn arrived(dir: &Path, id: &str, since: SystemTime) -> Option<PathBuf> {
    let mut found: Vec<(SystemTime, PathBuf)> = fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter_map(|e| {
            let (path, meta) = (e.path(), e.metadata().ok()?);
            let ending = path.extension()?.to_string_lossy().to_lowercase();
            // Browsers use another ending until the download is complete.
            if !["exe", "zip"].contains(&ending.as_str()) || !is_named(id, &path.file_stem()?.to_string_lossy()) || meta.len() == 0 {
                return None;
            }
            // The date inside a download can be old, so either one counts.
            let when = meta.created().ok()?.max(meta.modified().ok()?);
            (when >= since).then_some((when, path))
        })
        .collect();
    found.sort();
    let (_, path) = found.pop()?;
    // Someone still writing to it, such as the virus scanner or the browser, means it isn't ready.
    fs::OpenOptions::new().read(true).append(true).open(&path).is_ok().then_some(path)
}

/// Takes in a client that was downloaded from its makers' page.
pub struct Taken {
    /// The program to open. Without one, this is the folder with everything in it.
    pub program: Option<PathBuf>,
    pub folder: PathBuf,
    pub skipped: bool,
}

pub fn take(data: &Path, c: &Client, file: &Path) -> Result<Taken, String> {
    let skipped = matches!(installer::antivirus(file)?, Scan::Skipped(_));
    let folder = data.join("clients").join(c.id);
    let sorry = |e: std::io::Error| format!("Couldn't put {} in place: {e}. If it's open, close it and try again.", c.name);
    // Unpacked beside the old one first, so a damaged download changes nothing.
    let fresh = installer::Staging(data.join("clients").join(format!("new-{}", installer::unique())));
    fs::create_dir_all(&fresh.0).map_err(sorry)?;
    if file.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip")) {
        installer::unzip(file, &fresh.0)?;
    } else {
        // Copying keeps Windows' mark that it was downloaded, so Windows checks it as well.
        fs::copy(file, fresh.0.join(file.file_name().unwrap_or_default())).map_err(sorry)?;
    }
    let all = installer::files_in(&fresh.0)?;
    for rel in &all {
        let to = folder.join(rel);
        to.parent().map_or(Ok(()), fs::create_dir_all).and_then(|_| fs::rename(fresh.0.join(rel), &to)).map_err(sorry)?;
    }
    let programs: Vec<&PathBuf> = all.iter().filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe"))).collect();
    let named = programs.iter().find(|p| p.file_stem().is_some_and(|s| is_named(c.id, &s.to_string_lossy())));
    let program = named.or(if programs.len() == 1 { programs.first() } else { None }).map(|p| folder.join(p));
    Ok(Taken { program, folder, skipped })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lab() -> PathBuf {
        let d = std::env::temp_dir().join(format!("gamedock-hunt-{}", installer::unique()));
        fs::create_dir_all(&d).unwrap();
        d
    }
    fn put(p: PathBuf) -> PathBuf {
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, "MZ").unwrap();
        p
    }

    #[test]
    fn every_sign_belongs_to_a_client() {
        for s in &SIGNS {
            assert!(s.ids.iter().all(|i| clients::by_id(i).is_some()) && s.file == s.file.to_lowercase(), "{}", s.file);
        }
        assert!(CLIENTS.iter().all(|c| !words(c.id).is_empty()));
    }

    #[test]
    fn older_installs_are_found() {
        let d = lab();
        let one = Duration::from_secs(20);
        // The copy beside the game wins from a newer loose one.
        let real = put(d.join(r"E\Kronos Depot Downloader\KronosLauncher.exe"));
        fs::create_dir_all(d.join(r"E\Kronos Depot Downloader\cod25")).unwrap();
        std::thread::sleep(Duration::from_millis(30));
        put(d.join(r"Desktop\KronosLauncher.exe"));
        let plutonium = put(d.join(r"Games\Plutonium\plutonium.exe"));
        put(d.join(r"Games\a\b\c\d\iw4x.exe"));
        put(d.join(r"Windows\t7x.exe"));
        put(d.join(r"cod2\mss32_original.dll"));
        let found = walk(vec![(d.clone(), 3)], one);
        assert_eq!(found["bo7"], real);
        assert!(PLUTONIUM.iter().all(|i| found[i] == plutonium));
        assert!(!found.contains_key("mw2"), "too deep");
        assert!(!found.contains_key("bo3"), "Windows' own folder is left alone");
        assert!(!found.contains_key("cod2"), "the game itself isn't there");
        let play = put(d.join(r"cod2\CoD2MP_s.exe"));
        assert_eq!(walk(vec![(d.clone(), 3)], one)["cod2"], play);
        assert!(walk(vec![(d.clone(), 3)], Duration::ZERO).is_empty());
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn names_are_told_apart() {
        assert!(is_named("bo7", "KronosLauncher") && is_named("bo7", "my-kronos (1)") && is_named("hmw", "Horizon MW Launcher"));
        assert!(!is_named("wwii", "ps2x") && is_named("wwii", "s2x (2)"));
        assert!(!is_named("bo7", "KronDepot") && !is_named("cod4", "cod4"));
    }

    #[test]
    fn a_finished_download_is_noticed_and_taken_in() {
        let (d, data) = (lab(), lab());
        let old = put(d.join("KronosLauncher.exe"));
        let c = clients::by_id("bo7").unwrap();
        std::thread::sleep(Duration::from_millis(30));
        let since = SystemTime::now();
        assert_eq!(arrived(&d, "bo7", since), None, "it was there before");
        std::thread::sleep(Duration::from_millis(30));
        put(d.join("KronosLauncher (1).exe.crdownload"));
        put(d.join("holiday.exe"));
        assert_eq!(arrived(&d, "bo7", since), None);
        let new = put(d.join("KronosLauncher (1).exe"));
        assert_eq!(arrived(&d, "bo7", since), Some(new.clone()));
        let t = take(&data, c, &new).unwrap();
        assert_eq!(t.program, Some(data.join(r"clients\bo7\KronosLauncher (1).exe")));
        assert!(t.program.unwrap().is_file() && new.is_file() && old.is_file(), "the download itself stays");
        // A zip without a clear program is only unpacked.
        let mut z = zip::ZipWriter::new(fs::File::create(d.join("cod4x.zip")).unwrap());
        for n in ["a.exe", "b.exe", "sub/c.txt"] {
            z.start_file(n, zip::write::SimpleFileOptions::default()).unwrap();
        }
        z.finish().unwrap();
        let t = take(&data, clients::by_id("cod4").unwrap(), &d.join("cod4x.zip")).unwrap();
        assert!(t.program.is_none() && t.folder.join(r"sub\c.txt").is_file());
        assert_eq!(fs::read_dir(data.join("clients")).unwrap().count(), 2, "nothing is left behind");
        let _ = (fs::remove_dir_all(d), fs::remove_dir_all(data));
    }

    #[test]
    #[ignore = "looks through this PC"]
    fn live_hunt() {
        let start = Instant::now();
        let games = crate::scanner::scan(&State::default());
        let begun = start.elapsed();
        println!("games {begun:?}\n{:#?}\n{:?} in {:?}, downloads {:?}", hunt(&games), drives(), start.elapsed() - begun, downloads());
    }
}
