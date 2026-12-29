//! Installs a downloaded mod and can take it out again.
//!
//! Order matters here: the record is saved before the first file is copied, and originals are
//! backed up before they are replaced. If the PC loses power halfway, Remove still works.

use crate::catalog::{Origin, SITES, Target, origin_of};
use crate::core::*;
use crate::scanner::file_name;
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{self, Read};
use std::os::windows::fs::MetadataExt;
use std::os::windows::process::CommandExt;
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

const NO_WINDOW: u32 = 0x0800_0000;
const REPARSE_POINT: u32 = 0x400;

#[derive(Debug, PartialEq)]
pub enum Scan {
    Clean,
    /// The antivirus check could not run, with the reason.
    Skipped(String),
}

/// Everything the person should see before agreeing to install.
#[derive(Debug)]
pub struct Plan {
    pub name: String,
    pub origin: Origin,
    pub scan: Scan,
    pub root: PathBuf,
    pub files: Vec<(PathBuf, PathBuf)>, // unpacked file -> place under root
    pub replaces: Vec<PathBuf>,
    pub programs: Vec<PathBuf>,
    pub skipped: usize,
    pub project: String,
    pub known: Known,
    /// Other mods this one can't run without.
    pub needs: Vec<String>,
    /// The download, when OneLobby fetched it itself. Deleted together with the plan.
    pub _download: Option<Staging>,
    pub _staging: Option<Staging>,
}

/// What a download's file name says about where it belongs.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Known {
    pub page: String,
    pub version: String,
    pub stamp: u64,
}

