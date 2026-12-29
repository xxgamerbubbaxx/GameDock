//! Shows on Discord what is being played, through the Discord app on this PC. Off until someone
//! switches it on. Games hidden in the library are never mentioned.

use crate::friends::{Playable, playing_now};
use serde_json::{Value, json};
use std::io::{Read, Write};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// OneLobby's number on Discord. Not a secret. Empty until someone registers OneLobby there, and
/// then nothing about Discord shows in the app.
const APP_ID: &str = "";

pub fn ready() -> bool {
    !app_id().is_empty()
}
fn app_id() -> String {
    #[cfg(any(test, feature = "shots"))]
    if let Ok(id) = std::env::var("GAMEDOCK_DISCORD") {
        return id;
    }
    APP_ID.into()
}

/// What the app tells the thread.
#[derive(Default)]
pub struct Told {
    pub on: bool,
    pub games: Vec<Playable>,
    /// How many people sit in the lobby. 0 without one.
    pub party: usize,
}

/// One message: its kind, its length and the words.
fn frame(kind: u32, body: &Value) -> Vec<u8> {
    let text = body.to_string();
    [&kind.to_le_bytes()[..], &(text.len() as u32).to_le_bytes(), text.as_bytes()].concat()
}

fn answer(pipe: &mut impl Read) -> Option<(u32, Value)> {
    let mut head = [0u8; 8];
    pipe.read_exact(&mut head).ok()?;
    let word = |i: usize| u32::from_le_bytes(head[i..i + 4].try_into().unwrap());
    let len = word(4) as usize;
    let mut body = vec![0u8; (len <= 65_536).then_some(len)?];
    pipe.read_exact(&mut body).ok()?;
    Some((word(0), serde_json::from_slice(&body).ok()?))
}

fn activity(game: Option<&str>, party: usize, since: u64) -> Value {
    if game.is_none() && party == 0 {
        return Value::Null;
    }
    // Discord wants at least two letters.
    let details = game.filter(|g| g.chars().count() > 1).unwrap_or("Picking a game");
    let mut a = json!({ "details": details, "timestamps": { "start": since } });
    if party > 0 {
        a["state"] = format!("In a lobby ({party} of 8)").into();
    }
    a
}

struct Line {
    pipe: std::fs::File,
    count: u64,
}

impl Line {
    fn open(id: &str) -> Option<Line> {
        let pipe = (0..10).find_map(|n| std::fs::OpenOptions::new().read(true).write(true).open(format!(r"\\.\pipe\discord-ipc-{n}")).ok())?;
        let mut line = Line { pipe, count: 0 };
        line.pipe.write_all(&frame(0, &json!({ "v": 1, "client_id": id }))).ok()?;
        answer(&mut line.pipe).filter(|(kind, v)| *kind == 1 && v["evt"] == "READY").map(|_| line)
    }
    fn say(&mut self, activity: &Value) -> Option<()> {
        self.count += 1;
        let body = json!({ "cmd": "SET_ACTIVITY", "args": { "pid": std::process::id(), "activity": activity }, "nonce": self.count.to_string() });
        self.pipe.write_all(&frame(1, &body)).ok()?;
        answer(&mut self.pipe).filter(|(kind, _)| *kind == 1).map(|_| ())
    }
}

pub fn start() -> Arc<Mutex<Told>> {
    let told: Arc<Mutex<Told>> = Default::default();
    let id = app_id();
    if !id.is_empty() {
        let told = told.clone();
        std::thread::spawn(move || {
            let mut line: Option<Line> = None;
            let mut shown = (None::<String>, 0usize);
            let mut since = crate::core::now();
            loop {
                let (on, games, party) = {
                    let t = told.lock().unwrap_or_else(|e| e.into_inner());
                    (t.on, t.games.clone(), t.party)
                };
                if !on {
                    // Letting go of the pipe clears the status.
                    (line, shown) = (None, (None, 0));
                } else {
                    let now = (playing_now(&games), party);
                    if now.0 != shown.0 {
                        since = crate::core::now();
                    }
                    let fresh = line.is_none();
                    if fresh && (now.0.is_some() || now.1 > 0) {
                        line = Line::open(&id);
                    }
                    if let Some(l) = line.as_mut().filter(|_| fresh || now != shown) {
                        match l.say(&activity(now.0.as_deref(), now.1, since)) {
                            Some(()) => shown = now,
                            None => line = None,
                        }
                    }
                }
                std::thread::sleep(Duration::from_secs(if on { 15 } else { 5 }));
            }
        });
    }
    told
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_have_the_shape_discord_reads() {
        let f = frame(1, &json!({ "a": "é" }));
        assert_eq!((&f[..8], f.len()), (&[1, 0, 0, 0, 10, 0, 0, 0][..], 18));
        assert_eq!(answer(&mut &f[..]), Some((1, json!({ "a": "é" }))));
        assert_eq!(answer(&mut &[1, 0, 0, 0, 255, 255, 255, 255][..]), None, "nothing that big is read");
    }

    #[test]
    fn the_status_says_what_is_going_on() {
        assert_eq!(activity(None, 0, 5), Value::Null);
        assert_eq!(activity(Some("Doom"), 0, 5), json!({ "details": "Doom", "timestamps": { "start": 5 } }));
        assert_eq!(activity(None, 2, 5)["state"], "In a lobby (2 of 8)");
    }
}
