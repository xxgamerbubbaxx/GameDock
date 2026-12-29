//! Colours, fonts and the small set of controls every screen shares.

use eframe::egui::text::{LayoutJob, TextFormat, TextWrapping};
use eframe::egui::{self, *};
use std::sync::Arc;

/// Every colour that a theme can change.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Palette {
    bg: Color32,
    side: Color32,
    card: Color32,
    raised: Color32,
    line: Color32,
    accent: Color32,
    fire: Color32,
    fire_lit: Color32,
}
const EMBER: Palette = Palette {
    bg: Color32::from_rgb(26, 31, 39),
    side: Color32::from_rgb(32, 38, 48),
    card: Color32::from_rgb(38, 45, 55),
    raised: Color32::from_rgb(50, 58, 70),
    line: Color32::from_rgb(59, 68, 81),
    accent: Color32::from_rgb(244, 129, 78),
    fire: Color32::from_rgb(209, 84, 37),
    fire_lit: Color32::from_rgb(228, 102, 52),
};
thread_local! {
    // Only the window's own thread draws.
    static NOW: std::cell::Cell<Palette> = const { std::cell::Cell::new(EMBER) };
}
pub fn bg_color() -> Color32 { NOW.get().bg }

thread_local! {
    static PHOTO: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
/// The big surfaces turn see-through when a photo lies behind them. Cards and windows never do.
pub fn surface(color: Color32, strength: f32) -> Color32 {
    if PHOTO.get() { color.gamma_multiply(strength) } else { color }
}

/// Fills the window with the photo, darkened so text on it stays readable.
pub fn backdrop(ui: &Ui, photo: Option<&TextureHandle>, dark: u8) {
    PHOTO.set(photo.is_some());
    if let Some(t) = photo {
        let all = ui.ctx().content_rect();
        picture(ui, t, all, 0, 0.5);
        ui.painter().rect_filled(all, 0.0, bg_color().gamma_multiply(dark.clamp(MIN_DARK, 95) as f32 / 100.0));
    }
}
pub const MIN_DARK: u8 = 55;

/// Shrinks a photo to what a screen can show and suggests how dark it should be.
pub fn prepare_photo(from: &std::path::Path, to: &std::path::Path) -> Result<u8, String> {
    let bad = "That picture can't be read. Try a JPG or PNG.";
    let photo = image::ImageReader::open(from).ok().and_then(|r| r.with_guessed_format().ok()).and_then(|r| r.decode().ok()).ok_or(bad)?;
    let photo = if photo.width() > 2560 || photo.height() > 2560 { photo.resize(2560, 2560, image::imageops::FilterType::Triangle) } else { photo };
    let small = photo.thumbnail(32, 32).to_luma8();
    let light = small.pixels().map(|p| p.0[0] as u32).sum::<u32>() / small.pixels().len().max(1) as u32;
    let _ = to.parent().map(std::fs::create_dir_all);
    photo.to_rgb8().save_with_format(to, image::ImageFormat::Jpeg).map_err(|e| format!("Couldn't save the picture: {e}"))?;
    Ok((68 + light * 20 / 255) as u8)
}
pub fn side_color() -> Color32 { NOW.get().side }
pub fn card_color() -> Color32 { NOW.get().card }
pub fn raised_color() -> Color32 { NOW.get().raised }
pub fn line_color() -> Color32 { NOW.get().line }
/// For text and icons on dark. The fire colour is the same hue, dark enough to put white text on.
pub fn accent_color() -> Color32 { NOW.get().accent }
pub fn fire_color() -> Color32 { NOW.get().fire }
pub fn fire_lit_color() -> Color32 { NOW.get().fire_lit }
pub fn ink_color() -> Color32 { Color32::from_rgb(234, 237, 240) }
pub fn dim_color() -> Color32 { Color32::from_rgb(166, 176, 189) }

/// Two colours chosen by a theme. The rest follows from them, so text always stays readable.
#[derive(Clone, Debug)]
pub struct Theme {
    pub source: (String, String),
    palette: Palette,
}

fn brightness(c: Color32) -> f32 {
    let part = |v: u8| {
        let v = v as f32 / 255.0;
        if v <= 0.040_45 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * part(c.r()) + 0.7152 * part(c.g()) + 0.0722 * part(c.b())
}
/// How well one colour reads on another, from 1 to 21.
fn contrast(a: Color32, b: Color32) -> f32 {
    let (a, b) = (brightness(a), brightness(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}
fn mix(a: Color32, b: Color32, part: f32) -> Color32 {
    let one = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * part).round() as u8;
    Color32::from_rgb(one(a.r(), b.r()), one(a.g(), b.g()), one(a.b(), b.b()))
}

impl Theme {
    pub fn from_hex(background: &str, accent: &str) -> Option<Theme> {
        let read = |t: &str| {
            let hex = t.strip_prefix('#').filter(|h| h.len() == 6 && h.bytes().all(|b| b.is_ascii_hexdigit()))?;
            let n = u32::from_str_radix(hex, 16).ok()?;
            Some(Color32::from_rgb((n >> 16) as u8, (n >> 8) as u8, n as u8))
        };
        let (bg, wish) = (read(background)?, read(accent)?);
        if brightness(bg) > 0.03 {
            return None;
        }
        let white = Color32::WHITE;
        let raised = mix(bg, white, 0.13);
        let steps = || (0..=20).map(|i| i as f32 / 20.0);
        let light = steps().map(|p| mix(wish, white, p)).find(|c| contrast(*c, raised) >= 4.5)?;
        let fire = steps().map(|p| mix(wish, Color32::BLACK, p)).find(|c| contrast(*c, white) >= 4.2)?;
        let palette = Palette {
            bg,
            side: mix(bg, white, 0.03),
            card: mix(bg, white, 0.065),
            raised,
            line: mix(bg, white, 0.17),
            accent: light,
            fire,
            fire_lit: mix(fire, white, 0.12),
        };
        Some(Theme { source: (background.into(), accent.into()), palette })
    }

    pub fn colors(&self) -> (Color32, Color32) {
        (self.palette.bg, self.palette.accent)
    }
}

pub fn use_theme(ctx: &Context, theme: Option<&Theme>) {
    NOW.set(theme.map_or(EMBER, |t| t.palette));
    paint_controls(ctx);
}

pub const GOOD: Color32 = Color32::from_rgb(100, 205, 145);
pub const BAD: Color32 = Color32::from_rgb(245, 120, 105);

/// Icons from the font Windows uses for its own.
pub mod icon {
    pub const PLAY: &str = "\u{E768}";
    pub const LIBRARY: &str = "\u{E8F1}";
    pub const MODS: &str = "\u{EA86}";
    pub const SEARCH: &str = "\u{E721}";
    pub const FOLDER: &str = "\u{E8B7}";
    pub const REFRESH: &str = "\u{E72C}";
    pub const ADD: &str = "\u{E710}";
    pub const STAR: &str = "\u{E734}";
    pub const STAR_ON: &str = "\u{E735}";
    pub const BACK: &str = "\u{E72B}";
    pub const SHIELD: &str = "\u{EA18}";
    pub const HIDE: &str = "\u{ED1A}";
    pub const SHOW: &str = "\u{E7B3}";
    pub const DELETE: &str = "\u{E74D}";
    pub const WARNING: &str = "\u{E7BA}";
    pub const OPEN: &str = "\u{E8A7}";
    pub const GAME: &str = "\u{E7FC}";
    pub const DONE: &str = "\u{E73E}";
    pub const DOWNLOAD: &str = "\u{E896}";
    pub const GRID: &str = "\u{E80A}";
    pub const CHART: &str = "\u{E9D9}";
    pub const SETTINGS: &str = "\u{E713}";
    pub const CLOCK: &str = "\u{E823}";
    pub const APP: &str = "\u{ECAA}";
    pub const NEWS: &str = "\u{E8A5}";
    pub const SPEED: &str = "\u{EC4A}";
    pub const LOOKS: &str = "\u{E790}";
    pub const EDIT: &str = "\u{E70F}";
    pub const PICTURE: &str = "\u{E8B9}";
    pub const PLUGIN: &str = "\u{ECAA}";
    pub const TIP: &str = "\u{EA80}";
    pub const SAVE: &str = "\u{E74E}";
    pub const UNDO: &str = "\u{E7A7}";
    pub const GIFT: &str = "\u{E719}";
    pub const FRIENDS: &str = "\u{E716}";
    pub const PERSON: &str = "\u{E77B}";
    pub const COPY: &str = "\u{E8C8}";
    pub const DICE: &str = "\u{E8B1}";
    pub const SHOP: &str = "\u{E7BF}";
    pub const CAMERA: &str = "\u{E722}";
    pub const DRIVE: &str = "\u{EDA2}";
    pub const NEXT: &str = "\u{E72A}";
    pub const BLOCK: &str = "\u{E733}";
    pub const CHAT: &str = "\u{E8BD}";
    pub const TV: &str = "\u{E7F4}";
    pub const LOCK: &str = "\u{E72E}";
}

pub fn body(size: f32) -> FontId { FontId::new(size, FontFamily::Proportional) }
pub fn bold(size: f32) -> FontId { FontId::new(size, FontFamily::Name("bold".into())) }
pub fn title(size: f32) -> FontId { FontId::new(size, FontFamily::Name("title".into())) }
pub fn icons(size: f32) -> FontId { FontId::new(size, FontFamily::Name("icons".into())) }

pub fn setup(ctx: &Context) {
    let mut fonts = FontDefinitions::default();
    let fallback = fonts.families[&FontFamily::Proportional].clone();
    let dir = crate::core::env_path("SystemRoot").join("Fonts");
    let mut family = |name: FontFamily, files: &[&str]| {
        let mut list = Vec::new();
        for f in files {
            if let Ok(bytes) = std::fs::read(dir.join(f)) {
                fonts.font_data.insert(f.to_string(), Arc::new(FontData::from_owned(bytes)));
                list.push(f.to_string());
                break;
            }
        }
        list.extend(fallback.clone());
        fonts.families.insert(name, list);
    };
    family(FontFamily::Proportional, &["segoeui.ttf"]);
    family(FontFamily::Name("bold".into()), &["seguisb.ttf", "segoeuib.ttf", "segoeui.ttf"]);
    family(FontFamily::Name("title".into()), &["bahnschrift.ttf", "seguisb.ttf"]);
    family(FontFamily::Name("icons".into()), &["SegoeIcons.ttf", "segmdl2.ttf"]);
    ctx.set_fonts(fonts);

    ctx.set_theme(egui::Theme::Dark);
    paint_controls(ctx);
}

fn paint_controls(ctx: &Context) {
    ctx.all_styles_mut(|s| {
        s.text_styles.insert(TextStyle::Body, body(14.0));
        s.text_styles.insert(TextStyle::Button, body(14.0));
        s.text_styles.insert(TextStyle::Small, body(12.0));
        s.spacing.item_spacing = vec2(8.0, 8.0);
        s.spacing.scroll.floating = true;
        s.interaction.selectable_labels = false;
        let v = &mut s.visuals;
        v.panel_fill = bg_color();
        v.window_fill = side_color();
        v.window_stroke = Stroke::new(1.0, line_color());
        v.extreme_bg_color = card_color();
        v.override_text_color = Some(ink_color());
        v.selection.bg_fill = accent_color().gamma_multiply(0.35);
        v.selection.stroke = Stroke::new(1.0, accent_color());
        for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
            w.corner_radius = CornerRadius::same(6);
            w.expansion = 0.0;
        }
        v.widgets.inactive.bg_stroke = Stroke::new(1.0, line_color());
        v.widgets.hovered.bg_stroke = Stroke::new(1.0, dim_color());
    });
}

pub fn window_icon() -> IconData {
    app_picture(64)
}

/// The app's picture as a PNG file.
pub fn app_png(n: usize) -> Vec<u8> {
    let (i, mut png) = (app_picture(n), Vec::new());
    if let Some(p) = image::RgbaImage::from_raw(i.width, i.height, i.rgba) {
        let _ = p.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png);
    }
    png
}

/// A white play triangle on an orange tile, `n` pixels wide.
pub fn app_picture(n: usize) -> IconData {
    let mut rgba = Vec::with_capacity(n * n * 4);
    // Every pixel is looked at in 16 places, so edges come out smooth at any size.
    const FINE: usize = 4;
    for y in 0..n {
        for x in 0..n {
            let (mut tile, mut play) = (0u32, 0u32);
            for i in 0..FINE * FINE {
                let at = |p: usize, s: usize| (p as f32 + (s as f32 + 0.5) / FINE as f32) * 64.0 / n as f32;
                let (fx, fy) = (at(x, i % FINE), at(y, i / FINE));
                let corner = |a: f32| (14.0 - a).max(a - 50.0).max(0.0);
                tile += u32::from(corner(fx).hypot(corner(fy)) <= 14.0);
                play += u32::from(fx >= 23.0 && (fy - 32.0).abs() <= (47.5 - fx) * 0.62);
            }
            let whole = (FINE * FINE) as u32;
            let part = |from: u32, to: u32| ((from * (whole - play) + to * play) / whole) as u8;
            // The developer's copy is blue, so the two are easy to tell apart.
            let tint = if cfg!(feature = "dev") { [38, 110, 200] } else { [209, 84, 37] };
            rgba.extend([part(tint[0], 255), part(tint[1], 255), part(tint[2], 255), (tile * 255 / whole) as u8]);
        }
    }
    IconData { rgba, width: n as u32, height: n as u32 }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Primary,
    Plain,
    Danger,
}

pub fn button(ui: &mut Ui, glyph: &str, label: &str, kind: Kind) -> Response {
    let (fill, hover, ink) = match kind {
        Kind::Primary => (fire_color(), fire_lit_color(), Color32::WHITE),
        Kind::Plain => (raised_color(), Color32::from_rgb(66, 76, 91), ink_color()),
        Kind::Danger => (raised_color(), Color32::from_rgb(92, 44, 42), BAD),
    };
    let on = ui.is_enabled();
    let ink = if on { ink } else { ink.gamma_multiply(0.45) };
    let icon = (!glyph.is_empty()).then(|| ui.painter().layout_no_wrap(glyph.into(), icons(15.0), ink));
    let text = (!label.is_empty()).then(|| ui.painter().layout_no_wrap(label.into(), bold(14.0), ink));
    let gap = if icon.is_some() && text.is_some() { 8.0 } else { 0.0 };
    let inner = icon.as_ref().map_or(0.0, |g| g.size().x) + gap + text.as_ref().map_or(0.0, |g| g.size().x);
    let pad = if text.is_some() { 14.0 } else { 9.5 };
    let (rect, resp) = ui.allocate_exact_size(vec2(inner + pad * 2.0, 34.0), Sense::click());
    let fill = if !on { fill.gamma_multiply(0.45) } else if resp.hovered() { hover } else { fill };
    ui.painter().rect_filled(rect, 6.0, fill);
    focus_ring(ui, &resp, rect);
    let mut x = rect.left() + pad;
    for g in [icon, text].into_iter().flatten() {
        let w = g.size().x;
        ui.painter().galley(pos2(x, rect.center().y - g.size().y / 2.0), g, ink);
        x += w + gap;
    }
    let name = label.to_string();
    resp.widget_info(move || WidgetInfo::labeled(Role::Button, on, &name));
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

/// The large button on the banner.
pub fn launch_button(ui: &mut Ui) -> Response {
    let text = ui.painter().layout_no_wrap("LAUNCH".into(), title(18.0), Color32::WHITE);
    let (rect, resp) = ui.allocate_exact_size(vec2(text.size().x + 62.0, 42.0), Sense::click());
    let glow = Shadow { offset: [0, 0], blur: 18, spread: 1, color: fire_color().gamma_multiply(0.55) };
    ui.painter().add(glow.as_shape(rect, 6.0));
    ui.painter().rect_filled(rect, 6.0, if resp.hovered() { fire_lit_color() } else { fire_color() });
    ui.painter().text(pos2(rect.left() + 18.0, rect.center().y), Align2::LEFT_CENTER, icon::PLAY, icons(15.0), Color32::WHITE);
    ui.painter().galley(pos2(rect.left() + 43.0, rect.center().y - text.size().y / 2.0), text, Color32::WHITE);
    focus_ring(ui, &resp, rect);
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Play"));
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

/// Falling snow. Every flake's place follows from the time alone, so nothing has to be kept.
pub fn snow(ui: &Ui, area: Rect, time: f64) {
    let part = |n: f32| (n * 12.9898).sin().mul_add(43758.547, 0.0).rem_euclid(1.0);
    let painter = ui.painter().with_clip_rect(area);
    for i in 0..46 {
        let (a, b, c) = (part(i as f32 + 1.0), part(i as f32 + 57.3), part(i as f32 + 131.7));
        let fall = (b as f64 * area.height() as f64 + time * (14.0 + 22.0 * c as f64)) % (area.height() as f64 + 10.0);
        let sway = ((time * (0.4 + a as f64) + c as f64 * 6.0).sin() * 10.0) as f32;
        let spot = pos2(area.left() + a * area.width() + sway, area.top() + fall as f32 - 5.0);
        painter.circle_filled(spot, 1.1 + 1.6 * c, Color32::from_white_alpha(50 + (c * 60.0) as u8));
    }
}

/// A string of lights along a line. A few of them dim and light up again.
pub fn lights(painter: &Painter, from: Pos2, width: f32, time: f64) {
    let colors = [Color32::from_rgb(235, 80, 80), Color32::from_rgb(250, 200, 80), Color32::from_rgb(90, 200, 120), Color32::from_rgb(90, 160, 245)];
    let gap = 34.0;
    let count = (width / gap) as usize;
    let hang = |i: f32| pos2(from.x + i * gap, from.y + ((i * 1.05).sin().abs()) * 4.0);
    for i in 0..count {
        painter.line_segment([hang(i as f32), hang(i as f32 + 1.0)], Stroke::new(1.0, line_color()));
        let glow = 0.65 + 0.35 * (time * 1.6 + i as f64 * 1.9).sin() as f32;
        let bulb = hang(i as f32 + 0.5) + vec2(0.0, 3.0);
        painter.circle_filled(bulb, 5.5, colors[i % 4].gamma_multiply(0.22 * glow));
        painter.circle_filled(bulb, 2.6, colors[i % 4].gamma_multiply(glow));
    }
}

/// An on/off switch. Returns true when it was clicked.
pub fn switch(ui: &mut Ui, on: bool, name: &str) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(44.0, 24.0), Sense::click());
    let fill = if on { fire_color() } else { raised_color() };
    ui.painter().rect(rect, 12.0, fill, Stroke::new(1.0, if on { fire_lit_color() } else { dim_color() }), StrokeKind::Inside);
    let x = if on { rect.right() - 12.0 } else { rect.left() + 12.0 };
    ui.painter().circle_filled(pos2(x, rect.center().y), 7.0, if on { Color32::WHITE } else { dim_color() });
    focus_ring(ui, &resp, rect);
    let name = name.to_string();
    resp.widget_info(move || WidgetInfo::selected(Role::CheckBox, true, on, &name));
    resp.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

/// A filled bar with its label above it.
pub fn meter(ui: &mut Ui, label: &str, value: &str, percent: f32, warn: bool) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::hover());
    ui.painter().text(rect.left_top(), Align2::LEFT_TOP, label, bold(14.0), ink_color());
    ui.painter().text(rect.right_top(), Align2::RIGHT_TOP, value, body(13.0), dim_color());
    let bar = Rect::from_min_max(pos2(rect.left(), rect.bottom() - 10.0), pos2(rect.right(), rect.bottom() - 2.0));
    ui.painter().rect_filled(bar, 4.0, raised_color());
    let full = Rect::from_min_size(bar.min, vec2((bar.width() * (percent / 100.0).clamp(0.0, 1.0)).max(if percent > 0.0 { 8.0 } else { 0.0 }), bar.height()));
    ui.painter().rect_filled(full, 4.0, if warn && percent >= 90.0 { BAD } else { accent_color() });
}

