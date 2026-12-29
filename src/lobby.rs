//! The Lobby page, invites, and what pops up by the clock.

use super::*;
use crate::party::{self, Invite, Party};
use crate::tray;
use serde_json::json;
use std::sync::atomic::Ordering;

#[derive(Default)]
pub struct Room {
    pub party: Option<Party>,
    pub invites: Vec<Invite>,
    pub draft: String,
    pub busy: bool,
    /// The last chat line someone could have read.
    read: u64,
    /// Someone pressed Start, and this person hasn't launched yet.
    pub begun: bool,
    /// When a friend was last announced, so a shaky connection doesn't announce them all day.
    told: HashMap<u64, u64>,
    /// Where a click on the last alert leads.
    goto: Option<View>,
}

/// Which alerts someone wants. Saved as a number.
pub const ALERTS: [(u8, &str); 3] = [(0, "All"), (1, "Invites only"), (2, "None")];

#[derive(Debug, PartialEq)]
struct Alert {
    title: String,
    text: String,
    /// Shown even when only invites are wanted.
    invite: bool,
    lobby: bool,
}

/// What is new since the last look at the friends list.
fn whats_new(old: Option<&Circle>, new: &Circle, told: &mut HashMap<u64, u64>, now: u64) -> Vec<Alert> {
    let mut out = Vec::new();
    for i in new.invites.iter().filter(|i| old.is_none_or(|o| !o.invites.iter().any(|x| x.id == i.id))) {
        let text = if i.game.is_empty() { "Click to see the lobby.".into() } else { format!("They want to play {}.", i.game) };
        out.push(Alert { title: format!("{} invited you", i.name), text, invite: true, lobby: true });
    }
    let Some(old) = old else { return out };
    for p in new.requests.iter().filter(|p| !old.requests.iter().any(|x| x.id == p.id)) {
        out.push(Alert { title: format!("{} wants to be friends", p.name), text: "Click to answer.".into(), invite: true, lobby: false });
    }
    let before = |id: u64| old.friends.iter().find(|p| p.id == id);
    let mut came: Vec<Alert> = Vec::new();
    for p in &new.friends {
        // Someone who just became a friend was announced already.
        let Some(b) = before(p.id) else { continue };
        let started = !p.playing.is_empty() && p.playing != b.playing;
        if !p.online || !(started || !b.online) || told.get(&p.id).is_some_and(|t| now < t + 600) && !started {
            continue;
        }
        told.insert(p.id, now);
        let title = if started { format!("{} is playing {}", p.name, p.playing) } else { format!("{} is online", p.name) };
        came.push(Alert { title, text: "Click to see your friends.".into(), invite: false, lobby: false });
    }
    if came.len() > 2 {
        came = vec![Alert { title: format!("{} are online", plural(came.len(), "friend")), text: "Click to see who.".into(), invite: false, lobby: false }];
    }
    out.extend(came);
    out
}

impl App {
    /// True while nobody is looking at OneLobby.
    fn unseen(&self) -> bool {
        self.away || !self.near.load(Ordering::Relaxed)
    }

    fn alert(&mut self, title: &str, text: &str, to: View, invite: bool) {
        if self.unseen() && (self.saved.alerts == 0 || invite && self.saved.alerts == 1) {
            self.room.goto = Some(to);
            self.tray.alert(title, text);
        }
    }

    pub(super) fn friend_alerts(&mut self, ctx: &Context, new: &Circle) {
        let list = whats_new(self.circle.as_ref(), new, &mut self.room.told, now());
        self.room.invites = new.invites.clone();
        for a in list {
            if a.lobby && self.off("lobby").is_some() {
                continue;
            }
            if a.invite && !self.unseen() {
                self.say(ctx, if a.lobby { format!("{}. Open Lobby to answer.", a.title) } else { format!("{}. Open Friends to answer.", a.title) }, GOOD);
            }
            self.alert(&a.title, &a.text, if a.lobby { View::Lobby } else { View::Friends }, a.invite);
        }
    }

    pub(super) fn tray_news(&mut self, ctx: &Context, event: tray::Event) {
        match event {
            tray::Event::Quit => {
                if self.busy.is_some() {
                    self.come_back(ctx);
                    return self.say(ctx, "OneLobby is still installing something. Quit when it's done.", BAD);
                }
                self.quit = true;
                ctx.send_viewport_cmd(ViewportCommand::Close);
                ctx.request_repaint();
            }
            e => {
                self.come_back(ctx);
                if let Some(to) = self.room.goto.take().filter(|_| e == tray::Event::Clicked && self.busy.is_none()) {
                    self.dialog = None;
                    self.show(ctx, to);
                }
            }
        }
    }

