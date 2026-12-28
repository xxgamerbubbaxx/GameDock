//! The page with fan-made clients for older shooters.

use super::*;
use crate::clients::{self, CLIENTS, Client, Get as Way, Status};

const FRESH: u64 = 60;
/// How often to look for newer versions.
const LOOK: u64 = 15 * 60;

/// What the page remembers: the status with the time it arrived.
#[derive(Default)]
pub struct Fans {
    pub status: Option<(u64, Status)>,
    pub busy: bool,
    /// When newer versions were last looked for.
    checked: u64,
}

impl App {
    pub(super) fn fans_act(&mut self, ctx: &Context, act: Act) {
        match act {
            Act::LoadClients if !self.fans.busy => {
                self.fans.busy = true;
                let (net, data, games, got) = (self.net.clone(), self.data.clone(), self.games.clone(), self.saved.clients.clone());
                let newer = self.fans.status.as_ref().map(|s| s.1.newer.clone()).unwrap_or_default();
                let check = now() > self.fans.checked + LOOK;
                if check {
                    self.fans.checked = now();
                }
                self.background(ctx, move || Msg::Clients(clients::look(&net, &data, &games, &got, newer, check)));
            }
            Act::SetUpClient(id) if self.busy.is_none() => {
                self.dialog = None;
                let Some(c) = clients::by_id(id) else { return };
                let (game, old) = (self.client_game(id), self.saved.clients.get(id).cloned().unwrap_or_default());
                self.busy = Some(format!("Getting {}", c.name));
                let progress = Progress::new(c.name);
                self.progress = Some(progress.clone());
                let data = self.data.clone();
                self.background(ctx, move || {
                    // Some of these are large, so this one may take longer than most.
                    let net = catalog::agent_with(std::time::Duration::from_secs(3600));
                    Msg::ClientReady(c.id, clients::fetch(&net, &data, c, game.as_ref(), &old, &progress))
                });
            }
            Act::UpdateClients(ids) if self.busy.is_none() && !ids.is_empty() => {
                self.dialog = None;
                let jobs: Vec<_> = ids.iter().filter_map(|id| Some((clients::by_id(id)?, self.client_game(id), self.saved.clients.get(*id).cloned().unwrap_or_default()))).collect();
                self.busy = Some(if let [(c, ..)] = &jobs[..] { format!("Updating {}", c.name) } else { format!("Updating {} clients", jobs.len()) });
                let progress = Progress::new("the newest version");
                self.progress = Some(progress.clone());
                let data = self.data.clone();
                self.background(ctx, move || {
                    let net = catalog::agent_with(std::time::Duration::from_secs(3600));
                    Msg::ClientsUpdated(jobs.into_iter().map(|(c, game, old)| (c.id, clients::fetch(&net, &data, c, game.as_ref(), &old, &progress))).collect())
                });
            }
            Act::RemoveClient(id) if self.busy.is_none() => {
                self.dialog = None;
                let Some(c) = clients::by_id(id) else { return };
                let Some(got) = clients::removable(&self.data, c, self.saved.clients.get(id)) else { return };
                match clients::remove(&self.data, c, &got) {
                    Ok(()) => {
                        // One program can be the client of several games.
                        self.change(ctx, |s| s.clients.retain(|_, g| !g.files.iter().any(|f| got.files.iter().any(|o| o.path == f.path))));
                        self.fans.status = None;
                        self.say(ctx, format!("{} is off your PC. Your game is as it was.", c.name), GOOD);
                    }
                    Err(e) => self.say(ctx, e, BAD),
                }
            }
            Act::ClientFolder(id) => {
                if let Some(p) = self.fans.status.as_ref().and_then(|s| s.1.ready.get(id)).cloned() {
                    self.act(ctx, Act::ShowFile(p));
                }
            }
            Act::PlayClient(id) => {
                let program = self.fans.status.as_ref().and_then(|s| s.1.ready.get(id)).cloned();
                if let (Some(c), Some(program)) = (clients::by_id(id), program) {
                    self.dialog = None;
                    if let Some(g) = self.client_game(id) {
                        self.change(ctx, |s| {
                            s.played.insert(g.id, now());
                        });
                    }
                    self.start_client(ctx, c, program);
                }
            }
            Act::ClientSite(url) => {
                if let Err(e) = open(url, "", None) {
                    self.say(ctx, format!("Couldn't open the page. {e}"), BAD);
                }
            }
            _ => {}
        }
    }

