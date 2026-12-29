//! TV mode: the whole screen, big covers, and everything within reach of a controller. Also the
//! Achievements tab of a game's page.

use super::*;
use crate::pad::Press;
use crate::trophies::{self, Trophy};

#[derive(Default)]
pub struct Tv {
    row: usize,
    /// Which cover is chosen in each row, by the row's name.
    at: HashMap<String, usize>,
    pub moves: Vec<Press>,
    /// The mouse only counts once it has moved.
    mouse: Option<Pos2>,
}

/// The game whose achievements are shown. None inside while they load or when Steam has no list.
#[derive(Default)]
pub struct Wall {
    pub game: String,
    pub list: Option<Option<Vec<Trophy>>>,
}

impl App {
    fn tv_rows(&self) -> Vec<(String, Vec<Game>)> {
        let shown = |f: &Filter| -> Vec<Game> { self.games.iter().filter(|g| self.matches(g, f)).cloned().collect() };
        let mut recent: Vec<Game> = shown(&Filter::All).into_iter().filter(|g| g.last_played > 0).collect();
        recent.sort_by_key(|g| std::cmp::Reverse(g.last_played));
        recent.truncate(12);
        let mut rows = vec![("Continue playing".to_string(), recent), ("Favorites".into(), shown(&Filter::Favorites))];
        rows.extend(self.saved.groups.iter().map(|g| (g.name.clone(), shown(&Filter::Group(g.name.clone())))));
        rows.push(("All games".into(), shown(&Filter::All)));
        rows.retain(|r| !r.1.is_empty());
        rows
    }