/// A temporary folder that disappears with the plan.
#[derive(Debug)]
pub struct Staging(pub PathBuf);
impl Plan {
    /// Nothing here needs a second look, so one click is enough.
    pub fn is_plain(&self) -> bool {
        let known = |name: &str| SITES.iter().any(|s| s.name == name && !s.ask_first);
        matches!(self.origin, Origin::Trusted(site) if known(site)) && self.scan == Scan::Clean && self.programs.is_empty()
    }
}
impl Drop for Staging {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub fn unique() -> String {
    static N: AtomicU64 = AtomicU64::new(0);
    format!("{}-{}-{}", now(), std::process::id(), N.fetch_add(1, Ordering::Relaxed))
}

pub fn clear_staging(data: &Path) {
    let _ = fs::remove_dir_all(data.join("staging"));
}

// ---------------------------------------------------------------- step 1: look, don't touch

/// `site` is where OneLobby itself fetched the file from, if it did.
pub fn prepare(data: &Path, file: &Path, target: &Target, site: Option<Origin>) -> Result<Plan, String> {
    look(data, file, target, site).map(|p| Plan { known: known_as(file, &p.origin), ..p })
}

fn look(data: &Path, file: &Path, target: &Target, site: Option<Origin>) -> Result<Plan, String> {
    let origin = site.unwrap_or_else(|| origin_of(file));
    match target {
        Target::GameFolder { dir, .. } if !dir.is_dir() => return Err("The game's folder is missing. Rescan your library and try again.".into()),
        Target::DropIn { needs, .. } if !needs.is_dir() => {
            return Err(format!("Start the game once first. It hasn't created its folder yet: {}", needs.display()));
        }
        _ => {}
    }
    let scan = antivirus(file)?;
    let ext = extension(file);
    let title = title_from(file);

    if let Target::DropIn { dir, ext: allowed, .. } = target {
        if allowed.contains(&ext.as_str()) {
            let files = vec![(file.to_path_buf(), PathBuf::from(file_name(file)))];
            return Ok(finish(title, origin, scan, dir.clone(), files, 0, None));
        }
    }
    if !["zip", "7z", "rar"].contains(&ext.as_str()) {
        return Err("That file type isn't a mod I can install. Pick the .zip, .7z or .rar you downloaded.".into());
    }

    let dir = data.join("staging").join(unique());
    fs::create_dir_all(&dir).map_err(|e| format!("Couldn't create a temporary folder: {e}"))?;
    let staging = Staging(dir.clone());
    if ext == "zip" { unzip(file, &dir)? } else { untar(file, &dir)? }
    let found = files_in(&dir)?;
    if found.is_empty() {
        return Err("That archive is empty.".into());
    }
    let (root, files) = match target {
        Target::GameFolder { dir: root, roots, loose, loose_dir } if roots.contains(&"Stalker2") => (root.clone(), layout_stalker(&dir, &found, root, roots, loose, loose_dir, &title)?),
        Target::GameFolder { dir: root, .. } if is_package(&found) => (root.clone(), layout_package(&dir, &found, root, &title)?),
        Target::GameFolder { dir: root, roots, loose, loose_dir } => (root.clone(), layout_game(&dir, &found, root, roots, loose, loose_dir)?),
        Target::DropIn { dir: root, ext: allowed, marker, strict_names, .. } => {
            (root.clone(), layout_drop(file, &dir, &found, allowed, *marker, *strict_names)?)
        }
    };
    let whole = files.iter().any(|(src, _)| src == file);
    let skipped = if whole { 0 } else { found.len() - files.len() };
    Ok(finish(title, origin, scan, root, files, skipped, Some(staging)))
}

fn finish(name: String, origin: Origin, scan: Scan, root: PathBuf, files: Vec<(PathBuf, PathBuf)>, skipped: usize, staging: Option<Staging>) -> Plan {
    let rels = || files.iter().map(|(_, rel)| rel);
    let replaces = rels().filter(|r| root.join(r).exists()).cloned().collect();
    let programs = rels().filter(|r| ["exe", "bat", "cmd", "ps1", "vbs", "js", "msi", "scr", "com", "lnk"].contains(&extension(r).as_str())).cloned().collect();
    Plan { name, origin, scan, root, files, replaces, programs, skipped, project: String::new(), known: Known::default(), needs: vec![], _download: None, _staging: staging }
}

/// STALKER 2 loads every pak below its ~mods folder. Mods made with the official kit come with a
/// deep folder of their own, which their makers say to keep, and sometimes with console files.
#[allow(clippy::too_many_arguments)]
fn layout_stalker(staging: &Path, found: &[PathBuf], game: &Path, roots: &[&str], loose: &[&str], loose_dir: &str, title: &str) -> Result<Vec<(PathBuf, PathBuf)>, String> {
    let has = |f: &Path, names: &[&str]| f.components().any(|c| names.iter().any(|n| c.as_os_str().eq_ignore_ascii_case(n)));
    if found.iter().any(|f| has(f, &["LogicMods", "ue4ss"])) {
        return Err("This mod needs UE4SS, which OneLobby can't set up for STALKER 2. Follow the steps on the mod's page.".into());
    }
    let (console, here): (Vec<PathBuf>, Vec<PathBuf>) = found.iter().cloned().partition(|f| has(f, &["PS5", "XSX", "XB1"]));
    let paks: Vec<&PathBuf> = here.iter().filter(|f| loose.contains(&extension(f).as_str())).collect();
    if paks.is_empty() && !console.is_empty() {
        return Err("That file is for PlayStation or Xbox consoles. Pick the one for Windows, or get the mod from the Steam Workshop.".into());
    }
    if !here.iter().any(|f| has(f, &["NewContent", "OverrideContent"])) {
        return layout_game(staging, &here, game, roots, loose, loose_dir);
    }
    let place = |f: &Path| {
        let deep = Path::new(loose_dir).join(f);
        // Games often can't open paths longer than this.
        if game.join(&deep).as_os_str().len() < 245 { deep } else { Path::new(loose_dir).join(title).join(f.file_name().unwrap_or_default()) }
    };
    Ok(paks.into_iter().map(|f| (staging.join(f), place(f))).collect())
}

/// Thunderstore mods always carry these two files at the top.
fn is_package(found: &[PathBuf]) -> bool {
    ["manifest.json", "icon.png"].iter().all(|n| found.iter().any(|f| f.as_os_str().eq_ignore_ascii_case(n)))
}

/// Thunderstore mods load through BepInEx, which gives every mod a folder of its own.
fn layout_package(staging: &Path, found: &[PathBuf], game: &Path, name: &str) -> Result<Vec<(PathBuf, PathBuf)>, String> {
    // The loader itself: one folder whose contents go next to the game.
    if let Some(pack) = found.iter().find(|f| f.components().count() == 2 && f.file_name().is_some_and(|n| n.eq_ignore_ascii_case("winhttp.dll"))).and_then(|f| f.parent()) {
        return Ok(found.iter().filter_map(|f| Some((staging.join(f), f.strip_prefix(pack).ok()?.to_path_buf()))).collect());
    }
    if !game.join("BepInEx").is_dir() {
        return Err("This mod needs BepInEx. Install BepInExPack for this game from Thunderstore first, then try again.".into());
    }
    let own: String = name.chars().map(|c| if c.is_alphanumeric() || " -_.".contains(c) { c } else { '_' }).collect();
    let own = own.trim_matches([' ', '.']).to_string();
    let place = |f: &Path| -> Option<PathBuf> {
        let rest: PathBuf = f.components().skip(1).collect();
        if f.components().count() == 1 {
            let about = ["manifest.json", "icon.png", "readme.md", "changelog.md", "license", "license.md", "license.txt"];
            return (!about.iter().any(|a| f.as_os_str().eq_ignore_ascii_case(a))).then(|| Path::new(r"BepInEx\plugins").join(&own).join(f));
        }
        Some(match first(f).to_lowercase().as_str() {
            "bepinex" => f.to_path_buf(),
            "config" => Path::new(r"BepInEx\config").join(rest),
            part @ ("plugins" | "patchers" | "monomod" | "core") => Path::new("BepInEx").join(part).join(&own).join(rest),
            _ => Path::new(r"BepInEx\plugins").join(&own).join(f),
        })
    };
    let out: Vec<(PathBuf, PathBuf)> = found.iter().filter_map(|f| Some((staging.join(f), place(f)?))).collect();
    if out.is_empty() { Err("That mod has no files to install. It may only be a list of other mods.".into()) } else { Ok(out) }
}

/// Works out where files from an archive belong in the game folder.
fn layout_game(staging: &Path, found: &[PathBuf], game: &Path, roots: &[&str], loose: &[&str], loose_dir: &str) -> Result<Vec<(PathBuf, PathBuf)>, String> {
    let known = |name: &str| {
        if roots.is_empty() { game.join(name).is_dir() } else { roots.iter().any(|r| r.eq_ignore_ascii_case(name)) }
    };
    // Many archives wrap everything in one extra folder, so step inside until something fits.
    let mut base = PathBuf::new();
    loop {
        let inside: Vec<&Path> = found.iter().filter_map(|f| f.strip_prefix(&base).ok()).collect();
        let folders: Vec<String> = {
            let mut v: Vec<String> = inside.iter().filter(|p| p.components().count() > 1).map(|p| first(p)).collect();
            v.sort();
            v.dedup();
            v
        };
        let is_loose = |p: &Path| p.components().count() == 1 && loose.contains(&extension(p).as_str());
        let has_root = folders.iter().any(|f| known(f));
        // Loose files beside a folder we don't recognise: installing half a mod is worse than none.
        let clear = has_root || !inside.iter().any(|p| p.components().count() > 1 && !is_reading(p));
        if clear && (has_root || inside.iter().any(|p| is_loose(p))) {
            let mut out = Vec::new();
            for p in &inside {
                let src = staging.join(&base).join(p);
                if is_loose(p) {
                    out.push((src, Path::new(loose_dir).join(p)));
                } else if p.components().count() > 1 && (known(&first(p)) || (roots.is_empty() && !is_reading(p))) {
                    out.push((src, p.to_path_buf()));
                }
            }
            return Ok(out);
        }
        match folders.as_slice() {
            [only] if !inside.iter().any(|p| is_loose(p)) => base.push(only),
            _ => return Err("I can't tell where this mod's files go, so I haven't changed anything. Follow the install steps on the mod's page.".into()),
        }
    }
}

fn layout_drop(file: &Path, staging: &Path, found: &[PathBuf], allowed: &[&str], marker: Option<&str>, strict: bool) -> Result<Vec<(PathBuf, PathBuf)>, String> {
    let is_marker = |p: &Path| marker.is_some_and(|m| p.as_os_str().eq_ignore_ascii_case(m));
    if found.iter().any(|p| is_marker(p)) {
        if extension(file) != "zip" {
            return Err("This mod has to stay a .zip file for the game to load it. Download the .zip version.".into());
        }
        let name = if strict { strict_name(file)? } else { file_name(file) };
        return Ok(vec![(file.to_path_buf(), name.into())]);
    }
    let mut out: Vec<(PathBuf, PathBuf)> = Vec::new();
    for p in found {
        let src = staging.join(p);
        let nested_mod = extension(p) == "zip" && marker.is_some_and(|m| zip_has(&src, m));
        if allowed.contains(&extension(p).as_str()) || nested_mod {
            let name = PathBuf::from(if strict { strict_name(p)? } else { file_name(p) });
            if out.iter().any(|(_, n)| n.as_os_str().eq_ignore_ascii_case(&name)) {
                return Err("This download holds several versions of the same mod. Unpack it and choose the one you want.".into());
            }
            out.push((src, name));
        }
    }
    if out.is_empty() {
        return Err("I didn't find a mod for this game in that file. Check that you downloaded it for the right game.".into());
    }
    Ok(out)
}

/// Undo renames made by browsers ("Mod (1).zip") and Nexus ("Mod-12-1-0-1732314696.zip").
fn strict_name(file: &Path) -> Result<String, String> {
    let stem = title_from(file);
    let clean: String = stem.chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '_' }).collect();
    if !clean.starts_with(|c: char| c.is_ascii_alphabetic()) {
        return Err("The game won't load a mod whose file name doesn't start with a letter. Rename the file and try again.".into());
    }
    Ok(format!("{clean}.zip"))
}

