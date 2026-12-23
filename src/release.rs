//! The button that sends the running developer build to everyone. Only GameDock Dev has it.
//!
//! dev-build.ps1 keeps the code of each developer build on this PC. Releasing puts exactly that
//! code on GitHub, and GitHub then tests, builds and publishes it (see release.yml). People are
//! offered the new version in their app and choose for themselves when to take it.

use super::*;
use crate::switches::{FEATURES, Off, Switches};
use serde_json::{Value, json};

const API: &str = "https://api.github.com/repos/xxgamerbubbaxx/GameDock";
/// GitHub fills in most of this form from the address.
const NEW_KEY: &str = "https://github.com/settings/personal-access-tokens/new?name=GameDock%20release%20button&description=Lets%20GameDock%20Dev%20publish%20a%20build&target_name=xxgamerbubbaxx&expires_in=90&contents=write";
const KEY_NAME: &str = "GameDock Dev release key";
const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Clone, Debug, PartialEq)]
enum Step {
    Ask,
    Working(&'static str),
    Building,
    Out,
    Failed(String),
}

/// The code of one build, as saved by dev-build.ps1.
#[derive(Clone, Debug, serde::Deserialize)]
struct Source {
    version: String,
    /// The newest upload on GitHub that this code was made from.
    base: String,
    files: std::collections::BTreeMap<String, String>,
}

pub struct Desk {
    pub open: bool,
    typed: String,
    key: Option<String>,
    source: Result<Source, String>,
    step: Arc<Mutex<Step>>,
}

impl Default for Desk {
    fn default() -> Desk {
        Desk { open: false, typed: String::new(), key: None, source: Err(String::new()), step: Arc::new(Mutex::new(Step::Ask)) }
    }
}

impl Desk {
    pub fn show_up(&mut self, data: &Path) {
        self.open = true;
        self.key = key::read(KEY_NAME);
        #[cfg(feature = "shots")]
        if let Ok(k) = std::env::var("GAMEDOCK_KEY") {
            self.key = Some(k).filter(|k| !k.is_empty());
        }
        self.source = source_of_this_build(data);
        let mut step = self.step.lock().unwrap_or_else(|e| e.into_inner());
        if matches!(*step, Step::Failed(_)) {
            *step = Step::Ask;
        }
    }

    fn start(&self, ctx: &Context, data: &Path) {
        let (Some(key), Ok(source)) = (self.key.clone(), self.source.clone()) else { return };
        let (step, ctx, dev) = (self.step.clone(), ctx.clone(), data.join("dev"));
        let tell = move |s: Step| {
            *step.lock().unwrap_or_else(|e| e.into_inner()) = s;
            ctx.request_repaint();
        };
        tell(Step::Working("Checking GitHub"));
        std::thread::spawn(move || {
            let work = std::panic::AssertUnwindSafe(|| {
                let net = catalog::agent_with(std::time::Duration::from_secs(60));
                match publish(&net, API, &key, &source, &tell) {
                    Ok(commit) => {
                        // The next developer build starts from here.
                        let _ = std::fs::write(dev.join("released.txt"), &commit);
                        tell(Step::Building);
                        tell(watch(&net, &commit));
                    }
                    Err(e) => tell(Step::Failed(e)),
                }
            });
            if std::panic::catch_unwind(work).is_err() {
                tell(Step::Failed("Something went wrong in GameDock Dev. Look at GitHub to see if the build went out.".into()));
            }
        });
    }

