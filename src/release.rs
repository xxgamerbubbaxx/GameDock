//! The button that sends the running developer build to everyone. Only OneLobby Dev has it.
//!
//! GitHub makes the developer builds from the dev branch (see dev.yml), and each one knows which
//! upload it was made from. Releasing puts exactly that code on main, and GitHub then tests, builds
//! and publishes it (see release.yml). People are offered the new version in their app and choose
//! for themselves when to take it. A build made on this PC has its code saved by dev-build.ps1.

use super::*;
use crate::switches::{FEATURES, Off, Switches};
use serde_json::{Value, json};

pub(super) const API: &str = "https://api.github.com/repos/xxgamerbubbaxx/GameDock";
/// GitHub fills in most of this form from the address.
const NEW_KEY: &str = "https://github.com/settings/personal-access-tokens/new?name=GameDock%20release%20button&description=Lets%20OneLobby%20Dev%20publish%20a%20build&target_name=xxgamerbubbaxx&expires_in=90&contents=write";
/// GitHub's newer keys only work for your own projects, so people who help out need the older kind.
const HELPER_KEY: &str = "https://github.com/settings/tokens/new?scopes=public_repo&description=OneLobby%20Dev";
pub(super) const KEY_NAME: &str = "GameDock Dev release key";
const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Clone, Debug, PartialEq)]
enum Step {
    Ask,
    Working(&'static str),
    Building,
    Out,
    Failed(String),
}

/// The code of one build.
#[derive(Clone, Debug, serde::Deserialize)]
struct Source {
    version: String,
    /// The newest upload on main that this code was made from.
    base: String,
    /// The code itself, as saved by dev-build.ps1. Empty when GitHub has it already.
    #[serde(default)]
    files: std::collections::BTreeMap<String, String>,
    /// The upload on the dev branch that GitHub made this build from.
    #[serde(default)]
    commit: Option<String>,
}

pub struct Desk {
    pub open: bool,
    typed: String,
    /// Whether the person helps with someone else's OneLobby. None until they say.
    helper: Option<bool>,
    key: Option<String>,
    source: Result<Source, String>,
    step: Arc<Mutex<Step>>,
}

impl Default for Desk {
    fn default() -> Desk {
        Desk { open: false, typed: String::new(), helper: None, key: None, source: Err(String::new()), step: Arc::new(Mutex::new(Step::Ask)) }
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
        #[cfg(feature = "shots")]
        if let Ok(h) = std::env::var("GAMEDOCK_HELPER") {
            self.helper = Some(h == "yes");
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
                tell(Step::Failed("Something went wrong in OneLobby Dev. Look at GitHub to see if the build went out.".into()));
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
                    say(ui, "GitHub is testing and building it. That usually takes about 6 minutes. You can close this window or OneLobby, and it carries on.");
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
                    say(ui, "Everyone with OneLobby is offered it now, and they choose when to update. It becomes the main download on GitHub in about a day.");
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
        let Some(helper) = self.helper else {
            ui.add(Label::new(RichText::new("GitHub needs to know it's you. Each person makes a key of their own. Which one are you?").color(dim_color())).wrap());
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if button(ui, icon::OPEN, "OneLobby is on my GitHub", Kind::Primary).clicked() {
                    self.helper = Some(false);
                }
                if button(ui, icon::OPEN, "I was invited to help", Kind::Plain).clicked() {
                    self.helper = Some(true);
                }
            });
            ui.add_space(4.0);
            if button(ui, icon::CLOCK, "Not now", Kind::Plain).clicked() {
                self.open = false;
            }
            return;
        };
        let lines: &[&str] = if helper {
            &[
                "First accept the invitation to OneLobby. GitHub sends it by email, and it's under your notifications there too.",
                "1. Press Open GitHub and sign in to your own account. The form is filled in already: only public_repo is ticked.",
                "2. Press Generate token at the bottom, copy the key and paste it here.",
                "This kind of key can change all of your own public projects too, so keep it to yourself.",
            ]
        } else {
            &[
                "You make a key that can change OneLobby and nothing else.",
                "1. Press Open GitHub and sign in. Most of the form is filled in already.",
                "2. Under Repository access, choose Only select repositories and pick GameDock.",
                "3. Under Permissions, check that Contents says Read and write.",
                "4. Press Generate token, copy the key and paste it here.",
            ]
        };
        for line in lines {
            ui.add(Label::new(RichText::new(*line).color(dim_color())).wrap());
        }
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if button(ui, icon::OPEN, "Open GitHub", Kind::Plain).clicked() {
                let _ = open(if helper { HELPER_KEY } else { NEW_KEY }, "", None);
            }
            if button(ui, icon::REFRESH, "Back", Kind::Plain).clicked() {
                self.typed.clear();
                self.helper = None;
            }
        });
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
        let start = if helper { "ghp_" } else { "github_pat_" };
        let right = right_key(&typed, start);
        if !typed.is_empty() && !right {
            note(ui, icon::WARNING, BAD, &format!("That isn't the right kind of key. It starts with {start}."));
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

fn right_key(typed: &str, start: &str) -> bool {
    typed.len() > start.len() && typed.starts_with(start) && typed.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

fn source_of_this_build(data: &Path) -> Result<Source, String> {
    // GitHub writes these into the builds it makes.
    if let (Some(commit), Some(base)) = (option_env!("GAMEDOCK_COMMIT"), option_env!("GAMEDOCK_BASE")) {
        return Ok(Source { version: VERSION.into(), base: base.into(), files: Default::default(), commit: Some(commit.into()) });
    }
    let missing = "OneLobby doesn't have the code of this build. Update to the newest developer build first, then press the button again.";
    let me = std::env::current_exe().and_then(std::fs::read).map_err(|_| missing)?;
    let text = std::fs::read_to_string(data.join("dev").join("source").join(format!("{}.json", updater::hash_of(&me)))).map_err(|_| missing)?;
    let source: Source = serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|_| missing)?;
    if source.version != VERSION || !source.files.contains_key("Cargo.toml") {
        return Err(missing.into());
    }
    Ok(source)
}

/// One question to GitHub: the status and the answer. `body` holds the method and what to send.
pub(super) fn ask(net: &ureq::Agent, key: Option<&str>, url: &str, body: Option<(&str, Value)>) -> Result<(u16, Value), String> {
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
        Some(("DELETE", _)) => {
            let r = net.delete(url).header("Accept", "application/vnd.github+json").header("Authorization", sign(key.unwrap_or_default()));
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
        403 | 404 => "This key isn't allowed to change OneLobby. If you were invited to help, accept the invitation on GitHub first. Otherwise make a new key for the GameDock repository, with Contents set to Read and write.".into(),
        _ => format!("GitHub said no: {} (error {status}). Nothing was released.", v["message"].as_str().unwrap_or("no reason given")),
    }
}

/// The same, for things that aren't a release.
pub(super) fn person_says_no(status: u16, v: &Value) -> String {
    refused(status, v).replace("released", "changed")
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
    let mut parents = vec![source.base.clone()];
    let tree = match &source.commit {
        // The code is on GitHub already. Naming its upload as well keeps the two branches together.
        Some(made_from) => {
            let (status, v) = get(&format!("/git/commits/{made_from}"))?;
            if status != 200 {
                return Err(refused(status, &v));
            }
            if *made_from != source.base {
                parents.push(made_from.clone());
            }
            id(&v["tree"], "sha")?
        }
        None => {
            let files: Vec<Value> = source.files.iter().map(|(path, text)| json!({ "path": path, "mode": "100644", "type": "blob", "content": text })).collect();
            id(&send("POST", "/git/trees", json!({ "tree": files }))?, "sha")?
        }
    };
    let author = person(net, api, key, &repo["owner"]);
    let commit = json!({ "message": message(&source.version), "tree": tree, "parents": parents, "author": author });
    let commit = id(&send("POST", "/git/commits", commit)?, "sha")?;

    tell(Step::Working("Starting the release"));
    if let Err(e) = send("PATCH", "/git/refs/heads/main", json!({ "sha": commit, "force": false })) {
        // The answer can get lost after GitHub has already done it.
        if head().ok().as_ref() != Some(&commit) {
            return Err(e);
        }
    }
    if source.commit.is_some() {
        // The next developer build starts from here. When someone has already added more to the dev
        // branch, GitHub refuses, and their next upload has to bring the two together.
        let _ = send("PATCH", "/git/refs/heads/dev", json!({ "sha": commit, "force": false }));
    }
    Ok(commit)
}

/// Whose key this is, with GitHub's private address, so no real one ends up in public.
fn person(net: &ureq::Agent, api: &str, key: &str, owner: &Value) -> Value {
    let user = format!("{}/user", api.split("/repos/").next().unwrap_or(api));
    let me = ask(net, Some(key), &user, None).ok().filter(|a| a.0 == 200).map(|a| a.1);
    let who = me.as_ref().filter(|v| v["login"].is_string() && v["id"].is_u64()).unwrap_or(owner);
    let (login, number) = (who["login"].as_str().unwrap_or("xxgamerbubbaxx"), who["id"].as_u64().unwrap_or(0));
    json!({ "name": login, "email": format!("{number}+{login}@users.noreply.github.com") })
}

/// The upload's message is also what people read before they update.
fn message(version: &str) -> String {
    let notes = patch_notes();
    let lines = notes.iter().find(|n| n.0 == version).map(|n| n.1.iter().map(|l| format!("- {l}\n")).collect::<String>()).unwrap_or_default();
    format!("OneLobby {version}\n\n{lines}\nCo-Authored-By: Claude Opus 5.6 <noreply@anthropic.com>")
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
            ui.add(Label::new(RichText::new("The next version you release has it back by itself, so the fix reaches people as soon as they update. Everything stays on in OneLobby Dev, so you can test the fix.").color(dim_color())).wrap());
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

/// A small list on GitHub and the file's id, which is needed to change it. None when there is none yet.
pub(super) fn read_list(net: &ureq::Agent, api: &str, key: Option<&str>, file: &str) -> Result<Option<(String, Option<String>)>, String> {
    let (status, v) = ask(net, key, &format!("{api}/contents/{file}?ref=switches"), None)?;
    match status {
        200 => {
            let text = v["content"].as_str().and_then(from_base64).and_then(|b| String::from_utf8(b).ok()).ok_or(UNREADABLE)?;
            Ok(Some((text, v["sha"].as_str().map(str::to_string))))
        }
        404 => Ok(None),
        s => Err(refused(s, &v).replace(" Nothing was released.", "")),
    }
}

const UNREADABLE: &str = "The list on GitHub can't be read. Ask Claude to look at it.";

/// Puts a list on GitHub. The lists have a branch of their own, so this never starts a release or
/// gets in the way of one.
pub(super) fn keep_list(net: &ureq::Agent, api: &str, key: &str, file: &str, text: &str, id: Option<String>, message: &str) -> Result<(), String> {
    let get = |path: &str| ask(net, Some(key), &format!("{api}{path}"), None);
    let send = |method: &str, path: &str, v: Value| -> Result<Value, String> {
        let (status, v) = ask(net, Some(key), &format!("{api}{path}"), Some((method, v)))?;
        if (200..300).contains(&status) { Ok(v) } else { Err(refused(status, &v).replace("released", "changed")) }
    };
    if get("/git/ref/heads/switches")?.0 == 404 {
        let (_, main) = get("/git/ref/heads/main")?;
        let sha = main["object"]["sha"].as_str().ok_or("GitHub sent an answer I couldn't read. Nothing was changed.")?;
        send("POST", "/git/refs", json!({ "ref": "refs/heads/switches", "sha": sha }))?;
    }
    let (_, repo) = get("")?;
    let me = person(net, api, key, &repo["owner"]);
    let mut body = json!({ "message": message, "content": to_base64(text.as_bytes()), "branch": "switches", "author": me, "committer": me });
    if let Some(sha) = id {
        body["sha"] = json!(sha);
    }
    send("PUT", &format!("/contents/{file}"), body).map(|_| ())
}

fn read_switches(net: &ureq::Agent, api: &str, key: Option<&str>) -> Result<(Switches, Option<String>), String> {
    match read_list(net, api, key, "switches.json")? {
        Some((text, id)) => Ok((Switches::parse(&text).ok_or(UNREADABLE)?, id)),
        None => Ok(Default::default()),
    }
}

/// Switches one feature on or off for everyone.
fn set_switch(net: &ureq::Agent, api: &str, key: &str, id: &str, name: &str, on: bool, note: &str) -> Result<Switches, String> {
    let (mut list, file) = read_switches(net, api, Some(key))?;
    if on {
        list.off.remove(id);
    } else {
        // Up to what people have, not what is still being worked on here: that is where the fix goes.
        let (status, v) = ask(net, Some(key), &format!("{api}/releases?per_page=20"), None)?;
        let newest = v.as_array().into_iter().flatten().filter_map(|r| r["tag_name"].as_str()).map(|t| t.trim_start_matches('v')).max_by_key(|t| updater::numbers(t));
        let up_to = newest.filter(|t| status == 200 && updater::numbers(t).is_some()).ok_or("Couldn't find out which version is out now. Try again.")?.to_string();
        list.off.insert(id.into(), Off { up_to, note: note.into() });
    }
    let text = serde_json::to_string_pretty(&list).map_err(|e| e.to_string())?;
    keep_list(net, api, key, "switches.json", &text, file, &format!("Switch {} {name}", if on { "on" } else { "off" }))?;
    Ok(list)
}

// ---------------------------------------------------------------- taking someone's access away

type Ids = std::collections::BTreeSet<u64>;

/// The people without access. The friends server reads the same file. It is public, so it holds
/// numbers and no names.
fn read_revoked(net: &ureq::Agent, api: &str, key: Option<&str>) -> Result<(Ids, Option<String>), String> {
    match read_list(net, api, key, "revoked.json")? {
        Some((text, id)) => {
            let v: Value = serde_json::from_str(&text).map_err(|_| UNREADABLE)?;
            Ok((v["ids"].as_array().ok_or(UNREADABLE)?.iter().filter_map(Value::as_u64).collect(), id))
        }
        None => Ok(Default::default()),
    }
}

fn set_revoked(net: &ureq::Agent, api: &str, key: &str, id: u64, gone: bool) -> Result<Ids, String> {
    let (mut list, file) = read_revoked(net, api, Some(key))?;
    if gone { list.insert(id) } else { list.remove(&id) };
    keep_list(net, api, key, "revoked.json", &json!({ "ids": list }).to_string(), file, if gone { "Take away someone's access" } else { "Give someone's access back" })?;
    Ok(list)
}

/// The page for taking away someone's access.
#[derive(Default)]
pub struct Crowd {
    words: String,
    asked: bool,
    sure: Option<u64>,
    now: Arc<Mutex<Seen>>,
}

#[derive(Clone, Default)]
struct Seen {
    found: Option<Vec<Person>>,
    gone: Option<Ids>,
    /// Names are only kept on this PC.
    names: std::collections::BTreeMap<u64, String>,
    busy: bool,
    trouble: Option<String>,
}

impl Crowd {
    fn work(&self, ctx: &Context, job: impl FnOnce(&mut Seen) -> Result<(), String> + Send + 'static) {
        let (now, ctx) = (self.now.clone(), ctx.clone());
        let mut seen = {
            let mut n = now.lock().unwrap_or_else(|e| e.into_inner());
            (n.busy, n.trouble) = (true, None);
            n.clone()
        };
        std::thread::spawn(move || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| job(&mut seen).map(|_| seen))).unwrap_or(Err("Something went wrong. Try again.".into()));
            let mut n = now.lock().unwrap_or_else(|e| e.into_inner());
            match result {
                Ok(s) => *n = s,
                Err(e) => n.trouble = Some(e),
            }
            n.busy = false;
            ctx.request_repaint();
        });
    }

    pub fn show(&mut self, ui: &mut Ui, net: &ureq::Agent, friends: Option<&str>, data: &Path, acts: &mut Vec<Act>) {
        let ctx = ui.ctx().clone();
        let key = key::read(KEY_NAME);
        let kept = data.join("dev").join("revoked-names.json");
        if !std::mem::replace(&mut self.asked, true) {
            let (net, key, kept) = (net.clone(), key.clone(), kept.clone());
            self.work(&ctx, move |s| {
                s.names = std::fs::read_to_string(kept).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
                s.gone = Some(read_revoked(&net, API, key.as_deref())?.0);
                Ok(())
            });
        }
        let seen = self.now.lock().unwrap_or_else(|e| e.into_inner()).clone();
        ScrollArea::vertical().id_salt("people").auto_shrink(false).show(ui, |ui| {
            ui.set_max_width((ui.available_width() - 4.0).min(860.0));
            let say = |ui: &mut Ui, text: &str| {
                ui.add(Label::new(RichText::new(text).color(dim_color())).wrap());
            };
            ui.horizontal(|ui| {
                ui.label(RichText::new("People's access").font(title(26.0)));
                if seen.busy {
                    ui.add(Spinner::new().size(20.0).color(accent_color()));
                }
            });
            say(ui, "Someone without access can't use Friends: nobody sees them online, finds them or hears from them. Their own games and mods keep working. It takes up to about 10 minutes.");
            say(ui, "OneLobby doesn't know who people really are, so someone could come back under a new name.");
            if let Some(t) = &seen.trouble {
                note(ui, icon::WARNING, BAD, t);
            }
            ui.add_space(8.0);
            ui.label(RichText::new("Developers").font(title(20.0)));
            say(ui, "People you invited on GitHub can change OneLobby and release it. Remove someone there and that stops straight away.");
            if button(ui, icon::OPEN, "Manage developers on GitHub", Kind::Plain).clicked() {
                let _ = open("https://github.com/xxgamerbubbaxx/GameDock/settings/access", "", None);
            }
            ui.add_space(8.0);
            ui.label(RichText::new("Take away access").font(title(20.0)));
            let Some(key) = key else {
                note(ui, icon::SHIELD, accent_color(), "Connect GitHub first. It's the same key as for releasing.");
                if button(ui, icon::OPEN, "Connect GitHub", Kind::Primary).clicked() {
                    acts.push(Act::Release);
                }
                return;
            };
            let Some(friends) = friends else {
                note(ui, icon::FRIENDS, accent_color(), "Turn on Friends first, so you can look people up.");
                if button(ui, icon::FRIENDS, "Open Friends", Kind::Primary).clicked() {
                    acts.push(Act::Show(View::Friends));
                }
                return;
            };
            ui.horizontal(|ui| {
                let resp = look::search_box(ui, "revoke-find", &mut self.words, "Their OneLobby name or friend code", 320.0);
                ui.add_space(8.0);
                let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                if ui.add_enabled_ui(!seen.busy, |ui| button(ui, icon::SEARCH, "Search", Kind::Plain).clicked()).inner || enter && !seen.busy {
                    let (words, friends) = (self.words.trim().to_string(), friends.to_string());
                    self.sure = None;
                    self.work(&ctx, move |s| {
                        let server = friends::Client::new(Some(friends));
                        let ask = |path: &str, body: Value| server.call(path, &body).map(friends::people).map_err(friends::Trouble::text);
                        let mut list = if words.chars().filter(|c| c.is_ascii_alphanumeric()).count() == 8 { ask("who", json!({ "code": words })).unwrap_or_default() } else { vec![] };
                        list.extend(ask("find", json!({ "name": words }))?);
                        // Friends don't show up when searching, because they are on the list already.
                        let circle = server.call("sync", &json!({})).map_err(friends::Trouble::text)?;
                        let circle: Circle = serde_json::from_value(circle).map_err(|_| "The friends server sent an answer I couldn't read.")?;
                        let low = words.to_lowercase();
                        list.extend(circle.friends.into_iter().chain(circle.requests).chain(circle.sent).filter(|p| p.name.to_lowercase().contains(&low)));
                        let mut once = Ids::new();
                        list.retain(|p| once.insert(p.id));
                        s.found = Some(list);
                        Ok(())
                    });
                }
            });
            let change = |app: &Crowd, p: &Person, gone: bool| {
                let (net, key, kept, p) = (net.clone(), key.clone(), kept.clone(), p.clone());
                app.work(&ctx, move |s| {
                    s.gone = Some(set_revoked(&net, API, &key, p.id, gone)?);
                    if gone { s.names.insert(p.id, p.name.clone()) } else { s.names.remove(&p.id) };
                    let _ = kept.parent().map(std::fs::create_dir_all);
                    let _ = std::fs::write(&kept, serde_json::to_string(&s.names).unwrap_or_default());
                    Ok(())
                });
            };
            let row = |ui: &mut Ui, name: &str, add: &mut dyn FnMut(&mut Ui)| {
                Frame::new().fill(card_color()).corner_radius(8.0).inner_margin(Margin::symmetric(16, 7)).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.add_enabled_ui(!seen.busy, |ui| add(ui));
                            ui.with_layout(Layout::left_to_right(Align::Center), |ui| ui.add(Label::new(RichText::new(name).font(bold(14.5))).truncate()));
                        });
                    });
                });
            };
            let gone = seen.gone.clone().unwrap_or_default();
            for p in seen.found.iter().flatten().filter(|p| !gone.contains(&p.id)) {
                let sure = self.sure == Some(p.id);
                row(ui, &p.name, &mut |ui| {
                    if button(ui, icon::BLOCK, if sure { "Press again to take it away" } else { "Take away access" }, Kind::Danger).clicked() {
                        if sure {
                            change(self, p, true);
                        }
                        self.sure = if sure { None } else { Some(p.id) };
                    }
                });
            }
            if seen.found.as_ref().is_some_and(|f| f.iter().all(|p| gone.contains(&p.id))) {
                say(ui, "Nobody found. People who switched off being found only show up by their friend code.");
            }
            if !gone.is_empty() {
                ui.add_space(8.0);
                ui.label(RichText::new("Without access").font(title(20.0)));
                for id in &gone {
                    let p = Person { id: *id, name: seen.names.get(id).cloned().unwrap_or(format!("Person {id}")), ..Default::default() };
                    row(ui, &p.name, &mut |ui| {
                        if button(ui, icon::UNDO, "Give it back", Kind::Plain).clicked() {
                            change(self, &p, false);
                        }
                    });
                }
            }
            ui.add_space(20.0);
        });
    }
}

