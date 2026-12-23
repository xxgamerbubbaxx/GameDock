//! Mod sites shown inside GameDock's own window, using the Edge engine that comes with Windows.
//!
//! Only trusted mod sites and news sites open here. Downloads are kept from the mod sites alone.

use crate::catalog::{page_name, site_for};
use crate::installer;
use eframe::egui;
use std::path::{Path, PathBuf};
use wry::dpi::{PhysicalPosition, PhysicalSize};
use wry::raw_window_handle::HasWindowHandle;
use wry::{NewWindowResponse, Rect, WebContext, WebView, WebViewBuilder};

pub enum Event {
    Moved(String),
    /// A page wanted a new window; show it in this one.
    Open(String),
    Blocked(String),
    Started(String),
    /// The file, and the trusted site it came from.
    Finished(PathBuf, &'static str),
    Failed,
    /// Edge holds back .jar files until someone confirms them, so GameDock fetches those itself.
    Fetch { url: String, name: String, site: &'static str },
}

pub struct Web {
    view: WebView,
    _context: WebContext,
    placed: Option<(egui::Rect, f32)>,
    shown: bool,
}

/// Where downloads wait until they are checked. Emptied at every start.
pub fn downloads(data: &Path) -> PathBuf {
    data.join("downloads")
}

fn allowed(url: &str) -> bool {
    page_name(url).is_some() || url == "about:blank"
}

/// What to call a refused address in a message: its host, or the start of something odd.
fn short(url: &str) -> String {
    match url.split_once("://") {
        Some((_, rest)) if url.starts_with("http") => rest.split(['/', '?', '#']).next().unwrap_or("").chars().take(60).collect(),
        _ => url.split(':').next().unwrap_or("").chars().take(20).collect(),
    }
}

impl Web {
    pub fn open(window: &impl HasWindowHandle, data: &Path, url: &str, tell: impl Fn(Event) + Clone + 'static) -> Result<Web, String> {
        let mut context = WebContext::new(Some(data.join("web")));
        let folder = downloads(data);
        let (nav, new, start, done, load) = (tell.clone(), tell.clone(), tell.clone(), tell.clone(), tell);
        let view = WebViewBuilder::new_with_web_context(&mut context)
            .with_url(url)
            .with_visible(false)
            .with_background_color((26, 31, 39, 255))
            .with_navigation_handler(move |url| {
                let ok = allowed(&url);
                if !ok {
                    nav(Event::Blocked(short(&url)));
                }
                ok
            })
            .with_new_window_req_handler(move |url, _| {
                new(if allowed(&url) { Event::Open(url) } else { Event::Blocked(short(&url)) });
                NewWindowResponse::Deny
            })
            .with_on_page_load_handler(move |_, url| load(Event::Moved(url)))
            .with_download_started_handler(move |url, path| {
                if site_for(&url).is_none() {
                    start(Event::Blocked(short(&url)));
                    return false;
                }
                let name = path.file_name().map_or("mod.zip".into(), |n| n.to_string_lossy().into_owned());
                if name.to_lowercase().ends_with(".jar") {
                    start(Event::Fetch { site: site_for(&url).map_or("", |s| s.name), url, name });
                    return false;
                }
                let dir = folder.join(installer::unique());
                if std::fs::create_dir_all(&dir).is_err() {
                    start(Event::Failed);
                    return false;
                }
                *path = dir.join(&name);
                start(Event::Started(name));
                true
            })
            .with_download_completed_handler(move |url, path, ok| {
                done(match (site_for(&url), path) {
                    (Some(site), Some(path)) if ok => Event::Finished(path, site.name),
                    _ => Event::Failed,
                });
            })
            .build_as_child(window)
            .map_err(|_| "Couldn't open the site inside GameDock. Installing Microsoft Edge WebView2 usually fixes this.".to_string())?;
        Ok(Web { view, _context: context, placed: None, shown: false })
    }

    pub fn go(&self, url: &str) {
        if allowed(url) {
            let _ = self.view.load_url(url);
        }
    }
    pub fn back(&self) {
        let _ = self.view.go_back();
    }
    pub fn reload(&self) {
        let _ = self.view.reload();
    }
    /// Gives the keyboard back to GameDock's own text boxes.
    pub fn release_keys(&self) {
        let _ = self.view.focus_parent();
    }
    #[cfg(feature = "shots")]
    pub fn run(&self, js: &str) {
        let _ = self.view.evaluate_script(js);
    }

    /// The site is a window of its own on top of ours, so it has to be moved and hidden by hand.
    pub fn place(&mut self, rect: Option<egui::Rect>, scale: f32) {
        if let Some(r) = rect.filter(|r| self.placed != Some((*r, scale))) {
            let at = |v: f32| (v * scale).round() as i32;
            let size = PhysicalSize::new(at(r.width()).max(1) as u32, at(r.height()).max(1) as u32);
            let _ = self.view.set_bounds(Rect { position: PhysicalPosition::new(at(r.left()), at(r.top())).into(), size: size.into() });
            self.placed = Some((r, scale));
        }
        if self.shown != rect.is_some() {
            self.shown = rect.is_some();
            let _ = self.view.set_visible(self.shown);
        }
    }
}

/// Downloads one file from a trusted site. Refuses to be sent on to any other place.
pub fn fetch(data: &Path, url: &str, name: &str) -> Result<PathBuf, String> {
    use ureq::ResponseExt;
    let failed = |_| "The download didn't finish. Try again.".to_string();
    let net = crate::catalog::agent_with(std::time::Duration::from_secs(600));
    let mut answer = net.get(url).call().map_err(failed)?;
    if site_for(&answer.get_uri().to_string()).is_none() {
        return Err("That download comes from a site GameDock doesn't trust, so I stopped it.".into());
    }
    let bytes = answer.body_mut().with_config().limit(500_000_000).read_to_vec().map_err(failed)?;
    let name = Path::new(name).file_name().ok_or("That download has no usable name.")?;
    let dir = downloads(data).join(installer::unique());
    let saved = std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(dir.join(name), bytes));
    saved.map_err(|e| format!("Couldn't save the download: {e}"))?;
    Ok(dir.join(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_trusted_pages_open() {
        for good in ["https://www.nexusmods.com/games", "https://users.nexusmods.com/auth/sign_in", "about:blank"] {
            assert!(allowed(good), "{good}");
        }
        for bad in ["nxm://x", "file:///C:/Windows/win.ini", "javascript:alert(1)", "http://www.nexusmods.com/", "https://ads.example/", "data:text/html,x", "blob:https://www.nexusmods.com/1"] {
            assert!(!allowed(bad), "{bad}");
        }
        assert_eq!(short("https://ads.example/a?b"), "ads.example");
        assert_eq!(short("nxm://cyberpunk2077/mods/1"), "nxm");
    }
}