    pub(super) fn tv_page(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        let all = ui.max_rect();
        ui.painter().rect_filled(all, 0.0, bg_color());
        let rows = self.tv_rows();
        let big = (all.height() / 1080.0).clamp(0.6, 2.4);
        let edge = 70.0 * big;
        let mut moves = std::mem::take(&mut self.tv.moves);
        if self.dialog.is_some() || self.busy.is_some() {
            moves.clear();
        } else {
            let keys = [(Key::ArrowUp, Press::Up), (Key::ArrowDown, Press::Down), (Key::ArrowLeft, Press::Left), (Key::ArrowRight, Press::Right), (Key::Enter, Press::Select), (Key::PageUp, Press::Previous), (Key::PageDown, Press::Next)];
            ui.input(|i| moves.extend(keys.iter().filter(|k| i.key_pressed(k.0)).map(|k| k.1)));
        }

        // Top right: the time, and a way out for the mouse.
        let out = Rect::from_min_size(pos2(all.right() - edge - 44.0 * big, all.top() + 38.0 * big), Vec2::splat(44.0 * big));
        let way_out = ui.interact(out, ui.scope_id().with("tv-out"), Sense::click());
        if way_out.clicked() || moves.contains(&Press::Back) {
            return acts.push(Act::Show(View::Library));
        }
        if rows.is_empty() {
            let text = if self.scanning { "Looking for your games" } else { "No games found yet" };
            ui.painter().text(all.center(), Align2::CENTER_CENTER, text, title(34.0 * big), dim_color());
            return self.tv_corner(ui, out, &way_out, big);
        }
        self.tv.row = self.tv.row.min(rows.len() - 1);
        for m in moves {
            let (name, list) = &rows[self.tv.row];
            let at = self.tv.at.entry(name.clone()).or_default();
            *at = (*at).min(list.len() - 1);
            match m {
                Press::Left => *at = at.saturating_sub(1),
                Press::Right => *at = (*at + 1).min(list.len() - 1),
                Press::Previous => *at = at.saturating_sub(6),
                Press::Next => *at = (*at + 6).min(list.len() - 1),
                Press::Up => self.tv.row = self.tv.row.saturating_sub(1),
                Press::Down => self.tv.row = (self.tv.row + 1).min(rows.len() - 1),
                Press::Select | Press::Play => acts.push(Act::Play(list[*at].id.clone())),
                Press::Back => {}
            }
        }
        let wheel = ui.input(|i| i.events.iter().filter_map(|e| if let Event::MouseWheel { delta, .. } = e { Some(delta.y) } else { None }).sum::<f32>());
        if wheel > 0.0 {
            self.tv.row = self.tv.row.saturating_sub(1);
        } else if wheel < 0.0 {
            self.tv.row = (self.tv.row + 1).min(rows.len() - 1);
        }

        let chosen = |tv: &Tv, r: usize| tv.at.get(&rows[r].0).copied().unwrap_or(0).min(rows[r].1.len() - 1);
        let game = rows[self.tv.row].1[chosen(&self.tv, self.tv.row)].clone();

        // The chosen game fills the screen.
        let hero = self.pictures.get(&format!("hero:{}", game.id), 1920, || {
            let steam = || game.steam_id.clone().map(|id| Source::Steam { id, file: "library_hero.jpg" });
            game.hero.clone().map(Source::File).or_else(steam)
        });
        if let Some(t) = &hero {
            let top = Rect::from_min_size(all.min, vec2(all.width(), all.height() * 0.72));
            picture(ui, t, top, 0, 0.3);
            let (dark, none) = (bg_color(), Color32::TRANSPARENT);
            fade(ui.painter(), Rect::from_min_max(pos2(all.left(), top.center().y - top.height() * 0.2), top.max + vec2(0.0, 2.0)), [none, none, dark, dark]);
            fade(ui.painter(), Rect::from_min_max(all.min, pos2(all.left() + all.width() * 0.6, top.bottom() + 2.0)), [dark.gamma_multiply(0.85), none, none, dark.gamma_multiply(0.85)]);
        }
        let name = clipped(ui.painter(), &game.name, title(58.0 * big), ink_color(), all.width() * 0.6, 2);
        let facts: Vec<String> = [played_text(&game), hours_text(game.minutes), game.store.clone()].into_iter().filter(|s| !s.is_empty()).collect();
        let line = all.top() + all.height() * 0.42;
        ui.painter().galley(pos2(all.left() + edge, line - name.size().y - 14.0 * big), name, ink_color());
        ui.painter().text(pos2(all.left() + edge, line), Align2::LEFT_TOP, facts.join("   ·   "), body(23.0 * big), ink_color());

        // The rows. The chosen one is always in the same place, so eyes don't have to follow it.
        let cover = vec2(212.0, 318.0) * big;
        let (gap, step) = (24.0 * big, cover.y + 92.0 * big);
        let top = all.top() + all.height() * 0.51;
        let slide = ui.ctx().animate_value_with_time(Id::unique("tv-row"), self.tv.row as f32, 0.16);
        let clip = Rect::from_min_max(pos2(all.left(), top - 12.0 * big), pos2(all.right(), all.bottom()));
        let paint = ui.painter().with_clip_rect(clip);
        let mouse = ui.input(|i| i.pointer.hover_pos());
        let moved = mouse.is_some() && self.tv.mouse.is_some() && mouse != self.tv.mouse;
        self.tv.mouse = mouse;
        for (r, (label, list)) in rows.iter().enumerate() {
            let y = top + (r as f32 - slide) * step;
            if y > all.bottom() || y + step < clip.top() {
                continue;
            }
            let here = r == self.tv.row;
            paint.text(pos2(all.left() + edge, y), Align2::LEFT_TOP, label, title(27.0 * big), if here { ink_color() } else { dim_color() });
            let at = chosen(&self.tv, r);
            let fits = ((all.width() - edge * 2.0) / (cover.x + gap)).floor().max(1.0) as usize;
            let first = ui.ctx().animate_value_with_time(Id::unique(("tv-col", label)), at.saturating_sub(fits.saturating_sub(2)) as f32, 0.16);
            for (c, g) in list.iter().enumerate() {
                let x = all.left() + edge + (c as f32 - first) * (cover.x + gap);
                if x > all.right() || x + cover.x < all.left() {
                    continue;
                }
                let picked = here && c == at;
                let rect = Rect::from_min_size(pos2(x, y + 46.0 * big), cover);
                let rect = if picked { rect.expand(7.0 * big) } else { rect };
                let resp = ui.interact(rect.intersect(clip), ui.scope_id().with(("tv", r, c)), Sense::click());
                let mut inner = ui.new_child(UiBuilder::new().max_rect(all));
                inner.set_clip_rect(clip);
                self.paint_cover(&inner, g, rect, 8);
                if !here {
                    paint.rect_filled(rect, 8.0, bg_color().gamma_multiply(0.45));
                }
                if picked {
                    paint.rect_stroke(rect.expand(3.0 * big), 11.0, Stroke::new(4.0 * big, accent_color()), StrokeKind::Outside);
                }
                if resp.clicked() {
                    // The first click chooses, the second plays, so nobody starts a game by accident.
                    if picked {
                        acts.push(Act::Play(g.id.clone()));
                    }
                    self.tv.row = r;
                    self.tv.at.insert(label.clone(), c);
                } else if resp.hovered() && moved && here {
                    self.tv.at.insert(label.clone(), c);
                }
            }
        }
        let shade = Rect::from_min_max(pos2(all.left(), all.bottom() - 62.0 * big), all.max);
        ui.painter().rect_filled(shade, 0.0, bg_color().gamma_multiply(0.92));
        let help = if self.pad_used { "A  Play      B  Exit TV mode      LB RB  Jump      Arrows  Choose" } else { "Enter  Play      Esc  Exit TV mode      Arrows  Choose" };
        ui.painter().text(pos2(all.left() + edge, shade.center().y), Align2::LEFT_CENTER, help, bold(18.0 * big), dim_color());
        self.tv_corner(ui, out, &way_out, big);
    }

