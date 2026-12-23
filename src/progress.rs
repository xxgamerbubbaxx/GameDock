//! How far a download has got. The part that downloads fills it in, and the window draws it.

use crate::core::plural;
use std::io::Read;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone, Debug)]
pub struct Progress(Arc<Mutex<State>>);

#[derive(Clone, Debug)]
pub struct State {
    pub name: String,
    pub got: u64,
    /// 0 when the site doesn't say how big the file is.
    pub total: u64,
    began: Instant,
}

impl Progress {
    pub fn new(name: &str) -> Progress {
        Progress(Arc::new(Mutex::new(State { name: name.into(), got: 0, total: 0, began: Instant::now() })))
    }

    /// The next file of the same job.
    pub fn restart(&self, name: &str) {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = State { name: name.into(), got: 0, total: 0, began: Instant::now() };
    }

    pub fn set(&self, got: u64, total: u64) {
        let mut s = self.0.lock().unwrap_or_else(|e| e.into_inner());
        (s.got, s.total) = (got, total);
    }

    pub fn state(&self) -> State {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Reads a whole download, keeping count.
    pub fn read(&self, answer: &mut ureq::http::Response<ureq::Body>, limit: u64) -> Result<Vec<u8>, ureq::Error> {
        let total = answer.body().content_length().unwrap_or(0);
        self.set(0, total);
        let mut from = answer.body_mut().with_config().limit(limit).reader();
        let (mut out, mut part) = (Vec::new(), vec![0; 64 * 1024]);
        loop {
            match from.read(&mut part) {
                Ok(0) => return Ok(out),
                Ok(n) => out.extend_from_slice(&part[..n]),
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(e.into()),
            }
            self.set(out.len() as u64, total);
        }
    }
}

impl State {
    /// 0 to 1, or None when the size isn't known.
    pub fn part(&self) -> Option<f32> {
        (self.total > 0 && self.got <= self.total).then(|| (self.got as f64 / self.total as f64) as f32)
    }

    pub fn done(&self) -> bool {
        self.total > 0 && self.got >= self.total
    }

    /// "12.0 MB of 48.0 MB  ·  6.0 MB/s  ·  6 seconds left"
    pub fn text(&self) -> String {
        self.text_after(self.began.elapsed())
    }

    fn text_after(&self, time: Duration) -> String {
        if self.got == 0 {
            return "Starting".into();
        }
        let mut out = if self.part().is_some() { format!("{} of {}", size(self.got), size(self.total)) } else { size(self.got) };
        // The speed jumps around in the first moments.
        if time.as_secs_f64() < 1.0 || self.done() {
            return out;
        }
        let speed = self.got as f64 / time.as_secs_f64();
        out += &format!("  ·  {}/s", size(speed as u64));
        if self.part().is_some() {
            let left = ((self.total - self.got) as f64 / speed).ceil() as usize;
            out += &format!("  ·  {} left", if left < 60 { plural(left.max(1), "second") } else { plural(left.div_ceil(60), "minute") });
        }
        out
    }
}

fn size(bytes: u64) -> String {
    let mb = bytes as f64 / 1_048_576.0;
    match mb {
        _ if mb >= 1024.0 => format!("{:.2} GB", mb / 1024.0),
        _ if mb >= 1.0 => format!("{mb:.1} MB"),
        _ => format!("{:.0} KB", (bytes as f64 / 1024.0).max(1.0)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_reads_well() {
        let p = Progress::new("a.zip");
        assert_eq!((p.state().part(), p.state().text().as_str()), (None, "Starting"));
        const MB: u64 = 1_048_576;
        let after = |got: u64, total: u64, secs: u64| {
            p.set(got, total);
            p.state().text_after(Duration::from_secs(secs))
        };
        assert_eq!(after(12 * MB, 48 * MB, 2), "12.0 MB of 48.0 MB  ·  6.0 MB/s  ·  6 seconds left");
        assert_eq!(p.state().part(), Some(0.25));
        assert_eq!(after(MB, 601 * MB, 1), "1.0 MB of 601.0 MB  ·  1.0 MB/s  ·  10 minutes left");
        assert_eq!(after(MB / 2, 2 * MB, 0), "512 KB of 2.0 MB");
        assert_eq!(after(4 * MB, 0, 2), "4.0 MB  ·  2.0 MB/s", "no size known");
        assert_eq!(after(48 * MB, 48 * MB, 9), "48.0 MB of 48.0 MB");
        assert!(p.state().done());
        // A site can be wrong about the size.
        assert_eq!(after(9 * MB, 8 * MB, 3), "9.0 MB");
        assert_eq!(p.state().part(), None);
        p.restart("b.zip");
        assert_eq!((p.state().name.as_str(), p.state().got), ("b.zip", 0));
    }
}
