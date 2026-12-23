//! Loads artwork on background threads so the window never stutters.

use eframe::egui::{ColorImage, Context, TextureHandle, TextureOptions};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

#[derive(Clone, Debug)]
pub enum Source {
    File(PathBuf),
    Web(String),
    /// Steam artwork missing from this PC: download once, then keep.
    Steam { id: String, file: &'static str },
}

struct Job {
    key: String,
    source: Source,
    width: u32,
}

pub struct Pictures {
    slots: HashMap<String, Option<TextureHandle>>,
    jobs: Sender<Job>,
    done: Receiver<(String, Option<ColorImage>)>,
}

impl Pictures {
    pub fn new(ctx: &Context, data: &Path) -> Pictures {
        let (jobs, inbox) = channel::<Job>();
        let (outbox, done) = channel();
        let inbox = Arc::new(Mutex::new(inbox));
        let net = crate::catalog::agent();
        for _ in 0..4 {
            let (inbox, outbox, net, ctx) = (inbox.clone(), outbox.clone(), net.clone(), ctx.clone());
            let art = data.join("art");
            std::thread::spawn(move || {
                loop {
                    let job = inbox.lock().unwrap_or_else(|e| e.into_inner()).recv();
                    let Ok(job) = job else { return };
                    // A damaged picture must not take the thread down with it.
                    let image = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| load(&net, &art, &job))).ok().flatten();
                    if outbox.send((job.key, image)).is_err() {
                        return;
                    }
                    ctx.request_repaint();
                }
            });
        }
        Pictures { slots: HashMap::new(), jobs, done }
    }

    pub fn receive(&mut self, ctx: &Context) {
        while let Ok((key, image)) = self.done.try_recv() {
            let texture = image.map(|i| ctx.load_texture(&key, i, TextureOptions::LINEAR));
            self.slots.insert(key, texture);
        }
    }

    /// The picture if it is ready. The first call for a key starts loading it.
    pub fn get(&mut self, key: &str, width: u32, source: impl FnOnce() -> Option<Source>) -> Option<TextureHandle> {
        if let Some(slot) = self.slots.get(key) {
            return slot.clone();
        }
        self.slots.insert(key.to_string(), None);
        if let Some(source) = source() {
            let _ = self.jobs.send(Job { key: key.to_string(), source, width });
        }
        None
    }

    /// Lets go of pictures whose key starts with this, freeing graphics memory.
    pub fn forget(&mut self, prefix: &str) {
        self.slots.retain(|k, _| !k.starts_with(prefix));
    }
}

fn load(net: &ureq::Agent, art: &Path, job: &Job) -> Option<ColorImage> {
    let bytes = match &job.source {
        Source::File(p) => std::fs::read(p).ok()?,
        Source::Web(url) => fetch(net, url)?,
        Source::Steam { id, file } => {
            let kept = art.join(format!("{id}-{file}"));
            match std::fs::read(&kept) {
                Ok(b) => b,
                Err(_) => {
                    let b = fetch(net, &format!("https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/{id}/{file}"))?;
                    image::load_from_memory(&b).ok()?;
                    let _ = std::fs::create_dir_all(art);
                    let _ = std::fs::write(&kept, &b);
                    b
                }
            }
        }
    };
    let mut img = image::load_from_memory(&bytes).ok()?;
    if img.width() > job.width {
        let height = (img.height() as u64 * job.width as u64 / img.width() as u64).max(1) as u32;
        img = img.resize_exact(job.width, height, image::imageops::FilterType::Triangle);
    }
    let rgba = img.to_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    // Graphics cards refuse extreme sizes.
    (size[0] > 0 && size[1] > 0 && size[1] <= 4096).then(|| ColorImage::from_rgba_unmultiplied(size, &rgba))
}

fn fetch(net: &ureq::Agent, url: &str) -> Option<Vec<u8>> {
    net.get(url).call().ok()?.body_mut().with_config().limit(12_000_000).read_to_vec().ok()
}