/// How far something has got, 0 to 1. A piece that slides along when nobody knows.
pub fn progress_bar(ui: &mut Ui, part: Option<f32>) {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 10.0), Sense::hover());
    resp.widget_info(move || WidgetInfo::labeled(Role::ProgressIndicator, true, part.map_or("Downloading".into(), |p| format!("{:.0} percent", p * 100.0))));
    ui.painter().rect_filled(rect, 5.0, raised_color());
    let (from, to) = match part {
        Some(p) => (0.0, p.clamp(0.0, 1.0)),
        None => {
            let at = (ui.input(|i| i.time) * 0.7).fract() as f32 * 1.3 - 0.3;
            (at.max(0.0), (at + 0.3).min(1.0))
        }
    };
    let left = rect.left() + rect.width() * from;
    let right = (rect.left() + rect.width() * to).max(if to > 0.0 { (left + 10.0).min(rect.right()) } else { left });
    if right > left {
        ui.painter().rect_filled(Rect::from_min_max(pos2(left, rect.top()), pos2(right, rect.bottom())), 5.0, accent_color());
    }
}

/// Scrolls to what just got the focus. Moving with arrows or a controller can lead out of sight.
fn follow_focus(ui: &Ui, resp: &Response, rect: Rect) {
    if !ui.memory(|m| m.has_focus(resp.id)) {
        return;
    }
    // egui's own "gained focus" stays silent for arrow keys, so remember who had it last.
    let last = Id::unique("last-focus");
    let new = ui.data_mut(|d| {
        let new = d.get_temp::<Id>(last) != Some(resp.id);
        d.insert_temp(last, resp.id);
        new
    });
    if new && !ui.clip_rect().contains_rect(rect) {
        ui.scroll_to_rect(rect.expand(30.0), None);
    }
}

