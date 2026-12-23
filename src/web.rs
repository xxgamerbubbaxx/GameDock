//! Mod sites shown inside GameDock's own window, using the Edge engine that comes with Windows.
//!
//! Only trusted mod sites and news sites open here. Downloads are kept from the mod sites alone.

use crate::catalog::{page_name, site_for};
use crate::installer;
use crate::progress::Progress;
use eframe::egui;
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2_4;
use webview2_com::{BytesReceivedChangedEventHandler, DownloadStartingEventHandler};
use windows_core::Interface;
use wry::dpi::{PhysicalPosition, PhysicalSize};
use wry::raw_window_handle::HasWindowHandle;
use wry::{NewWindowResponse, Rect, WebContext, WebView, WebViewBuilder, WebViewBuilderExtWindows, WebViewExtWindows};

pub enum Event {
    Moved(String),
    /// A page wanted a new window; show it in this one.
    Open(String),
    /// Where a link led, and the whole address when the person's own browser could open it.
    Blocked(String, Option<String>),
    /// A download from a place that isn't trusted.
    Refused(String),
    /// Downloads are told apart by their address.
    Started { url: String, progress: Progress },
    /// The file, and the trusted site it came from.
    Finished { url: String, file: PathBuf, site: &'static str },
    Failed(String),
    /// Edge holds back .jar files until someone confirms them, so GameDock fetches those itself.
    Fetch { url: String, name: String, site: &'static str },
}

pub struct Web {
    view: WebView,
    _context: WebContext,
    placed: Option<(egui::Rect, f32)>,
    shown: bool,
}

/// Cookies and sign-ins: with ads, and without.
pub const FOLDERS: [&str; 2] = ["web", "web-quiet"];

/// Where downloads wait until they are checked. Emptied at every start.
pub fn downloads(data: &Path) -> PathBuf {
    data.join("downloads")
}

/// Advertising networks, by the end of their address. Sites keep their own hosts.
const ADS: [&str; 96] = [
    "doubleclick.net", "googlesyndication.com", "googleadservices.com", "adservice.google.com", "googletagservices.com", "2mdn.net", "amazon-adsystem.com",
    "adnxs.com", "adsrvr.org", "rubiconproject.com", "pubmatic.com", "openx.net", "criteo.com", "criteo.net", "casalemedia.com", "indexww.com", "sharethrough.com",
    "taboola.com", "outbrain.com", "teads.tv", "smartadserver.com", "sascdn.com", "33across.com", "triplelift.com", "3lift.com", "media.net", "yieldmo.com", "gumgum.com",
    "sovrn.com", "lijit.com", "bidswitch.net", "adform.net", "contextweb.com", "mgid.com", "revcontent.com", "adroll.com", "zedo.com", "propellerads.com",
    "popads.net", "popcash.net", "adsterra.com", "exoclick.com", "exosrv.com", "juicyads.com", "trafficjunky.net", "adcolony.com", "unrulymedia.com", "spotxchange.com",
    "spotx.tv", "springserve.com", "primis.tech", "connatix.com", "ex.co", "vidazoo.com", "aniview.com", "playwire.com", "intergient.com", "intergi.com", "venatusmedia.com",
    "vntsm.com", "nitropay.com", "nitrocnct.com", "adthrive.com", "mediavine.com", "ezoic.net", "ezojs.com", "freestar.com", "freestar.io", "pub.network", "snigelweb.com",
    "adinplay.com", "publift.com", "fuseplatform.net", "monetixads.com",
    // These bring ads back in past blockers, or prepare them.
    "html-load.cc", "btloader.com", "ad-delivery.net", "dns-finder.com", "imasdk.googleapis.com", "creativecdn.com", "richaudience.com", "seedtag.com", "turn.com", "fastclick.net", "durationmedia.net",
    "openxcdn.net", "crwdcntrl.net", "ccgateway.net", "id5-sync.com", "rlcdn.com", "liadm.com", "hadronid.net", "optable.co", "everesttech.net", "adtrafficquality.google", "fundingchoicesmessages.google.com",
];

/// The page engine looks these addresses up as "nowhere", so nothing from them ever loads.
fn engine_options(block_ads: bool) -> String {
    let mut out = "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection".to_string();
    if block_ads {
        let rules: Vec<String> = ADS.iter().map(|a| format!("MAP {a} ~NOTFOUND,MAP *.{a} ~NOTFOUND")).collect();
        out += &format!(" --host-resolver-rules=\"{}\"", rules.join(","));
    }
    out
}

/// Closes the gaps that blocked ads leave behind.
const TIDY: &str = r#"(() => {
  const css = 'ins.adsbygoogle,[id^="google_ads_"],[id^="div-gpt-ad"],[id^="aswift_"],iframe[src*="doubleclick"],iframe[src*="googlesyndication"],iframe[id^="google_ads"],[class*="nitro-ad"],[id^="nitro-"],[data-ad-slot],[data-google-query-id],.ad-container,.ad-wrapper,.ad-slot,.adsbox,.advertisement,.pw-tag,.pw-corner-ad-video,[id^="pw-oop"],#adBanner,.leaderboard_ad,iframe[src*="/media/block/"]{display:none!important}';
  const add = () => { const s = document.createElement('style'); s.textContent = css; (document.head || document.documentElement).appendChild(s); };
  if (document.documentElement) add(); else document.addEventListener('DOMContentLoaded', add);
})();"#;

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

