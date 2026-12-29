//! The lobby: a few friends, a game, who is ready, and a short chat. Its thread only asks the
//! friends server something while this person sits in one.

use crate::friends::{Client, Trouble};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::time::Duration;

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Seat {
    pub id: u64,
    pub name: String,
    pub ready: bool,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Line {
    pub id: u64,
    /// 0 for lines the server wrote, like "Ann joined".
    pub who: u64,
    pub name: String,
    pub text: String,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Party {
    pub id: u64,
    pub me: u64,
    pub owner: u64,
    pub game: String,
    /// How often the owner pressed Start.
    pub starts: u64,
    pub people: Vec<Seat>,
    pub lines: Vec<Line>,
    /// Who has an open invite.
    pub asked: Vec<u64>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Invite {
    /// The lobby's number.
    pub id: u64,
    pub name: String,
    pub game: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Answer {
    pub party: Option<Party>,
    pub invites: Vec<Invite>,
}

pub enum Ask {
    /// The same key as the friends list, or None when friends is off.
    Key(Option<String>),
    Do(&'static str, Value),
}

pub enum Report {
    /// `path` is set when the person asked for something.
    Fresh { answer: Answer, path: Option<&'static str> },
    Failed { text: String, asked: bool },
}

impl Party {
    /// The server only sends new lines, so the ones from before are kept here.
    fn after(mut self, old: Option<&Party>) -> Party {
        if let Some(old) = old.filter(|o| o.id == self.id) {
            let new = std::mem::take(&mut self.lines);
            let last = old.lines.last().map_or(0, |l| l.id);
            self.lines = old.lines.iter().cloned().chain(new.into_iter().filter(|l| l.id > last)).collect();
            let extra = self.lines.len().saturating_sub(100);
            self.lines.drain(..extra);
        }
        self
    }
}

/// `near` is true while the window is in front, when a chat should feel quick.
pub fn start(key: Option<String>, near: Arc<AtomicBool>, report: impl Fn(Report) + Send + 'static) -> Sender<Ask> {
    let (send, asks) = channel();
    std::thread::spawn(move || {
        let mut on = key.is_some();
        let mut me = Client::new(key);
        let mut now: Option<Party> = None;
        // Closing OneLobby doesn't leave the lobby, so look once.
        let mut look = on;
        loop {
            let wait = match (&now, near.load(Ordering::Relaxed)) {
                _ if look => Duration::ZERO,
                (None, _) => Duration::from_secs(3600),
                (_, true) => Duration::from_secs(3),
                (_, false) => Duration::from_secs(10),
            };
            let (path, mut body, asked) = match asks.recv_timeout(wait) {
                Ok(Ask::Key(k)) => {
                    on = k.is_some();
                    (me, now, look) = (Client::new(k), None, on);
                    continue;
                }
                Ok(Ask::Do(path, body)) => (path, body, true),
                Err(RecvTimeoutError::Timeout) if on && (look || now.is_some()) => ("party", json!({}), false),
                Err(RecvTimeoutError::Timeout) => continue,
                Err(RecvTimeoutError::Disconnected) => return,
            };
            look = false;
            if let Some(last) = now.as_ref().and_then(|p| p.lines.last()) {
                body["after"] = last.id.into();
            }
            report(match me.call(path, &body) {
                Ok(v) => match serde_json::from_value::<Answer>(v) {
                    Ok(mut answer) => {
                        now = answer.party.take().map(|p| p.after(now.as_ref()));
                        answer.party = now.clone();
                        Report::Fresh { answer, path: asked.then_some(path) }
                    }
                    Err(_) => Report::Failed { text: "The friends server sent an answer I couldn't read.".into(), asked },
                },
                // The friends list says what is wrong. Here it only means there is no lobby.
                Err(Trouble::Unknown | Trouble::Off) => {
                    now = None;
                    Report::Fresh { answer: Answer::default(), path: None }
                }
                Err(Trouble::Said(text)) => Report::Failed { text, asked },
            });
        }
    });
    send
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chat_lines_add_up() {
        let line = |id: u64| Line { id, text: id.to_string(), ..Default::default() };
        let party = |id: u64, lines: &[u64]| Party { id, lines: lines.iter().map(|l| line(*l)).collect(), ..Default::default() };
        let ids = |p: &Party| p.lines.iter().map(|l| l.id).collect::<Vec<_>>();
        let old = party(1, &[4, 5]);
        assert_eq!(ids(&party(1, &[6]).after(Some(&old))), [4, 5, 6]);
        assert_eq!(ids(&party(1, &[4, 5, 6]).after(Some(&old))), [4, 5, 6], "a full answer repeats nothing");
        assert_eq!(ids(&party(2, &[9]).after(Some(&old))), [9], "another lobby starts fresh");
        let long = party(1, &(1..=100).collect::<Vec<_>>());
        assert_eq!(ids(&party(1, &[101]).after(Some(&long))).len(), 100);
    }
}
