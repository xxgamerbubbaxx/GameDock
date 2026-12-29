//! Updates OneLobby from its own GitHub releases.
//!
//! The new program is downloaded, checked against the fingerprint GitHub publishes, and only
//! then swapped in. If any step fails, the version that is running stays in place.

use serde_json::Value;
use sha2::{Digest, Sha256};
use std::fs;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// The whole list, because a new version is offered here a day before it becomes the main download.
const RELEASES: &str = "https://api.github.com/repos/xxgamerbubbaxx/GameDock/releases?per_page=10";
const DOWNLOADS: &str = "https://github.com/xxgamerbubbaxx/GameDock/releases/download/";
const ZIP: &str = "GameDock-windows.zip";
const PROGRAM: &str = "GameDock.exe";
const LIMIT: u64 = 200_000_000;
/// The newest developer build. GitHub replaces it each time the dev branch changes (see dev.yml).
/// Its tag isn't a version number, so the public app never offers it.
const DEV_ABOUT: &str = "https://github.com/xxgamerbubbaxx/GameDock/releases/download/dev/build.json";
const DEV_PROGRAM: &str = "https://github.com/xxgamerbubbaxx/GameDock/releases/download/dev/GameDock-Dev-Setup.exe";

#[derive(Clone, Debug, PartialEq)]
pub struct Update {
    pub version: String,
    pub notes: String,
    from: From,
    sha256: String,
}

#[derive(Clone, Debug, PartialEq)]
enum From {
    Web(String),
    /// A build that waits on this PC, for the person who makes OneLobby.
    Dev(PathBuf),
    /// A build GitHub made for everyone who works on OneLobby.
    DevWeb,
}

pub fn current() -> String {
    #[cfg(feature = "shots")]
    if let Ok(v) = std::env::var("GAMEDOCK_VERSION") {
        return v;
    }
    env!("CARGO_PKG_VERSION").to_string()
}

/// Where unpublished builds wait on the developer's PC. The public app never looks here.
fn dev_folder(data: &Path) -> PathBuf {
    data.join("dev")
}

/// An unpublished build that differs from the running one. Never older than it.
fn dev_build(folder: &Path, mine: &str, now: &str) -> Option<Update> {
    let about = fs::read_to_string(folder.join("build.json")).ok()?;
    dev_offer(&about, From::Dev(folder.into()), mine, now).filter(|_| folder.join(PROGRAM).is_file())
}

fn dev_offer(about: &str, from: From, mine: &str, now: &str) -> Option<Update> {
    let about: Value = serde_json::from_str(about.trim_start_matches('\u{feff}')).ok()?;
    let version = about["version"].as_str()?;
    let sha256 = about["sha256"].as_str().filter(|h| h.len() == 64)?.to_lowercase();
    if numbers(version)? < numbers(now)? || sha256 == mine {
        return None;
    }
    let notes = about["notes"].as_str().unwrap_or("").replace('\r', "").trim().chars().take(1500).collect();
    Some(Update { version: format!("{version} (developer build)"), notes, from, sha256 })
}

/// The build that waits on GitHub. Asked for by its fixed address, which doesn't count towards
/// GitHub's limit on questions.
fn dev_web(net: &ureq::Agent, mine: &str, now: &str) -> Result<Option<Update>, String> {
    match net.get(DEV_ABOUT).call().and_then(|mut r| r.body_mut().read_to_string()) {
        Ok(about) => Ok(dev_offer(&about, From::DevWeb, mine, now)),
        // There is none right now, for example while GitHub swaps in a new one.
        Err(ureq::Error::StatusCode(404)) => Ok(None),
        Err(_) => Err("Couldn't check for developer builds. Check your internet connection.".into()),
    }
}

