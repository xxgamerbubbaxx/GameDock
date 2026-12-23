//! Mod sites shown inside GameDock's own window, using the Edge engine that comes with Windows.
//!
//! Any https site opens here. Downloads remember where they came from, so that the installer can
//! show mods from sites GameDock doesn't know before it installs them.

use crate::catalog::{Origin, host_of, page_name, site_for};
use crate::installer;
use crate::progress::Progress;
use eframe::egui;
use std::cell::RefCell;
use std::collections::HashMap;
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
    /// Where a link led, and the whole address when the person may still choose to open it.
    Blocked(String, Option<String>),
    /// A download without a secure connection.
    Refused(String),
    /// Downloads are told apart by their address.
    Started { url: String, progress: Progress },
    /// The file, and the site it came from.
    Finished { url: String, file: PathBuf, from: Origin },
    Failed(String),
    /// Edge holds back .jar files until someone confirms them, so GameDock fetches those itself.
    Fetch { url: String, name: String, from: Origin },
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
    let mut out = "--disable-features=msWebOOUI,msPdfOOUI".to_string();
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
    host_of(url).is_some() || url == "about:blank"
}

fn is_ad(url: &str) -> bool {
    host_of(url).is_some_and(|h| ADS.iter().any(|a| belongs(&h, a)))
}

fn belongs(host: &str, domain: &str) -> bool {
    host.strip_suffix(domain).is_some_and(|rest| rest.is_empty() || rest.ends_with('.'))
}

/// Whether two pages belong to the same website, going by the last two parts of their address.
fn same_site(a: &str, b: &str) -> bool {
    let end = |u: &str| host_of(u).and_then(|h| h.rmatch_indices('.').nth(1).map(|(i, _)| h[i + 1..].to_string()).or(Some(h)));
    end(a).is_some() && end(a) == end(b)
}

/// What a page wants when it asks for a new window. Ads do this too, so a site that is new here
/// gets a question instead of taking the place of the page.
fn popup(url: String, page: &str, block_ads: bool) -> Option<Event> {
    if block_ads && is_ad(&url) {
        return None;
    }
    Some(if url == "about:blank" || page_name(&url).is_some() || same_site(&url, page) { Event::Open(url) } else { outside(&url) })
}

/// Where a download comes from. None without a secure connection. `last` is the address the page
/// went to last: a known site that sends people on to an unknown one doesn't vouch for it.
fn origin(url: &str, last: &str) -> Option<Origin> {
    let url = url.strip_prefix("blob:").unwrap_or(url);
    let host = host_of(url)?;
    Some(match (site_for(url), host_of(last)) {
        (Some(_), Some(before)) if site_for(last).is_none() => Origin::Untrusted(before),
        (Some(site), _) => Origin::Trusted(site.name),
        (None, _) => Origin::Untrusted(host),
    })
}

