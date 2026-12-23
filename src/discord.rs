//! Signing in with Discord, for people who want their Discord name and picture in GameDock.
//!
//! The person signs in on Discord's own page in their own browser, so GameDock never sees a
//! password. It asks for the name and picture once, then hands its permission back.

use crate::core::*;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// GameDock's number on Discord. It isn't a secret. Empty until GameDock is registered there.
const APP_ID: &str = "";
/// Discord only sends people back to an address that was registered beforehand.
const PORT: u16 = 47_823;
const API: &str = "https://discord.com/api";
const PICTURES: &str = "https://cdn.discordapp.com";

pub fn ready() -> bool {
    !APP_ID.is_empty()
}

pub fn picture_file(data: &Path) -> std::path::PathBuf {
    data.join("discord.png")
}

pub fn sign_in(data: &Path, stop: &AtomicBool, open: impl Fn(&str) -> Result<(), String>) -> Result<Discord, String> {
    let net = crate::catalog::agent_with(Duration::from_secs(20));
    let door = TcpListener::bind(("127.0.0.1", PORT)).map_err(|_| "Another program is using the connection Discord needs. Close other GameDock windows and try again.")?;
    let back = format!("http://127.0.0.1:{PORT}/discord");
    sign_in_with(&net, API, PICTURES, APP_ID, &door, &back, data, stop, open)
}

#[allow(clippy::too_many_arguments)]
fn sign_in_with(net: &ureq::Agent, api: &str, pictures: &str, app: &str, door: &TcpListener, back: &str, data: &Path, stop: &AtomicBool, open: impl Fn(&str) -> Result<(), String>) -> Result<Discord, String> {
    // The answer only counts if it carries `state`, and the code only works together with `proof`.
    let (state, proof) = (secret()?, secret()?);
    let challenge = base64url(&Sha256::digest(proof.as_bytes()));
    open(&format!(
        "https://discord.com/oauth2/authorize?response_type=code&client_id={app}&scope=identify&state={state}&redirect_uri={}&code_challenge={challenge}&code_challenge_method=S256",
        escape(back)
    ))?;
    let code = wait_for_code(door, &state, stop, Duration::from_secs(300))?;

    let failed = |_| "Discord didn't answer. Check your internet connection and try again.".to_string();
    let form = |url: String, fields: &[(&str, &str)]| -> Result<Value, String> {
        let text: Vec<String> = fields.iter().map(|(k, v)| format!("{k}={}", escape(v))).collect();
        let mut r = net.post(url).header("Content-Type", "application/x-www-form-urlencoded").send(text.join("&")).map_err(failed)?;
        Ok(serde_json::from_str(&r.body_mut().read_to_string().map_err(failed)?).unwrap_or(Value::Null))
    };
    let pass = form(format!("{api}/oauth2/token"), &[("grant_type", "authorization_code"), ("code", &code), ("redirect_uri", back), ("client_id", app), ("code_verifier", &proof)])?;
    let pass = pass["access_token"].as_str().ok_or("Discord didn't let GameDock in. Try again.")?.to_string();
    let me = net.get(format!("{api}/users/@me")).header("Authorization", format!("Bearer {pass}")).call().and_then(|mut r| r.body_mut().read_to_string()).map_err(failed);
    // Done with it either way.
    let _ = form(format!("{api}/oauth2/token/revoke"), &[("token", &pass), ("client_id", app)]);
    let me: Value = serde_json::from_str(&me?).unwrap_or(Value::Null);

    let name = me["global_name"].as_str().filter(|n| !n.trim().is_empty()).or(me["username"].as_str()).ok_or("Discord sent an answer I couldn't read.")?;
    let name: String = name.chars().filter(|c| !c.is_control()).take(32).collect();
    let plain = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
    let file = picture_file(data);
    let _ = std::fs::remove_file(&file);
    if let (Some(id), Some(hash)) = (me["id"].as_str().filter(|i| plain(i)), me["avatar"].as_str().filter(|h| plain(h))) {
        let bytes = net.get(format!("{pictures}/avatars/{id}/{hash}.png?size=128")).call().ok().and_then(|mut r| r.body_mut().with_config().limit(3_000_000).read_to_vec().ok());
        if let Some(b) = bytes.filter(|b| image::load_from_memory(b).is_ok()) {
            let _ = std::fs::create_dir_all(data).and_then(|_| std::fs::write(&file, b));
        }
    }
    Ok(Discord { name, picture: file.is_file() })
}