    pub(super) fn come_back(&mut self, ctx: &Context) {
        if self.away && std::mem::take(&mut self.off_screen) {
            // It waited outside the screen, so nobody saw it flash when Windows started.
            let room = ctx.input(|i| i.viewport().monitor_size).unwrap_or(vec2(1920.0, 1080.0));
            let at = ((room - vec2(1280.0, 820.0)) / 2.0).max(Vec2::ZERO);
            ctx.send_viewport_cmd(ViewportCommand::OuterPosition(at.to_pos2()));
        }
        self.away = false;
        for c in [ViewportCommand::Visible(true), ViewportCommand::Minimized(false), ViewportCommand::Focus] {
            ctx.send_viewport_cmd(c);
        }
        ctx.request_repaint();
    }

    /// Closing the window only puts it away when someone wants OneLobby to keep running.
    pub(super) fn put_away(&mut self, ctx: &Context) {
        let closing = ctx.input(|i| i.viewport().close_requested());
        if !closing || self.quit || !self.saved.stay || self.busy.is_some() {
            return;
        }
        ctx.send_viewport_cmd(ViewportCommand::CancelClose);
        self.go_away(ctx);
        if !self.saved.told_stay {
            self.change(ctx, |s| s.told_stay = true);
            self.tray.alert("OneLobby is still running", "Find it by the clock. Right-click it there to quit.");
        }
    }

    pub(super) fn go_away(&mut self, ctx: &Context) {
        if self.view == View::Tv {
            self.show(ctx, View::Library);
        }
        self.away = true;
        self.near.store(false, Ordering::Relaxed);
        self.pad.awake.store(false, Ordering::Relaxed);
        ctx.send_viewport_cmd(ViewportCommand::Visible(false));
    }

    // ------------------------------------------------------------ the lobby

    pub(super) fn party_news(&mut self, ctx: &Context, report: party::Report) {
        let (answer, path) = match report {
            party::Report::Fresh { answer, path } => (answer, path),
            party::Report::Failed { text, asked } => {
                if asked {
                    self.room.busy = false;
                    self.say(ctx, text, BAD);
                }
                return;
            }
        };
        if path.is_some() {
            self.room.busy = false;
        }
        self.room.invites = answer.invites;
        let old = std::mem::replace(&mut self.room.party, answer.party);
        let Some(p) = self.room.party.clone() else {
            if old.is_some() && path.is_none() {
                self.say(ctx, "You aren't in that lobby any more.", dim_color());
            }
            (self.room.read, self.room.begun) = (0, false);
            return self.share_status();
        };
        if path == Some("partysay") {
            self.room.draft.clear();
        }
        let same = old.as_ref().filter(|o| o.id == p.id);
        let last = p.lines.last().map_or(0, |l| l.id);
        if let Some(o) = same {
            if p.starts > o.starts {
                if path == Some("partystart") {
                    self.play_party(ctx);
                } else {
                    self.room.begun = true;
                    let who = p.people.iter().find(|s| s.id == p.owner).map_or("Your lobby".into(), |s| s.name.clone());
                    let text = format!("{who} started {}", p.game);
                    self.alert(&text, "Click to join in.", View::Lobby, true);
                    self.say(ctx, format!("{text}. Press Play on the Lobby page."), GOOD);
                }
            }
            let from = o.lines.last().map_or(0, |l| l.id);
            if let Some(l) = p.lines.iter().rev().find(|l| l.id > from && l.who != 0 && l.who != p.me) {
                self.alert(&l.name.clone(), &l.text.clone(), View::Lobby, false);
            }
        } else {
            self.room.read = if old.is_none() && path.is_none() { last } else { 0 };
            self.room.begun = false;
        }
        self.share_status();
    }

    /// Chat lines nobody here has seen yet.
    pub(super) fn unread(&self) -> usize {
        self.room.party.as_ref().map_or(0, |p| p.lines.iter().filter(|l| l.id > self.room.read && l.who != 0 && l.who != p.me).count())
    }

    /// My own copy of the game the lobby plays.
    fn party_game(&self) -> Option<&Game> {
        let want = normalize(&self.room.party.as_ref()?.game);
        self.games.iter().find(|g| !want.is_empty() && normalize(&g.name) == want)
    }