fn outside(url: &str) -> Event {
    Event::Blocked(short(url), crate::catalog::host_of(url).map(|_| url.trim().to_string()))
}

impl Web {
    pub fn open(window: &impl HasWindowHandle, data: &Path, url: &str, block_ads: bool, tell: impl Fn(Event) + Clone + 'static) -> Result<Web, String> {
        // Nexus gives half the download speed when ads are blocked, so its ads stay.
        let block_ads = block_ads && site_for(url).is_none_or(|s| s.name != "Nexus Mods");
        // The engine can't change its options while it runs, so each way has a folder of its own.
        let mut context = WebContext::new(Some(data.join(if block_ads { FOLDERS[1] } else { FOLDERS[0] })));
        let folder = downloads(data);
        // The download that is starting, on its way from the first handler to the one that counts.
        let starting: Rc<RefCell<Option<Progress>>> = Rc::default();
        let begun = starting.clone();
        let (nav, new, start, done, load) = (tell.clone(), tell.clone(), tell.clone(), tell.clone(), tell);
        let view = WebViewBuilder::new_with_web_context(&mut context)
            .with_url(url)
            .with_additional_browser_args(engine_options(block_ads))
            .with_initialization_script(if block_ads { TIDY } else { "" })
            .with_visible(false)
            .with_background_color((26, 31, 39, 255))
            .with_navigation_handler(move |url| {
                let ok = allowed(&url);
                if !ok {
                    nav(outside(&url));
                }
                ok
            })
            .with_new_window_req_handler(move |url, _| {
                new(if allowed(&url) { Event::Open(url) } else { outside(&url) });
                NewWindowResponse::Deny
            })
            .with_on_page_load_handler(move |_, url| load(Event::Moved(url)))
            .with_download_started_handler(move |url, path| {
                begun.take();
                if site_for(&url).is_none() {
                    start(Event::Refused(short(&url)));
                    return false;
                }
                let name = path.file_name().map_or("mod.zip".into(), |n| n.to_string_lossy().into_owned());
                if name.to_lowercase().ends_with(".jar") {
                    start(Event::Fetch { site: site_for(&url).map_or("", |s| s.name), url, name });
                    return false;
                }
                let dir = folder.join(installer::unique());
                if std::fs::create_dir_all(&dir).is_err() {
                    start(Event::Failed(url));
                    return false;
                }
                *path = dir.join(&name);
                let progress = Progress::new(&name);
                *begun.borrow_mut() = Some(progress.clone());
                start(Event::Started { url, progress });
                true
            })
            .with_download_completed_handler(move |url, path, ok| {
                done(match (site_for(&url), path) {
                    (Some(site), Some(path)) if ok => Event::Finished { file: path, site: site.name, url },
                    _ => Event::Failed(url),
                });
            })
            .build_as_child(window)
            .map_err(|_| "Couldn't open the site inside GameDock. Installing Microsoft Edge WebView2 usually fixes this.".to_string())?;
        // Without this, downloads still work but their bar can't tell how far they are.
        let _ = count_downloads(&view, starting);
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

/// Wry only says when a download starts and ends, so ask the page engine itself about the rest.
fn count_downloads(view: &WebView, starting: Rc<RefCell<Option<Progress>>>) -> windows_core::Result<()> {
    let engine: ICoreWebView2_4 = view.webview().cast()?;
    let handler = DownloadStartingEventHandler::create(Box::new(move |_, args| {
        let (Some(args), Some(progress)) = (args, starting.take()) else { return Ok(()) };
        // SAFETY: plain calls into the engine on the thread that owns it, with pointers to our own numbers.
        unsafe {
            let count = BytesReceivedChangedEventHandler::create(Box::new(move |download, _| {
                if let Some(d) = download {
                    let (mut got, mut total) = (0, 0);
                    d.BytesReceived(&mut got)?;
                    d.TotalBytesToReceive(&mut total)?;
                    progress.set(got.max(0) as u64, total.max(0) as u64);
                }
                Ok(())
            }));
            args.DownloadOperation()?.add_BytesReceivedChanged(&count, &mut 0)
        }
    }));
    // SAFETY: as above. The engine keeps the handler for as long as it needs it.
    unsafe { engine.add_DownloadStarting(&handler, &mut 0) }
}

/// Downloads one file from a trusted site. Refuses to be sent on to any other place.
pub fn fetch(data: &Path, url: &str, name: &str, progress: &Progress) -> Result<PathBuf, String> {
    use ureq::ResponseExt;
    let failed = |_| "The download didn't finish. Try again.".to_string();
    let net = crate::catalog::agent_with(std::time::Duration::from_secs(600));
    let mut answer = net.get(url).call().map_err(failed)?;
    if site_for(&answer.get_uri().to_string()).is_none() {
        return Err("That download comes from a site GameDock doesn't trust, so I stopped it.".into());
    }
    let bytes = progress.read(&mut answer, 500_000_000).map_err(failed)?;
    let name = Path::new(name).file_name().ok_or("That download has no usable name.")?;
    let dir = downloads(data).join(installer::unique());
    let saved = std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(dir.join(name), bytes));
    saved.map_err(|e| format!("Couldn't save the download: {e}"))?;
    Ok(dir.join(name))
}

/// Downloads a file that GameDock looked up itself.
pub fn fetch_file(data: &Path, f: &crate::freely::File, progress: &Progress) -> Result<PathBuf, String> {
    use ureq::ResponseExt;
    let failed = |_| "The download didn't finish. Try again.".to_string();
    let mut answer = crate::catalog::agent_with(std::time::Duration::from_secs(900)).get(&f.url).call().map_err(failed)?;
    if !crate::freely::may_come_from(f.site, &answer.get_uri().to_string()) {
        return Err("That download comes from a place GameDock doesn't know, so I stopped it.".into());
    }
    let bytes = progress.read(&mut answer, 2_000_000_000).map_err(failed)?;
    if f.sha256.as_ref().is_some_and(|h| *h != crate::updater::hash_of(&bytes)) {
        return Err("The download was damaged on the way, so I didn't install it. Try again.".into());
    }
    let dir = downloads(data).join(installer::unique());
    std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(dir.join(&f.name), bytes)).map_err(|e| format!("Couldn't save the download: {e}"))?;
    Ok(dir.join(&f.name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ad_blocking_never_touches_the_sites_themselves() {
        let own = crate::catalog::SITES.iter().flat_map(|s| s.domains).copied();
        for d in own.chain(["users.nexusmods.com", "steamstatic.com", "challenges.cloudflare.com", "eurogamer.net", "pcgamer.com", "gamespot.com", "dexerto.com"]) {
            assert!(!ADS.iter().any(|a| d == *a || d.ends_with(&format!(".{a}")) || a.ends_with(&format!(".{d}"))), "{d}");
        }
        assert!(ADS.iter().all(|a| a.bytes().all(|b| b.is_ascii_alphanumeric() || b".-".contains(&b))));
        assert!(!engine_options(false).contains("MAP") && engine_options(true).contains("MAP *.doubleclick.net ~NOTFOUND"));
        assert!(engine_options(true).len() < 12_000, "Windows limits how long a command can be");
    }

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
        // Only plain web links are ever offered to the person's own browser.
        let offered = |u: &str| matches!(outside(u), Event::Blocked(_, Some(_)));
        assert!(offered("https://discord.com/invite/x"));
        for bad in ["nxm://x", "file:///C:/Windows/System32/calc.exe", "javascript:alert(1)", "ms-settings:", "http://x.io/", "https://user@evil.io/"] {
            assert!(!offered(bad), "{bad}");
        }
    }
}