/// The key lives in Windows' own password store.
pub(super) mod key {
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
pub(super) mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Read, Write};

    /// A pretend GitHub on this PC. `replies` maps "METHOD /path" to a status and an answer.
    pub fn pretend(replies: Vec<(&'static str, u16, Value)>) -> (String, Arc<Mutex<Vec<(String, Value)>>>) {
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
                seen.lock().unwrap().push((what.clone(), serde_json::from_slice(&body).unwrap_or(if size > 0 { json!(size) } else { Value::Null })));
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
        let source = Source { version: "0.6.1".into(), base: "base".into(), files: [("Cargo.toml".to_string(), "a \"b\"\n".to_string()), ("src/x.rs".into(), "é".into())].into(), commit: None };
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
        assert!(commit["message"].as_str().unwrap().starts_with("OneLobby 0.6.1\n\n- "));
        assert_eq!(body("PATCH /git/refs/heads/main"), json!({ "sha": "commit", "force": false }));
        assert!(log.last().unwrap().0.starts_with("PATCH"), "people are only affected by the very last step");
    }

    #[test]
    fn a_github_build_releases_its_own_upload() {
        let from = |head: &'static str, user: (u16, Value)| {
            let mut replies = good();
            replies.retain(|r| r.0 != "POST /git/trees");
            replies.iter_mut().find(|r| r.0 == "GET /git/ref/heads/main").unwrap().2 = json!({ "object": { "sha": head } });
            replies.push(("GET /git/commits/devup", 200, json!({ "tree": { "sha": "devtree" } })));
            replies.push(("GET /user", user.0, user.1));
            replies.push(("PATCH /git/refs/heads/dev", 422, json!({ "message": "not a fast forward" })));
            let (url, log) = pretend(replies);
            let source = Source { version: "0.6.1".into(), base: "base".into(), files: Default::default(), commit: Some("devup".into()) };
            let result = publish(&ureq::agent(), &url, "github_pat_test", &source, &|_| {});
            let log = log.lock().unwrap().clone();
            (result, log)
        };
        let (result, log) = from("base", (200, json!({ "login": "helper", "id": 9 })));
        assert_eq!(result.as_deref(), Ok("commit"), "a dev branch that moved on doesn't undo the release");
        let commit = &log.iter().find(|l| l.0 == "POST /git/commits").unwrap().1;
        assert_eq!((&commit["tree"], &commit["parents"]), (&json!("devtree"), &json!(["base", "devup"])));
        assert_eq!(commit["author"], json!({ "name": "helper", "email": "9+helper@users.noreply.github.com" }));
        assert!(!log.iter().any(|l| l.0 == "POST /git/trees"), "nothing is uploaded again");
        assert!(log.iter().position(|l| l.0.ends_with("heads/main") && l.0.starts_with("PATCH")) < log.iter().position(|l| l.0 == "PATCH /git/refs/heads/dev"));

        let (_, log) = from("base", (403, json!({})));
        assert_eq!(log.iter().find(|l| l.0 == "POST /git/commits").unwrap().1["author"]["name"], "someone");
        let (result, log) = from("moved", (403, json!({})));
        assert!(result.unwrap_err().contains("newer changes"));
        assert!(!log.iter().any(|l| l.0.starts_with("P")), "nothing is changed");
    }

    #[test]
    fn keys_are_told_apart() {
        for (typed, start, right) in [("ghp_a1", "ghp_", true), ("github_pat_a_1", "github_pat_", true), ("github_pat_a", "ghp_", false), ("ghp_a", "github_pat_", false), ("ghp_", "ghp_", false), ("ghp_a b", "ghp_", false)] {
            assert_eq!(right_key(typed, start), right, "{typed}");
        }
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
    fn access_is_taken_and_given_back() {
        let list = |ids: Value| json!({ "content": to_base64(json!({ "ids": ids }).to_string().as_bytes()), "sha": "f1" });
        let github = |now: Option<Value>| pretend(vec![
            ("GET /contents/revoked.json?ref=switches", if now.is_some() { 200 } else { 404 }, now.unwrap_or_default()), ("GET /git/ref/heads/switches", 200, json!({})),
            ("GET ", 200, json!({})), ("GET /", 200, json!({})), ("PUT /contents/revoked.json", 200, json!({})),
        ]);
        let net = ureq::agent();
        let sent = |log: Arc<Mutex<Vec<(String, Value)>>>| {
            let put = log.lock().unwrap().iter().find(|l| l.0.starts_with("PUT")).unwrap().1.clone();
            (String::from_utf8(from_base64(put["content"].as_str().unwrap()).unwrap()).unwrap(), put["sha"].clone(), put["branch"].clone())
        };
        let (url, log) = github(None);
        assert_eq!(set_revoked(&net, &url, "github_pat_test", 7, true).unwrap(), Ids::from([7]));
        assert_eq!(sent(log), (r#"{"ids":[7]}"#.into(), Value::Null, json!("switches")));
        let (url, log) = github(Some(list(json!([3, 7]))));
        assert_eq!(set_revoked(&net, &url, "github_pat_test", 7, false).unwrap(), Ids::from([3]));
        assert_eq!(sent(log), (r#"{"ids":[3]}"#.into(), json!("f1"), json!("switches")));
        // A list that can't be read is never written over.
        let (url, log) = github(Some(json!({ "content": to_base64(b"oops"), "sha": "f1" })));
        assert!(set_revoked(&net, &url, "github_pat_test", 7, true).is_err());
        assert!(!log.lock().unwrap().iter().any(|l| l.0.starts_with("PUT")));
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
        let name = format!("OneLobby test {}", std::process::id());
        assert_eq!(key::read(&name), None);
        assert!(key::save(&name, "github_pat_abc"));
        assert_eq!(key::read(&name).as_deref(), Some("github_pat_abc"));
        key::forget(&name);
        assert_eq!(key::read(&name), None);
    }
}
