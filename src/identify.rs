//! Works out which game a program added by hand really is, so it gets the same artwork, news,
//! mods and presets as a game from a store.
//!
//! The answer comes from the program's own version details, its folders and its file name, and is
//! then looked up in Steam's public search. Only the game's name is sent.

use crate::catalog::offline;
use crate::core::*;
use crate::scanner::file_name;
use serde_json::Value;
use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Match {
    pub app: String,
    pub name: String,
}

/// What could be learned about a program without asking the person anything.
#[derive(Clone, Debug, Default)]
pub struct Found {
    /// The real program behind a shortcut.
    pub exe: Option<PathBuf>,
    /// The game's top folder. None when it sits loose in Downloads or on the desktop.
    pub root: Option<PathBuf>,
    pub size: u64,
    pub name: String,
    /// Set only when the name matches exactly.
    pub sure: Option<Match>,
    /// False when Steam couldn't be reached, so it's worth trying again later.
    pub asked: bool,
}

/// File names that say too little, with the game they belong to.
const KNOWN: [(&str, &str, &str); 14] = [
    ("gta5", "Grand Theft Auto V", "271590"),
    ("gta5enhanced", "Grand Theft Auto V Enhanced", "3240220"),
    ("eurotrucks2", "Euro Truck Simulator 2", "227300"),
    ("amtrucks", "American Truck Simulator", "270880"),
    ("farmingsimulator2025", "Farming Simulator 25", "2300320"),
    ("farmingsimulator2025game", "Farming Simulator 25", "2300320"),
    ("farmingsimulator2022", "Farming Simulator 22", "1248130"),
    ("farmingsimulator2022game", "Farming Simulator 22", "1248130"),
    ("witcher3", "The Witcher 3: Wild Hunt", "292030"),
    ("rdr2", "Red Dead Redemption 2", "1174180"),
    ("skyrimse", "The Elder Scrolls V: Skyrim Special Edition", "489830"),
    ("fallout4", "Fallout 4", "377160"),
    ("eldenring", "ELDEN RING", "1245620"),
    ("cyberpunk2077", "Cyberpunk 2077", "1091500"),
];

pub fn inspect(net: &ureq::Agent, path: &Path) -> Found {
    let mut found = Found::default();
    let link = target_of(path);
    if let Target::Program(exe) = &link {
        found.root = root_of(exe);
        found.size = found.root.as_deref().map_or_else(|| fs::metadata(exe).map_or(0, |m| m.len()), |r| folder_size(r, &mut 200_000));
        found.exe = Some(exe.clone());
    }
    let names = guesses(path, found.exe.as_deref(), found.root.as_deref());
    found.name = names.first().cloned().unwrap_or_else(|| "Game".into());

    let stem = |p: &Path| normalize(&p.file_stem().unwrap_or_default().to_string_lossy());
    let known = found.exe.iter().map(|e| stem(e)).chain([stem(path)]).find_map(|s| KNOWN.iter().find(|k| k.0 == s));
    if let Some((_, name, app)) = known {
        (found.sure, found.asked) = (Some(Match { app: (*app).into(), name: (*name).into() }), true);
    } else if let Target::Steam(app) = &link {
        (found.sure, found.asked) = (Some(Match { app: app.clone(), name: found.name.clone() }), true);
    } else {
        found.asked = true;
        for name in names.iter().take(4) {
            match search(net, name) {
                Ok(list) => {
                    found.sure = list.into_iter().find(|m| names.iter().any(|n| normalize(n) == normalize(&m.name)));
                }
                Err(_) => found.asked = false,
            }
            if found.sure.is_some() || !found.asked {
                break;
            }
        }
    }
    if let Some(m) = &found.sure {
        found.name = m.name.clone();
    }
    found
}

/// Games on Steam whose name fits these words.
pub fn search(net: &ureq::Agent, words: &str) -> Result<Vec<Match>, String> {
    let term: String = words.trim().bytes().map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else { format!("%{b:02X}") }).collect();
    if term.is_empty() {
        return Ok(vec![]);
    }
    let text = net
        .get(format!("https://store.steampowered.com/api/storesearch/?term={term}&l=english&cc=US"))
        .call()
        .and_then(|mut r| r.body_mut().read_to_string())
        .map_err(|e| offline("Steam", &e))?;
    let j: Value = serde_json::from_str(&text).map_err(|_| "Steam sent an answer I couldn't read.".to_string())?;
    let list = j["items"].as_array().into_iter().flatten().filter(|i| i["type"] == "app");
    Ok(list.filter_map(|i| Some(Match { app: i["id"].as_u64()?.to_string(), name: clean_name(i["name"].as_str()?) })).take(8).collect())
}

