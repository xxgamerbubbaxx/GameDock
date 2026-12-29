//! The page where OneLobby's maker adds games to the store. Only OneLobby Dev has it.
//!
//! A game's file goes to the release called "games" on GitHub first, and the list that everyone
//! reads changes last, so nobody is ever offered something that isn't there.

use super::release::{API, KEY_NAME, ask, keep_list, key, person_says_no, read_list};
use super::*;
use crate::shop::{self, Item};
use serde_json::{Value, json};

const UPLOADS: &str = "https://uploads.github.com/repos/xxgamerbubbaxx/GameDock";
const TAG: &str = "games";

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum How {
    #[default]
    File,
    Made,
    Sold,
}

#[derive(Default)]
pub struct Stock {
    form: Form,
    asked: bool,
    sure: Option<String>,
    now: Arc<Mutex<Now>>,
}

#[derive(Clone, Default)]
struct Form {
    how: How,
    name: String,
    by: String,
    about: String,
    price: String,
    buy: String,
    code: String,
    programs: Vec<String>,
    program: usize,
    /// The zip that goes to GitHub, and what to call it on screen.
    file: Option<(PathBuf, String)>,
    picture: Option<PathBuf>,
    allowed: bool,
    /// The game being changed.
    old: Option<Item>,
}

#[derive(Clone, Default)]
struct Now {
    list: Option<Vec<Item>>,
    busy: Option<String>,
    progress: Option<Progress>,
    trouble: Option<String>,
    said: Option<String>,
    /// Handed to the form by a file window.
    file: Option<(PathBuf, String, Vec<String>)>,
    picture: Option<PathBuf>,
    clear: bool,
}