    pub fn show(&mut self, ctx: &Context, data: &Path, newer: bool) {
        if !self.open {
            return;
        }
        let step = self.step.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let frame = Frame::new().fill(side_color()).stroke(Stroke::new(1.0, line_color())).corner_radius(12.0).inner_margin(24.0);
        let shown = Modal::new(Id::unique("release")).frame(frame).backdrop_color(Color32::from_black_alpha(170)).show(ctx, |ui| {
            ui.set_width(480.0);
            let say = |ui: &mut Ui, text: &str| {
                ui.add(Label::new(RichText::new(text).color(dim_color())).wrap());
            };
            match (&step, &self.source) {
                (Step::Working(what), _) => {
                    ui.horizontal(|ui| {
                        ui.add(Spinner::new().size(22.0).color(accent_color()));
                        ui.label(RichText::new(*what).font(bold(15.0)));
                    });
                }
                (Step::Building, _) => {
                    ui.label(RichText::new(format!("{VERSION} is on its way")).font(title(21.0)));
                    say(ui, "GitHub is testing and building it. That usually takes about 6 minutes. You can close this window or GameDock, and it carries on.");
                    ui.add_space(6.0);
                    progress_bar(ui, None);
                    ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
                    ui.add_space(8.0);
                    if button(ui, icon::DONE, "Close", Kind::Plain).clicked() {
                        self.open = false;
                    }
                }
                (Step::Out, _) => {
                    ui.label(RichText::new(format!("{VERSION} is out")).font(title(21.0)));
                    say(ui, "Everyone with GameDock is offered it now, and they choose when to update. It becomes the main download on GitHub in about a day.");
                    ui.add_space(8.0);
                    if button(ui, icon::DONE, "Close", Kind::Primary).clicked() {
                        self.open = false;
                    }
                }
                (Step::Failed(why), _) | (Step::Ask, Err(why)) => {
                    ui.label(RichText::new("This build can't go out yet").font(title(21.0)));
                    ui.add(Label::new(why.as_str()).wrap());
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if button(ui, icon::DONE, "Close", Kind::Primary).clicked() {
                            self.open = false;
                        }
                        if self.key.is_some() && button(ui, icon::REFRESH, "Use another key", Kind::Plain).clicked() {
                            key::forget(KEY_NAME);
                            self.key = None;
                            *self.step.lock().unwrap_or_else(|e| e.into_inner()) = Step::Ask;
                        }
                    });
                }
                (Step::Ask, Ok(_)) if self.key.is_none() => self.ask_key(ui),
                (Step::Ask, Ok(_)) => {
                    ui.label(RichText::new(format!("Release {VERSION} to everyone?")).font(title(21.0)));
                    say(ui, "This puts the build you're using now on GitHub. People see an Update button and choose when to update. You can't take it back from someone who already has it.");
                    if newer {
                        note(ui, icon::WARNING, BAD, "A newer developer build is waiting for you. This releases the one you have open now.");
                    }
                    if let Some((_, lines)) = patch_notes().first() {
                        ui.add_space(6.0);
                        ui.label(RichText::new("What people will read").font(bold(14.0)));
                        ScrollArea::vertical().max_height(180.0).auto_shrink([false, true]).show(ui, |ui| note_lines(ui, lines));
                    }
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if button(ui, icon::OPEN, "Release it", Kind::Primary).clicked() {
                            self.start(ctx, data);
                        }
                        if button(ui, icon::CLOCK, "Not yet", Kind::Plain).clicked() {
                            self.open = false;
                        }
                    });
                }
            }
        });
        if shown.should_close() && !matches!(step, Step::Working(_)) {
            self.open = false;
        }
    }

    /// Puts what was copied into the key box, in place of what is there.
    pub fn paste(&mut self, ctx: &Context) {
        self.typed.clear();
        ctx.memory_mut(|m| m.request_focus(Id::unique("release-key")));
        ctx.send_viewport_cmd(ViewportCommand::RequestPaste);
    }

    fn ask_key(&mut self, ui: &mut Ui) {
        ui.label(RichText::new("Connect GitHub once").font(title(21.0)));
        for line in [
            "GitHub needs to know it's you. You make a key there that can change GameDock and nothing else.",
            "1. Press Open GitHub and sign in. Most of the form is filled in already.",
            "2. Under Repository access, choose Only select repositories and pick GameDock.",
            "3. Under Permissions, check that Contents says Read and write.",
            "4. Press Generate token, copy the key and paste it here.",
        ] {
            ui.add(Label::new(RichText::new(line).color(dim_color())).wrap());
        }
        ui.add_space(4.0);
        if button(ui, icon::OPEN, "Open GitHub", Kind::Plain).clicked() {
            let _ = open(NEW_KEY, "", None);
        }
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if button(ui, icon::DOWNLOAD, "Paste", Kind::Plain).clicked() {
                self.paste(ui.ctx());
            }
            let edit = egui::TextEdit::singleline(&mut self.typed).id(Id::unique("release-key")).password(true).hint_text("Paste the key here");
            ui.add_sized(vec2(ui.available_width(), 34.0), edit.align(Align2::LEFT_CENTER));
        });
        ui.add(Label::new(RichText::new("Windows keeps the key safe on this PC. Don't share it with anyone, not even in a chat.").color(dim_color()).font(body(12.5))).wrap());
        let typed = self.typed.trim().to_string();
        let right = typed.starts_with("github_pat_") && typed.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
        if !typed.is_empty() && !right {
            note(ui, icon::WARNING, BAD, "That isn't the right kind of key. It starts with github_pat_.");
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if ui.add_enabled_ui(right, |ui| button(ui, icon::DONE, "Save key", Kind::Primary).clicked()).inner {
                self.typed.clear();
                self.key = key::save(KEY_NAME, &typed).then_some(typed);
                if self.key.is_none() {
                    *self.step.lock().unwrap_or_else(|e| e.into_inner()) = Step::Failed("Windows couldn't save the key. Try again.".into());
                }
            }
            if button(ui, icon::CLOCK, "Not now", Kind::Plain).clicked() {
                self.typed.clear();
                self.open = false;
            }
        });
    }
}