    /// The game on this PC that a client belongs to.
    fn client_game(&self, id: &str) -> Option<Game> {
        self.fans.status.as_ref()?.1.own.get(id).and_then(|g| self.game(g)).cloned()
    }

    fn keep_client(&mut self, ctx: &Context, id: &str, got: Option<clients::Got>) {
        let Some(got) = got else { return };
        // The same program can serve several games, such as Plutonium.
        let same: Vec<String> = match clients::by_id(id).map(|c| c.get) {
            Some(w @ Way::Keep(..)) => CLIENTS.iter().filter(|c| c.get == w).map(|c| c.id.to_string()).collect(),
            _ => vec![id.to_string()],
        };
        self.change(ctx, |s| s.clients.extend(same.into_iter().map(|i| (i, got.clone()))));
    }

    pub(super) fn client_ready(&mut self, ctx: &Context, id: &'static str, result: Result<clients::Done, String>) {
        (self.busy, self.progress) = (None, None);
        match (clients::by_id(id), result) {
            (Some(c), Ok(done)) => {
                self.keep_client(ctx, id, done.got);
                let text = if done.open.is_some() { format!("Opening {}. Follow its steps to finish.", c.name) } else { format!("{} is installed. Press Play to start it.", c.name) };
                if let Some(program) = done.open {
                    self.start_client(ctx, c, program);
                }
                let scan = if done.skipped { " Windows Defender couldn't scan it, so only go on if you trust it." } else { "" };
                self.say(ctx, format!("{text}{scan}"), if done.skipped { BAD } else { GOOD });
                self.fans.status = None;
            }
            (_, Err(e)) => self.say(ctx, e, BAD),
            _ => {}
        }
    }

