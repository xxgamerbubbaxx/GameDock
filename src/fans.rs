//! The page with fan-made clients for older shooters.

use super::*;
use crate::clients::{self, CLIENTS, Client, Get as Way, Status};

const FRESH: u64 = 60;

/// What the page remembers: the status with the time it arrived.
#[derive(Default)]
pub struct Fans {
    pub status: Option<(u64, Status)>,
    pub busy: bool,
}

impl App {
    pub(super) fn fans_act(&mut self, ctx: &Context, act: Act) {
        match act {
            Act::LoadClients if !self.fans.busy => {
                self.fans.busy = true;
                let (net, data, games) = (self.net.clone(), self.data.clone(), self.games.clone());
                self.background(ctx, move || Msg::Clients(clients::look(&net, &data, &games)));
            }
            Act::SetUpClient(id) if self.busy.is_none() => {
                self.dialog = None;
                let Some(c) = clients::by_id(id) else { return };
                let game = self.fans.status.as_ref().and_then(|s| s.1.own.get(id)).and_then(|g| self.game(g)).cloned();
                self.busy = Some(format!("Getting {}", c.name));
                let progress = Progress::new(c.name);
                self.progress = Some(progress.clone());
                let data = self.data.clone();
                self.background(ctx, move || {
                    // Some of these are large, so this one may take longer than most.
                    let net = catalog::agent_with(std::time::Duration::from_secs(3600));
                    Msg::ClientReady(c.id, clients::fetch(&net, &data, c, game.as_ref(), &progress))
                });
            }
            Act::PlayClient(id) => {
                let program = self.fans.status.as_ref().and_then(|s| s.1.ready.get(id)).cloned();
                if let (Some(c), Some(program)) = (clients::by_id(id), program) {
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

    pub(super) fn client_ready(&mut self, ctx: &Context, id: &'static str, result: Result<(PathBuf, bool), String>) {
        (self.busy, self.progress) = (None, None);
        match (clients::by_id(id), result) {
            (Some(c), Ok((program, skipped))) => {
                self.start_client(ctx, c, program);
                let scan = if skipped { " Windows Defender couldn't scan it, so only go on if you trust it." } else { "" };
                self.say(ctx, format!("Opening {}. Follow its steps to finish.{scan}", c.name), if skipped { BAD } else { GOOD });
                self.fans.status = None;
            }
            (_, Err(e)) => self.say(ctx, e, BAD),
            _ => {}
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
            let (gap, room) = (16.0, ui.available_width());
            let columns = ((room + gap) / (170.0 + gap)).floor().max(1.0);
            let width = (room - gap * (columns - 1.0)) / columns;
            ui.spacing_mut().item_spacing = vec2(gap, 16.0);
            // Games on this PC come first.
            let mut list: Vec<&'static Client> = CLIENTS.iter().collect();
            list.sort_by_key(|c| !status.own.contains_key(c.id));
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
            if button(ui, icon::PLAY, if own { "Play" } else { "Open client" }, Kind::Primary).clicked() {
                acts.push(Act::PlayClient(c.id));
            }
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
        let (Way::Keep(url, _) | Way::InGame(url, _) | Way::Setup(url, ..)) = c.get else { return };
        let shown = Modal::new(Id::unique("client"))
            .frame(Frame::new().fill(side_color()).stroke(Stroke::new(1.0, line_color())).corner_radius(12.0).inner_margin(24.0))
            .backdrop_color(Color32::from_black_alpha(170))
            .show(ctx, |ui| {
                ui.set_width(460.0);
                ui.label(RichText::new(format!("Get {}?", c.name)).font(title(21.0)));
                ui.add(Label::new(format!("GameDock downloads it from {}, scans it with Windows Defender and opens it. Then follow its own steps.", more::web_name(url))).wrap());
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
                if matches!(c.get, Way::InGame(..)) {
                    ui.add_space(4.0);
                    ui.add(Label::new("It goes in the game's own folder, because it only works from there.").wrap());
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

/// Whether GameDock can get this client itself. Some have to go in the game's folder, so without the game only their site can help.
fn gets_here(way: Way, own: bool) -> bool {
    match way {
        Way::Site => false,
        Way::InGame(..) => own,
        Way::Keep(..) | Way::Setup(..) => true,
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