// ---------------------------------------------------------------- shortcuts

#[derive(Debug, PartialEq)]
enum Target {
    Program(PathBuf),
    Steam(String),
    Unknown,
}

fn target_of(path: &Path) -> Target {
    let ending = path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
    match ending.as_str() {
        "exe" => Target::Program(path.to_path_buf()),
        "url" => {
            let text = fs::read(path).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
            let id = text.lines().find_map(|l| l.trim().strip_prefix("URL=steam://rungameid/")).unwrap_or("").trim();
            if !id.is_empty() && id.len() < 11 && id.bytes().all(|b| b.is_ascii_digit()) { Target::Steam(id.into()) } else { Target::Unknown }
        }
        "lnk" => {
            // Windows itself reads the shortcut. The path travels as a variable, never as part of the command.
            let ask = "[Console]::OutputEncoding=[Text.Encoding]::UTF8; (New-Object -ComObject WScript.Shell).CreateShortcut($env:GAMEDOCK_LINK).TargetPath";
            let out = std::process::Command::new(env_path("SystemRoot").join(r"System32\WindowsPowerShell\v1.0\powershell.exe"))
                .args(["-NoProfile", "-NonInteractive", "-Command", ask])
                .env("GAMEDOCK_LINK", path)
                .creation_flags(0x0800_0000)
                .output();
            let exe = out.map(|o| PathBuf::from(String::from_utf8_lossy(&o.stdout).trim())).unwrap_or_default();
            if exe.is_file() && exe.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe")) { Target::Program(exe) } else { Target::Unknown }
        }
        _ => Target::Unknown,
    }
}

// ---------------------------------------------------------------- folders

/// Folders that only hold the program inside a game's own folder.
const INNER: [&str; 13] = ["bin", "binaries", "win64", "win32", "x64", "x86", "win_x64", "win_x86", "wingdk", "release", "shipping", "retail", "system"];

fn root_of(exe: &Path) -> Option<PathBuf> {
    let mut dir = exe.parent()?;
    while INNER.iter().any(|i| dir.file_name().is_some_and(|n| n.eq_ignore_ascii_case(i))) {
        dir = dir.parent()?;
    }
    // Unreal Engine games keep the project one step below the folder that also holds "Engine".
    if let Some(up) = dir.parent().filter(|u| u.join("Engine").is_dir() && dir.join("Binaries").is_dir()) {
        dir = up;
    }
    (!is_shared(dir)).then(|| dir.to_path_buf())
}

/// True for places that hold more than one game. Mods must never be unpacked there.
pub fn is_shared(dir: &Path) -> bool {
    if dir.components().count() < 3 {
        // A drive, or a folder directly on it: only fine when it isn't a collection of games.
        let programs = fs::read_dir(dir).map_or(0, |d| d.flatten().filter(|e| e.path().is_dir()).count());
        let has_exe = fs::read_dir(dir).is_ok_and(|d| d.flatten().any(|e| e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("exe"))));
        return dir.components().count() < 2 || dir.parent().is_none() || (programs > 0 && !has_exe);
    }
    let home = env_path("USERPROFILE");
    let same = |p: PathBuf| !p.as_os_str().is_empty() && p.as_os_str().eq_ignore_ascii_case(dir);
    let homes = ["", "Desktop", "Downloads", "Documents", "Games", "OneDrive", r"OneDrive\Desktop", r"OneDrive\Documents", r"AppData\Local", r"AppData\Roaming", r"AppData\Local\Programs"];
    let places = ["ProgramFiles", "ProgramFiles(x86)", "ProgramData", "SystemRoot", "PUBLIC"];
    let windows = env_path("SystemRoot").to_string_lossy().to_lowercase() + "\\";
    homes.iter().any(|h| same(if h.is_empty() { home.clone() } else { home.join(h) }))
        || places.iter().any(|p| same(env_path(p)))
        || same(documents())
        || same(env_path("PUBLIC").join("Desktop"))
        || dir.to_string_lossy().to_lowercase().starts_with(&windows)
}

/// Stops after `left` files, so a strange folder can't keep it busy forever.
fn folder_size(dir: &Path, left: &mut u32) -> u64 {
    let mut total = 0;
    for e in fs::read_dir(dir).into_iter().flatten().flatten() {
        if *left == 0 {
            break;
        }
        *left -= 1;
        // Links are not followed: this is the entry's own information.
        let Ok(m) = e.metadata() else { continue };
        total += if m.is_dir() && !m.is_symlink() { folder_size(&e.path(), left) } else { m.len() };
    }
    total
}

// ---------------------------------------------------------------- names