    pub(super) fn clients_updated(&mut self, ctx: &Context, list: Vec<(&'static str, Result<clients::Done, String>)>) {
        (self.busy, self.progress) = (None, None);
        let (mut fine, mut trouble) = (vec![], None);
        for (id, result) in list {
            match result {
                Ok(done) => {
                    self.keep_client(ctx, id, done.got);
                    if let Some(s) = &mut self.fans.status {
                        s.1.newer.remove(id);
                    }
                    fine.extend(clients::by_id(id).map(|c| c.name));
                }
                Err(e) => trouble = Some(e),
            }
        }
        match trouble {
            Some(e) => self.say(ctx, e, BAD),
            None => self.say(ctx, format!("{} {} up to date.", fine.join(" and "), if fine.len() == 1 { "is" } else { "are" }), GOOD),
        }
        // Looks again, because one update can count for several games.
        self.fans.checked = 0;
        if let Some(s) = &mut self.fans.status {
            s.0 = 0;
        }
    }

    /// Windows may ask a question first, so the window doesn't wait for it.
    fn start_client(&mut self, ctx: &Context, c: &'static Client, program: PathBuf) {
        self.say(ctx, format!("Starting {}", c.name), GOOD);
        self.background(ctx, move || {
            let dir = if program.extension().is_some_and(|x| x.eq_ignore_ascii_case("lnk")) { None } else { program.parent() };
            Msg::ClientOpened(c.name, open(&program.display().to_string(), "", dir))
        });
    }

    pub(super) fn clients_page(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        let off = self.off("clients").is_some();
        if self.fans.status.as_ref().is_none_or(|s| now() > s.0 + FRESH) && !self.fans.busy && !off && !self.scanning {
            acts.push(Act::LoadClients);
        }
        ScrollArea::vertical().id_salt("clients").auto_shrink(false).show(ui, |ui| {
            ui.set_max_width(ui.available_width() - 4.0);
            ui.label(RichText::new("Fan clients").font(title(26.0)));
            if self.off_note(ui, "clients") {
                return;
            }
            ui.add(Label::new(RichText::new("Fans keep these older shooters going with their own servers. You need your own copy of the game. A green number is how many people are playing right now.").color(dim_color())).wrap());
            ui.add_space(6.0);
            let status = self.fans.status.as_ref().map(|s| s.1.clone()).unwrap_or_default();
            // Games that share a client only need it once.
            let mut newer: Vec<&'static Client> = CLIENTS.iter().filter(|c| status.newer.contains(c.id)).collect();
            newer.dedup_by_key(|c| c.name);
            if !newer.is_empty() {
                let names = newer.iter().map(|c| c.name).collect::<Vec<_>>().join(", ");
                ui.horizontal(|ui| {
                    if button(ui, icon::DOWNLOAD, if newer.len() == 1 { "Update" } else { "Update all" }, Kind::Primary).clicked() {
                        acts.push(Act::UpdateClients(newer.iter().map(|c| c.id).collect()));
                    }
                    ui.label(format!("There's a newer version of {names}."));
                });
                ui.add_space(6.0);
            }
            let (gap, room) = (16.0, ui.available_width());
            let columns = ((room + gap) / (170.0 + gap)).floor().max(1.0);
            let width = (room - gap * (columns - 1.0)) / columns;
            ui.spacing_mut().item_spacing = vec2(gap, 16.0);
            // What can be played comes first, then other games on this PC.
            let mut list: Vec<&'static Client> = CLIENTS.iter().collect();
            list.sort_by_key(|c| (!status.ready.contains_key(c.id), !status.own.contains_key(c.id)));
            for row in list.chunks(columns as usize) {
                ui.horizontal(|ui| {
                    for c in row {
                        self.client_card(ui, c, &status, width, acts);
                    }
                });
            }
            ui.add_space(20.0);
        });
    }

    fn client_card(&mut self, ui: &mut Ui, c: &'static Client, status: &Status, width: f32, acts: &mut Vec<Act>) {
        let art = (width * 1.5).round();
        let (rect, _) = ui.allocate_exact_size(vec2(width, art + 98.0), Sense::hover());
        if !ui.is_rect_visible(rect) {
            return;
        }
        ui.painter().rect(rect, 8.0, card_color(), Stroke::new(1.0, line_color()), StrokeKind::Inside);
        let spot = Rect::from_min_size(rect.min, vec2(width, art));
        let round = CornerRadius { nw: 8, ne: 8, sw: 0, se: 0 };
        let poster = c.steam.first().map(|id| Source::Steam { id: id.to_string(), file: "library_600x900.jpg" });
        match self.pictures.get(&format!("client:{}", c.id), 400, || poster) {
            Some(t) => picture(ui, &t, spot, round, 0.5),
            None => {
                ui.painter().rect_filled(spot, round, raised_color());
                let name = clipped(ui.painter(), c.short(), title(20.0), ink_color(), width - 24.0, 5);
                ui.painter().text(spot.center() - vec2(0.0, name.size().y / 2.0 + 10.0), Align2::CENTER_BOTTOM, icon::GAME, icons(art * 0.14), dim_color());
                ui.painter().galley(pos2(spot.left() + 12.0, spot.center().y - name.size().y / 2.0), name, ink_color());
            }
        }
        if let Some(n) = status.players.get(c.id) {
            let text = ui.painter().layout_no_wrap(thousands(*n), bold(12.5), Color32::WHITE);
            let tag = Rect::from_min_size(spot.min + vec2(8.0, 8.0), vec2(text.size().x + 28.0, 22.0));
            ui.painter().rect_filled(tag, 5.0, Color32::from_black_alpha(205));
            ui.painter().circle_filled(pos2(tag.left() + 11.0, tag.center().y), 4.0, if *n > 0 { GOOD } else { dim_color() });
            ui.painter().galley(pos2(tag.left() + 20.0, tag.center().y - text.size().y / 2.0), text, Color32::WHITE);
            ui.interact(tag, Id::unique(("players", c.id)), Sense::hover()).on_hover_text(format!("{} playing right now", thousands(*n)));
        }
        let (x, room) = (rect.left() + 10.0, width - 20.0);
        let name = clipped(ui.painter(), c.short(), bold(13.5), ink_color(), room, 1);
        ui.painter().galley(pos2(x, spot.bottom() + 8.0), name, ink_color());
        let line = clipped(ui.painter(), c.name, body(12.0), dim_color(), room, 1);
        ui.painter().galley(pos2(x, spot.bottom() + 28.0), line, dim_color());
        ui.interact(Rect::from_min_size(pos2(x, spot.bottom() + 6.0), vec2(room, 40.0)), Id::unique(("client", c.id)), Sense::hover()).on_hover_text(format!("{} with {}", c.game, c.name));

        let spot = Rect::from_min_max(pos2(x, rect.bottom() - 45.0), rect.max - vec2(8.0, 9.0));
        let mut child = ui.new_child(UiBuilder::new().id_salt(c.id).max_rect(spot).layout(Layout::left_to_right(Align::Center)));
        let ui = &mut child;
        ui.spacing_mut().item_spacing.x = 6.0;
        if self.fans.status.is_none() {
            ui.add(Spinner::new().size(18.0).color(accent_color()));
            return;
        }
        let warning = c.warning().map(|w| format!(". {w}")).unwrap_or_default();
        let site = format!("Opens {} in your browser{warning}", more::web_name(c.site));
        let own = status.own.contains_key(c.id);
        let direct = gets_here(c.get, own);
        if status.ready.contains_key(c.id) {
            if status.newer.contains(c.id) {
                if button(ui, icon::DOWNLOAD, "Update", Kind::Primary).on_hover_text("Its makers have a newer version").clicked() {
                    acts.push(Act::UpdateClients(vec![c.id]));
                }
            } else if button(ui, icon::PLAY, if own { "Play" } else { "Open" }, Kind::Primary).clicked() {
                acts.push(Act::PlayClient(c.id));
            }
            if button(ui, icon::SETTINGS, "", Kind::Plain).on_hover_text("Play, update, open its folder or remove it").clicked() {
                acts.push(Act::Ask(Dialog::ManageClient(c.id)));
            }
            return;
        } else if !direct {
            if button(ui, icon::OPEN, "Get client", Kind::Primary).on_hover_text(&site).clicked() {
                acts.push(Act::ClientSite(c.site));
            }
        } else if button(ui, icon::DOWNLOAD, "Get client", Kind::Primary).on_hover_text(format!("Downloads {}{warning}", c.name)).clicked() {
            acts.push(Act::Ask(Dialog::Client(c.id)));
        }
        match c.steam.first().filter(|_| !own) {
            Some(id) => {
                if button(ui, icon::SHOP, "", Kind::Plain).on_hover_text("Get the game on Steam. It isn't on this PC. If you have it from somewhere else, add it to your library.").clicked() {
                    acts.push(Act::Link(format!("https://store.steampowered.com/app/{id}/")));
                }
            }
            None if direct && button(ui, icon::OPEN, "", Kind::Plain).on_hover_text(site).clicked() => acts.push(Act::ClientSite(c.site)),
            None => {}
        }
    }

    pub(super) fn client_dialog(&self, ctx: &Context, acts: &mut Vec<Act>) {
        let Some(Dialog::Client(id)) = &self.dialog else { return };
        let Some(c) = clients::by_id(id).filter(|_| self.busy.is_none()) else { return };
        let Some(url) = c.get.urls().first().copied() else { return };
        let shown = Modal::new(Id::unique("client"))
            .frame(Frame::new().fill(side_color()).stroke(Stroke::new(1.0, line_color())).corner_radius(12.0).inner_margin(24.0))
            .backdrop_color(Color32::from_black_alpha(170))
            .show(ctx, |ui| {
                ui.set_width(460.0);
                ui.label(RichText::new(format!("Get {}?", c.name)).font(title(21.0)));
                ui.add(Label::new(format!("GameDock downloads it from {}, scans it with Windows Defender and {}", more::web_name(url), if matches!(c.get, Way::Files(..)) { "installs it." } else { "opens it. Then follow its own steps." })).wrap());
                ui.add_space(4.0);
                ui.add(Label::new(format!("Fans made {}. It isn't from the makers of {} or of GameDock, and it may stop working if they object to it.", c.name, c.game)).wrap());
                if let Some(w) = c.warning() {
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(icon::WARNING).font(icons(15.0)).color(accent_color()));
                        ui.add(Label::new(w).wrap());
                    });
                }
                ui.add_space(4.0);
                ui.add(Label::new("If it asks you to make an account, use a password you don't use anywhere else.").wrap());
                if self.fans.status.as_ref().is_some_and(|s| !s.1.own.contains_key(c.id)) {
                    ui.add_space(4.0);
                    ui.add(Label::new(format!("{} isn't on this PC. You need your own copy before you can play.", c.short())).wrap());
                }
                if c.get.needs_game() {
                    ui.add_space(4.0);
                    let back = if matches!(c.get, Way::SetupInGame(..)) { "" } else { " GameDock keeps a copy of any file it replaces and puts it back when you remove the client." };
                    ui.add(Label::new(format!("It goes in the game's own folder, because it only works from there.{back}")).wrap());
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if button(ui, icon::DOWNLOAD, "Get it", Kind::Primary).clicked() {
                        acts.push(Act::SetUpClient(c.id));
                    }
                    if button(ui, "", "Not now", Kind::Plain).clicked() {
                        acts.push(Act::Close);
                    }
                });
            });
        if shown.should_close() {
            acts.push(Act::Close);
        }
    }
}