/// Waits for the browser to come back from Discord.
fn wait_for_code(door: &TcpListener, state: &str, stop: &AtomicBool, limit: Duration) -> Result<String, String> {
    door.set_nonblocking(true).map_err(|e| e.to_string())?;
    let end = Instant::now() + limit;
    while Instant::now() < end {
        if stop.load(Ordering::Relaxed) {
            return Err("Signing in to Discord was cancelled.".into());
        }
        let Ok((mut stream, _)) = door.accept() else {
            std::thread::sleep(Duration::from_millis(100));
            continue;
        };
        let Some(query) = asked(&mut stream) else { continue };
        let part = |name: &str| query.split('&').find_map(|p| p.strip_prefix(name)?.strip_prefix('='));
        if part("state") != Some(state) {
            answer(&mut stream, "This link has expired. Start again from GameDock.");
            continue;
        }
        return match part("code").filter(|c| !c.is_empty() && c.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))) {
            Some(code) => {
                answer(&mut stream, "You're signed in. You can close this tab and go back to GameDock.");
                Ok(code.to_string())
            }
            None => {
                answer(&mut stream, "Nothing was connected. You can close this tab.");
                Err("Discord wasn't connected.".into())
            }
        };
    }
    Err("Signing in to Discord took too long. Try again.".into())
}

/// The part after "?" of a visit to our address. Browsers also ask for icons and other things.
fn asked(stream: &mut TcpStream) -> Option<String> {
    stream.set_nonblocking(false).ok()?;
    stream.set_read_timeout(Some(Duration::from_secs(3))).ok()?;
    let (mut text, mut part) = (Vec::new(), [0; 1024]);
    while !text.windows(2).any(|w| w == b"\r\n") && text.len() < 8192 {
        match stream.read(&mut part) {
            Ok(n) if n > 0 => text.extend_from_slice(&part[..n]),
            _ => break,
        }
    }
    let text = String::from_utf8_lossy(&text);
    let query = text.lines().next()?.strip_prefix("GET /discord?")?.split(' ').next()?;
    Some(query.to_string())
}

fn answer(stream: &mut TcpStream, text: &str) {
    let page = format!("<!doctype html><meta charset=utf-8><title>GameDock</title><body style=\"background:#10161f;color:#eaedf0;font:20px Segoe UI,sans-serif;display:grid;place-items:center;height:90vh\"><p>{text}</p>");
    let _ = write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{page}", page.len());
}

/// 43 unguessable characters.
fn secret() -> Result<String, String> {
    use windows_sys::Win32::Security::Cryptography::{BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom};
    let mut b = [0u8; 32];
    // SAFETY: the buffer is ours and its real length is passed along.
    let ok = unsafe { BCryptGenRandom(std::ptr::null_mut(), b.as_mut_ptr(), b.len() as u32, BCRYPT_USE_SYSTEM_PREFERRED_RNG) } == 0;
    if ok { Ok(base64url(&b)) } else { Err("Windows couldn't make a safe code. Try again.".into()) }
}

fn base64url(bytes: &[u8]) -> String {
    const SET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::new();
    for c in bytes.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..=c.len() {
            out.push(SET[(n >> (18 - 6 * i) & 63) as usize] as char);
        }
    }
    out
}