pub fn hash_of(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

/// The newer version, or None when this one is up to date.
pub fn check(net: &ureq::Agent, data: &Path) -> Result<Option<Update>, String> {
    if cfg!(feature = "dev") {
        // A published version would turn this into the public app, so only developer builds count.
        let mine = std::env::current_exe().and_then(fs::read).map(|b| hash_of(&b)).unwrap_or_default();
        return match dev_build(&dev_folder(data), &mine, &current()) {
            Some(here) => Ok(Some(here)),
            None => dev_web(net, &mine, &current()),
        };
    }
    check_web(net)
}

fn check_web(net: &ureq::Agent) -> Result<Option<Update>, String> {
    let text = net
        .get(RELEASES)
        .header("Accept", "application/vnd.github+json")
        .call()
        .and_then(|mut r| r.body_mut().read_to_string())
        .map_err(|e| match e {
            ureq::Error::StatusCode(403 | 429) => "GitHub is busy. Try checking for updates again later.".to_string(),
            ureq::Error::StatusCode(c) => format!("Couldn't check for updates (error {c})."),
            _ => "Couldn't check for updates. Check your internet connection.".to_string(),
        })?;
    let list: Vec<Value> = serde_json::from_str(&text).map_err(|_| "GitHub sent an answer I couldn't read.".to_string())?;
    Ok(newest(&list, &current()))
}

fn newest(releases: &[Value], now: &str) -> Option<Update> {
    let ready = releases.iter().filter(|r| r["draft"] != true);
    ready.filter_map(|r| newer(r, now)).max_by_key(|u| numbers(&u.version))
}

fn newer(release: &Value, now: &str) -> Option<Update> {
    let version = release["tag_name"].as_str()?.trim_start_matches('v').to_string();
    if numbers(&version)? <= numbers(now)? {
        return None;
    }
    let asset = release["assets"].as_array()?.iter().find(|a| a["name"] == ZIP)?;
    let url = asset["browser_download_url"].as_str().filter(|u| u.starts_with(DOWNLOADS))?;
    let sha256 = asset["digest"].as_str()?.strip_prefix("sha256:").filter(|h| h.len() == 64)?;
    Some(Update {
        version,
        notes: release["body"].as_str().unwrap_or("").replace('\r', "").trim().chars().take(1500).collect(),
        from: From::Web(url.into()),
        sha256: sha256.to_lowercase(),
    })
}

/// "1.10.0" is newer than "1.9.0", so compare numbers and not text.
pub fn numbers(version: &str) -> Option<[u64; 3]> {
    let mut parts = version.split('.').map(|p| p.parse().ok());
    let all = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some(all)
}

/// Downloads and swaps in the new version. Returns the program to start.
pub fn install(update: &Update, progress: &crate::progress::Progress) -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| format!("Couldn't find OneLobby's own file: {e}"))?;
    let url = match &update.from {
        From::Web(url) => url.as_str(),
        From::DevWeb => DEV_PROGRAM,
        From::Dev(folder) => {
            let program = fs::read(folder.join(PROGRAM)).map_err(|e| format!("Couldn't read the developer build: {e}"))?;
            if hash_of(&program) != update.sha256 || !program.starts_with(b"MZ") {
                return Err("The developer build isn't complete. Nothing was changed.".into());
            }
            if let Some(name) = crate::core::HELPER && folder.join(name).is_file() && !exe.with_file_name(name).exists() {
                fs::copy(folder.join(name), exe.with_file_name(name)).map_err(|e| format!("Couldn't put a needed file beside OneLobby: {e}"))?;
            }
            swap(&exe, &program)?;
            return Ok(exe);
        }
    };
    // The usual time limit is too short for a big file on a slow connection.
    let net = crate::catalog::agent_with(Duration::from_secs(15 * 60));
    let bytes = net
        .get(url)
        .call()
        .and_then(|mut r| progress.read(&mut r, LIMIT))
        .map_err(|_| "The update didn't finish downloading. Nothing was changed. Try again.".to_string())?;
    let program = if update.from == From::DevWeb { bare(bytes, &update.sha256)? } else { unpack(&bytes, &update.sha256)? };
    swap(&exe, &program)?;
    Ok(exe)
}

/// A developer build comes as the program itself.
fn bare(program: Vec<u8>, sha256: &str) -> Result<Vec<u8>, String> {
    if hash_of(&program) != sha256 || !program.starts_with(b"MZ") {
        return Err("GitHub was just swapping in a newer build, or the download was damaged. Nothing was changed. Try again in a minute.".into());
    }
    Ok(program)
}

fn unpack(zip: &[u8], sha256: &str) -> Result<Vec<u8>, String> {
    if hash_of(zip) != sha256 {
        return Err("The update was damaged on the way, so I didn't install it. Try again.".into());
    }
    let bad = "The update doesn't contain a working OneLobby, so I didn't install it.";
    let mut archive = zip::ZipArchive::new(Cursor::new(zip)).map_err(|_| bad)?;
    let mut program = Vec::new();
    archive.by_name(PROGRAM).map_err(|_| bad)?.take(LIMIT).read_to_end(&mut program).map_err(|_| bad)?;
    if !program.starts_with(b"MZ") {
        return Err(bad.into());
    }
    Ok(program)
}