pub fn title_from(file: &Path) -> String {
    let mut s = file.file_stem().unwrap_or_default().to_string_lossy().trim().to_string();
    if let Some((head, tail)) = s.rsplit_once('(') {
        if tail.strip_suffix(')').is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())) && !head.trim().is_empty() {
            s = head.trim().to_string();
        }
    }
    // Nexus adds "-<mod id>-<version>-<upload time>".
    let parts: Vec<&str> = s.split('-').collect();
    let digits = |p: &str| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit());
    if parts.len() >= 3 && digits(parts[parts.len() - 1]) && parts[parts.len() - 1].len() >= 9 {
        if let Some(i) = (1..parts.len() - 1).find(|i| digits(parts[*i])) {
            s = parts[..i].join("-").trim().to_string();
        }
    }
    s
}

/// Nexus names files "Mod-107-1-39-2-1764000000.zip" and Thunderstore "Author-Mod-1.2.3.zip".
fn known_as(file: &Path, origin: &Origin) -> Known {
    let stem = file.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let stem = stem.rsplit_once(" (").filter(|(_, n)| n.trim_end_matches(')').bytes().all(|b| b.is_ascii_digit())).map_or(stem.clone(), |(s, _)| s.to_string());
    let parts: Vec<&str> = stem.split('-').collect();
    let digits = |p: &str| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit());
    let last = parts.len() - 1;
    match origin {
        Origin::Trusted("Nexus Mods") if last >= 2 && digits(parts[last]) && parts[last].len() >= 9 => match (1..last).find(|i| digits(parts[*i])) {
            Some(i) => Known { page: format!("nexus:{}", parts[i]), version: parts[i + 1..last].join("."), stamp: parts[last].parse().unwrap_or(0) },
            None => Known::default(),
        },
        Origin::Trusted("Thunderstore") if last == 2 && parts[2].split('.').count() == 3 && parts[2].split('.').all(digits) => {
            let plain = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
            if plain(parts[0]) && plain(parts[1]) { Known { page: format!("thunderstore:{}/{}", parts[0], parts[1]), version: parts[2].into(), stamp: 0 } } else { Known::default() }
        }
        _ => Known::default(),
    }
}

fn is_reading(p: &Path) -> bool {
    ["txt", "md", "url", "pdf", "png", "jpg", "jpeg"].contains(&extension(p).as_str())
}
fn extension(p: &Path) -> String {
    p.extension().unwrap_or_default().to_string_lossy().to_lowercase()
}
fn first(p: &Path) -> String {
    p.components().next().map(|c| c.as_os_str().to_string_lossy().into_owned()).unwrap_or_default()
}

// ---------------------------------------------------------------- unpacking and checking

pub fn unzip(file: &Path, to: &Path) -> Result<(), String> {
    let bad = |e: &dyn std::fmt::Display| format!("Couldn't open that archive. Try downloading it again. ({e})");
    let mut zip = zip::ZipArchive::new(File::open(file).map_err(|e| bad(&e))?).map_err(|e| bad(&e))?;
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).map_err(|e| bad(&e))?;
        if entry.is_symlink() {
            return Err("This archive contains links to other places on your PC, so I won't install it.".into());
        }
        let rel = entry.enclosed_name().filter(|p| safe_relative(p));
        let Some(rel) = rel else {
            return Err("This archive tries to write outside its own folder, so I won't install it.".into());
        };
        let dest = to.join(rel);
        if entry.is_dir() {
            fs::create_dir_all(&dest).map_err(|e| bad(&e))?;
            continue;
        }
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent).map_err(|e| bad(&e))?;
        }
        let mut out = File::create(&dest).map_err(|e| bad(&e))?;
        io::copy(&mut entry, &mut out).map_err(|e| bad(&e))?;
    }
    Ok(())
}

/// Windows includes tar.exe, which also reads .7z and .rar and refuses paths that climb out.
fn untar(file: &Path, to: &Path) -> Result<(), String> {
    let out = Command::new(env_path("SystemRoot").join(r"System32\tar.exe"))
        .arg("-xf").arg(file).arg("-C").arg(to)
        .creation_flags(NO_WINDOW)
        .output()
        .map_err(|e| format!("Couldn't start Windows' unpacking tool: {e}"))?;
    if out.status.success() {
        return Ok(());
    }
    let why = String::from_utf8_lossy(&out.stderr);
    Err(format!("Windows couldn't unpack that file. Try the .zip version if there is one. ({})", why.lines().next().unwrap_or("no details")))
}

fn zip_has(file: &Path, name: &str) -> bool {
    File::open(file).ok().and_then(|f| zip::ZipArchive::new(f).ok()).is_some_and(|z| z.file_names().flatten().any(|n| n.eq_ignore_ascii_case(name)))
}

pub fn safe_relative(p: &Path) -> bool {
    let normal = p.components().all(|c| matches!(c, Component::Normal(n) if !n.to_string_lossy().contains(':')));
    normal && p.components().next().is_some()
}

/// Every file under `dir`, as relative paths. Refuses links, which could point anywhere.
pub fn files_in(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let mut out = Vec::new();
    let mut todo = vec![dir.to_path_buf()];
    while let Some(d) = todo.pop() {
        for entry in fs::read_dir(&d).map_err(|e| format!("Couldn't read the unpacked files: {e}"))? {
            let path = entry.map_err(|e| e.to_string())?.path();
            let meta = fs::symlink_metadata(&path).map_err(|e| format!("Couldn't read the unpacked files: {e}"))?;
            if meta.file_attributes() & REPARSE_POINT != 0 {
                return Err("This archive contains links to other places on your PC, so I won't install it.".into());
            }
            if meta.is_dir() {
                todo.push(path);
            } else {
                out.push(path.strip_prefix(dir).unwrap().to_path_buf());
            }
        }
    }
    out.sort();
    Ok(out)
}

pub fn antivirus(file: &Path) -> Result<Scan, String> {
    let tool = env_path("ProgramFiles").join(r"Windows Defender\MpCmdRun.exe");
    let run = Command::new(tool)
        .args(["-Scan", "-ScanType", "3", "-DisableRemediation", "-File"])
        .arg(file)
        .creation_flags(NO_WINDOW)
        .output();
    match run {
        Ok(o) => verdict(o.status.code(), &String::from_utf8_lossy(&o.stdout)),
        Err(_) => Ok(Scan::Skipped("Windows Defender isn't available".into())),
    }
}

/// Defender exits with 2 both for a threat and for its own failures. Only failures print an "hr =" code,
/// and that part is the same in every language. When in doubt, treat it as a threat.
fn verdict(code: Option<i32>, output: &str) -> Result<Scan, String> {
    match code {
        Some(0) => Ok(Scan::Clean),
        Some(2) if !output.contains("hr =") => {
            Err("Windows Defender found a threat in this file, so I won't install it. Delete the download.".into())
        }
        _ => Ok(Scan::Skipped("Windows Defender couldn't scan this file".into())),
    }
}

// ---------------------------------------------------------------- step 2: install