/// Whether to draw something at all.
pub fn in_sight(ui: &Ui, resp: &Response, rect: Rect) -> bool {
    follow_focus(ui, resp, rect);
    ui.is_rect_visible(rect)
}

pub fn focus_ring(ui: &Ui, resp: &Response, rect: Rect) {
    follow_focus(ui, resp, rect);
    if resp.has_focus() {
        ui.painter().rect_stroke(rect.expand(2.0), 8.0, Stroke::new(2.0, ink_color()), StrokeKind::Outside);
    }
}

/// A row of options where one is chosen. Returns the newly clicked one.
pub fn choice<T: Copy + PartialEq>(ui: &mut Ui, now: T, options: &[(T, &str)]) -> Option<T> {
    let mut picked = None;
    ui.spacing_mut().item_spacing.x = 4.0;
    for (value, label) in options {
        let on = *value == now;
        let text = ui.painter().layout_no_wrap(label.to_string(), bold(13.0), if on { ink_color() } else { dim_color() });
        let (rect, resp) = ui.allocate_exact_size(text.size() + vec2(22.0, 0.0) + vec2(0.0, 34.0 - text.size().y), Sense::click());
        if on || resp.hovered() {
            ui.painter().rect_filled(rect, 6.0, if on { raised_color() } else { card_color() });
        }
        focus_ring(ui, &resp, rect);
        ui.painter().galley(rect.center() - text.size() / 2.0, text, ink_color());
        if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() && !on {
            picked = Some(*value);
        }
    }
    picked
}