impl Stock {
    fn work(&self, ctx: &Context, busy: &str, progress: Option<Progress>, job: impl FnOnce(&mut Now) -> Result<(), String> + Send + 'static) {
        let (now, ctx) = (self.now.clone(), ctx.clone());
        let mut n = {
            let mut n = now.lock().unwrap_or_else(|e| e.into_inner());
            (n.busy, n.progress, n.trouble, n.said) = (Some(busy.into()), progress, None, None);
            n.clone()
        };
        std::thread::spawn(move || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| job(&mut n).map(|_| n))).unwrap_or(Err("Something went wrong. Try again.".into()));
            let mut seen = now.lock().unwrap_or_else(|e| e.into_inner());
            match result {
                Ok(n) => *seen = n,
                Err(e) => seen.trouble = Some(e),
            }
            (seen.busy, seen.progress) = (None, None);
            ctx.request_repaint();
        });
    }

    fn pick(&self, ctx: &Context, data: &Path, folder: bool) {
        let data = data.to_path_buf();
        self.work(ctx, if folder { "Packing the folder. A big game takes a while" } else { "Looking at the file" }, None, move |n| {
            let ask = rfd::FileDialog::new().set_title("Choose the finished game");
            let Some(from) = (if folder { ask.pick_folder() } else { ask.add_filter("Zip files", &["zip"]).pick_file() }) else { return Ok(()) };
            n.file = Some(ready(&data, &from)?);
            Ok(())
        });
    }

    #[cfg(feature = "shots")]
    pub fn test(&mut self, ctx: &Context, net: &ureq::Agent, data: &Path, what: &str) {
        let (what, more) = what.split_once(':').unwrap_or((what, ""));
        let more = more.to_string();
        match what {
            "file" => {
                let data = data.to_path_buf();
                self.work(ctx, "Packing", None, move |n| {
                    n.file = Some(ready(&data, Path::new(&more))?);
                    Ok(())
                });
            }
            "fill" => (self.form.name, self.form.by, self.form.about, self.form.allowed) = (more, "Tester".into(), "Jump, run and find every star in twelve hand made worlds.".into(), true),
            "picture" => self.form.picture = Some(more.into()),
            "sold" => (self.form.how, self.form.price, self.form.buy) = (How::Sold, "$4.99".into(), more),
            "send" => self.send(ctx, net, data, test_key().unwrap_or_default()),
            _ => panic!("unknown {what}"),
        }
    }

    fn send(&mut self, ctx: &Context, net: &ureq::Agent, data: &Path, key: String) {
        let (net, form, data) = (net.clone(), self.form.clone(), data.to_path_buf());
        let progress = Progress::new(form.name.trim());
        self.work(ctx, "Putting it in the store", Some(progress.clone()), move |n| {
            let (api, uploads) = places();
            let (item, picture) = item_of(&form, &data, now())?;
            let file = form.file.as_ref().filter(|_| form.how == How::File).map(|f| f.0.clone());
            let list = add(&net, &api, &uploads, &key, item, file.as_deref(), picture.as_deref(), &progress)?;
            let _ = std::fs::remove_dir_all(pack_folder(&data));
            (n.list, n.clear) = (Some(list), true);
            n.said = Some(format!("{} is in your store. Everyone sees it within about 5 minutes.", form.name.trim()));
            Ok(())
        });
    }

    pub fn show(&mut self, ui: &mut Ui, net: &ureq::Agent, data: &Path, acts: &mut Vec<Act>) {
        let ctx = ui.ctx().clone();
        let key = test_key().or_else(|| key::read(KEY_NAME));
        if !std::mem::replace(&mut self.asked, true) {
            let (net, key) = (net.clone(), key.clone());
            self.work(&ctx, "Loading your store", None, move |n| {
                n.list = Some(read(&net, &places().0, key.as_deref())?.0);
                Ok(())
            });
        }
        let now = {
            let mut n = self.now.lock().unwrap_or_else(|e| e.into_inner());
            if let Some((file, label, programs)) = n.file.take() {
                (self.form.file, self.form.programs, self.form.program) = (Some((file, label)), programs, 0);
            }
            if let Some(p) = n.picture.take() {
                self.form.picture = Some(p);
            }
            if std::mem::take(&mut n.clear) {
                self.form = Form { by: std::mem::take(&mut self.form.by), ..Default::default() };
            }
            n.clone()
        };
        let idle = now.busy.is_none();
        ScrollArea::vertical().id_salt("stock").auto_shrink(false).show(ui, |ui| {
            ui.set_max_width((ui.available_width() - 4.0).min(820.0));
            let say = |ui: &mut Ui, text: &str| {
                ui.add(Label::new(RichText::new(text).color(dim_color())).wrap());
            };
            ui.label(RichText::new("Your store").font(title(26.0)));
            say(ui, "Games you add show up in the OneLobby store for everyone, right away and without an update.");
            if let Some(busy) = &now.busy {
                ui.horizontal(|ui| {
                    ui.add(Spinner::new().size(20.0).color(accent_color()));
                    ui.label(busy);
                });
                if let Some(p) = &now.progress {
                    download_bar(ui, p);
                }
            }
            if let Some(t) = &now.trouble {
                note(ui, icon::WARNING, BAD, t);
            }
            if let Some(t) = &now.said {
                note(ui, icon::DONE, GOOD, t);
            }
            let Some(key) = key else {
                note(ui, icon::SHIELD, accent_color(), "Connect GitHub first. It's the same key as for releasing.");
                if button(ui, icon::OPEN, "Connect GitHub", Kind::Primary).clicked() {
                    acts.push(Act::Release);
                }
                return;
            };
            ui.add_space(6.0);
            Frame::new().fill(card_color()).stroke(Stroke::new(1.0, line_color())).corner_radius(8.0).inner_margin(Margin::symmetric(18, 14)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.add_enabled_ui(idle, |ui| {
                    self.form_ui(ui, &ctx, data);
                    let missing = missing(&self.form);
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        let label = if self.form.old.is_some() { "Save the change" } else { "Put it in the store" };
                        if ui.add_enabled_ui(missing.is_none(), |ui| button(ui, icon::OPEN, label, Kind::Primary).clicked()).inner {
                            self.send(&ctx, net, data, key.clone());
                        }
                        if self.form.old.is_some() && button(ui, "", "Cancel", Kind::Plain).clicked() {
                            self.form = Form { by: std::mem::take(&mut self.form.by), ..Default::default() };
                        }
                        if let Some(m) = missing {
                            ui.add(Label::new(RichText::new(m).color(dim_color())).truncate());
                        }
                    });
                });
            });
            let Some(list) = &now.list else {
                if idle && button(ui, icon::REFRESH, "Try again", Kind::Plain).clicked() {
                    self.asked = false;
                }
                return;
            };
            ui.add_space(10.0);
            ui.label(RichText::new(format!("In your store ({})", list.len())).font(title(20.0)));
            for i in list {
                Frame::new().fill(card_color()).corner_radius(8.0).inner_margin(Margin::symmetric(16, 8)).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let sure = self.sure.as_ref() == Some(&i.id);
                            if ui.add_enabled_ui(idle, |ui| button(ui, icon::DELETE, if sure { "Press again to remove" } else { "Remove" }, Kind::Danger).clicked()).inner {
                                if sure {
                                    let (net, key, id, name) = (net.clone(), key.clone(), i.id.clone(), i.name.clone());
                                    self.work(&ctx, "Removing it", None, move |n| {
                                        n.list = Some(take_out(&net, &places().0, &key, &id)?);
                                        n.said = Some(format!("{name} is out of your store. People who have it keep it."));
                                        Ok(())
                                    });
                                }
                                self.sure = if sure { None } else { Some(i.id.clone()) };
                            }
                            if ui.add_enabled_ui(idle, |ui| button(ui, icon::EDIT, "Change", Kind::Plain).on_hover_text("New version, text, price or picture").clicked()).inner {
                                self.form = Form {
                                    how: if !i.buy.is_empty() { How::Sold } else if !i.code.is_empty() { How::Made } else { How::File },
                                    name: i.name.clone(), by: i.by.clone(), about: i.about.clone(), price: i.price.clone(), buy: i.buy.clone(), code: i.code.clone(),
                                    allowed: true, old: Some(i.clone()), ..Default::default()
                                };
                            }
                            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                                ui.label(RichText::new(&i.name).font(bold(14.5)));
                                let about = if !i.buy.is_empty() { format!("{} on {}", i.price, more::web_name(&i.buy)) } else if !i.code.is_empty() { "Free, made in OneLobby".into() } else { format!("Free, {}", size_text(i.size)) };
                                ui.add(Label::new(RichText::new(about).color(dim_color())).truncate());
                            });
                        });
                    });
                });
            }
            ui.add_space(20.0);
        });
    }

    fn form_ui(&mut self, ui: &mut Ui, ctx: &Context, data: &Path) {
        let f = &mut self.form;
        let wide = ui.available_width();
        ui.label(RichText::new(match &f.old { Some(o) => format!("Change {}", o.name), None => "Add a game".into() }).font(title(20.0)));
        if f.old.is_none() {
            ui.horizontal(|ui| {
                if let Some(h) = choice(ui, f.how, &[(How::File, "Free download"), (How::Sold, "For sale"), (How::Made, "Made in OneLobby")]) {
                    f.how = h;
                }
            });
        }
        field(ui, icon::GAME, "stock-name", &mut f.name, "Name of the game", wide, 60);
        field(ui, icon::PERSON, "stock-by", &mut f.by, "Who made it", wide, 40);
        field(ui, icon::EDIT, "stock-about", &mut f.about, "What it's about, in a sentence or two", wide, 240);
        let mut pick = None;
        match f.how {
            How::File => {
                ui.horizontal(|ui| {
                    if button(ui, icon::FOLDER, "Pick the game's folder", Kind::Plain).clicked() {
                        pick = Some(true);
                    }
                    if button(ui, icon::OPEN, "Pick a .zip", Kind::Plain).clicked() {
                        pick = Some(false);
                    }
                    let text = match (&f.file, &f.old) {
                        (Some((_, label)), _) => label.clone(),
                        (None, Some(_)) => "Keeps the file it has, unless you pick a new one".into(),
                        _ => "Up to 2 GB".into(),
                    };
                    ui.add(Label::new(RichText::new(text).color(dim_color())).truncate());
                });
                if f.programs.len() > 1 {
                    ui.label("Which program starts the game?");
                    ui.horizontal_wrapped(|ui| {
                        for (n, p) in f.programs.iter().enumerate().take(8) {
                            if choice(ui, f.program, &[(n, p.as_str())]).is_some() {
                                f.program = n;
                            }
                        }
                    });
                }
            }
            How::Made => {
                field(ui, icon::COPY, "stock-code", &mut f.code, "Its code. Press the copy button on the game under Make a game", wide, 600_000);
            }
            How::Sold => {
                field(ui, icon::SHOP, "stock-price", &mut f.price, "Price, like $4.99", wide, 20);
                field(ui, icon::OPEN, "stock-buy", &mut f.buy, "Link to where people buy it, like https://you.itch.io/your-game", wide, 300);
                ui.add(Label::new(RichText::new("Put the game up for sale on itch.io or Steam first. They take the payment, give people the download and pay you. OneLobby sends people there.").color(dim_color()).font(body(12.5))).wrap());
            }
        }
        ui.horizontal(|ui| {
            if button(ui, icon::PICTURE, "Pick a picture", Kind::Plain).clicked() {
                self.work(ctx, "Choosing a picture", None, |n| {
                    n.picture = rfd::FileDialog::new().set_title("Choose a wide picture of the game").add_filter("Pictures", &["jpg", "jpeg", "png", "webp"]).pick_file();
                    Ok(())
                });
            }
            let f = &self.form;
            let text = f.picture.as_deref().map(file_name).unwrap_or_else(|| if f.old.as_ref().is_some_and(|o| !o.picture.is_empty()) { "Keeps the picture it has".into() } else { "A wide one looks best".into() });
            ui.add(Label::new(RichText::new(text).color(dim_color())).truncate());
        });
        let f = &mut self.form;
        ui.horizontal(|ui| {
            if switch(ui, f.allowed, "I may share this game") {
                f.allowed = !f.allowed;
            }
            ui.add(Label::new("I made this game, or its maker said I may offer it here").wrap());
        });
        if let Some(folder) = pick {
            self.pick(ctx, data, folder);
        }
    }
}