/// What someone typed: an address, or words to search for.
pub fn address(typed: &str) -> Option<String> {
    let typed = typed.trim();
    if typed.is_empty() {
        return None;
    }
    let bare = typed.strip_prefix("https://").or(typed.strip_prefix("http://")).unwrap_or(typed);
    let link = format!("https://{bare}");
    if !bare.contains(char::is_whitespace) && host_of(&link).is_some_and(|h| h.trim_matches('.').contains('.')) {
        return Some(link);
    }
    let words: String = typed.bytes().map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else { format!("%{b:02X}") }).collect();
    Some(format!("https://duckduckgo.com/?q={words}"))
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
        // The page being shown, and the last address it went to, which can be a download.
        let (page, last): (Rc<RefCell<String>>, Rc<RefCell<String>>) = (Rc::new(RefCell::new(url.into())), Rc::default());
        let (page_now, last_now) = (page.clone(), last.clone());
        // Where each running download comes from.
        let origins: Rc<RefCell<HashMap<String, Origin>>> = Rc::default();
        let known = origins.clone();
        let upgraded = RefCell::new(String::new());
        let (nav, new, start, done, load) = (tell.clone(), tell.clone(), tell.clone(), tell.clone(), tell);
        let view = WebViewBuilder::new_with_web_context(&mut context)
            .with_url(url)
            .with_additional_browser_args(engine_options(block_ads))
            .with_initialization_script(if block_ads { TIDY } else { "" })
            .with_visible(false)
            .with_background_color((26, 31, 39, 255))
            .with_navigation_handler(move |url| {
                if block_ads && is_ad(&url) {
                    return false;
                }
                if allowed(&url) {
                    *last_now.borrow_mut() = url;
                    return true;
                }
                // Try the secure address of an old link, but only once in a row: some sites send people back.
                match url.strip_prefix("http://").map(|rest| format!("https://{rest}")) {
                    Some(safe) if allowed(&safe) && *upgraded.borrow() != safe => {
                        upgraded.replace(safe.clone());
                        nav(Event::Open(safe));
                    }
                    _ => nav(outside(&url)),
                }
                false
            })
            .with_new_window_req_handler(move |url, _| {
                if let Some(event) = popup(url, &page.borrow(), block_ads) {
                    new(event);
                }
                NewWindowResponse::Deny
            })
            .with_on_page_load_handler(move |_, url| {
                page_now.replace(url.clone());
                load(Event::Moved(url))
            })
            .with_download_started_handler(move |url, path| {
                begun.take();
                let Some(from) = origin(&url, &last.borrow()) else {
                    start(Event::Refused(short(&url)));
                    return false;
                };
                let name = path.file_name().map_or("mod.zip".into(), |n| n.to_string_lossy().into_owned());
                if name.to_lowercase().ends_with(".jar") {
                    start(Event::Fetch { url, name, from });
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
                known.borrow_mut().insert(url.clone(), from);
                start(Event::Started { url, progress });
                true
            })
            .with_download_completed_handler(move |url, path, ok| {
                let from = origins.borrow_mut().remove(&url);
                done(match (from, path) {
                    (Some(from), Some(path)) if ok => Event::Finished { file: path, from, url },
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

/// Downloads one file. A site that sends it on to an unknown place doesn't vouch for that place.
pub fn fetch(data: &Path, url: &str, name: &str, from: Origin, progress: &Progress) -> Result<(PathBuf, Origin), String> {
    use ureq::ResponseExt;
    let failed = |_| "The download didn't finish. Try again.".to_string();
    let net = crate::catalog::agent_with(std::time::Duration::from_secs(600));
    let mut answer = net.get(url).call().map_err(failed)?;
    let end = answer.get_uri().to_string();
    let from = match origin(&end, "") {
        None => return Err("That download isn't sent securely, so I stopped it.".into()),
        Some(Origin::Trusted(_)) => from,
        Some(elsewhere) => elsewhere,
    };
    let bytes = progress.read(&mut answer, 500_000_000).map_err(failed)?;
    let name = Path::new(name).file_name().ok_or("That download has no usable name.")?;
    let dir = downloads(data).join(installer::unique());
    let saved = std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(dir.join(name), bytes));
    saved.map_err(|e| format!("Couldn't save the download: {e}"))?;
    Ok((dir.join(name), from))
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
    fn only_secure_pages_open() {
        for good in ["https://some-site.example/mods", "https://www.nexusmods.com/games", "https://users.nexusmods.com/auth/sign_in", "about:blank"] {
            assert!(allowed(good), "{good}");
        }
        for bad in ["nxm://x", "file:///C:/Windows/win.ini", "javascript:alert(1)", "http://www.nexusmods.com/", "https://nexusmods.com@evil.io/", "data:text/html,x", "blob:https://www.nexusmods.com/1"] {
            assert!(!allowed(bad), "{bad}");
        }
        assert_eq!(short("https://ads.example/a?b"), "ads.example");
        assert_eq!(short("nxm://cyberpunk2077/mods/1"), "nxm");
        // Only plain web links are ever offered.
        let offered = |u: &str| matches!(outside(u), Event::Blocked(_, Some(_)));
        assert!(offered("https://discord.com/invite/x"));
        for bad in ["nxm://x", "file:///C:/Windows/System32/calc.exe", "javascript:alert(1)", "ms-settings:", "http://x.io/", "https://user@evil.io/"] {
            assert!(!offered(bad), "{bad}");
        }
    }

    #[test]
    fn new_windows_of_unknown_sites_ask_and_ads_stay_shut() {
        let page = "https://www.cool-mods.example/a";
        let at = |u: &str, block| popup(u.into(), page, block);
        assert!(at("https://ad.doubleclick.net/x", true).is_none());
        assert!(matches!(at("https://files.cool-mods.example/b.zip", true), Some(Event::Open(_))));
        assert!(matches!(at("https://www.nexusmods.com/", true), Some(Event::Open(_))));
        assert!(matches!(at("https://casino.example/", true), Some(Event::Blocked(_, Some(_)))));
        assert!(matches!(at("ms-settings:", true), Some(Event::Blocked(_, None))));
        assert!(!is_ad("https://notdoubleclick.net/") && !same_site("https://a.example/", "https://b.example.evil.io/"));
    }

    #[test]
    fn downloads_know_where_they_came_from() {
        let nexus = "https://cf-files.nexusmods.com/m.zip";
        let other = |h: &str| Some(Origin::Untrusted(h.into()));
        assert_eq!(origin(nexus, "https://www.nexusmods.com/x"), Some(Origin::Trusted("Nexus Mods")));
        assert_eq!(origin("https://evil.io/m.zip", "https://www.nexusmods.com/x"), other("evil.io"));
        // A known site that sends on to an unknown one.
        assert_eq!(origin(nexus, "https://evil.io/m.zip"), other("evil.io"));
        assert_eq!(origin("blob:https://mega.example/1", "https://mega.example/f"), other("mega.example"));
        for bad in ["http://evil.io/m.zip", "data:application/zip,x", "blob:null/1", "ftp://x.io/a.zip", "file:///C:/a.zip"] {
            assert_eq!(origin(bad, "https://www.nexusmods.com/"), None, "{bad}");
        }
    }

    #[test]
    fn typed_text_becomes_an_address_or_a_search() {
        let go = |t: &str| address(t).unwrap_or_default();
        assert_eq!(go(" moddb.com/mods "), "https://moddb.com/mods");
        assert_eq!(go("http://old-mods.example"), "https://old-mods.example");
        assert_eq!(go("https://a.example/x?y=1"), "https://a.example/x?y=1");
        assert_eq!(go("gta 5 cars & maps"), "https://duckduckgo.com/?q=gta%205%20cars%20%26%20maps");
        for odd in ["skyrim", "file:///C:/Windows", "javascript:alert(1)", "https://x.io@evil.io/", "..."] {
            assert!(go(odd).starts_with("https://duckduckgo.com/?q="), "{odd}");
        }
        assert_eq!(address("  "), None);
    }
}