pub fn search_box(ui: &mut Ui, id: &str, text: &mut String, hint: &str, width: f32) -> Response {
    field(ui, icon::SEARCH, id, text, hint, width, 100)
}

pub fn field(ui: &mut Ui, glyph: &str, id: &str, text: &mut String, hint: &str, width: f32, limit: usize) -> Response {
    let (rect, _) = ui.allocate_exact_size(vec2(width, 34.0), Sense::hover());
    ui.painter().rect_filled(rect, 6.0, card_color());
    let edit = TextEdit::singleline(text)
        .id(Id::unique(id))
        .hint_text(RichText::new(hint).color(dim_color()))
        .frame(Frame::NONE)
        .align(Align2::LEFT_CENTER)
        .char_limit(limit);
    let inner = Rect::from_min_max(rect.min + vec2(34.0, 0.0), rect.max - vec2(10.0, 0.0));
    let resp = ui.put(inner, edit);
    ui.painter().text(pos2(rect.left() + 12.0, rect.center().y), Align2::LEFT_CENTER, glyph, icons(14.0), dim_color());
    let line = if resp.has_focus() { accent_color() } else { line_color() };
    ui.painter().rect_stroke(rect, 6.0, Stroke::new(1.0, line), StrokeKind::Inside);
    resp
}