fn source_of_this_build(data: &Path) -> Result<Source, String> {
    let missing = "GameDock doesn't have the code of this build. Update to the newest developer build first, then press the button again.";
    let me = std::env::current_exe().and_then(std::fs::read).map_err(|_| missing)?;
    let text = std::fs::read_to_string(data.join("dev").join("source").join(format!("{}.json", updater::hash_of(&me)))).map_err(|_| missing)?;
    let source: Source = serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|_| missing)?;
    if source.version != VERSION || !source.files.contains_key("Cargo.toml") {
        return Err(missing.into());
    }
    Ok(source)
}

/// One question to GitHub: the status and the answer. `body` holds the method and what to send.
fn ask(net: &ureq::Agent, key: Option<&str>, url: &str, body: Option<(&str, Value)>) -> Result<(u16, Value), String> {
    let lost = |_| "Couldn't reach GitHub. Check your internet connection and try again.".to_string();
    let sign = |k: &str| format!("Bearer {k}");
    let answer = match body {
        None => {
            let mut r = net.get(url).header("Accept", "application/vnd.github+json");
            if let Some(k) = key {
                r = r.header("Authorization", sign(k));
            }
            r.config().http_status_as_error(false).build().call()
        }
        Some((method, v)) => {
            let mut r = match method {
                "PATCH" => net.patch(url),
                "PUT" => net.put(url),
                _ => net.post(url),
            };
            r = r.header("Accept", "application/vnd.github+json").header("Content-Type", "application/json");
            if let Some(k) = key {
                r = r.header("Authorization", sign(k));
            }
            r.config().http_status_as_error(false).build().send(v.to_string())
        }
    };
    let mut answer = answer.map_err(lost)?;
    let text = answer.body_mut().read_to_string().map_err(lost)?;
    Ok((answer.status().as_u16(), serde_json::from_str(&text).unwrap_or(Value::Null)))
}

/// Why GitHub said no, in words that help.
fn refused(status: u16, v: &Value) -> String {
    match status {
        401 => "GitHub doesn't accept this key any more. Press Use another key and make a new one.".into(),
        403 | 404 => "This key isn't allowed to change GameDock. Make a new one for the GameDock repository, with Contents set to Read and write.".into(),
        _ => format!("GitHub said no: {} (error {status}). Nothing was released.", v["message"].as_str().unwrap_or("no reason given")),
    }
}

/// Puts the code on GitHub as one upload. Returns the upload's id. Nothing changes until the last step.
fn publish(net: &ureq::Agent, api: &str, key: &str, source: &Source, tell: &dyn Fn(Step)) -> Result<String, String> {
    let get = |path: &str| -> Result<(u16, Value), String> { ask(net, Some(key), &format!("{api}{path}"), None) };
    let send = |method: &str, path: &str, v: Value| -> Result<Value, String> {
        let (status, v) = ask(net, Some(key), &format!("{api}{path}"), Some((method, v)))?;
        if (200..300).contains(&status) { Ok(v) } else { Err(refused(status, &v)) }
    };
    let id = |v: &Value, what: &str| v[what].as_str().map(str::to_string).ok_or("GitHub sent an answer I couldn't read. Nothing was released.".to_string());

    match get(&format!("/releases/tags/v{}", source.version))? {
        (404, _) => {}
        (200, _) => return Err(format!("{} is already out. Ask Claude for a build with a new version number.", source.version)),
        (s, v) => return Err(refused(s, &v)),
    }
    let (status, repo) = get("")?;
    if status != 200 {
        return Err(refused(status, &repo));
    }
    let head = || -> Result<String, String> {
        let (status, v) = get("/git/ref/heads/main")?;
        if status != 200 {
            return Err(refused(status, &v));
        }
        id(&v["object"], "sha")
    };
    // Releasing over changes this build doesn't have would silently undo them.
    if head()? != source.base {
        return Err("GitHub has newer changes that this build doesn't have. Ask Claude for a fresh developer build. Nothing was released.".into());
    }

    tell(Step::Working("Sending the code to GitHub"));
    let files: Vec<Value> = source.files.iter().map(|(path, text)| json!({ "path": path, "mode": "100644", "type": "blob", "content": text })).collect();
    let tree = id(&send("POST", "/git/trees", json!({ "tree": files }))?, "sha")?;
    // GitHub's private address, so no real one ends up in public.
    let (login, number) = (repo["owner"]["login"].as_str().unwrap_or("xxgamerbubbaxx"), repo["owner"]["id"].as_u64().unwrap_or(0));
    let author = json!({ "name": login, "email": format!("{number}+{login}@users.noreply.github.com") });
    let commit = json!({ "message": message(&source.version), "tree": tree, "parents": [source.base], "author": author });
    let commit = id(&send("POST", "/git/commits", commit)?, "sha")?;

    tell(Step::Working("Starting the release"));
    if let Err(e) = send("PATCH", "/git/refs/heads/main", json!({ "sha": commit, "force": false })) {
        // The answer can get lost after GitHub has already done it.
        if head().ok().as_ref() != Some(&commit) {
            return Err(e);
        }
    }
    Ok(commit)
}