    fn play_party(&mut self, ctx: &Context) {
        self.room.begun = false;
        match self.party_game().map(|g| g.id.clone()) {
            Some(id) => self.act(ctx, Act::Play(id)),
            None => self.say(ctx, "You don't have that game in your library.", BAD),
        }
    }

    pub(super) fn lobby_act(&mut self, ctx: &Context, act: Act) {
        match act {
            Act::Party(path, body) => {
                if matches!(self.dialog, Some(Dialog::PartyGame(_))) {
                    self.dialog = None;
                }
                self.room.busy = true;
                if self.party.send(party::Ask::Do(path, body)).is_err() {
                    self.room.busy = false;
                    self.say(ctx, "The lobby stopped working. Close OneLobby and open it again.", BAD);
                }
            }
            Act::PartyPlay => self.play_party(ctx),
            _ => {}
        }
    }

    pub(super) fn lobby_page(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        let width = (ui.available_width() - 4.0).min(1080.0);
        ui.set_max_width(width);
        ui.label(RichText::new("Lobby").font(title(26.0)));
        if self.off_note(ui, "lobby") {
            return;
        }
        if self.saved.friends_key.is_none() {
            ui.add(Label::new("Get your friends together before you play: pick a game, chat, and see who's ready. It uses your friends list, so turn on Friends first.").wrap());
            ui.add_space(8.0);
            if button(ui, icon::FRIENDS, "Set up Friends", Kind::Primary).clicked() {
                acts.push(Act::Show(View::Friends));
            }
            return;
        }
        let free = !self.room.busy;
        for i in self.room.invites.clone() {
            Frame::new().fill(card_color()).stroke(Stroke::new(1.0, accent_color())).corner_radius(8.0).inner_margin(Margin::symmetric(16, 10)).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.add_enabled_ui(free, |ui| button(ui, "", "No thanks", Kind::Plain).clicked()).inner {
                            acts.push(Act::Party("partyno", json!({ "id": i.id })));
                        }
                        if ui.add_enabled_ui(free, |ui| button(ui, icon::DONE, "Join", Kind::Primary).clicked()).inner {
                            acts.push(Act::Party("partyjoin", json!({ "id": i.id })));
                        }
                        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                            ui.add(Label::new(RichText::new(format!("{} invited you", i.name)).font(bold(15.0))).truncate());
                            let about = if i.game.is_empty() { "No game picked yet".into() } else { format!("to play {}", i.game) };
                            ui.add(Label::new(RichText::new(about).color(dim_color())).truncate());
                        });
                    });
                });
            });
        }
        let Some(p) = self.room.party.clone() else {
            ui.add(Label::new("Get your friends together before you play. Pick a game, invite friends, chat, and see when everyone's ready.").wrap());
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.add_enabled_ui(free, |ui| button(ui, icon::ADD, "Make a lobby", Kind::Primary).clicked()).inner {
                    acts.push(Act::Party("partymake", json!({ "game": "" })));
                }
                if !free {
                    ui.add(Spinner::new().size(20.0).color(accent_color()));
                }
            });
            ui.add_space(8.0);
            return note(ui, icon::SHIELD, GOOD, "Only friends you invite can join, up to 8 people. Everyone in a lobby sees each other's OneLobby name. The chat is deleted when the last person leaves.");
        };

        self.party_top(ui, &p, free, acts);
        ui.add_space(6.0);
        let height = (ui.available_height() - 16.0).max(260.0);
        ui.horizontal_top(|ui| {
            let left = (width * 0.42).min(400.0);
            ui.allocate_ui_with_layout(vec2(left, height), Layout::top_down(Align::Min), |ui| {
                ui.set_width(left);
                ScrollArea::vertical().id_salt("party-people").auto_shrink(false).show(ui, |ui| self.party_people(ui, &p, free, acts));
            });
            ui.add_space(6.0);
            let right = ui.available_width() - 4.0;
            ui.allocate_ui_with_layout(vec2(right, height), Layout::top_down(Align::Min), |ui| {
                ui.set_width(right);
                self.party_chat(ui, &p, height, acts);
            });
        });
    }

    /// The game, and the big buttons.
    fn party_top(&mut self, ui: &mut Ui, p: &Party, free: bool, acts: &mut Vec<Act>) {
        let mine = self.party_game().cloned();
        let owner = p.owner == p.me;
        let ready = p.people.iter().any(|s| s.id == p.me && s.ready);
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 150.0), Sense::hover());
        ui.painter().rect_filled(rect, 10.0, card_color());
        if let Some(g) = &mine {
            let hero = self.pictures.get(&format!("hero:{}", g.id), 1920, || {
                let steam = || g.steam_id.clone().map(|id| Source::Steam { id, file: "library_hero.jpg" });
                g.hero.clone().map(Source::File).or_else(steam)
            });
            if let Some(t) = hero {
                picture(ui, &t, rect, 10, 0.3);
                let dark = bg_color().gamma_multiply(0.93);
                fade(ui.painter(), rect, [dark, bg_color().gamma_multiply(0.35), bg_color().gamma_multiply(0.75), dark]);
            }
        }
        ui.painter().rect_stroke(rect, 10.0, Stroke::new(1.0, line_color()), StrokeKind::Inside);
        let name = if p.game.is_empty() { "No game picked yet" } else { &p.game };
        let name = clipped(ui.painter(), name, title(28.0), ink_color(), rect.width() - 48.0, 1);
        ui.painter().galley(rect.min + vec2(24.0, 20.0), name, ink_color());
        let set = p.people.iter().filter(|s| s.ready).count();
        let about = match () {
            _ if self.room.begun => "The game has started. Press Play to join in.".to_string(),
            _ if p.game.is_empty() && owner => "Pick a game so everyone knows what you're playing.".into(),
            _ if !p.game.is_empty() && mine.is_none() => format!("{set} of {} ready. You don't have this game in your library.", p.people.len()),
            _ => format!("{set} of {} ready", p.people.len()),
        };
        let about = clipped(ui.painter(), &about, body(14.0), ink_color(), rect.width() - 48.0, 1);
        ui.painter().galley(rect.min + vec2(24.0, 58.0), about, ink_color());
        let bar = Rect::from_min_max(pos2(rect.left() + 24.0, rect.bottom() - 54.0), pos2(rect.right() - 20.0, rect.bottom() - 14.0));
        let mut child = ui.new_child(UiBuilder::new().max_rect(bar).layout(Layout::left_to_right(Align::Center)));
        let ui = &mut child;
        ui.add_enabled_ui(free, |ui| {
            if self.room.begun && mine.is_some() {
                if button(ui, icon::PLAY, "Play", Kind::Primary).clicked() {
                    acts.push(Act::PartyPlay);
                }
            } else if button(ui, if ready { icon::UNDO } else { icon::DONE }, if ready { "Not ready" } else { "I'm ready" }, if ready { Kind::Plain } else { Kind::Primary }).clicked() {
                acts.push(Act::Party("partyready", json!({ "on": !ready })));
            }
            if owner {
                let can = !p.game.is_empty();
                let start = ui.add_enabled_ui(can, |ui| button(ui, icon::PLAY, "Start", if ready { Kind::Primary } else { Kind::Plain })).inner;
                if start.on_hover_text("Starts the game here and tells everyone").clicked() {
                    acts.push(Act::Party("partystart", json!({})));
                }
                if button(ui, icon::GAME, if can { "Change game" } else { "Pick a game" }, Kind::Plain).clicked() {
                    acts.push(Act::Ask(Dialog::PartyGame(String::new())));
                }
            }
            if button(ui, icon::BACK, "Leave", Kind::Danger).clicked() {
                acts.push(Act::Party("partyleave", json!({})));
            }
        });
        if !free {
            ui.add(Spinner::new().size(18.0).color(accent_color()));
        }
    }

    fn party_people(&mut self, ui: &mut Ui, p: &Party, free: bool, acts: &mut Vec<Act>) {
        ui.spacing_mut().item_spacing.y = 6.0;
        let row = |ui: &mut Ui, color: Color32, name: &str, about: &str, add: &mut dyn FnMut(&mut Ui)| {
            Frame::new().fill(card_color()).corner_radius(8.0).inner_margin(Margin::symmetric(12, 7)).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.set_height(34.0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        add(ui);
                        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                            let (dot, _) = ui.allocate_exact_size(vec2(12.0, 30.0), Sense::hover());
                            ui.painter().circle_filled(dot.center(), 5.0, color);
                            ui.add(Label::new(RichText::new(name).font(bold(14.5))).truncate());
                            ui.add(Label::new(RichText::new(about).color(if color == GOOD { GOOD } else { dim_color() }).font(body(12.5))).truncate());
                        });
                    });
                });
            });
        };
        ui.label(RichText::new(format!("In the lobby ({} of 8)", p.people.len())).font(title(18.0)));
        for s in &p.people {
            let about = if s.ready { "Ready" } else { "Not ready" };
            let name = if s.id == p.me { format!("{} (you)", s.name) } else { s.name.clone() };
            row(ui, if s.ready { GOOD } else { line_color() }, &name, about, &mut |ui| {
                if p.owner == p.me && s.id != p.me {
                    if ui.add_enabled_ui(free, |ui| button(ui, icon::DELETE, "", Kind::Plain)).inner.on_hover_text("Take out of the lobby").clicked() {
                        acts.push(Act::Party("partykick", json!({ "id": s.id })));
                    }
                } else if s.id == p.owner {
                    ui.label(RichText::new("Runs the lobby").color(dim_color()).font(body(12.0)));
                }
            });
        }
        ui.add_space(8.0);
        ui.label(RichText::new("Invite friends").font(title(18.0)));
        let friends = self.circle.as_ref().map(|c| c.friends.clone()).unwrap_or_default();
        let mut others: Vec<&Person> = friends.iter().filter(|f| !p.people.iter().any(|s| s.id == f.id)).collect();
        others.sort_by_key(|f| !f.online);
        if others.is_empty() {
            let text = if friends.is_empty() { "You have no friends here yet. Add one on the Friends page." } else { "All your friends are here." };
            ui.add(Label::new(RichText::new(text).color(dim_color())).wrap());
        }
        for f in others {
            let about = match (f.online, f.playing.as_str()) {
                (false, _) => "Offline".to_string(),
                (true, "") => "Online".into(),
                (true, g) => format!("Playing {g}"),
            };
            row(ui, if f.online { GOOD } else { line_color() }, &f.name, &about, &mut |ui| {
                if p.asked.contains(&f.id) {
                    ui.label(RichText::new("Invited").color(dim_color()).font(body(12.5)));
                } else if ui.add_enabled_ui(free, |ui| button(ui, icon::ADD, "Invite", Kind::Plain).clicked()).inner {
                    acts.push(Act::Party("partyinvite", json!({ "id": f.id })));
                }
            });
        }
        ui.add_space(12.0);
    }

    fn party_chat(&mut self, ui: &mut Ui, p: &Party, height: f32, acts: &mut Vec<Act>) {
        ui.label(RichText::new("Chat").font(title(18.0)));
        let room = (height - 78.0).max(140.0);
        Frame::new().fill(card_color()).corner_radius(8.0).inner_margin(Margin::symmetric(14, 10)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ScrollArea::vertical().id_salt("party-chat").auto_shrink(false).max_height(room - 20.0).min_scrolled_height(room - 20.0).stick_to_bottom(true).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 5.0;
                for l in &p.lines {
                    let mut job = text::LayoutJob::default();
                    let style = |font, color| TextFormat { font_id: font, color, ..Default::default() };
                    if l.who == 0 {
                        job.append(&l.text, 0.0, style(body(12.5), dim_color()));
                    } else {
                        job.append(&l.name, 0.0, style(bold(13.5), if l.who == p.me { accent_color() } else { GOOD }));
                        job.append(&l.text, 8.0, style(body(14.0), ink_color()));
                    }
                    ui.add(Label::new(job).wrap().selectable(l.who != 0));
                }
            });
        });
        ui.add_space(2.0);
        ui.horizontal(|ui| {
            let resp = field(ui, icon::CHAT, "party-say", &mut self.room.draft, "Say something", ui.available_width() - 92.0, 300);
            ui.add_space(6.0);
            let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            let can = !self.room.draft.trim().is_empty() && !self.room.busy;
            let clicked = ui.add_enabled_ui(can, |ui| button(ui, "", "Send", Kind::Primary).clicked()).inner;
            if can && (enter || clicked) {
                acts.push(Act::Party("partysay", json!({ "text": self.room.draft.trim() })));
            }
            if enter || clicked {
                resp.request_focus();
            }
        });
        if !self.unseen() {
            self.room.read = p.lines.last().map_or(0, |l| l.id);
        }
    }

    /// Picks the lobby's game from this library.
    pub(super) fn party_game_dialog(&mut self, ctx: &Context, acts: &mut Vec<Act>) {
        let Some(Dialog::PartyGame(words)) = &mut self.dialog else { return };
        let mut words = std::mem::take(words);
        let frame = Frame::new().fill(side_color()).stroke(Stroke::new(1.0, line_color())).corner_radius(12.0).inner_margin(24.0);
        let shown = Modal::new(Id::unique("party-game")).frame(frame).backdrop_color(Color32::from_black_alpha(170)).show(ctx, |ui| {
            ui.set_width(430.0);
            ui.label(RichText::new("What are you playing?").font(title(21.0)));
            search_box(ui, "party-find", &mut words, "Search your games, or type any name", 430.0);
            let want = normalize(&words);
            let mut list: Vec<&Game> = self.games.iter().filter(|g| self.matches(g, &Filter::All) && normalize(&g.name).contains(&want)).collect();
            list.sort_by_key(|g| std::cmp::Reverse(g.last_played));
            let mut pick = |ui: &mut Ui, name: &str, about: &str| {
                let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width() - 8.0, 34.0), Sense::click());
                if !in_sight(ui, &resp, rect) {
                    return;
                }
                ui.painter().rect_filled(rect, 6.0, if resp.hovered() { raised_color() } else { card_color() });
                let text = clipped(ui.painter(), name, bold(14.0), ink_color(), rect.width() - 130.0, 1);
                ui.painter().galley(pos2(rect.left() + 12.0, rect.center().y - text.size().y / 2.0), text, ink_color());
                ui.painter().text(pos2(rect.right() - 12.0, rect.center().y), Align2::RIGHT_CENTER, about, body(12.5), dim_color());
                focus_ring(ui, &resp, rect);
                let label = name.to_string();
                resp.widget_info(move || WidgetInfo::labeled(Role::Button, true, &label));
                if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                    acts.push(Act::Party("partygame", json!({ "game": name })));
                }
            };
            ScrollArea::vertical().max_height(320.0).auto_shrink([false, true]).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                for g in &list {
                    pick(ui, &g.name, &g.store);
                }
                let typed = words.trim();
                if !typed.is_empty() && !list.iter().any(|g| normalize(&g.name) == want) {
                    pick(ui, typed, "Not in your library");
                }
            });
            ui.add_space(6.0);
            if button(ui, "", "Cancel", Kind::Plain).clicked() {
                acts.push(Act::Close);
            }
        });
        if shown.should_close() && acts.is_empty() {
            acts.push(Act::Close);
        }
        if let Some(Dialog::PartyGame(w)) = &mut self.dialog {
            *w = words;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn friend(id: u64, online: bool, playing: &str) -> Person {
        Person { id, name: format!("F{id}"), online, playing: playing.into(), ..Default::default() }
    }
    fn titles(old: Option<&Circle>, new: &Circle, told: &mut HashMap<u64, u64>, now: u64) -> Vec<String> {
        whats_new(old, new, told, now).into_iter().map(|a| a.title).collect()
    }

    #[test]
    fn friends_are_announced_once() {
        let circle = |friends: Vec<Person>| Circle { friends, ..Default::default() };
        let mut told = HashMap::new();
        let (off, on) = (circle(vec![friend(1, false, "")]), circle(vec![friend(1, true, "")]));
        assert!(titles(None, &on, &mut told, 1000).is_empty(), "nothing pops up just because OneLobby opened");
        assert_eq!(titles(Some(&off), &on, &mut told, 1000), ["F1 is online"]);
        assert!(titles(Some(&off), &on, &mut told, 1300).is_empty(), "a shaky connection");
        assert_eq!(titles(Some(&off), &on, &mut told, 1700), ["F1 is online"]);
        let play = circle(vec![friend(1, true, "Doom")]);
        assert_eq!(titles(Some(&on), &play, &mut told, 1701), ["F1 is playing Doom"]);
        assert!(titles(Some(&play), &on, &mut told, 1702).is_empty(), "stopping isn't news");
        assert!(titles(Some(&circle(vec![])), &on, &mut told, 9000).is_empty(), "a new friend was announced already");
        let many = |on| circle((1..=4).map(|i| friend(i, on, "")).collect());
        assert_eq!(titles(Some(&many(false)), &many(true), &mut HashMap::new(), 1), ["4 friends are online"]);
    }

    #[test]
    fn invites_and_requests_count_as_new_once() {
        let invite = Invite { id: 7, name: "Ann".into(), game: "Doom".into() };
        let new = Circle { invites: vec![invite], requests: vec![friend(3, false, "")], ..Default::default() };
        let mut told = HashMap::new();
        assert_eq!(titles(None, &new, &mut told, 1), ["Ann invited you"], "an invite from while OneLobby was closed");
        assert_eq!(titles(Some(&Circle::default()), &new, &mut told, 1), ["Ann invited you", "F3 wants to be friends"]);
        assert!(titles(Some(&new), &new, &mut told, 1).is_empty());
    }
}