    fn tv_corner(&self, ui: &Ui, out: Rect, way_out: &Response, big: f32) {
        ui.painter().rect_filled(out, 8.0, if way_out.hovered() { raised_color() } else { card_color().gamma_multiply(0.8) });
        ui.painter().text(out.center(), Align2::CENTER_CENTER, "\u{E8BB}", icons(16.0 * big), ink_color());
        way_out.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Exit TV mode"));
        let friends = self.circle.as_ref().map_or(0, |c| c.friends.iter().filter(|p| p.online).count());
        let mut text = clock_text();
        if friends > 0 {
            text = format!("{} online      {text}", plural(friends, "friend"));
        }
        ui.painter().text(pos2(out.left() - 24.0 * big, out.center().y), Align2::RIGHT_CENTER, text, bold(24.0 * big), ink_color());
    }

    // ------------------------------------------------------------ achievements

    pub(super) fn load_wall(&mut self, ctx: &Context, id: &str) {
        let Some(app) = self.game(id).and_then(|g| g.steam_id.clone()) else { return };
        if self.wall.game == id {
            return;
        }
        self.pictures.forget("trophy:");
        self.wall = Wall { game: id.into(), list: None };
        let id = id.to_string();
        self.background(ctx, move || Msg::Wall(id, scanner::steam_root().and_then(|s| trophies::load(&s, &app))));
    }