/// The upload's message is also what people read before they update.
fn message(version: &str) -> String {
    let notes = patch_notes();
    let lines = notes.iter().find(|n| n.0 == version).map(|n| n.1.iter().map(|l| format!("- {l}\n")).collect::<String>()).unwrap_or_default();
    format!("GameDock {version}\n\n{lines}\nCo-Authored-By: Claude Opus 5.6 <noreply@anthropic.com>")
}

/// Waits for GitHub's build to end. These pages are public, so the key stays out of it.
fn watch(net: &ureq::Agent, commit: &str) -> Step {
    let url = format!("{API}/actions/workflows/release.yml/runs?head_sha={commit}");
    for _ in 0..40 {
        std::thread::sleep(std::time::Duration::from_secs(45));
        if let Ok((200, v)) = ask(net, None, &url, None) {
            if let Some(end) = ended(&v) {
                return end;
            }
        }
    }
    Step::Failed("GitHub is taking longer than usual. Look at the Actions page on GitHub to see how it's going.".into())
}

fn ended(runs: &Value) -> Option<Step> {
    let run = &runs["workflow_runs"][0];
    match (run["status"].as_str()?, run["conclusion"].as_str()) {
        ("completed", Some("success")) => Some(Step::Out),
        ("completed", _) => Some(Step::Failed("GitHub couldn't build it, so nobody got it. Ask Claude to look at what went wrong.".into())),
        _ => None,
    }
}

// ---------------------------------------------------------------- switching features off

/// The page with a switch for each feature.
#[derive(Default)]
pub struct Board {
    note: String,
    asked: bool,
    now: Arc<Mutex<Now>>,
}

#[derive(Clone, Default)]
struct Now {
    list: Option<Switches>,
    busy: bool,
    trouble: Option<String>,
}