/// Likely names, best first.
fn guesses(path: &Path, exe: Option<&Path>, root: Option<&Path>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut add = |name: String| {
        let name = tidy(&name);
        if !is_vague(&name) && !out.iter().any(|o| normalize(o) == normalize(&name)) {
            out.push(name);
        }
    };
    let stem = |p: &Path| p.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    // People name shortcuts after the game.
    if exe != Some(path) {
        add(stem(path));
    }
    if let Some(e) = exe {
        for field in ["FileDescription", "ProductName"] {
            add(version_text(e, field).unwrap_or_default());
        }
    }
    if let Some(r) = root {
        add(file_name(r));
    }
    if let Some(e) = exe {
        add(stem(e));
    }
    if out.is_empty() {
        out.push(clean_name(&stem(path)));
    }
    out
}

/// "FarmingSimulator2025-Win64-Shipping" reads "Farming Simulator 2025".
fn tidy(name: &str) -> String {
    let mut s = clean_name(&name.replace('_', " "));
    for tail in ["-Win64-Shipping", "-WinGDK-Shipping", "-Win64", " - Shortcut", " x64", " (64-bit)", " (x64)"] {
        s = s.strip_suffix(tail).unwrap_or(&s).to_string();
    }
    if s.contains(' ') {
        return s;
    }
    let mut out = String::new();
    let mut before = ' ';
    for c in s.chars() {
        if (c.is_uppercase() && before.is_lowercase()) || (c.is_ascii_digit() && before.is_lowercase()) {
            out.push(' ');
        }
        out.push(c);
        before = c;
    }
    out
}

/// Names of engines, starters and folders rather than of a game.
fn is_vague(name: &str) -> bool {
    let n = normalize(name);
    let part = ["launcher", "crashhandler", "crashreport", "bootstrap", "redistributable", "installer", "engine", "battleye", "easyanticheat", "electron"];
    let whole = ["", "game", "games", "start", "play", "main", "app", "application", "unity", "unityplayer", "client", "win64", "bin", "setup", "run", "nwjs", "java"];
    n.len() < 2 || whole.contains(&n.as_str()) || part.iter().any(|p| n.contains(p)) || n.bytes().all(|b| b.is_ascii_digit())
}