pub fn install(data: &Path, state: &Mutex<State>, game_id: &str, plan: &Plan) -> Result<String, String> {
    let mut state = state.lock().unwrap_or_else(|e| e.into_inner());
    let mut record = InstalledMod {
        id: unique(),
        game_id: game_id.into(),
        name: plan.name.clone(),
        source: match &plan.origin { Origin::Trusted(s) => s.to_string(), Origin::Untrusted(host) => host.clone(), Origin::Unknown => "Unknown source".into() },
        root: plan.root.clone(),
        installed_at: now(),
        project: plan.project.clone(),
        page: plan.known.page.clone(),
        version: plan.known.version.clone(),
        stamp: plan.known.stamp,
        ..Default::default()
    };
    for (src, rel) in &plan.files {
        if !safe_relative(rel) {
            return Err("This mod has an unsafe file name, so I won't install it.".into());
        }
        let dest = plan.root.join(rel);
        if dest.is_dir() {
            return Err(format!("The game has a folder where this mod wants a file: {}", rel.display()));
        }
        let hash = hash_of(src).map_err(|e| format!("Couldn't read the mod: {e}"))?;
        record.files.push(ModFile { rel: rel.clone(), hash, had_original: dest.exists() });
    }
    record.new_dirs = missing_dirs(&plan.root, plan.files.iter().map(|(_, rel)| rel));

    state.mods.push(record.clone());
    if let Err(e) = state.save(data) {
        state.mods.pop();
        return Err(format!("Couldn't save the install record, so nothing was changed: {e}"));
    }
    match copy_all(data, &plan.files, &record) {
        Ok(()) => Ok(record.name),
        Err(e) => {
            let left = take_out(data, &record);
            if left.is_empty() {
                state.mods.retain(|m| m.id != record.id);
                let _ = fs::remove_dir_all(data.join("backups").join(&record.id));
            }
            let _ = state.save(data);
            let undone = if left.is_empty() { "Everything was put back." } else { "Some files couldn't be put back. Close the game and remove the mod from the Installed tab." };
            Err(format!("Couldn't install {}: {e}. {undone}", record.name))
        }
    }
}

fn copy_all(data: &Path, files: &[(PathBuf, PathBuf)], record: &InstalledMod) -> io::Result<()> {
    let root = &record.root;
    fs::create_dir_all(root)?;
    let real_root = fs::canonicalize(root)?;
    let backups = data.join("backups").join(&record.id);
    // Back up first, so a full disk is noticed before the game is touched.
    for f in record.files.iter().filter(|f| f.had_original && files.iter().any(|(_, rel)| *rel == f.rel)) {
        copy_whole(&root.join(&f.rel), &backups.join(&f.rel))?;
    }
    for (src, rel) in files {
        let dest = root.join(rel);
        let parent = dest.parent().unwrap_or(root);
        fs::create_dir_all(parent)?;
        if !fs::canonicalize(parent)?.starts_with(&real_root) {
            return Err(io::Error::other(format!("{} leads outside the game folder", rel.display())));
        }
        copy_whole(src, &dest)?;
    }
    Ok(())
}

/// Copies next to the destination and then swaps it in, so no half-written file is ever left behind.
fn copy_whole(src: &Path, dest: &Path) -> io::Result<()> {
    if let Some(p) = dest.parent() {
        fs::create_dir_all(p)?;
    }
    let mut tmp = dest.as_os_str().to_os_string();
    tmp.push(".gamedock-tmp");
    let tmp = PathBuf::from(tmp);
    let result = io::copy(&mut File::open(src)?, &mut File::create(&tmp)?).and_then(|_| fs::rename(&tmp, dest));
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

fn missing_dirs<'a>(root: &Path, rels: impl Iterator<Item = &'a PathBuf>) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    for rel in rels {
        for dir in root.join(rel).ancestors().skip(1).take_while(|d| d.starts_with(root)) {
            if !dir.exists() && !out.iter().any(|d| d == dir) {
                out.push(dir.to_path_buf());
            }
        }
    }
    out.sort_by_key(|d| d.components().count());
    out
}

// ---------------------------------------------------------------- step 3: remove

/// Removes a mod. Returns files left alone because something else has changed them since.
/// `folder_now` is where this game keeps mods today, in case the game was moved to another drive.
pub fn remove(data: &Path, state: &Mutex<State>, mod_id: &str, folder_now: Option<&Path>) -> Result<(String, Vec<PathBuf>), String> {
    let mut state = state.lock().unwrap_or_else(|e| e.into_inner());
    let at = state.mods.iter().position(|m| m.id == mod_id).ok_or("That mod is already gone.")?;
    let mut record = state.mods[at].clone();
    // The game has nothing from a mod that is switched off.
    if record.off {
        state.mods.remove(at);
        state.save(data).map_err(|e| format!("Couldn't save the list, so nothing was changed: {e}"))?;
        forget_copies(data, &record.id);
        return Ok((record.name, vec![]));
    }
    reach(&mut record, folder_now)?;
    if let Some(later) = on_top(&state.mods, at) {
        return Err(format!("{later} was installed on top of this mod. Remove {later} first."));
    }
    let left = take_out(data, &record);
    let stuck: Vec<&PathBuf> = left.iter().filter(|l| l.1).map(|l| &l.0).collect();
    if let Some(f) = stuck.first() {
        return Err(format!("Couldn't finish removing {}. Close the game and try again. Stuck on {}", record.name, f.display()));
    }
    state.mods.remove(at);
    state.save(data).map_err(|e| format!("The mod was removed, but the list couldn't be saved: {e}"))?;
    let left: Vec<PathBuf> = left.into_iter().map(|l| l.0).collect();
    if left.is_empty() {
        forget_copies(data, &record.id);
    }
    Ok((record.name, left))
}

fn forget_copies(data: &Path, id: &str) {
    for kind in ["backups", "off"] {
        let _ = fs::remove_dir_all(data.join(kind).join(id));
    }
}

/// Follows a game that was moved to another folder since the mod went in.
fn reach(record: &mut InstalledMod, folder_now: Option<&Path>) -> Result<(), String> {
    if record.root.is_dir() {
        return Ok(());
    }
    let Some(moved) = folder_now.filter(|d| d.is_dir()) else {
        return Err(format!("Can't reach {}. If it's on another drive, connect it and try again.", record.root.display()));
    };
    record.new_dirs = record.new_dirs.iter().filter_map(|d| Some(moved.join(d.strip_prefix(&record.root).ok()?))).collect();
    record.root = moved.to_path_buf();
    Ok(())
}

/// The name of a mod that went in later and shares a file with this one.
fn on_top(mods: &[InstalledMod], at: usize) -> Option<String> {
    let low = |f: &ModFile| f.rel.to_string_lossy().to_lowercase();
    let mine: Vec<String> = mods[at].files.iter().map(low).collect();
    let later = mods[at + 1..].iter().find(|m| !m.off && m.game_id == mods[at].game_id && m.files.iter().any(|f| mine.contains(&low(f))));
    later.map(|m| m.name.clone())
}

// ---------------------------------------------------------------- switching mods off and on