impl Board {
    fn work(&self, ctx: &Context, job: impl FnOnce() -> Result<Switches, String> + Send + 'static) {
        let (now, ctx) = (self.now.clone(), ctx.clone());
        {
            let mut n = now.lock().unwrap_or_else(|e| e.into_inner());
            (n.busy, n.trouble) = (true, None);
        }
        std::thread::spawn(move || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(job)).unwrap_or(Err("Something went wrong. Try again.".into()));
            let mut n = now.lock().unwrap_or_else(|e| e.into_inner());
            n.busy = false;
            match result {
                Ok(list) => n.list = Some(list),
                Err(e) => n.trouble = Some(e),
            }
            ctx.request_repaint();
        });
    }

    pub fn show(&mut self, ui: &mut Ui, net: &ureq::Agent, acts: &mut Vec<Act>) {
        let ctx = ui.ctx().clone();
        #[allow(unused_mut)]
        let mut key = key::read(KEY_NAME);
        #[cfg(feature = "shots")]
        if let Ok(k) = std::env::var("GAMEDOCK_KEY") {
            key = Some(k).filter(|k| !k.is_empty());
        }
        if !std::mem::replace(&mut self.asked, true) {
            let (net, key) = (net.clone(), key.clone());
            self.work(&ctx, move || read_switches(&net, API, key.as_deref()).map(|r| r.0));
        }
        #[cfg(feature = "shots")]
        if let Some(s) = std::env::var("GAMEDOCK_SWITCHES").ok().and_then(|t| Switches::parse(&t)) {
            *self.now.lock().unwrap() = Now { list: Some(s), ..Default::default() };
        }
        let now = self.now.lock().unwrap_or_else(|e| e.into_inner()).clone();
        ScrollArea::vertical().id_salt("switches").auto_shrink(false).show(ui, |ui| {
            ui.set_max_width((ui.available_width() - 4.0).min(860.0));
            ui.horizontal(|ui| {
                ui.label(RichText::new("Switch features off").font(title(26.0)));
                if now.busy {
                    ui.add(Spinner::new().size(20.0).color(accent_color()));
                }
            });
            ui.add(Label::new(RichText::new("For when something has a bug. It goes off for everyone who has 0.7.0 or newer, within about half an hour, and nobody has to update. People see that it's being fixed.").color(dim_color())).wrap());
            ui.add(Label::new(RichText::new("The next version you release has it back by itself, so the fix reaches people as soon as they update. Everything stays on in GameDock Dev, so you can test the fix.").color(dim_color())).wrap());
            ui.add_space(4.0);
            if let Some(t) = &now.trouble {
                note(ui, icon::WARNING, BAD, t);
            }
            if key.is_none() {
                note(ui, icon::SHIELD, accent_color(), "Connect GitHub first. It's the same key as for releasing.");
                if button(ui, icon::OPEN, "Connect GitHub", Kind::Primary).clicked() {
                    acts.push(Act::Release);
                }
                return;
            }
            let Some(list) = &now.list else {
                if !now.busy && button(ui, icon::REFRESH, "Try again", Kind::Plain).clicked() {
                    self.asked = false;
                }
                return;
            };
            look::field(ui, icon::EDIT, "switch-note", &mut self.note, "A note for people, if you want (write it before switching off)", ui.available_width(), 160);
            ui.add_space(4.0);
            for f in &FEATURES {
                let off = list.off.get(f.id);
                Frame::new().fill(card_color()).stroke(Stroke::new(1.0, if off.is_some() { BAD } else { line_color() })).corner_radius(8.0).inner_margin(Margin::symmetric(18, 11)).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.add_enabled_ui(!now.busy, |ui| switch(ui, off.is_none(), f.name)).inner {
                                let (net, key, note, on) = (net.clone(), key.clone().unwrap_or_default(), self.note.trim().to_string(), off.is_some());
                                self.work(&ctx, move || set_switch(&net, API, &key, f.id, f.name, on, &note));
                                self.note.clear();
                            }
                            ui.with_layout(Layout::top_down(Align::Min), |ui| {
                                ui.spacing_mut().item_spacing.y = 2.0;
                                ui.label(RichText::new(f.name).font(bold(14.5)));
                                let text = match off {
                                    Some(o) => format!("Off for everyone up to version {}. {}", o.up_to, o.note),
                                    None => f.about.to_string(),
                                };
                                ui.add(Label::new(RichText::new(text).color(if off.is_some() { BAD } else { dim_color() }).font(body(13.0))).wrap());
                            });
                        });
                    });
                });
            }
            ui.add_space(20.0);
        });
    }
}

const SWITCH_FILE: &str = "/contents/switches.json";

/// The list as GitHub has it now, and the file's id, which is needed to change it.
fn read_switches(net: &ureq::Agent, api: &str, key: Option<&str>) -> Result<(Switches, Option<String>), String> {
    let (status, v) = ask(net, key, &format!("{api}{SWITCH_FILE}?ref=switches"), None)?;
    match status {
        200 => {
            let text = v["content"].as_str().and_then(from_base64).and_then(|b| String::from_utf8(b).ok());
            let list = text.as_deref().and_then(Switches::parse).ok_or("The list on GitHub can't be read. Ask Claude to look at it.")?;
            Ok((list, v["sha"].as_str().map(str::to_string)))
        }
        404 => Ok(Default::default()),
        s => Err(refused(s, &v).replace(" Nothing was released.", "")),
    }
}