/// One line from the details Windows shows under Properties.
fn version_text(file: &Path, field: &str) -> Option<String> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let path: Vec<u16> = file.as_os_str().encode_wide().chain([0]).collect();
    unsafe {
        let size = GetFileVersionInfoSizeW(path.as_ptr(), std::ptr::null_mut());
        if size == 0 {
            return None;
        }
        let mut data = vec![0u8; size as usize];
        if GetFileVersionInfoW(path.as_ptr(), 0, size, data.as_mut_ptr().cast()) == 0 {
            return None;
        }
        // Copies the answer out right away. `len` is in the unit each query uses.
        let query = |what: &str, unit: usize| -> Option<Vec<u16>> {
            let (mut at, mut len) = (std::ptr::null_mut(), 0u32);
            if VerQueryValueW(data.as_ptr().cast(), wide(what).as_ptr(), &mut at, &mut len) == 0 || at.is_null() || len == 0 {
                return None;
            }
            let count = len as usize / unit;
            Some((0..count).map(|i| std::ptr::read_unaligned((at as *const u16).add(i))).collect())
        };
        let mut languages: Vec<(u16, u16)> = query(r"\VarFileInfo\Translation", 2).unwrap_or_default().chunks_exact(2).map(|c| (c[0], c[1])).collect();
        languages.extend([(0x409, 0x4b0), (0x409, 0x4e4), (0, 0x4b0)]);
        languages.iter().find_map(|(lang, page)| {
            let text = query(&format!(r"\StringFileInfo\{lang:04x}{page:04x}\{field}"), 1)?;
            let text = String::from_utf16_lossy(&text).trim_end_matches('\0').trim().to_string();
            (!text.is_empty()).then_some(text)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lab(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("gamedock-id-{tag}-{}", std::process::id())).join("Games");
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn names_are_made_readable() {
        assert_eq!(tidy("FarmingSimulator2025"), "Farming Simulator 2025");
        assert_eq!(tidy("Hogwarts-Win64-Shipping"), "Hogwarts");
        assert_eq!(tidy("Granny 3"), "Granny 3");
        assert_eq!(tidy("My_Cool_Game"), "My Cool Game");
        for vague in ["GIANTS Launcher", "GIANTS Engine 10.0.0", "Unity", "UnityCrashHandler64", "game", "BattlEye Launcher", "", "2077"] {
            assert!(is_vague(vague), "{vague}");
        }
        for fine in ["Granny 3", "Cyberpunk 2077", "Hades II", "Portal"] {
            assert!(!is_vague(fine), "{fine}");
        }
    }

    #[test]
    fn the_top_folder_is_found() {
        let lab = lab("root");
        let make = |p: &str| {
            let f = lab.join(p);
            fs::create_dir_all(f.parent().unwrap()).unwrap();
            fs::write(&f, "x").unwrap();
            f
        };
        assert_eq!(root_of(&make(r"Cool\bin\x64\Cool.exe")), Some(lab.join("Cool")));
        assert_eq!(root_of(&make(r"Plain\Plain.exe")), Some(lab.join("Plain")));
        make(r"Unreal\Engine\a.txt");
        assert_eq!(root_of(&make(r"Unreal\Proj\Binaries\Win64\Proj-Win64-Shipping.exe")), Some(lab.join("Unreal")));
        assert_eq!(folder_size(&lab.join("Cool"), &mut 100), 1);
        fs::remove_dir_all(lab.parent().unwrap()).unwrap();
    }

    #[test]
    fn shared_folders_are_never_a_games_folder() {
        let home = env_path("USERPROFILE");
        for dir in [home.clone(), home.join("Desktop"), home.join("downloads"), documents(), env_path("ProgramFiles"), env_path("SystemRoot").join("System32"), PathBuf::from("C:\\")] {
            assert!(is_shared(&dir), "{}", dir.display());
        }
        assert!(!is_shared(&home.join(r"Downloads\Cool Game")));
        assert_eq!(root_of(&home.join(r"Downloads\Cool.exe")), None);
        assert_eq!(root_of(&home.join(r"Desktop\bin\Cool.exe")), None);
    }

    #[test]
    fn shortcuts_lead_to_the_program() {
        let lab = lab("link");
        let url = lab.join("Cyber.url");
        fs::write(&url, "[InternetShortcut]\r\nURL=steam://rungameid/1091500\r\n").unwrap();
        assert_eq!(target_of(&url), Target::Steam("1091500".into()));
        fs::write(&url, "[InternetShortcut]\r\nURL=https://evil.example/1091500\r\n").unwrap();
        assert_eq!(target_of(&url), Target::Unknown);
        let (exe, link) = (lab.join("It's a Gâme & $more.exe"), lab.join("Link 'x' $(y).lnk"));
        fs::write(&exe, "x").unwrap();
        let make = "$s=(New-Object -ComObject WScript.Shell).CreateShortcut($env:L); $s.TargetPath=$env:T; $s.Save()";
        let ok = std::process::Command::new("powershell.exe").args(["-NoProfile", "-Command", make]).env("L", &link).env("T", &exe).status().unwrap();
        assert!(ok.success());
        // Windows may answer with the long form of a shortened folder name, so compare the files themselves.
        let Target::Program(found) = target_of(&link) else { panic!("the shortcut wasn't followed") };
        assert_eq!(fs::canonicalize(found).unwrap(), fs::canonicalize(&exe).unwrap());
        assert_eq!(target_of(&lab.join("missing.lnk")), Target::Unknown);
        fs::remove_dir_all(lab.parent().unwrap()).unwrap();
    }

    #[test]
    fn version_details_are_read() {
        let notepad = env_path("SystemRoot").join(r"System32\cmd.exe");
        assert!(version_text(&notepad, "ProductName").unwrap().contains("Windows"));
        assert_eq!(version_text(Path::new("C:\\nope.exe"), "ProductName"), None);
        assert_eq!(version_text(&env_path("SystemRoot").join("win.ini"), "ProductName"), None);
    }

    /// Pretends the games installed here were added by hand.
    #[test]
    #[ignore]
    fn live_installed_games_are_recognised() {
        let net = crate::catalog::agent();
        for g in crate::scanner::scan(&State::default()).into_iter().filter(|g| g.store == "Steam") {
            let Some(dir) = &g.dir else { continue };
            let mut programs: Vec<PathBuf> = [dir.clone(), dir.join(r"bin\x64"), dir.join(r"bin\win_x64")]
                .iter()
                .flat_map(|d| fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path()))
                .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe")) && !is_vague(&p.file_stem().unwrap().to_string_lossy()))
                .collect();
            programs.sort_by_key(|p| std::cmp::Reverse(fs::metadata(p).map_or(0, |m| m.len())));
            let Some(exe) = programs.first() else { continue };
            let f = inspect(&net, exe);
            println!("{:<32} {:<28} -> {:<32} sure={:?} root ok={} {}", g.name, file_name(exe), f.name, f.sure.map(|m| m.app), f.root.as_ref() == Some(dir), size_text(f.size));
        }
    }
}