impl App {
    /// Everything that can be done with a client that is set up, and the question before it goes.
    pub(super) fn manage_dialog(&self, ctx: &Context, acts: &mut Vec<Act>) {
        let (id, sure) = match self.dialog {
            Some(Dialog::ManageClient(id)) => (id, false),
            Some(Dialog::DropClient(id)) => (id, true),
            _ => return,
        };
        let Some(c) = clients::by_id(id).filter(|_| self.busy.is_none()) else { return };
        let got = clients::removable(&self.data, c, self.saved.clients.get(id));
        let newer = self.fans.status.as_ref().is_some_and(|s| s.1.newer.contains(id));
        let others = CLIENTS.iter().filter(|o| o.id != c.id && o.get == c.get && matches!(c.get, Way::Keep(..))).map(|o| o.short()).collect::<Vec<_>>().join(", ");
        let shown = Modal::new(Id::unique("manage-client"))
            .frame(Frame::new().fill(side_color()).stroke(Stroke::new(1.0, line_color())).corner_radius(12.0).inner_margin(24.0))
            .backdrop_color(Color32::from_black_alpha(170))
            .show(ctx, |ui| {
                ui.set_width(460.0);
                if sure {
                    ui.label(RichText::new(format!("Remove {}?", c.name)).font(title(21.0)));
                    ui.add(Label::new("This takes away what GameDock installed and puts back any game file it replaced. Things the client downloaded by itself stay, and so does your game.").wrap());
                    if !others.is_empty() {
                        ui.add_space(4.0);
                        ui.add(Label::new(format!("It's also the client for {others}.")).wrap());
                    }
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if button(ui, icon::DELETE, "Remove it", Kind::Danger).clicked() {
                            acts.push(Act::RemoveClient(c.id));
                        }
                        if button(ui, "", "Keep it", Kind::Plain).clicked() {
                            acts.push(Act::Close);
                        }
                    });
                    return;
                }
                ui.label(RichText::new(format!("{} for {}", c.name, c.short())).font(title(21.0)));
                let state = if newer { "There's a newer version." } else if got.is_some() { "GameDock looks for newer versions. Many clients also update themselves when they start." } else { "It updates itself when it starts." };
                ui.add(Label::new(RichText::new(state).color(dim_color())).wrap());
                if let Some(w) = c.warning() {
                    ui.add_space(4.0);
                    ui.add(Label::new(w).wrap());
                }
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    if newer && button(ui, icon::DOWNLOAD, "Update", Kind::Primary).clicked() {
                        acts.push(Act::UpdateClients(vec![c.id]));
                    }
                    if button(ui, icon::PLAY, "Play", if newer { Kind::Plain } else { Kind::Primary }).clicked() {
                        acts.push(Act::PlayClient(c.id));
                    }
                    if button(ui, icon::FOLDER, "Show file", Kind::Plain).clicked() {
                        acts.push(Act::ClientFolder(c.id));
                    }
                    if button(ui, icon::OPEN, "Its site", Kind::Plain).clicked() {
                        acts.push(Act::ClientSite(c.site));
                    }
                    if got.is_some() {
                        if button(ui, icon::DELETE, "Remove", Kind::Danger).clicked() {
                            acts.push(Act::Ask(Dialog::DropClient(c.id)));
                        }
                    } else if button(ui, icon::DELETE, "Uninstall in Windows", Kind::Plain).on_hover_text(format!("Look for {} in the list and press Uninstall", c.name)).clicked() {
                        acts.push(Act::ClientSite("ms-settings:appsfeatures"));
                    }
                });
                ui.add_space(6.0);
                if button(ui, "", "Close", Kind::Plain).clicked() {
                    acts.push(Act::Close);
                }
            });
        if shown.should_close() {
            acts.push(Act::Close);
        }
    }
}

/// Whether GameDock can get this client itself. Some have to go in the game's folder, so without the game only their site can help.
fn gets_here(way: Way, own: bool) -> bool {
    match way {
        Way::Site => false,
        _ => own || !way.needs_game(),
    }
}

fn thousands(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_client_can_be_had_with_or_without_the_game() {
        use super::*;
        for c in &CLIENTS {
            assert!(gets_here(c.get, false) || c.site.starts_with("https://"));
            assert_eq!(gets_here(c.get, true), c.get != Way::Site);
        }
        assert!(!gets_here(clients::by_id("bo3").unwrap().get, false) && gets_here(clients::by_id("bo2").unwrap().get, false));
    }

    #[test]
    fn numbers_are_easy_to_read() {
        assert_eq!([0, 999, 1212, 46658, 1234567].map(super::thousands), ["0", "999", "1,212", "46,658", "1,234,567"]);
    }
}