/// Text that is cut off with an ellipsis after `rows` lines.
pub fn clipped(painter: &Painter, text: &str, font: FontId, color: Color32, width: f32, rows: usize) -> Arc<Galley> {
    let mut job = LayoutJob::single_section(text.to_string(), TextFormat { font_id: font, color, ..Default::default() });
    job.wrap = TextWrapping { max_width: width.max(10.0), max_rows: rows, break_anywhere: false, ..Default::default() };
    painter.layout_job(job)
}

/// Fills `rect` with the picture, cropping whatever doesn't fit.
pub fn picture(ui: &Ui, texture: &TextureHandle, rect: Rect, radius: impl Into<CornerRadius>, focus_y: f32) {
    let size = texture.resolution_vec2();
    let scale = (rect.width() / size.x).max(rect.height() / size.y);
    let part = vec2(rect.width() / (size.x * scale), rect.height() / (size.y * scale));
    let corner = pos2((1.0 - part.x) / 2.0, (1.0 - part.y) * focus_y);
    Image::from_texture((texture.id(), size)).uv(Rect::from_min_size(corner, part)).corner_radius(radius).paint_at(ui, rect);
}

pub fn fade(painter: &Painter, rect: Rect, corners: [Color32; 4]) {
    let mut mesh = Mesh::default();
    for (p, c) in [rect.left_top(), rect.right_top(), rect.right_bottom(), rect.left_bottom()].into_iter().zip(corners) {
        mesh.colored_vertex(p, c);
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(mesh);
}

pub fn note(ui: &mut Ui, glyph: &str, color: Color32, text: &str) {
    Frame::new().fill(card_color()).corner_radius(6.0).inner_margin(Margin::symmetric(14, 10)).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new(glyph).font(icons(16.0)).color(color));
            ui.add(Label::new(text).wrap());
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn photos_are_shrunk_and_judged() {
        let dir = std::env::temp_dir().join(format!("gamedock-photo-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (from, to) = (dir.join("in.png"), dir.join(r"sub\out.jpg"));
        let mut dark = vec![];
        for shade in [10u8, 250] {
            image::RgbImage::from_pixel(3000, 1500, image::Rgb([shade; 3])).save(&from).unwrap();
            dark.push(prepare_photo(&from, &to).unwrap());
            assert_eq!(image::open(&to).unwrap().width(), 2560);
        }
        assert!(dark[0] < 72 && dark[1] > 84, "bright photos need more: {dark:?}");
        std::fs::write(&from, "not a picture").unwrap();
        assert!(prepare_photo(&from, &to).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn themes_stay_readable() {
        for (bg, accent) in [("#000000", "#000000"), ("#101C2B", "#0000FF"), ("#13211B", "#FFFFFF"), ("#24171D", "#FFFF00"), ("#1A1F27", "#F4814E")] {
            let p = Theme::from_hex(bg, accent).unwrap().palette;
            assert!(contrast(p.accent, p.raised) >= 4.5 && contrast(p.fire, Color32::WHITE) >= 4.2, "{bg} {accent}");
            assert!(contrast(Color32::from_rgb(166, 176, 189), p.card) >= 4.5, "{bg}");
        }
        for bad in ["#FFFFFF", "#888888", "red", "#12345", "", "#12345é"] {
            assert!(Theme::from_hex(bad, "#F4814E").is_none(), "{bad}");
        }
    }
}