fn test_key() -> Option<String> {
    #[cfg(feature = "shots")]
    if let Ok(k) = std::env::var("GAMEDOCK_KEY") {
        return Some(k).filter(|k| !k.is_empty());
    }
    None
}

/// Where GitHub is. A test copy talks to a pretend one.
fn places() -> (String, String) {
    #[cfg(feature = "shots")]
    if let Ok(url) = std::env::var("GAMEDOCK_API") {
        return (url.clone(), format!("{url}/up"));
    }
    (API.into(), UPLOADS.into())
}

fn pack_folder(data: &Path) -> PathBuf {
    data.join("dev").join("pack")
}

/// Turns what someone picked into a zip, and finds the programs in it.
fn ready(data: &Path, from: &Path) -> Result<(PathBuf, String, Vec<String>), String> {
    let zip = if from.is_dir() {
        let to = pack_folder(data).join(format!("{}.zip", installer::unique()));
        shop::pack(from, &to)?;
        to
    } else {
        from.to_path_buf()
    };
    let size = zip.metadata().map_or(0, |m| m.len());
    if size > shop::LIMIT {
        return Err("That game is bigger than 2 GB, which is the most GitHub takes. Sell or share it on another site and add its link instead.".into());
    }
    let programs = shop::programs(&zip)?;
    let label = format!("{} ({} MB)", file_name(from), size.div_ceil(1_048_576));
    Ok((zip, label, programs))
}