fn escape(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    #[test]
    fn codes_are_made_the_way_discord_wants() {
        // The example from the standard (RFC 7636).
        assert_eq!(base64url(&Sha256::digest(b"dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk")), "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
        assert_eq!((base64url(b"a"), base64url(b"ab"), base64url(b"")), ("YQ".into(), "YWI".into(), String::new()));
        let (a, b) = (secret().unwrap(), secret().unwrap());
        assert!(a.len() == 43 && a != b);
        assert_eq!(escape("http://127.0.0.1:1/a"), "http%3A%2F%2F127.0.0.1%3A1%2Fa");
    }

    fn visit(to: &str, path: &str) -> String {
        let mut s = TcpStream::connect(to).unwrap();
        write!(s, "GET {path} HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
        let mut out = String::new();
        let _ = s.read_to_string(&mut out);
        out
    }

    /// A pretend Discord on this PC, from the browser's visit to handing the permission back.
    #[test]
    fn signing_in_works_from_start_to_finish() {
        let api = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", api.local_addr().unwrap());
        let log = Arc::new(Mutex::new(Vec::<String>::new()));
        let seen = log.clone();
        std::thread::spawn(move || {
            let mut png = std::io::Cursor::new(Vec::new());
            image::RgbaImage::new(4, 4).write_to(&mut png, image::ImageFormat::Png).unwrap();
            for s in api.incoming() {
                let mut s = s.unwrap();
                s.set_read_timeout(Some(Duration::from_millis(300))).unwrap();
                let (mut text, mut part) = (Vec::new(), [0; 2048]);
                while let Ok(n) = s.read(&mut part) {
                    if n == 0 { break }
                    text.extend_from_slice(&part[..n]);
                }
                let text = String::from_utf8_lossy(&text).into_owned();
                let body: Vec<u8> = match text.split(' ').nth(1).unwrap() {
                    "/oauth2/token" => br#"{"access_token":"pass"}"#.to_vec(),
                    "/users/@me" => br#"{"id":"12","username":"x","global_name":"Test Person","avatar":"ab1"}"#.to_vec(),
                    p if p.starts_with("/avatars/12/ab1.png") => png.get_ref().clone(),
                    _ => b"{}".to_vec(),
                };
                seen.lock().unwrap().push(text);
                write!(s, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).unwrap();
                s.write_all(&body).unwrap();
            }
        });
        let door = TcpListener::bind("127.0.0.1:0").unwrap();
        let at = door.local_addr().unwrap().to_string();
        let data = std::env::temp_dir().join(format!("gamedock-discord-{}", std::process::id()));
        let browser = |url: &str| {
            let state = url.split("state=").nth(1).unwrap().split('&').next().unwrap().to_string();
            let at = at.clone();
            std::thread::spawn(move || {
                visit(&at, "/favicon.ico");
                assert!(visit(&at, "/discord?code=evil&state=guess").contains("expired"));
                assert!(visit(&at, &format!("/discord?code=good1&state={state}")).contains("signed in"));
            });
            Ok(())
        };
        let me = sign_in_with(&ureq::agent(), &base, &base, "77", &door, "http://127.0.0.1:1/discord", &data, &AtomicBool::new(false), browser).unwrap();
        assert_eq!((me.name.as_str(), me.picture), ("Test Person", true));
        assert!(picture_file(&data).is_file());
        let log = log.lock().unwrap().join("\n");
        assert!(log.contains("code=good1") && log.contains("client_id=77") && !log.contains("evil"));
        assert!(log.contains("/oauth2/token/revoke") && log.contains("token=pass"), "the permission is handed back");
        std::fs::remove_dir_all(&data).unwrap();
    }

    #[test]
    fn saying_no_or_stopping_is_fine() {
        let door = TcpListener::bind("127.0.0.1:0").unwrap();
        let at = door.local_addr().unwrap().to_string();
        std::thread::spawn(move || visit(&at, "/discord?error=access_denied&state=s"));
        assert!(wait_for_code(&door, "s", &AtomicBool::new(false), Duration::from_secs(5)).unwrap_err().contains("wasn't connected"));
        assert!(wait_for_code(&door, "s", &AtomicBool::new(true), Duration::from_secs(5)).unwrap_err().contains("cancelled"));
        assert!(wait_for_code(&door, "s", &AtomicBool::new(false), Duration::ZERO).unwrap_err().contains("too long"));
    }
}
