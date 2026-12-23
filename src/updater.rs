//! Updates GameDock from its own GitHub releases.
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

#[derive(Clone, Debug, PartialEq)]
pub struct Update {
    pub version: String,
    pub notes: String,
    url: String,
    sha256: String,
}

pub fn current() -> String {
    #[cfg(feature = "shots")]
    if let Ok(v) = std::env::var("GAMEDOCK_VERSION") {
        return v;
    }
    env!("CARGO_PKG_VERSION").to_string()
}

/// The newer version on GitHub, or None when this one is up to date.
pub fn check(net: &ureq::Agent) -> Result<Option<Update>, String> {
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
        url: url.into(),
        sha256: sha256.to_lowercase(),
    })
}

/// "1.10.0" is newer than "1.9.0", so compare numbers and not text.
fn numbers(version: &str) -> Option<[u64; 3]> {
    let mut parts = version.split('.').map(|p| p.parse().ok());
    let all = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some(all)
}

/// Downloads and swaps in the new version. Returns the program to start.
pub fn install(update: &Update) -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| format!("Couldn't find GameDock's own file: {e}"))?;
    // The usual time limit is too short for a big file on a slow connection.
    let net = crate::catalog::agent_with(Duration::from_secs(15 * 60));
    let bytes = net
        .get(&update.url)
        .call()
        .and_then(|mut r| r.body_mut().with_config().limit(LIMIT).read_to_vec())
        .map_err(|_| "The update didn't finish downloading. Nothing was changed. Try again.".to_string())?;
    let program = unpack(&bytes, &update.sha256)?;
    swap(&exe, &program)?;
    Ok(exe)
}

fn unpack(zip: &[u8], sha256: &str) -> Result<Vec<u8>, String> {
    let hash: String = Sha256::digest(zip).iter().map(|b| format!("{b:02x}")).collect();
    if hash != sha256 {
        return Err("The update was damaged on the way, so I didn't install it. Try again.".into());
    }
    let bad = "The update doesn't contain a working GameDock, so I didn't install it.";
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
    let denied = |e| format!("Couldn't write to {folder}, so nothing was changed. Move GameDock to a folder like Documents and try again. ({e})");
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