/// What still has to be filled in.
fn missing(f: &Form) -> Option<&'static str> {
    let link = f.buy.trim();
    Some(match f.how {
        _ if f.name.trim().is_empty() => "Give it a name first.",
        How::File if f.file.is_none() && f.old.is_none() => "Pick the game's folder or zip.",
        How::Made if crate::maker::Made::from_code(&f.code).is_err() => "Paste the game's code. It starts with GDG1-.",
        How::Sold if f.price.trim().is_empty() => "Fill in the price.",
        How::Sold if !link.starts_with("https://") || !more::web_name(link).contains('.') || link.contains(char::is_whitespace) => "The link has to start with https://",
        _ if !f.allowed => "Switch on that you may share it.",
        _ => return None,
    })
}

/// The new entry, and its picture made ready. The files get new names each time, so nobody is
/// given an old one from somewhere in between.
fn item_of(f: &Form, data: &Path, now: u64) -> Result<(Item, Option<PathBuf>), String> {
    let slug: String = f.name.to_lowercase().chars().filter(|c| c.is_ascii_alphanumeric()).take(24).collect();
    let old = f.old.clone().unwrap_or_else(|| Item { id: format!("{}-{now}", if slug.is_empty() { "game" } else { &slug }), added: now, ..Default::default() });
    let mut item = Item { name: f.name.trim().into(), by: f.by.trim().into(), about: f.about.trim().into(), ..old };
    match f.how {
        How::Sold => (item.price, item.buy) = (f.price.trim().into(), f.buy.trim().into()),
        How::Made => item.code = f.code.trim().into(),
        How::File => if let Some((zip, _)) = &f.file {
            item.file = format!("{}-{now}.zip", item.id);
            item.size = zip.metadata().map_err(|e| format!("Couldn't read the game's file: {e}"))?.len();
            item.sha256 = shop::hash_file(zip).map_err(|e| format!("Couldn't read the game's file: {e}"))?;
            item.program = f.programs.get(f.program).cloned().unwrap_or_default();
        },
    }
    let picture = match &f.picture {
        None => None,
        Some(p) => {
            let bad = "That picture can't be read. Try a JPG or PNG.";
            let img = image::ImageReader::open(p).ok().and_then(|r| r.with_guessed_format().ok()).and_then(|r| r.decode().ok()).ok_or(bad)?;
            let img = if img.width() > 920 { img.resize(920, 1200, image::imageops::FilterType::Triangle) } else { img };
            let to = pack_folder(data).join("picture.jpg");
            let _ = to.parent().map(std::fs::create_dir_all);
            img.to_rgb8().save_with_format(&to, image::ImageFormat::Jpeg).map_err(|e| format!("Couldn't save the picture: {e}"))?;
            item.picture = format!("{}-{now}.jpg", item.id);
            Some(to)
        }
    };
    if !item.sound() {
        return Err("Something in here can't be used. Check the name, the link and the file.".into());
    }
    Ok((item, picture))
}