fn beside(exe: &Path, ending: &str) -> PathBuf {
    let mut name = exe.as_os_str().to_os_string();
    name.push(ending);
    name.into()
}

/// Windows won't overwrite a running program but does allow renaming it.
fn swap(exe: &Path, program: &[u8]) -> Result<(), String> {
    let (new, old) = (beside(exe, ".new"), beside(exe, ".old"));
    let folder = exe.parent().unwrap_or(exe).display().to_string();
    let denied = |e| format!("Couldn't write to {folder}, so nothing was changed. Move OneLobby to a folder like Documents and try again. ({e})");
    fs::write(&new, program).map_err(|e| {
        let _ = fs::remove_file(&new);
        denied(e)
    })?;
    let _ = fs::remove_file(&old);
    if let Err(e) = fs::rename(exe, &old) {
        let _ = fs::remove_file(&new);
        return Err(denied(e));
    }
    if let Err(e) = fs::rename(&new, exe) {
        let back = fs::rename(&old, exe);
        let _ = fs::remove_file(&new);
        return Err(match back {
            Ok(()) => denied(e),
            Err(_) => format!("The update failed halfway. Your old version is at {}. Rename it back to GameDock.exe.", old.display()),
        });
    }
    Ok(())
}

/// True right after an update. Also clears away the previous version once it has closed.
pub fn just_updated() -> bool {
    let Ok(exe) = std::env::current_exe() else { return false };
    let old = beside(&exe, ".old");
    if !old.is_file() {
        return false;
    }
    std::thread::spawn(move || {
        for _ in 0..40 {
            if fs::remove_file(&old).is_ok() {
                return;
            }
            std::thread::sleep(Duration::from_millis(250));
        }
    });
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::io::Write;

    fn release(tag: &str, url: &str, digest: Value) -> Value {
        json!({ "tag_name": tag, "body": "Notes", "assets": [{ "name": ZIP, "browser_download_url": url, "digest": digest }] })
    }
    fn good_url() -> String {
        format!("{DOWNLOADS}v0.10.0/{ZIP}")
    }
    fn zip_with(name: &str, body: &[u8]) -> (Vec<u8>, String) {
        let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
        z.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(body).unwrap();
        let bytes = z.finish().unwrap().into_inner();
        let hash = Sha256::digest(&bytes).iter().map(|b| format!("{b:02x}")).collect();
        (bytes, hash)
    }

    #[test]
    fn only_newer_versions_are_offered() {
        let digest = json!(format!("sha256:{}", "a".repeat(64)));
        let offer = |tag: &str, now: &str| newer(&release(tag, &good_url(), digest.clone()), now).map(|u| u.version);
        assert_eq!(offer("v0.10.0", "0.9.0").as_deref(), Some("0.10.0"));
        for (tag, now) in [("v0.2.0", "0.2.0"), ("v0.1.0", "0.2.0"), ("nightly", "0.2.0"), ("v1.0", "0.2.0"), ("v1.0.0-beta", "0.2.0")] {
            assert_eq!(offer(tag, now), None, "{tag} over {now}");
        }
    }

    #[test]
    fn early_versions_reach_the_app_and_drafts_do_not() {
        let digest = json!(format!("sha256:{}", "a".repeat(64)));
        let with = |tag: &str, extra: &str| {
            let mut r = release(tag, &good_url(), digest.clone());
            r[extra] = true.into();
            r
        };
        let list = [with("v0.4.0", "prerelease"), with("v0.10.0", "prerelease"), with("v0.3.0", "x"), with("v9.0.0", "draft")];
        assert_eq!(newest(&list, "0.3.0").unwrap().version, "0.10.0");
        assert_eq!(newest(&list, "0.10.0"), None);
        assert_eq!(newest(&[], "0.3.0"), None);
    }

    #[test]
    fn developer_builds_need_the_folder_and_a_newer_build() {
        let dir = std::env::temp_dir().join(format!("gamedock-dev-{}", std::process::id()));
        assert!(dev_build(&dir, "", "0.6.0").is_none(), "nobody else has the folder");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join(PROGRAM), "MZ new").unwrap();
        let hash = hash_of(b"MZ new");
        fs::write(dir.join("build.json"), json!({ "version": "0.6.0", "notes": "Hi", "sha256": hash }).to_string()).unwrap();
        let found = dev_build(&dir, "other", "0.6.0").unwrap();
        assert_eq!((found.version.as_str(), found.notes.as_str()), ("0.6.0 (developer build)", "Hi"));
        assert!(dev_build(&dir, "other", "0.5.0").is_some());
        assert!(dev_build(&dir, &hash, "0.6.0").is_none(), "already running it");
        assert!(dev_build(&dir, "other", "0.7.0").is_none(), "older");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn developer_builds_from_github() {
        let hash = "a".repeat(64);
        let about = |version: &str, sha: &str| json!({ "version": version, "notes": "Hi\r\n", "sha256": sha }).to_string();
        let offer = |about: &str, mine: &str, now: &str| dev_offer(about, From::DevWeb, mine, now);
        let found = offer(&about("0.9.0", &hash.to_uppercase()), "other", "0.9.0").unwrap();
        assert_eq!((found.version.as_str(), found.notes.as_str(), &found.sha256, &found.from), ("0.9.0 (developer build)", "Hi", &hash, &From::DevWeb));
        assert!(offer(&about("0.9.0", &hash), &hash, "0.9.0").is_none(), "already running it");
        assert!(offer(&about("0.8.0", &hash), "other", "0.9.0").is_none(), "older");
        for odd in ["", "<html>", "{}", &about("dev", &hash), &about("0.9.0", "short")] {
            assert!(offer(odd, "other", "0.9.0").is_none(), "{odd}");
        }
        let good = hash_of(b"MZ new");
        assert_eq!(bare(b"MZ new".to_vec(), &good).unwrap(), b"MZ new");
        assert!(bare(b"MZ old".to_vec(), &good).is_err());
        assert!(bare(b"<html>".to_vec(), &hash_of(b"<html>")).is_err());
        // The public app must not take the developer build for a new version.
        let digest = json!(format!("sha256:{hash}"));
        assert_eq!(newest(&[release("dev", &format!("{DOWNLOADS}dev/{ZIP}"), digest)], "0.1.0"), None);
    }

    #[test]
    fn updates_from_elsewhere_or_without_a_fingerprint_are_ignored() {
        let digest = json!(format!("sha256:{}", "a".repeat(64)));
        assert!(newer(&release("v9.0.0", "https://evil.example/GameDock-windows.zip", digest.clone()), "0.2.0").is_none());
        assert!(newer(&release("v9.0.0", "https://github.com/someone/GameDock/releases/download/v9/x.zip", digest), "0.2.0").is_none());
        assert!(newer(&release("v9.0.0", &good_url(), Value::Null), "0.2.0").is_none());
        assert!(newer(&json!({ "message": "Not Found" }), "0.2.0").is_none());
    }

    #[test]
    fn damaged_or_wrong_downloads_are_refused() {
        let (zip, hash) = zip_with(PROGRAM, b"MZ new");
        assert_eq!(unpack(&zip, &hash).unwrap(), b"MZ new");
        assert!(unpack(&zip[1..], &hash).unwrap_err().contains("damaged"));
        for (name, body) in [("other.exe", &b"MZ"[..]), (PROGRAM, b"<html>")] {
            let (zip, hash) = zip_with(name, body);
            assert!(unpack(&zip, &hash).is_err());
        }
    }

    #[test]
    fn a_failed_swap_keeps_the_old_version() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = std::env::temp_dir().join(format!("gamedock-swap-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let exe = dir.join(PROGRAM);
        fs::write(&exe, "one").unwrap();
        // Held open in a way that forbids renaming.
        let hold = fs::OpenOptions::new().read(true).share_mode(1).open(&exe).unwrap();
        assert!(swap(&exe, b"two").is_err());
        drop(hold);
        assert_eq!(fs::read(&exe).unwrap(), b"one");
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        swap(&exe, b"two").unwrap();
        assert_eq!(fs::read(&exe).unwrap(), b"two");
        assert_eq!(fs::read(beside(&exe, ".old")).unwrap(), b"one");
        fs::remove_dir_all(&dir).unwrap();
    }
}
