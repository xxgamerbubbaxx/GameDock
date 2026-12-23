//! Copies of game saves, and putting them back.
//!
//! Restoring first keeps a copy of what is there now, then swaps whole folders by renaming, so a
//! save is never half old and half new.

use crate::core::*;
use crate::installer::unique;
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

const LIMIT: u64 = 4 * 1_073_741_824;
/// Automatic copies kept per game. Copies someone made themselves are never thrown away.
const KEEP: usize = 10;
const LIST: &str = "gamedock.json";

/// A folder with saves. `only` limits it to what starts with this, when other things live there too.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Place {
    pub dir: PathBuf,
    pub only: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    /// Made before installing a mod.
    Mod,
    Mine,
    /// Made before putting an older copy back.
    Undo,
}

impl Kind {
    const ALL: [(Kind, &'static str); 3] = [(Kind::Mod, "mod"), (Kind::Mine, "mine"), (Kind::Undo, "undo")];
    pub fn text(self) -> &'static str {
        match self {
            Kind::Mod => "Made before installing a mod",
            Kind::Mine => "Made by you",
            Kind::Undo => "What you had before restoring",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Backup {
    pub file: PathBuf,
    pub at: u64,
    pub kind: Kind,
    pub size: u64,
}

#[derive(Serialize, Deserialize)]
struct About {
    /// Changes whenever any save does.
    mark: String,
    places: Vec<Place>,
    /// Place, path inside it and when it was last changed.
    files: Vec<(usize, String, u64)>,
}

// ---------------------------------------------------------------- finding saves

/// Where this game keeps its saves on this PC. `chosen` is a folder the person picked.
pub fn places(g: &Game, chosen: Option<&Path>, steam: Option<&Path>) -> Vec<Place> {
    let all = |dir: PathBuf| Place { dir, only: None };
    if let Some(dir) = chosen {
        return vec![all(dir.to_path_buf())];
    }
    let (key, docs, home) = (normalize(&g.name), documents(), env_path("USERPROFILE"));
    let mut out = Vec::new();
    if key.starts_with("cyberpunk2077") {
        out.push(all(home.join(r"Saved Games\CD Projekt Red\Cyberpunk 2077")));
    } else if let Some(year) = key.strip_prefix("farmingsimulator").filter(|y| matches!(*y, "19" | "22" | "25")) {
        // The mods folder sits beside the saves and can be enormous.
        out.push(Place { dir: docs.join(format!(r"My Games\FarmingSimulator20{year}")), only: Some("savegame".into()) });
    } else if key.starts_with("americantrucksimulator") || key.starts_with("eurotrucksimulator2") {
        let top = docs.join(if key.starts_with("american") { "American Truck Simulator" } else { "Euro Truck Simulator 2" });
        out.extend([all(top.join("profiles")), all(top.join("steam_profiles"))]);
    } else if key.starts_with("grandtheftautov") {
        let name = if key.contains("enhanced") { "GTAV Enhanced" } else { "GTA V" };
        out.push(all(docs.join("Rockstar Games").join(name).join("Profiles")));
    } else if key.starts_with("stalker2") {
        let top = env_path("LOCALAPPDATA").join(r"Stalker2\Saved");
        out.extend([all(top.join(r"Steam\SaveGames")), all(top.join("SaveGames"))]);
    } else if g.store == "Minecraft" {
        out.extend(g.dir.iter().map(|d| all(d.join("saves"))));
    } else {
        // Folders named after the game, in the usual spots.
        for top in [home.join("Saved Games"), docs.join("My Games")] {
            let named = fs::read_dir(top).into_iter().flatten().flatten().find(|e| normalize(&e.file_name().to_string_lossy()) == key && !key.is_empty());
            out.extend(named.map(|e| all(e.path())));
        }
        // Unreal games name their folder after the project, which sits in the game's folder.
        for e in g.dir.iter().flat_map(|d| fs::read_dir(d).into_iter().flatten().flatten()) {
            if e.path().join(r"Binaries\Win64").is_dir() && !e.file_name().eq_ignore_ascii_case("Engine") {
                out.push(all(env_path("LOCALAPPDATA").join(e.file_name()).join(r"Saved\SaveGames")));
            }
        }
    }
    // What Steam keeps in step with its cloud.
    if let (Some(root), Some(id), "Steam") = (steam, &g.steam_id, g.store.as_str()) {
        for user in fs::read_dir(root.join("userdata")).into_iter().flatten().flatten() {
            out.push(all(user.path().join(id).join("remote")));
        }
    }
    out.retain(|p| p.dir.is_dir() && !fs::symlink_metadata(&p.dir).is_ok_and(|m| m.file_type().is_symlink()));
    out
}

fn wanted(only: &Option<String>, name: &str) -> bool {
    !name.starts_with(".gamedock-") && only.as_ref().is_none_or(|o| name.to_lowercase().starts_with(o.as_str()))
}

struct Found {
    place: usize,
    rel: PathBuf,
    size: u64,
    changed: u64,
}

fn files_of(places: &[Place]) -> io::Result<Vec<Found>> {
    let mut out = Vec::new();
    for (place, p) in places.iter().enumerate() {
        let mut todo = vec![PathBuf::new()];
        while let Some(rel) = todo.pop() {
            for e in fs::read_dir(p.dir.join(&rel))? {
                let e = e?;
                let name = e.file_name();
                if rel.as_os_str().is_empty() && !wanted(&p.only, &name.to_string_lossy()) {
                    continue;
                }
                let (rel, meta) = (rel.join(&name), fs::symlink_metadata(e.path())?);
                if meta.is_dir() {
                    todo.push(rel);
                } else if meta.is_file() {
                    let changed = meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
                    out.push(Found { place, rel, size: meta.len(), changed });
                }
            }
        }
    }
    out.sort_by(|a, b| (a.place, &a.rel).cmp(&(b.place, &b.rel)));
    Ok(out)
}

// ---------------------------------------------------------------- copies

fn folder(data: &Path, game: &str) -> PathBuf {
    data.join("saves").join(&crate::updater::hash_of(game.as_bytes())[..16])
}

/// Every copy of this game's saves, newest first.
pub fn list(data: &Path, game: &str) -> Vec<Backup> {
    let read = |e: fs::DirEntry| -> Option<Backup> {
        let name = e.file_name().to_string_lossy().into_owned();
        let (at, kind) = name.strip_suffix(".zip")?.split_once('-')?;
        let kind = Kind::ALL.iter().find(|k| k.1 == kind)?.0;
        Some(Backup { at: at.parse().ok()?, kind, size: e.metadata().ok()?.len(), file: e.path() })
    };
    let mut out: Vec<Backup> = fs::read_dir(folder(data, game)).into_iter().flatten().flatten().filter_map(read).collect();
    out.sort_by_key(|b| std::cmp::Reverse(b.at));
    out
}

fn about(zip: &mut zip::ZipArchive<File>) -> Option<About> {
    let mut text = String::new();
    zip.by_name(LIST).ok()?.read_to_string(&mut text).ok()?;
    serde_json::from_str(&text).ok()
}

/// Copies the saves. None when there are none, or nothing changed since the newest copy.
pub fn back_up(data: &Path, game: &str, places: &[Place], kind: Kind) -> Result<Option<Backup>, String> {
    let bad = |e: &dyn std::fmt::Display| format!("Couldn't back up your saves: {e}");
    let files = files_of(places).map_err(|e| bad(&e))?;
    if files.is_empty() {
        return Ok(None);
    }
    let total: u64 = files.iter().map(|f| f.size).sum();
    if total > LIMIT {
        return Err(format!("Your saves are {}, which is too much to back up. Pick a smaller save folder on the Saves tab.", size_text(total)));
    }
    let lines: String = files.iter().map(|f| format!("{}|{}|{}|{}\n", places[f.place].dir.display(), f.rel.display(), f.size, f.changed)).collect();
    let mark = crate::updater::hash_of(lines.as_bytes());
    let known = list(data, game);
    if let Some(last) = known.first() {
        if File::open(&last.file).ok().and_then(|f| zip::ZipArchive::new(f).ok()).and_then(|mut z| about(&mut z)).is_some_and(|a| a.mark == mark) {
            return Ok(None);
        }
    }

    let dir = folder(data, game);
    fs::create_dir_all(&dir).map_err(|e| bad(&e))?;
    let mut at = now();
    while known.iter().any(|b| b.at >= at) {
        at += 1; // two copies in the same second
    }
    let name = Kind::ALL.iter().find(|k| k.0 == kind).unwrap().1;
    let (file, tmp) = (dir.join(format!("{at}-{name}.zip")), dir.join("unfinished.tmp"));
    let inside = |f: &Found| format!("{}/{}", f.place, f.rel.to_string_lossy().replace('\\', "/"));
    let write = || -> Result<(), Box<dyn std::error::Error>> {
        let mut zip = zip::ZipWriter::new(File::create(&tmp)?);
        let options = zip::write::SimpleFileOptions::default().large_file(true);
        zip.start_file(LIST, options)?;
        let listed = files.iter().map(|f| (f.place, f.rel.to_string_lossy().replace('\\', "/"), f.changed)).collect();
        zip.write_all(&serde_json::to_vec(&About { mark: mark.clone(), places: places.to_vec(), files: listed })?)?;
        for f in &files {
            zip.start_file(inside(f), options)?;
            io::copy(&mut File::open(places[f.place].dir.join(&f.rel))?, &mut zip)?;
        }
        zip.finish()?.sync_all()?;
        Ok(fs::rename(&tmp, &file)?)
    };
    if let Err(e) = write() {
        let _ = fs::remove_file(&tmp);
        return Err(bad(&e));
    }
    for old in list(data, game).iter().filter(|b| b.kind != Kind::Mine).skip(KEEP) {
        let _ = fs::remove_file(&old.file);
    }
    let size = fs::metadata(&file).map_or(0, |m| m.len());
    Ok(Some(Backup { file, at, kind, size }))
}

/// Puts a copy back. What is there now is kept as a copy of its own first.
pub fn restore(data: &Path, game: &str, copy: &Path) -> Result<(), String> {
    let bad = |e: &dyn std::fmt::Display| format!("Couldn't open that backup, so nothing was changed: {e}");
    let mut zip = zip::ZipArchive::new(File::open(copy).map_err(|e| bad(&e))?).map_err(|e| bad(&e))?;
    let about = about(&mut zip).ok_or_else(|| bad(&"it isn't complete"))?;
    let here: Vec<Place> = about.places.iter().filter(|p| p.dir.is_dir()).cloned().collect();
    // Pruning old copies must not take the one being restored.
    let held = File::open(copy).map_err(|e| bad(&e))?;
    back_up(data, game, &here, Kind::Undo)?;

    let id = unique();
    let fresh = |p: &Place| p.dir.join(format!(".gamedock-new-{id}"));
    let used: Vec<&Place> = about.places.iter().enumerate().filter(|(i, _)| about.files.iter().any(|f| f.0 == *i)).map(|(_, p)| p).collect();
    let clean = || used.iter().for_each(|p| drop(fs::remove_dir_all(fresh(p))));
    let mut unpack = || -> Result<(), Box<dyn std::error::Error>> {
        for (i, rel, changed) in &about.files {
            let place = about.places.get(*i).ok_or("it isn't complete")?;
            let mut entry = zip.by_name(&format!("{i}/{rel}"))?;
            let path = entry.enclosed_name().ok_or("it has an unsafe file name")?;
            let to = fresh(place).join(path.strip_prefix(i.to_string())?);
            fs::create_dir_all(to.parent().unwrap())?;
            let mut out = File::create(&to)?;
            io::copy(&mut entry, &mut out)?;
            // Many games list saves by date.
            out.set_modified(UNIX_EPOCH + Duration::from_secs(*changed))?;
        }
        Ok(())
    };
    if let Err(e) = unpack() {
        clean();
        return Err(format!("Couldn't unpack that backup, so nothing was changed: {e}"));
    }
    drop(held);
    for p in &used {
        if let Err(e) = swap(p, &fresh(p), &id) {
            clean();
            return Err(format!("Couldn't put the saves back: {e}. Close the game and try again. What you had is safe in the list of backups."));
        }
    }
    clean();
    Ok(())
}

/// Trades what is in the folder for what is in `fresh`. Undoes itself when something is in the way.
fn swap(p: &Place, fresh: &Path, id: &str) -> io::Result<()> {
    let old = p.dir.join(format!(".gamedock-old-{id}"));
    fs::create_dir_all(&old)?;
    let mut moved: Vec<(PathBuf, PathBuf)> = Vec::new();
    let mut go = || -> io::Result<()> {
        let kids: Vec<_> = fs::read_dir(&p.dir)?.collect::<io::Result<_>>()?;
        let away = kids.iter().filter(|k| wanted(&p.only, &k.file_name().to_string_lossy())).map(|k| (k.path(), old.join(k.file_name())));
        let new: Vec<_> = fs::read_dir(fresh)?.collect::<io::Result<_>>()?;
        for (from, to) in away.chain(new.iter().map(|k| (k.path(), p.dir.join(k.file_name())))) {
            fs::rename(&from, &to)?;
            moved.push((from, to));
        }
        Ok(())
    };
    let result = go();
    if result.is_err() {
        for (from, to) in moved.iter().rev() {
            let _ = fs::rename(to, from);
        }
        let _ = fs::remove_dir(&old); // stays if anything is still inside
    } else {
        let _ = fs::remove_dir_all(&old);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stage(name: &str) -> (PathBuf, PathBuf) {
        let top = std::env::temp_dir().join(format!("gamedock-saves-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&top);
        fs::create_dir_all(top.join(r"game\savegame1\deep")).unwrap();
        fs::write(top.join(r"game\savegame1\a.xml"), "one").unwrap();
        fs::write(top.join(r"game\savegame1\deep\b.bin"), "two").unwrap();
        fs::create_dir_all(top.join(r"game\mods")).unwrap();
        fs::write(top.join(r"game\mods\big.zip"), "mod").unwrap();
        (top.join("data"), top.join("game"))
    }
    fn read(p: &Path) -> String {
        fs::read_to_string(p).unwrap_or_default()
    }

    #[test]
    fn saves_come_back_exactly_and_nothing_else_changes() {
        let (data, game) = stage("back");
        let places = [Place { dir: game.clone(), only: Some("savegame".into()) }];
        let then = UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        File::options().write(true).open(game.join(r"savegame1\a.xml")).unwrap().set_modified(then).unwrap();
        let first = back_up(&data, "g", &places, Kind::Mine).unwrap().unwrap();
        assert_eq!(back_up(&data, "g", &places, Kind::Mod), Ok(None), "nothing changed");

        fs::write(game.join(r"savegame1\a.xml"), "ruined").unwrap();
        fs::remove_file(game.join(r"savegame1\deep\b.bin")).unwrap();
        fs::create_dir_all(game.join("savegame2")).unwrap();
        fs::write(game.join(r"savegame2\new.xml"), "new").unwrap();
        fs::write(game.join(r"mods\big.zip"), "newer mod").unwrap();
        restore(&data, "g", &first.file).unwrap();
        assert_eq!((read(&game.join(r"savegame1\a.xml")), read(&game.join(r"savegame1\deep\b.bin"))), ("one".into(), "two".into()));
        assert_eq!(fs::metadata(game.join(r"savegame1\a.xml")).unwrap().modified().unwrap(), then);
        assert!(!game.join("savegame2").exists(), "saves made later go too");
        assert_eq!(read(&game.join(r"mods\big.zip")), "newer mod", "only saves are touched");
        assert!(fs::read_dir(&game).unwrap().flatten().all(|e| !e.file_name().to_string_lossy().starts_with(".gamedock")));

        // Changing your mind works as well.
        let copies = list(&data, "g");
        assert_eq!((copies.len(), copies[0].kind), (2, Kind::Undo));
        restore(&data, "g", &copies[0].file).unwrap();
        assert_eq!((read(&game.join(r"savegame1\a.xml")), read(&game.join(r"savegame2\new.xml"))), ("ruined".into(), "new".into()));
        fs::remove_dir_all(data.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_locked_save_leaves_everything_as_it_was() {
        use std::os::windows::fs::OpenOptionsExt;
        let (data, game) = stage("locked");
        let places = [Place { dir: game.clone(), only: Some("savegame".into()) }];
        let first = back_up(&data, "g", &places, Kind::Mine).unwrap().unwrap();
        fs::write(game.join(r"savegame1\a.xml"), "later").unwrap();
        fs::create_dir_all(game.join("savegame0")).unwrap();
        fs::write(game.join(r"savegame0\c.xml"), "c").unwrap();
        // Others may read it, but it can't be moved: what a running game does.
        let held = File::options().read(true).share_mode(1).open(game.join(r"savegame1\a.xml")).unwrap();
        assert!(restore(&data, "g", &first.file).unwrap_err().contains("Close the game"));
        drop(held);
        assert_eq!((read(&game.join(r"savegame1\a.xml")), read(&game.join(r"savegame0\c.xml"))), ("later".into(), "c".into()));
        assert!(fs::read_dir(&game).unwrap().flatten().all(|e| !e.file_name().to_string_lossy().starts_with(".gamedock")));
        fs::write(&first.file, "broken").unwrap();
        assert!(restore(&data, "g", &first.file).unwrap_err().contains("nothing was changed"));
        fs::remove_dir_all(data.parent().unwrap()).unwrap();
    }

    #[test]
    fn old_automatic_copies_make_room_but_yours_stay() {
        let (data, game) = stage("many");
        let places = [Place { dir: game.clone(), only: None }];
        back_up(&data, "g", &places, Kind::Mine).unwrap().unwrap();
        for i in 0..KEEP + 3 {
            fs::write(game.join("x"), "x".repeat(i + 1)).unwrap();
            back_up(&data, "g", &places, Kind::Mod).unwrap().unwrap();
        }
        let copies = list(&data, "g");
        assert_eq!((copies.len(), copies.last().unwrap().kind), (KEEP + 1, Kind::Mine));
        assert!(list(&data, "other").is_empty());
        assert_eq!(back_up(&data, "g", &[], Kind::Mine), Ok(None));
        fs::remove_dir_all(data.parent().unwrap()).unwrap();
    }
}