/// Switches one feature on or off for everyone. The list has a branch of its own, so this never
/// starts a release or gets in the way of one.
fn set_switch(net: &ureq::Agent, api: &str, key: &str, id: &str, name: &str, on: bool, note: &str) -> Result<Switches, String> {
    let get = |path: &str| ask(net, Some(key), &format!("{api}{path}"), None);
    let send = |method: &str, path: &str, v: Value| -> Result<Value, String> {
        let (status, v) = ask(net, Some(key), &format!("{api}{path}"), Some((method, v)))?;
        if (200..300).contains(&status) { Ok(v) } else { Err(refused(status, &v).replace("released", "changed")) }
    };
    let (mut list, file) = read_switches(net, api, Some(key))?;
    if on {
        list.off.remove(id);
    } else {
        // Up to what people have, not what is still being worked on here: that is where the fix goes.
        let (status, v) = get("/releases?per_page=20")?;
        let newest = v.as_array().into_iter().flatten().filter_map(|r| r["tag_name"].as_str()).map(|t| t.trim_start_matches('v')).max_by_key(|t| updater::numbers(t));
        let up_to = newest.filter(|t| status == 200 && updater::numbers(t).is_some()).ok_or("Couldn't find out which version is out now. Try again.")?.to_string();
        list.off.insert(id.into(), Off { up_to, note: note.into() });
    }
    if get("/git/ref/heads/switches")?.0 == 404 {
        let (_, main) = get("/git/ref/heads/main")?;
        let sha = main["object"]["sha"].as_str().ok_or("GitHub sent an answer I couldn't read. Nothing was changed.")?;
        send("POST", "/git/refs", json!({ "ref": "refs/heads/switches", "sha": sha }))?;
    }
    let (_, repo) = get("")?;
    let (login, number) = (repo["owner"]["login"].as_str().unwrap_or("xxgamerbubbaxx"), repo["owner"]["id"].as_u64().unwrap_or(0));
    let me = json!({ "name": login, "email": format!("{number}+{login}@users.noreply.github.com") });
    let text = serde_json::to_string_pretty(&list).map_err(|e| e.to_string())?;
    let mut body = json!({ "message": format!("Switch {} {name}", if on { "on" } else { "off" }), "content": to_base64(text.as_bytes()), "branch": "switches", "author": me, "committer": me });
    if let Some(sha) = file {
        body["sha"] = json!(sha);
    }
    send("PUT", SWITCH_FILE, body)?;
    Ok(list)
}