    pub(super) fn trophies_tab(&mut self, ui: &mut Ui, g: &Game) {
        if self.off_note(ui, "trophies") {
            return;
        }
        if g.store != "Steam" {
            return note(ui, icon::STAR, accent_color(), "OneLobby can show achievements for games from Steam. Other stores don't keep them on your PC.");
        }
        let list = match &self.wall.list {
            Some(Some(l)) if self.wall.game == g.id && !l.is_empty() => l.clone(),
            None => {
                ui.add(Spinner::new().size(24.0).color(accent_color()));
                return;
            }
            Some(Some(_)) => return note(ui, icon::STAR, accent_color(), "This game has no achievements."),
            _ => return note(ui, icon::STAR, accent_color(), "Steam hasn't put this game's achievements on this PC yet. Open the game's page in Steam or play it once, then come back."),
        };
        let done = list.iter().filter(|t| t.done).count();
        let part = done as f32 / list.len() as f32;
        ui.horizontal(|ui| {
            ui.label(RichText::new(format!("{done} of {} unlocked", list.len())).font(title(20.0)));
            ui.label(RichText::new(format!("{:.0}%", (part * 100.0).floor())).color(accent_color()).font(title(20.0)));
        });
        progress_bar(ui, Some(part));
        ui.add_space(8.0);
        // Closest first, and among equals the one most people have.
        let mut close: Vec<&Trophy> = list.iter().filter(|t| !t.done && !t.secret && t.share() >= 0.4).collect();
        close.sort_by(|a, b| b.share().total_cmp(&a.share()));
        close.truncate(6);
        let mut todo: Vec<&Trophy> = list.iter().filter(|t| !t.done && !close.iter().any(|c| c.id == t.id)).collect();
        todo.sort_by(|a, b| (a.secret, b.rare.unwrap_or(0.0)).partial_cmp(&(b.secret, a.rare.unwrap_or(0.0))).unwrap_or(std::cmp::Ordering::Equal));
        let mut won: Vec<&Trophy> = list.iter().filter(|t| t.done).collect();
        won.sort_by_key(|t| std::cmp::Reverse(t.at));
        for (head, group) in [("Almost there", close), ("Still to get", todo), ("Unlocked", won)] {
            if group.is_empty() {
                continue;
            }
            ui.label(RichText::new(format!("{head} ({})", group.len())).font(title(18.0)));
            let (gap, room) = (12.0, ui.available_width() - 4.0);
            let columns = ((room + gap) / (330.0 + gap)).floor().max(1.0);
            let width = (room - gap * (columns - 1.0)) / columns;
            for line in group.chunks(columns as usize) {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    for t in line {
                        self.trophy(ui, g, t, width);
                    }
                });
            }
            ui.add_space(12.0);
        }
        ui.label(RichText::new("This comes from the files Steam keeps on your PC. If something is missing, open the game in Steam once.").color(dim_color()).font(body(12.5)));
    }

    fn trophy(&mut self, ui: &mut Ui, g: &Game, t: &Trophy, width: f32) {
        let (rect, resp) = ui.allocate_exact_size(vec2(width, 84.0), Sense::hover());
        if !ui.is_rect_visible(rect) {
            return;
        }
        ui.painter().rect_filled(rect, 8.0, card_color());
        let hidden = t.secret && !t.done;
        let spot = Rect::from_min_size(rect.min + vec2(12.0, 12.0), Vec2::splat(60.0));
        let art = self.pictures.get(&format!("trophy:{}:{}", g.id, t.id), 128, || {
            let app = g.steam_id.as_deref()?;
            trophies::picture(app, &t.icon).filter(|_| !hidden).map(Source::Web)
        });
        match art {
            Some(a) => {
                picture(ui, &a, spot, 6, 0.5);
                if !t.done {
                    ui.painter().rect_filled(spot, 6.0, card_color().gamma_multiply(0.55));
                }
            }
            None => {
                ui.painter().rect_filled(spot, 6.0, raised_color());
                ui.painter().text(spot.center(), Align2::CENTER_CENTER, if t.done { icon::DONE } else { icon::LOCK }, icons(20.0), dim_color());
            }
        }
        let (left, room) = (spot.right() + 12.0, rect.width() - 96.0);
        let (name, about) = if hidden { ("Hidden achievement", "Steam shows what it's for once you unlock it.") } else { (t.name.as_str(), t.about.as_str()) };
        let name = clipped(ui.painter(), name, bold(14.0), ink_color(), room, 1);
        ui.painter().galley(pos2(left, rect.top() + 9.0), name, ink_color());
        let about_text = clipped(ui.painter(), about, body(12.5), dim_color(), room, if t.part.is_some() { 1 } else { 2 });
        ui.painter().galley(pos2(left, rect.top() + 28.0), about_text, dim_color());
        let mut facts = Vec::new();
        if t.done {
            facts.push(if t.at > 0 { format!("Unlocked {}", ago(t.at)) } else { "Unlocked".into() });
        }
        if let Some((now, most)) = t.part {
            facts.push(format!("{} of {}", count(now), count(most)));
            let bar = Rect::from_min_size(pos2(left, rect.bottom() - 34.0), vec2(room, 6.0));
            ui.painter().rect_filled(bar, 3.0, raised_color());
            if t.share() > 0.0 {
                ui.painter().rect_filled(Rect::from_min_size(bar.min, vec2((bar.width() * t.share()).max(6.0), 6.0)), 3.0, accent_color());
            }
        }
        if let Some(r) = t.rare {
            facts.push(format!("{r:.1}% of players have it"));
        }
        let facts = clipped(ui.painter(), &facts.join("  ·  "), body(12.0), dim_color(), room, 1);
        ui.painter().galley(pos2(left, rect.bottom() - 23.0), facts, dim_color());
        if !hidden && !about.is_empty() {
            resp.on_hover_text(about);
        }
    }
}

fn count(n: f32) -> String {
    if n.fract() == 0.0 { count_text(n as u64) } else { format!("{n:.1}") }
}