/// Switches a mod off or on. While it is off its files wait in OneLobby's folder and the game's own are back.
pub fn set_on(data: &Path, state: &Mutex<State>, mod_id: &str, on: bool, folder_now: Option<&Path>) -> Result<String, String> {
    let mut state = state.lock().unwrap_or_else(|e| e.into_inner());
    let at = state.mods.iter().position(|m| m.id == mod_id).ok_or("That mod is already gone.")?;
    let mut record = state.mods[at].clone();
    if record.off != on {
        return Ok(record.name);
    }
    reach(&mut record, folder_now)?;
    let store = data.join("off").join(&record.id);
    let unsaved = |e: io::Error| format!("The list of mods couldn't be saved: {e}");
    if !on {
        if let Some(later) = on_top(&state.mods, at) {
            return Err(format!("{later} was installed on top of this mod. Switch {later} off first."));
        }
        // Copy everything out before the game is touched. A file someone edited stays where it is.
        for f in &record.files {
            let from = record.root.join(&f.rel);
            if hash_of(&from).ok().as_ref() == Some(&f.hash) {
                copy_whole(&from, &store.join(&f.rel)).map_err(|e| format!("Couldn't set the mod's files aside, so nothing was changed: {e}"))?;
            }
        }
        let left = take_out(data, &record);
        if let Some((file, _)) = left.iter().find(|l| l.1) {
            return Err(format!("Couldn't finish switching {} off. Close the game and try again. Stuck on {}", record.name, file.display()));
        }
        record.off = true;
        let name = record.name.clone();
        state.mods[at] = record;
        state.save(data).map_err(unsaved)?;
        return Ok(name);
    }
    let mut files = Vec::new();
    for f in &mut record.files {
        let (from, to) = (store.join(&f.rel), record.root.join(&f.rel));
        if from.is_file() {
            f.had_original = to.exists();
            files.push((from, f.rel.clone()));
        } else if !to.exists() {
            return Err(format!("Some files of {} are missing. Remove it and install it again.", record.name));
        }
    }
    record.new_dirs = missing_dirs(&record.root, files.iter().map(|(_, rel)| rel));
    record.off = false;
    let before = state.mods.clone();
    // It goes in last, so it now sits on top of the others.
    state.mods.remove(at);
    state.mods.push(record.clone());
    if let Err(e) = state.save(data) {
        state.mods = before;
        return Err(format!("Couldn't save the list, so nothing was changed: {e}"));
    }
    match copy_all(data, &files, &record) {
        Ok(()) => {
            let _ = fs::remove_dir_all(&store);
            Ok(record.name)
        }
        Err(e) => {
            if !take_out(data, &record).iter().any(|l| l.1) {
                state.mods = before;
            }
            let _ = state.save(data);
            Err(format!("Couldn't switch {} on: {e}. Close the game and try again.", record.name))
        }
    }
}

/// Installs a mod in place of an older version of itself, if there is one. The old one only goes
/// for good once the new one is in.
pub fn install_newer(data: &Path, state: &Mutex<State>, game_id: &str, plan: &Plan, folder_now: Option<&Path>) -> Result<String, String> {
    let same = |m: &&InstalledMod| {
        // One page can hold several files that belong together, so the name has to match as well.
        let page = !plan.known.page.is_empty() && m.page == plan.known.page && m.name.eq_ignore_ascii_case(&plan.name);
        m.game_id == game_id && (page || (!plan.project.is_empty() && m.project == plan.project))
    };
    let old = state.lock().unwrap_or_else(|e| e.into_inner()).mods.iter().find(same).map(|m| (m.id.clone(), m.off));
    let Some((old, was_off)) = old else { return install(data, state, game_id, plan) };
    set_on(data, state, &old, false, folder_now)?;
    match install(data, state, game_id, plan) {
        Ok(name) => {
            remove(data, state, &old, folder_now)?;
            Ok(name)
        }
        Err(e) => {
            if !was_off {
                set_on(data, state, &old, true, folder_now).map_err(|e2| format!("{e} The old version is switched off: {e2}"))?;
            }
            Err(e)
        }
    }
}

/// Puts the game back. Returns (file, true if an error stopped us / false if deliberately kept).
fn take_out(data: &Path, record: &InstalledMod) -> Vec<(PathBuf, bool)> {
    let backups = data.join("backups").join(&record.id);
    let mut left = Vec::new();
    for f in &record.files {
        let (dest, backup) = (record.root.join(&f.rel), backups.join(&f.rel));
        let current = match hash_of(&dest) {
            Ok(h) => Some(h),
            Err(e) if e.kind() == io::ErrorKind::NotFound => None,
            Err(_) => {
                left.push((f.rel.clone(), true));
                continue;
            }
        };
        let ours = current.as_ref() == Some(&f.hash);
        let done = if f.had_original {
            if ours || current.is_none() {
                if backup.is_file() { copy_whole(&backup, &dest) } else if ours { left.push((f.rel.clone(), false)); continue } else { Ok(()) }
            } else {
                // Changed since: a game update, or we never got as far as replacing it.
                if !backup.is_file() || hash_of(&backup).ok() == current { continue }
                left.push((f.rel.clone(), false));
                continue;
            }
        } else if ours {
            fs::remove_file(&dest)
        } else {
            if current.is_some() {
                left.push((f.rel.clone(), false));
            }
            continue;
        };
        if done.is_err() {
            left.push((f.rel.clone(), true));
        }
    }
    for dir in record.new_dirs.iter().rev() {
        let _ = fs::remove_dir(dir); // only succeeds when empty
    }
    left
}