type Listed = (Vec<Item>, Option<String>);

fn read(net: &ureq::Agent, api: &str, key: Option<&str>) -> Result<Listed, String> {
    match read_list(net, api, key, "shop.json")? {
        Some((text, id)) => Ok((shop::parse(&text).ok_or("The store's list on GitHub can't be read. Ask Claude to look at it.")?, id)),
        None => Ok(Default::default()),
    }
}

/// The release that holds all games. One for all of them, because older versions of OneLobby only
/// look at the newest ten releases for updates.
fn shelf(net: &ureq::Agent, api: &str, key: &str) -> Result<Value, String> {
    let (status, v) = ask(net, Some(key), &format!("{api}/releases/tags/{TAG}"), None)?;
    match status {
        200 => Ok(v),
        404 => {
            let about = "The games in OneLobby's own store. Get them inside OneLobby, under OneLobby store.";
            // Never the main download, and OneLobby's updater skips it because it isn't a version.
            let new = json!({ "tag_name": TAG, "name": "Games in the OneLobby store", "body": about, "prerelease": true, "make_latest": "false" });
            let (status, v) = ask(net, Some(key), &format!("{api}/releases"), Some(("POST", new)))?;
            if status == 201 { Ok(v) } else { Err(person_says_no(status, &v)) }
        }
        s => Err(person_says_no(s, &v)),
    }
}

/// Reads a file while keeping count, for the bar.
struct Counted {
    file: std::fs::File,
    got: u64,
    total: u64,
    progress: Progress,
}
impl std::io::Read for Counted {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = std::io::Read::read(&mut self.file, buf)?;
        self.got += n as u64;
        self.progress.set(self.got, self.total);
        Ok(n)
    }
}