const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn to_base64(bytes: &[u8]) -> String {
    let mut out = String::new();
    for c in bytes.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            out.push(if i <= c.len() { LETTERS[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
        }
    }
    out
}

fn from_base64(text: &str) -> Option<Vec<u8>> {
    let (mut out, mut bits, mut have) = (Vec::new(), 0u32, 0);
    for b in text.bytes().filter(|b| !b.is_ascii_whitespace() && *b != b'=') {
        bits = bits << 6 | LETTERS.iter().position(|l| *l == b)? as u32;
        have += 6;
        if have >= 8 {
            have -= 8;
            out.push((bits >> have) as u8);
            bits &= (1 << have) - 1;
        }
    }
    Some(out)
}

/// The key lives in Windows' own password store.
mod key {
    use windows_sys::Win32::Security::Credentials::{CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC, CREDENTIALW, CredDeleteW, CredFree, CredReadW, CredWriteW};

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain([0]).collect()
    }

    pub fn save(name: &str, key: &str) -> bool {
        let (mut name, mut blob) = (wide(name), key.as_bytes().to_vec());
        // SAFETY: every pointer is to a buffer that lives until the call returns, and zero is valid for the rest.
        unsafe {
            let mut c: CREDENTIALW = std::mem::zeroed();
            (c.Type, c.Persist) = (CRED_TYPE_GENERIC, CRED_PERSIST_LOCAL_MACHINE);
            c.TargetName = name.as_mut_ptr();
            (c.CredentialBlob, c.CredentialBlobSize) = (blob.as_mut_ptr(), blob.len() as u32);
            CredWriteW(&c, 0) != 0
        }
    }

    pub fn read(name: &str) -> Option<String> {
        let mut found: *mut CREDENTIALW = std::ptr::null_mut();
        // SAFETY: Windows fills `found` in when it says yes, and it is read before it is freed.
        unsafe {
            if CredReadW(wide(name).as_ptr(), CRED_TYPE_GENERIC, 0, &mut found) == 0 {
                return None;
            }
            let c = &*found;
            let key = if c.CredentialBlobSize == 0 { None } else { String::from_utf8(std::slice::from_raw_parts(c.CredentialBlob, c.CredentialBlobSize as usize).to_vec()).ok() };
            CredFree(found as _);
            key
        }
    }

    pub fn forget(name: &str) {
        // SAFETY: the name is a finished string that outlives the call.
        unsafe { CredDeleteW(wide(name).as_ptr(), CRED_TYPE_GENERIC, 0) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Read, Write};

    /// A pretend GitHub on this PC. `replies` maps "METHOD /path" to a status and an answer.
    fn pretend(replies: Vec<(&'static str, u16, Value)>) -> (String, Arc<Mutex<Vec<(String, Value)>>>) {
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let (url, log) = (format!("http://{}", server.local_addr().unwrap()), Arc::new(Mutex::new(vec![])));
        let seen = log.clone();
        std::thread::spawn(move || {
            for stream in server.incoming() {
                let mut from = BufReader::new(stream.unwrap());
                let (mut first, mut size, mut signed) = (String::new(), 0, false);
                from.read_line(&mut first).unwrap();
                loop {
                    let mut line = String::new();
                    from.read_line(&mut line).unwrap();
                    let line = line.trim().to_lowercase();
                    if line.is_empty() {
                        break;
                    }
                    signed |= line == "authorization: bearer github_pat_test";
                    if let Some(n) = line.strip_prefix("content-length:") {
                        size = n.trim().parse().unwrap();
                    }
                }
                let mut body = vec![0; size];
                from.read_exact(&mut body).unwrap();
                let what = first.rsplit_once(' ').unwrap().0.to_string();
                seen.lock().unwrap().push((what.clone(), serde_json::from_slice(&body).unwrap_or(Value::Null)));
                let (status, answer) = match replies.iter().find(|r| r.0 == what) {
                    Some(r) if signed => (r.1, r.2.to_string()),
                    Some(_) => (401, "{}".into()),
                    None => (500, "{}".into()),
                };
                let _ = write!(from.get_mut(), "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{answer}", answer.len());
            }
        });
        (url, log)
    }

    fn good() -> Vec<(&'static str, u16, Value)> {
        vec![
            ("GET /releases/tags/v0.6.1", 404, json!({})),
            ("GET ", 200, json!({ "owner": { "login": "someone", "id": 7 } })),
            ("GET /", 200, json!({ "owner": { "login": "someone", "id": 7 } })),
            ("GET /git/ref/heads/main", 200, json!({ "object": { "sha": "base" } })),
            ("POST /git/trees", 201, json!({ "sha": "tree" })),
            ("POST /git/commits", 201, json!({ "sha": "commit" })),
            ("PATCH /git/refs/heads/main", 200, json!({})),
        ]
    }

    fn try_with(change: &[(&'static str, u16, Value)]) -> (Result<String, String>, Vec<(String, Value)>) {
        let mut replies = good();
        for c in change {
            *replies.iter_mut().find(|r| r.0 == c.0).unwrap() = c.clone();
        }
        let (url, log) = pretend(replies);
        let source = Source { version: "0.6.1".into(), base: "base".into(), files: [("Cargo.toml".to_string(), "a \"b\"\n".to_string()), ("src/x.rs".into(), "é".into())].into() };
        let result = publish(&ureq::agent(), &url, "github_pat_test", &source, &|_| {});
        let log = log.lock().unwrap().clone();
        (result, log)
    }

    #[test]
    fn a_release_sends_exactly_the_saved_code() {
        let (result, log) = try_with(&[]);
        assert_eq!(result.as_deref(), Ok("commit"));
        let body = |what: &str| log.iter().find(|l| l.0 == what).unwrap().1.clone();
        assert_eq!(body("POST /git/trees"), json!({ "tree": [
            { "path": "Cargo.toml", "mode": "100644", "type": "blob", "content": "a \"b\"\n" }, { "path": "src/x.rs", "mode": "100644", "type": "blob", "content": "é" },
        ] }), "no base tree, so nothing old stays behind");
        let commit = body("POST /git/commits");
        assert_eq!((&commit["tree"], &commit["parents"], &commit["author"]["email"]), (&json!("tree"), &json!(["base"]), &json!("7+someone@users.noreply.github.com")));
        assert!(commit["message"].as_str().unwrap().starts_with("GameDock 0.6.1\n\n- "));
        assert_eq!(body("PATCH /git/refs/heads/main"), json!({ "sha": "commit", "force": false }));
        assert!(log.last().unwrap().0.starts_with("PATCH"), "people are only affected by the very last step");
    }

    #[test]
    fn a_release_stops_when_something_is_off() {
        for (change, says) in [
            (("GET /releases/tags/v0.6.1", 200, json!({})), "already out"),
            (("GET /releases/tags/v0.6.1", 401, json!({})), "doesn't accept this key"),
            (("GET /git/ref/heads/main", 200, json!({ "object": { "sha": "other" } })), "newer changes"),
            (("POST /git/trees", 403, json!({})), "isn't allowed"),
            (("POST /git/commits", 422, json!({ "message": "odd" })), "odd"),
        ] {
            let what = change.0;
            let (result, log) = try_with(&[change]);
            assert!(result.unwrap_err().contains(says), "{what}");
            assert!(!log.iter().any(|l| l.0.starts_with("PATCH")), "{what} must not release anything");
        }
        assert!(try_with(&[("PATCH /git/refs/heads/main", 422, json!({ "message": "not a fast forward" }))]).0.unwrap_err().contains("fast forward"));
    }

    #[test]
    fn a_feature_goes_off_and_on() {
        for t in ["", "a", "ab", "abc", "{\"off\":{}} \u{e9}"] {
            assert_eq!(from_base64(&to_base64(t.as_bytes())).unwrap(), t.as_bytes());
        }
        assert_eq!(to_base64(b"hello"), "aGVsbG8=");
        assert_eq!(from_base64("aGVs\nbG8="), Some(b"hello".to_vec()));

        let tags = json!([{ "tag_name": "v0.6.9" }, { "tag_name": "v0.10.0" }, { "tag_name": "odd" }]);
        let first = vec![
            ("GET /contents/switches.json?ref=switches", 404, json!({})), ("GET /releases?per_page=20", 200, tags.clone()),
            ("GET /git/ref/heads/switches", 404, json!({})), ("GET /git/ref/heads/main", 200, json!({ "object": { "sha": "m" } })),
            ("POST /git/refs", 201, json!({})), ("GET ", 200, json!({ "owner": { "login": "someone", "id": 7 } })), ("GET /", 200, json!({ "owner": { "login": "someone", "id": 7 } })),
            ("PUT /contents/switches.json", 201, json!({})),
        ];
        let (url, log) = pretend(first);
        let net = ureq::agent();
        let list = set_switch(&net, &url, "github_pat_test", "mods", "Installing mods", false, "Fixing it.").unwrap();
        assert_eq!(list.off["mods"], Off { up_to: "0.10.0".into(), note: "Fixing it.".into() });
        let put = log.lock().unwrap().iter().find(|l| l.0.starts_with("PUT")).unwrap().1.clone();
        assert_eq!((&put["branch"], &put["message"], put.get("sha")), (&json!("switches"), &json!("Switch off Installing mods"), None));
        let stored = put["content"].as_str().unwrap().to_string();
        assert_eq!(Switches::parse(&String::from_utf8(from_base64(&stored).unwrap()).unwrap()), Some(list));

        // On again, with the file already there.
        let again = vec![
            ("GET /contents/switches.json?ref=switches", 200, json!({ "content": stored, "sha": "f1" })), ("GET /git/ref/heads/switches", 200, json!({})),
            ("GET ", 200, json!({})), ("GET /", 200, json!({})), ("PUT /contents/switches.json", 200, json!({})),
        ];
        let (url, log) = pretend(again);
        assert!(set_switch(&net, &url, "github_pat_test", "mods", "Installing mods", true, "").unwrap().off.is_empty());
        let log = log.lock().unwrap().clone();
        assert_eq!(log.iter().find(|l| l.0.starts_with("PUT")).unwrap().1["sha"], "f1");
        assert!(!log.iter().any(|l| l.0.contains("heads/main") || l.0.starts_with("POST")), "the app's own code is left alone");
        let (url, _) = pretend(vec![("GET /contents/switches.json?ref=switches", 401, json!({}))]);
        assert!(set_switch(&net, &url, "github_pat_test", "mods", "", true, "").unwrap_err().contains("doesn't accept"));
    }

    #[test]
    fn the_build_result_is_read() {
        let run = |s: &str, c: Value| ended(&json!({ "workflow_runs": [{ "status": s, "conclusion": c }] }));
        assert_eq!(run("in_progress", Value::Null), None);
        assert_eq!(ended(&json!({ "workflow_runs": [] })), None);
        assert_eq!(run("completed", json!("success")), Some(Step::Out));
        assert!(matches!(run("completed", json!("failure")), Some(Step::Failed(_))));
    }

    #[test]
    fn windows_keeps_the_key() {
        let name = format!("GameDock test {}", std::process::id());
        assert_eq!(key::read(&name), None);
        assert!(key::save(&name, "github_pat_abc"));
        assert_eq!(key::read(&name).as_deref(), Some("github_pat_abc"));
        key::forget(&name);
        assert_eq!(key::read(&name), None);
    }
}