fn hash_of(file: &Path) -> io::Result<String> {
    let mut f = File::open(file)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1 << 18];
    loop {
        match f.read(&mut buf)? {
            0 => break,
            n => hasher.update(&buf[..n]),
        }
    }
    Ok(hasher.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    struct Lab {
        dir: PathBuf,
        state: Mutex<State>,
    }
    impl Lab {
        fn new(tag: &str) -> Lab {
            let dir = std::env::temp_dir().join(format!("gamedock-{tag}-{}", unique()));
            for d in ["data", "game\\archive\\pc", "home"] {
                fs::create_dir_all(dir.join(d)).unwrap();
            }
            fs::write(dir.join("game\\archive\\pc\\base.txt"), "original").unwrap();
            Lab { dir, state: Mutex::new(State::default()) }
        }
        fn data(&self) -> PathBuf { self.dir.join("data") }
        fn zip(&self, name: &str, files: &[(&str, &str)]) -> PathBuf {
            let path = self.dir.join(name);
            let mut z = zip::ZipWriter::new(File::create(&path).unwrap());
            for (n, body) in files {
                z.start_file(*n, zip::write::SimpleFileOptions::default()).unwrap();
                z.write_all(body.as_bytes()).unwrap();
            }
            z.finish().unwrap();
            path
        }
        fn cyberpunk(&self) -> Target {
            Target::GameFolder { dir: self.dir.join("game"), roots: &["archive", "r6"], loose: &["archive"], loose_dir: r"archive\pc\mod" }
        }
        fn farming(&self) -> Target {
            Target::DropIn { dir: self.dir.join("home\\mods"), needs: self.dir.join("home"), ext: &[], marker: Some("modDesc.xml"), strict_names: true }
        }
        fn put(&self, file: &Path, target: &Target) -> Result<String, String> {
            let plan = prepare(&self.data(), file, target, None)?;
            install(&self.data(), &self.state, "g", &plan)
        }
        fn id(&self, i: usize) -> String { self.state.lock().unwrap().mods[i].id.clone() }
        /// Every file under the game folder with its contents.
        fn snapshot(&self) -> Vec<(PathBuf, Vec<u8>)> {
            files_in(&self.dir.join("game")).unwrap().into_iter().map(|p| (p.clone(), fs::read(self.dir.join("game").join(p)).unwrap())).collect()
        }
    }
    impl Drop for Lab {
        fn drop(&mut self) { let _ = fs::remove_dir_all(&self.dir); }
    }

    #[test]
    fn stalker_mods_land_where_the_game_looks() {
        let list = |l: &[&str]| l.iter().map(PathBuf::from).collect::<Vec<_>>();
        let lay_in = |game: &str, l: &[&str]| layout_stalker(Path::new("s"), &list(l), Path::new(game), &["Stalker2"], &["pak", "ucas", "utoc", "sig"], r"Stalker2\Content\Paks\~mods", "Mod").map(|v| v.into_iter().map(|f| f.1).collect::<Vec<_>>());
        let lay = |l: &[&str]| lay_in("g", l);
        let mods = |n: &str| Path::new(r"Stalker2\Content\Paks\~mods").join(n);
        assert!(lay(&["R/PS5/NewContent/PS5/Stalker2/Mods/I/Content/Paks/PS5/a.pak"]).unwrap_err().contains("consoles"));
        assert!(lay(&["LogicMods/a.pak"]).unwrap_err().contains("UE4SS"));
        // Made with the official kit: the Windows files keep their folders, the rest stays out.
        let kit = ["M/Windows/NewContent/Windows/Manifest.txt", "M/Windows/NewContent/Windows/Stalker2/Mods/M/Content/Paks/Windows/a.pak", "M/Windows/NewContent/Windows/Stalker2/Mods/M/Content/Paks/Windows/a.ucas", "M/XSX/NewContent/XSX/a.pak"];
        assert_eq!(lay(&kit).unwrap(), [mods(kit[1]), mods(kit[2])]);
        assert_eq!(lay_in(&"g".repeat(150), &kit).unwrap(), [mods("Mod/a.pak"), mods("Mod/a.ucas")], "very long paths are shortened");
        assert_eq!(lay(&["Mod_P.pak", "Mod_P.ucas", "readme.txt"]).unwrap(), [mods("Mod_P.pak"), mods("Mod_P.ucas")]);
        assert_eq!(lay(&["~mods/Mod_P.pak"]).unwrap(), [mods("Mod_P.pak")]);
        assert_eq!(lay(&["My Mod/Stalker2/Content/Paks/~mods/Mod_P.pak"]).unwrap(), [mods("Mod_P.pak")]);
        assert!(lay(&["Fast/Mod_P.pak", "Slow/Mod_P.pak"]).is_err(), "two versions to choose from");
    }

    #[test]
    fn mods_switch_off_and_on_again() {
        let top = std::env::temp_dir().join(format!("gamedock-switch-{}", std::process::id()));
        let _ = fs::remove_dir_all(&top);
        let (data, game) = (top.join("data"), top.join("game"));
        let put = |p: PathBuf, text: &str| {
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, text).unwrap();
        };
        let get = |p: &str| fs::read_to_string(game.join(p)).ok();
        put(game.join("a.dll"), "original");
        let state = Mutex::new(State::default());
        let plan = |name: &str, version: &str, files: &[(&str, &str)]| {
            let from = top.join("mods").join(name).join(version);
            let files = files.iter().map(|(rel, text)| { put(from.join(rel), text); (from.join(rel), PathBuf::from(rel)) }).collect();
            let known = Known { page: "nexus:1".into(), version: version.into(), stamp: 1 };
            Plan { known, ..finish(name.into(), Origin::Trusted("Nexus Mods"), Scan::Clean, game.clone(), files, 0, None) }
        };
        let id = |n: usize| state.lock().unwrap().mods[n].id.clone();
        let switch = |id: &str, on| set_on(&data, &state, id, on, None);

        install(&data, &state, "g", &plan("One", "1", &[("a.dll", "one"), (r"new\b.ini", "settings"), (r"new\c.dll", "c")])).unwrap();
        let one = id(0);
        switch(&one, false).unwrap();
        assert_eq!((get("a.dll").as_deref(), game.join("new").exists()), (Some("original"), false));
        switch(&one, false).unwrap(); // again changes nothing
        switch(&one, true).unwrap();
        assert_eq!((get("a.dll").as_deref(), get(r"new\c.dll").as_deref()), (Some("one"), Some("c")));

        // Settings that someone edited survive.
        put(game.join(r"new\b.ini"), "edited");
        switch(&one, false).unwrap();
        assert_eq!((get(r"new\b.ini").as_deref(), get(r"new\c.dll")), (Some("edited"), None));
        switch(&one, true).unwrap();
        assert_eq!((get(r"new\b.ini").as_deref(), get(r"new\c.dll").as_deref()), (Some("edited"), Some("c")));

        // A mod on top has to go off first. Switched off, it no longer stands in the way.
        install(&data, &state, "g", &plan("Two", "1", &[("a.dll", "two")])).unwrap();
        let two = id(1);
        assert!(switch(&one, false).unwrap_err().contains("Two"));
        switch(&two, false).unwrap();
        switch(&one, false).unwrap();
        assert_eq!(get("a.dll").as_deref(), Some("original"));
        switch(&two, true).unwrap();
        switch(&one, true).unwrap();
        assert_eq!((get("a.dll").as_deref(), id(1) == one), (Some("one"), true), "the last one switched on wins");
        switch(&one, false).unwrap();
        assert_eq!(get("a.dll").as_deref(), Some("two"));
        remove(&data, &state, &one, None).unwrap();
        assert!(!data.join("off").join(&one).exists());

        // A newer version takes the old one's place, and a failed one doesn't.
        install_newer(&data, &state, "g", &plan("Two", "2", &[("a.dll", "two new"), ("d.dll", "d")]), None).unwrap();
        assert_eq!((state.lock().unwrap().mods.len(), get("a.dll").as_deref()), (1, Some("two new")));
        fs::create_dir_all(game.join("folder")).unwrap();
        assert!(install_newer(&data, &state, "g", &plan("Two", "3", &[("folder", "x")]), None).is_err());
        assert_eq!((state.lock().unwrap().mods.len(), get("a.dll").as_deref()), (1, Some("two new")));
        install_newer(&data, &state, "g", &plan("Two extra", "1", &[("e.dll", "e")]), None).unwrap();
        assert_eq!(state.lock().unwrap().mods.len(), 2, "another file from the same page stays beside it");
        let (a, b) = (id(0), id(1));
        remove(&data, &state, &b, None).unwrap();
        remove(&data, &state, &a, None).unwrap();
        assert_eq!((get("a.dll").as_deref(), get("d.dll")), (Some("original"), None));
        fs::remove_dir_all(&top).unwrap();
    }

    #[test]
    fn file_names_tell_where_a_mod_is_from() {
        let of = |name: &str, site: &'static str| known_as(Path::new(name), &Origin::Trusted(site));
        assert_eq!(of("Cyber Engine Tweaks-107-1-39-2-1764000000.zip", "Nexus Mods"), Known { page: "nexus:107".into(), version: "1.39.2".into(), stamp: 1_764_000_000 });
        assert_eq!(of("Half-Life-9-1-1700000000 (1).7z", "Nexus Mods").page, "nexus:9");
        assert_eq!(of("denikson-BepInExPack_Valheim-5.4.2333.zip", "Thunderstore"), Known { page: "thunderstore:denikson/BepInExPack_Valheim".into(), version: "5.4.2333".into(), stamp: 0 });
        for (name, site) in [("plain.zip", "Nexus Mods"), ("a-b.zip", "Thunderstore"), ("a-..-1.2.3.zip", "Thunderstore"), ("Mod-1-2-1764000000.zip", "GameBanana"), ("", "Nexus Mods")] {
            assert_eq!(of(name, site), Known::default(), "{name}");
        }
    }

    #[test]
    fn install_then_remove_restores_the_game_exactly() {
        let lab = Lab::new("round");
        let before = lab.snapshot();
        let z = lab.zip("Cool Mod-12-1-0-1732314696.zip", &[("Wrap/archive/pc/base.txt", "modded"), ("Wrap/r6/scripts/a.reds", "x"), ("Wrap/readme.txt", "hi")]);
        let plan = prepare(&lab.data(), &z, &lab.cyberpunk(), None).unwrap();
        assert_eq!((plan.name.as_str(), plan.replaces.len(), plan.skipped), ("Cool Mod", 1, 1));
        install(&lab.data(), &lab.state, "g", &plan).unwrap();
        assert_eq!(fs::read_to_string(lab.dir.join("game\\archive\\pc\\base.txt")).unwrap(), "modded");
        // The record must survive a restart.
        assert_eq!(State::load(&lab.data()).unwrap().0.mods.len(), 1);
        let (_, left) = remove(&lab.data(), &lab.state, &lab.id(0), None).unwrap();
        assert!(left.is_empty());
        assert_eq!(lab.snapshot(), before);
        assert!(!lab.dir.join("game\\r6").exists(), "empty folders should go too");
        drop(plan);
        assert_eq!(fs::read_dir(lab.data().join("staging")).unwrap().count(), 0);
    }

    #[test]
    fn loose_files_go_to_the_mod_folder() {
        let lab = Lab::new("loose");
        lab.put(&lab.zip("a.zip", &[("car.archive", "1"), ("notes.txt", "2")]), &lab.cyberpunk()).unwrap();
        assert!(lab.dir.join("game\\archive\\pc\\mod\\car.archive").is_file());
        assert!(!lab.dir.join("game\\notes.txt").exists());
    }

    #[test]
    fn stacked_mods_come_off_in_order() {
        let lab = Lab::new("stack");
        let before = lab.snapshot();
        lab.put(&lab.zip("one.zip", &[("archive/pc/base.txt", "1")]), &lab.cyberpunk()).unwrap();
        lab.put(&lab.zip("two.zip", &[("ARCHIVE/pc/BASE.txt", "2")]), &lab.cyberpunk()).unwrap();
        let e = remove(&lab.data(), &lab.state, &lab.id(0), None).unwrap_err();
        assert!(e.contains("two"), "{e}");
        remove(&lab.data(), &lab.state, &lab.id(1), None).unwrap();
        assert_eq!(fs::read_to_string(lab.dir.join("game\\archive\\pc\\base.txt")).unwrap(), "1");
        remove(&lab.data(), &lab.state, &lab.id(0), None).unwrap();
        assert_eq!(lab.snapshot(), before);
    }

    #[test]
    fn files_updated_by_the_game_are_left_alone() {
        let lab = Lab::new("update");
        lab.put(&lab.zip("m.zip", &[("archive/pc/base.txt", "mod"), ("r6/x.txt", "mod")]), &lab.cyberpunk()).unwrap();
        fs::write(lab.dir.join("game\\archive\\pc\\base.txt"), "game update").unwrap();
        let (_, left) = remove(&lab.data(), &lab.state, &lab.id(0), None).unwrap();
        assert_eq!(left.len(), 1);
        assert_eq!(fs::read_to_string(lab.dir.join("game\\archive\\pc\\base.txt")).unwrap(), "game update");
        assert!(!lab.dir.join("game\\r6").exists());
    }

    #[test]
    fn a_locked_file_undoes_the_whole_install() {
        use std::os::windows::fs::OpenOptionsExt;
        let lab = Lab::new("locked");
        fs::write(lab.dir.join("game\\archive\\z.txt"), "in use").unwrap();
        let before = lab.snapshot();
        let z = lab.zip("m.zip", &[("archive/pc/base.txt", "mod"), ("archive/z.txt", "mod"), ("r6/n.txt", "mod")]);
        // Readable but not replaceable, like a file the running game holds open.
        let hold = fs::OpenOptions::new().read(true).share_mode(1).open(lab.dir.join("game\\archive\\z.txt")).unwrap();
        let e = lab.put(&z, &lab.cyberpunk()).unwrap_err();
        assert!(e.contains("put back"), "{e}");
        drop(hold);
        assert_eq!(lab.snapshot(), before);
        assert!(lab.state.lock().unwrap().mods.is_empty());
    }

    #[test]
    fn unsafe_or_unclear_archives_change_nothing() {
        let lab = Lab::new("unsafe");
        let before = lab.snapshot();
        for (i, name) in ["../evil.txt", "archive/../../evil.txt", "C:/evil.txt", "archive/a.txt:hidden"].iter().enumerate() {
            let z = lab.zip(&format!("bad{i}.zip"), &[(name, "x")]);
            assert!(lab.put(&z, &lab.cyberpunk()).is_err(), "{name}");
        }
        assert!(lab.put(&lab.zip("odd.zip", &[("foo/a.txt", "x"), ("bar/b.txt", "y")]), &lab.cyberpunk()).is_err());
        assert!(lab.put(&lab.zip("none.zip", &[]), &lab.cyberpunk()).is_err());
        fs::write(lab.dir.join("broken.zip"), "not a zip").unwrap();
        assert!(lab.put(&lab.dir.join("broken.zip"), &lab.cyberpunk()).is_err());
        assert_eq!(lab.snapshot(), before);
        assert!(!lab.dir.join("evil.txt").exists());
    }

    #[test]
    fn mods_from_unknown_sites_are_always_shown_first() {
        let lab = Lab::new("origin");
        let z = lab.zip("m.zip", &[("archive/a.txt", "x")]);
        let zone = PathBuf::from(format!("{}:Zone.Identifier", z.display()));
        fs::write(&zone, "[ZoneTransfer]\r\nZoneId=3\r\nHostUrl=https://free-mods.example/m.zip\r\n").unwrap();
        let mut plan = prepare(&lab.data(), &z, &lab.cyberpunk(), None).unwrap();
        plan.scan = Scan::Clean;
        assert_eq!(plan.origin, Origin::Untrusted("free-mods.example".into()));
        assert!(!plan.is_plain(), "never installs by itself");
        fs::write(&zone, "[ZoneTransfer]\r\nZoneId=3\r\nHostUrl=https://cf-files.nexusmods.com/m.zip\r\n").unwrap();
        assert_eq!(prepare(&lab.data(), &z, &lab.cyberpunk(), None).unwrap().origin, Origin::Trusted("Nexus Mods"));
    }

    #[test]
    fn farming_mods_stay_zipped_with_a_valid_name() {
        let lab = Lab::new("farm");
        lab.put(&lab.zip("FS25_Barn (1).zip", &[("modDesc.xml", "<a/>"), ("barn.i3d", "x")]), &lab.farming()).unwrap();
        assert!(lab.dir.join("home\\mods\\FS25_Barn.zip").is_file());
        // A pack that holds the real mod inside.
        let inner = fs::read(lab.dir.join("home\\mods\\FS25_Barn.zip")).unwrap();
        let pack = lab.dir.join("Pack.zip");
        let mut z = zip::ZipWriter::new(File::create(&pack).unwrap());
        z.start_file("FS25_Other.zip", zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(&inner).unwrap();
        z.finish().unwrap();
        lab.put(&pack, &lab.farming()).unwrap();
        assert!(lab.dir.join("home\\mods\\FS25_Other.zip").is_file());
        assert!(lab.put(&lab.zip("no.zip", &[("a.txt", "x")]), &lab.farming()).is_err());
    }

    #[test]
    fn seven_zip_files_unpack() {
        let lab = Lab::new("7z");
        fs::create_dir_all(lab.dir.join("src\\r6")).unwrap();
        fs::write(lab.dir.join("src\\r6\\a.reds"), "x").unwrap();
        let ok = Command::new(r"C:\Windows\System32\tar.exe").args(["--format=7zip", "-cf"]).arg(lab.dir.join("m.7z")).arg("-C").arg(lab.dir.join("src")).arg("r6").status().unwrap();
        assert!(ok.success());
        lab.put(&lab.dir.join("m.7z"), &lab.cyberpunk()).unwrap();
        assert!(lab.dir.join("game\\r6\\a.reds").is_file());
    }

    #[test]
    fn mods_can_be_removed_after_the_game_moves() {
        let lab = Lab::new("moved");
        let before = lab.snapshot();
        lab.put(&lab.zip("m.zip", &[("archive/pc/base.txt", "mod"), ("r6/a/n.txt", "mod")]), &lab.cyberpunk()).unwrap();
        let (old, new) = (lab.dir.join("game"), lab.dir.join("moved"));
        fs::rename(&old, &new).unwrap();
        assert!(remove(&lab.data(), &lab.state, &lab.id(0), None).is_err());
        assert_eq!(lab.state.lock().unwrap().mods.len(), 1, "the record must survive");
        remove(&lab.data(), &lab.state, &lab.id(0), Some(&new)).unwrap();
        fs::rename(&new, &old).unwrap();
        assert_eq!(lab.snapshot(), before);
        assert!(!old.join("r6").exists());
    }

    #[test]
    fn half_understood_archives_are_refused() {
        let lab = Lab::new("half");
        let z = lab.zip("m.zip", &[("car.archive", "x"), ("Extras/more.archive", "y")]);
        assert!(lab.put(&z, &lab.cyberpunk()).is_err());
    }

    #[test]
    fn thunderstore_mods_go_where_bepinex_looks() {
        let lab = Lab::new("bep");
        let before = lab.snapshot();
        let any = Target::GameFolder { dir: lab.dir.join("game"), roots: &[], loose: &[], loose_dir: "" };
        let about = [("manifest.json", "{}"), ("icon.png", "x"), ("README.md", "x")];
        let files = |more: &[(&'static str, &'static str)]| about.iter().chain(more).copied().collect::<Vec<_>>();
        let coat = lab.zip("Sam-Coat-1.0.0.zip", &files(&[("Coat.dll", "a"), ("plugins/extra/b.txt", "b"), ("config/coat.cfg", "c")]));
        assert!(lab.put(&coat, &any).unwrap_err().contains("BepInExPack"));
        lab.put(&lab.zip("BepInExPack.zip", &files(&[("BepInExPack/winhttp.dll", "w"), ("BepInExPack/BepInEx/core/x.dll", "x")])), &any).unwrap();
        lab.put(&coat, &any).unwrap();
        for f in ["winhttp.dll", r"BepInEx\core\x.dll", r"BepInEx\plugins\Sam-Coat-1.0.0\Coat.dll", r"BepInEx\plugins\Sam-Coat-1.0.0\extra\b.txt", r"BepInEx\config\coat.cfg"] {
            assert!(lab.dir.join("game").join(f).is_file(), "{f}");
        }
        assert!(!lab.dir.join(r"game\manifest.json").exists() && !lab.dir.join(r"game\README.md").exists());
        assert!(lab.put(&lab.zip("list.zip", &files(&[])), &any).is_err());
        remove(&lab.data(), &lab.state, &lab.id(1), None).unwrap();
        remove(&lab.data(), &lab.state, &lab.id(0), None).unwrap();
        assert_eq!(lab.snapshot(), before);
    }

    #[test]
    fn one_click_stops_for_anything_unusual() {
        let lab = Lab::new("plain");
        let z = lab.zip("m.zip", &[("r6/a.reds", "x")]);
        let mut plan = prepare(&lab.data(), &z, &lab.cyberpunk(), Some(Origin::Trusted("Nexus Mods"))).unwrap();
        plan.scan = Scan::Clean;
        assert!(plan.is_plain());
        plan.origin = Origin::Trusted("GameBanana");
        assert!(!plan.is_plain(), "sites we know less about always ask");
        plan.origin = Origin::Trusted("Nexus Mods");
        plan.scan = Scan::Skipped("x".into());
        assert!(!plan.is_plain());
        let mut plan = prepare(&lab.data(), &z, &lab.cyberpunk(), None).unwrap();
        plan.scan = Scan::Clean;
        assert!(!plan.is_plain(), "unknown origin");
        let z = lab.zip("p.zip", &[("r6/setup.exe", "x")]);
        let mut plan = prepare(&lab.data(), &z, &lab.cyberpunk(), Some(Origin::Trusted("Nexus Mods"))).unwrap();
        plan.scan = Scan::Clean;
        assert!(!plan.is_plain(), "contains a program");
        let dir = lab.dir.join("dl");
        fs::create_dir_all(&dir).unwrap();
        plan._download = Some(Staging(dir.clone()));
        drop(plan);
        assert!(!dir.exists(), "the download goes with the plan");
    }

    #[test]
    fn defender_answers_are_read_safely() {
        assert_eq!(verdict(Some(0), ""), Ok(Scan::Clean));
        assert!(verdict(Some(2), "Bedrohung gefunden").is_err());
        assert!(matches!(verdict(Some(2), "CmdTool: Failed with hr = 0x80508023"), Ok(Scan::Skipped(_))));
        assert!(matches!(verdict(None, ""), Ok(Scan::Skipped(_))));
    }

    #[test]
    fn download_names_are_cleaned() {
        for (from, to) in [
            ("Cyber Engine Tweaks-107-1-39-2-1764000000.zip", "Cyber Engine Tweaks"), ("Mod (2).zip", "Mod"),
            ("Half-Life-9-1-1700000000.7z", "Half-Life"), ("plain-name.zip", "plain-name"), ("(1).zip", "(1)"),
        ] {
            assert_eq!(title_from(Path::new(from)), to);
        }
    }
}