fn upload(uploads: &str, key: &str, release: u64, name: &str, kind: &str, file: &Path, sha256: Option<&str>, progress: &Progress) -> Result<(), String> {
    let lost = "The upload didn't finish. Check your internet connection and try again.";
    let from = std::fs::File::open(file).map_err(|e| format!("Couldn't read the file: {e}"))?;
    let total = from.metadata().map_err(|e| format!("Couldn't read the file: {e}"))?.len();
    let body = ureq::SendBody::from_owned_reader(Counted { file: from, got: 0, total, progress: progress.clone() });
    // A big game on a slow connection takes hours.
    let mut answer = catalog::agent_with(std::time::Duration::from_secs(6 * 3600))
        .post(format!("{uploads}/releases/{release}/assets?name={name}"))
        .header("Accept", "application/vnd.github+json")
        .header("Authorization", format!("Bearer {key}"))
        .header("Content-Type", kind)
        .header("Content-Length", total.to_string())
        .config().http_status_as_error(false).build()
        .send(body)
        .map_err(|_| lost)?;
    let status = answer.status().as_u16();
    let v: Value = answer.body_mut().read_to_string().ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    if status != 201 {
        return Err(person_says_no(status, &v));
    }
    // GitHub says what arrived. An older answer without the fingerprint still has the size.
    let same = v["size"].as_u64() == Some(total) && (v["digest"].is_null() || sha256.is_none_or(|h| v["digest"].as_str() == Some(&format!("sha256:{h}"))));
    if same { Ok(()) } else { Err(lost.into()) }
}

#[allow(clippy::too_many_arguments)]
fn add(net: &ureq::Agent, api: &str, uploads: &str, key: &str, item: Item, file: Option<&Path>, picture: Option<&Path>, progress: &Progress) -> Result<Vec<Item>, String> {
    // Asked first, so a key that isn't allowed fails before a long upload.
    read(net, api, Some(key))?;
    let mut sent = vec![];
    let result = (|| {
        if file.is_some() || picture.is_some() {
            let id = shelf(net, api, key)?["id"].as_u64().ok_or("GitHub sent an answer I couldn't read. Nothing was changed.")?;
            if let Some(f) = picture {
                progress.restart("Picture");
                sent.push(item.picture.clone());
                upload(uploads, key, id, &item.picture, "image/jpeg", f, None, progress)?;
            }
            if let Some(f) = file {
                progress.restart(&item.name);
                sent.push(item.file.clone());
                upload(uploads, key, id, &item.file, "application/zip", f, Some(&item.sha256), progress)?;
            }
        }
        // Read again: a long upload leaves time for someone else to change it.
        let (mut list, id) = read(net, api, Some(key))?;
        let old = list.iter().position(|i| i.id == item.id);
        let before = match old {
            Some(at) => Some(std::mem::replace(&mut list[at], item.clone())),
            None => {
                list.insert(0, item.clone());
                None
            }
        };
        keep_list(net, api, key, "shop.json", &shop::to_text(&list), id, &format!("{} {} in the store", if old.is_some() { "Change" } else { "Put" }, item.name))?;
        Ok((list, before))
    })();
    match result {
        Ok((list, before)) => {
            let unused = before.into_iter().flat_map(|b| [(b.file != item.file).then_some(b.file), (b.picture != item.picture).then_some(b.picture)]).flatten().filter(|n| !n.is_empty()).collect::<Vec<_>>();
            tidy_up(net, api, key, &unused);
            Ok(list)
        }
        Err(e) => {
            tidy_up(net, api, key, &sent);
            Err(e)
        }
    }
}

/// Deletes files nobody is offered any more. Leaving one behind does no harm, so trouble is ignored.
fn tidy_up(net: &ureq::Agent, api: &str, key: &str, names: &[String]) {
    if names.is_empty() {
        return;
    }
    let Ok((200, v)) = ask(net, Some(key), &format!("{api}/releases/tags/{TAG}"), None) else { return };
    for a in v["assets"].as_array().into_iter().flatten() {
        if let (Some(name), Some(id)) = (a["name"].as_str(), a["id"].as_u64()) && names.iter().any(|n| n == name) {
            let _ = ask(net, Some(key), &format!("{api}/releases/assets/{id}"), Some(("DELETE", Value::Null)));
        }
    }
}

fn take_out(net: &ureq::Agent, api: &str, key: &str, id: &str) -> Result<Vec<Item>, String> {
    let (mut list, file) = read(net, api, Some(key))?;
    let Some(at) = list.iter().position(|i| i.id == id) else { return Ok(list) };
    let gone = list.remove(at);
    keep_list(net, api, key, "shop.json", &shop::to_text(&list), file, &format!("Take {} out of the store", gone.name))?;
    tidy_up(net, api, key, &[gone.file, gone.picture]);
    Ok(list)
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::release::tests::pretend;

    const KEY: &str = "github_pat_test";

    fn lab(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("gamedock-stock-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("game")).unwrap();
        std::fs::write(dir.join(r"game\Play.exe"), "MZ").unwrap();
        image::RgbImage::from_pixel(2000, 900, image::Rgb([9, 90, 200])).save(dir.join("p.png")).unwrap();
        dir
    }

    fn github(list: Option<Value>, more: Vec<(&'static str, u16, Value)>) -> (String, Arc<Mutex<Vec<(String, Value)>>>) {
        let mut all = vec![
            ("GET /contents/shop.json?ref=switches", if list.is_some() { 200 } else { 404 }, list.unwrap_or_default()), ("GET /git/ref/heads/switches", 200, json!({})),
            ("GET ", 200, json!({})), ("GET /", 200, json!({})), ("PUT /contents/shop.json", 200, json!({})),
        ];
        all.extend(more);
        pretend(all)
    }
    fn sent(log: &Arc<Mutex<Vec<(String, Value)>>>) -> Vec<Item> {
        let put = log.lock().unwrap().iter().find(|l| l.0.starts_with("PUT")).unwrap().1.clone();
        shop::parse(&String::from_utf8(from_base64(put["content"].as_str().unwrap()).unwrap()).unwrap()).unwrap()
    }

    #[test]
    fn a_game_goes_up_before_it_is_listed() {
        let dir = lab("up");
        let (zip, _, programs) = ready(&dir, &dir.join("game")).unwrap();
        let form = Form { name: " Star Run! ".into(), by: "Me".into(), file: Some((zip.clone(), String::new())), programs, picture: Some(dir.join("p.png")), allowed: true, ..Default::default() };
        assert_eq!(missing(&form), None);
        let (item, picture) = item_of(&form, &dir, 5).unwrap();
        assert_eq!((item.id.as_str(), item.file.as_str(), item.picture.as_str(), item.program.as_str(), item.name.as_str()), ("starrun-5", "starrun-5-5.zip", "starrun-5-5.jpg", "Play.exe", "Star Run!"));
        assert_eq!(image::open(picture.as_ref().unwrap()).unwrap().width(), 920);
        let sizes = (zip.metadata().unwrap().len(), picture.as_ref().unwrap().metadata().unwrap().len());
        let replies = |digest: String| vec![
            ("GET /releases/tags/games", 404, json!({})), ("POST /releases", 201, json!({ "id": 8 })),
            ("POST /up/releases/8/assets?name=starrun-5-5.jpg", 201, json!({ "size": sizes.1, "digest": null })),
            ("POST /up/releases/8/assets?name=starrun-5-5.zip", 201, json!({ "size": sizes.0, "digest": digest })),
        ];
        let net = ureq::agent();
        let p = Progress::new("");
        let (url, log) = github(None, replies(format!("sha256:{}", item.sha256)));
        let list = add(&net, &url, &format!("{url}/up"), KEY, item.clone(), Some(&zip), picture.as_deref(), &p).unwrap();
        assert_eq!((list, sent(&log)), (vec![item.clone()], vec![item.clone()]));
        let seen = log.lock().unwrap().clone();
        let at = |what: &str| seen.iter().position(|l| l.0.contains(what)).unwrap();
        assert!(at("5-5.jpg") < at("5-5.zip") && at("5-5.zip") < at("PUT"), "the list changes last");
        assert_eq!(seen[at("5-5.zip")].1, json!(sizes.0), "all of it arrived, with its size said beforehand");
        let release = &seen[at("POST /releases")].1;
        assert_eq!((&release["prerelease"], &release["make_latest"]), (&json!(true), &json!("false")), "never the main download");
        assert!(p.state().done());
        // What arrived isn't what was sent.
        let (url, log) = github(None, replies(format!("sha256:{}", "0".repeat(64))));
        assert!(add(&net, &url, &format!("{url}/up"), KEY, item, Some(&zip), picture.as_deref(), &p).is_err());
        assert!(!log.lock().unwrap().iter().any(|l| l.0.starts_with("PUT")), "nobody is offered it");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn games_are_changed_and_taken_out() {
        let dir = lab("change");
        let old = Item { id: "a-1".into(), name: "A".into(), file: "a-1-1.zip".into(), size: 1, sha256: "a".repeat(64), program: "a.exe".into(), picture: "a-1-1.jpg".into(), added: 1, ..Default::default() };
        let sold = Item { id: "b-2".into(), name: "B".into(), buy: "https://me.itch.io/b".into(), price: "$3".into(), ..Default::default() };
        let listed = json!({ "content": to_base64(shop::to_text(&[old.clone(), sold.clone()]).as_bytes()), "sha": "f1" });
        let assets = json!({ "id": 8, "assets": [{ "name": "a-1-1.zip", "id": 21 }, { "name": "a-1-1.jpg", "id": 22 }, { "name": "other.zip", "id": 23 }] });
        let more = || vec![("GET /releases/tags/games", 200, assets.clone()), ("DELETE /releases/assets/21", 204, json!({})), ("DELETE /releases/assets/22", 204, json!({}))];
        let net = ureq::agent();
        let (url, log) = github(Some(listed.clone()), more());
        assert_eq!(take_out(&net, &url, KEY, "a-1").unwrap(), vec![sold.clone()]);
        assert_eq!(sent(&log), vec![sold.clone()]);
        let deleted: Vec<String> = log.lock().unwrap().iter().filter(|l| l.0.starts_with("DELETE")).map(|l| l.0.clone()).collect();
        assert_eq!(deleted, ["DELETE /releases/assets/21", "DELETE /releases/assets/22"], "only its own files");
        // Changing the text keeps the file and its place in the list.
        let form = Form { name: "A2".into(), old: Some(old.clone()), allowed: true, ..Default::default() };
        assert_eq!(missing(&form), None);
        let (item, _) = item_of(&form, &dir, 9).unwrap();
        assert_eq!(item, Item { name: "A2".into(), ..old });
        let (url, log) = github(Some(listed), more());
        assert_eq!(add(&net, &url, "", KEY, item.clone(), None, None, &Progress::new("")).unwrap(), vec![item, sold]);
        assert!(!log.lock().unwrap().iter().any(|l| l.0.starts_with("DELETE") || l.0.starts_with("POST")));
        let (url, log) = github(Some(json!({ "content": to_base64(b"oops"), "sha": "f1" })), more());
        assert!(take_out(&net, &url, KEY, "a-1").is_err() && !log.lock().unwrap().iter().any(|l| l.0.starts_with("PUT")), "a list that can't be read is never written over");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_form_says_what_is_missing() {
        let f = |how, change: fn(&mut Form)| {
            let mut f = Form { how, name: "X".into(), allowed: true, ..Default::default() };
            change(&mut f);
            missing(&f)
        };
        assert!(f(How::File, |_| {}).unwrap().contains("folder"));
        assert!(f(How::Sold, |f| f.buy = "https://a.itch.io/x".into()).unwrap().contains("price"));
        for bad in ["", "http://a.itch.io", "https://x", "https://a.b c", "javascript:x"] {
            let mut form = Form { how: How::Sold, name: "X".into(), price: "$1".into(), allowed: true, ..Default::default() };
            form.buy = bad.into();
            assert!(missing(&form).unwrap().contains("https"), "{bad}");
        }
        assert_eq!(f(How::Sold, |f| (f.price, f.buy) = ("$1".into(), " https://a.itch.io/x ".into())), None);
        assert!(f(How::Made, |f| f.code = "x".into()).unwrap().contains("GDG1"));
        assert_eq!(f(How::Made, |f| f.code = crate::maker::starter(crate::maker::Style::Jump).code()), None);
        assert!(f(How::Made, |f| (f.code, f.allowed) = (crate::maker::starter(crate::maker::Style::Jump).code(), false)).unwrap().contains("may share"));
    }
}
