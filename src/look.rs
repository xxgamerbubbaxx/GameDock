//! Colours, fonts and the small set of controls every screen shares.

use eframe::egui::text::{LayoutJob, TextFormat, TextWrapping};
use eframe::egui::{self, *};
use std::sync::Arc;

pub const BG: Color32 = Color32::from_rgb(26, 31, 39);
pub const SIDE: Color32 = Color32::from_rgb(32, 38, 48);
pub const CARD: Color32 = Color32::from_rgb(38, 45, 55);
pub const RAISED: Color32 = Color32::from_rgb(50, 58, 70);
pub const LINE: Color32 = Color32::from_rgb(59, 68, 81);
pub const INK: Color32 = Color32::from_rgb(234, 237, 240);
pub const DIM: Color32 = Color32::from_rgb(166, 176, 189);
/// For text and icons on dark. FIRE is the same orange, dark enough to put white text on.
pub const ACCENT: Color32 = Color32::from_rgb(244, 129, 78);
pub const FIRE: Color32 = Color32::from_rgb(209, 84, 37);
pub const FIRE_LIT: Color32 = Color32::from_rgb(228, 102, 52);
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
    pub const FRIENDS: &str = "\u{E716}";
    pub const PERSON: &str = "\u{E77B}";
    pub const COPY: &str = "\u{E8C8}";
    pub const DICE: &str = "\u{E8B1}";
    pub const BLOCK: &str = "\u{E733}";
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
    ctx.all_styles_mut(|s| {
        s.text_styles.insert(TextStyle::Body, body(14.0));
        s.text_styles.insert(TextStyle::Button, body(14.0));
        s.text_styles.insert(TextStyle::Small, body(12.0));
        s.spacing.item_spacing = vec2(8.0, 8.0);
        s.spacing.scroll.floating = true;
        s.interaction.selectable_labels = false;
        let v = &mut s.visuals;
        v.panel_fill = BG;
        v.window_fill = SIDE;
        v.window_stroke = Stroke::new(1.0, LINE);
        v.extreme_bg_color = CARD;
        v.override_text_color = Some(INK);
        v.selection.bg_fill = ACCENT.gamma_multiply(0.35);
        v.selection.stroke = Stroke::new(1.0, ACCENT);
        for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
            w.corner_radius = CornerRadius::same(6);
            w.expansion = 0.0;
        }
        v.widgets.inactive.bg_stroke = Stroke::new(1.0, LINE);
        v.widgets.hovered.bg_stroke = Stroke::new(1.0, DIM);
    });
}

/// A play triangle on an orange tile.
pub fn window_icon() -> IconData {
    let n = 64usize;
    let mut rgba = Vec::with_capacity(n * n * 4);
    for y in 0..n {
        for x in 0..n {
            let (fx, fy) = (x as f32, y as f32);
            let corner = |a: f32| (14.0 - a).max(a - 49.0).max(0.0);
            let tile = corner(fx).hypot(corner(fy)) <= 14.0;
            let play = fx >= 23.0 && (fy - 31.5).abs() <= (47.0 - fx) * 0.62;
            rgba.extend(match (tile, play) {
                (false, _) => [0, 0, 0, 0],
                (true, true) => [255, 255, 255, 255],
                (true, false) => [209, 84, 37, 255],
            });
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
        Kind::Primary => (FIRE, FIRE_LIT, Color32::WHITE),
        Kind::Plain => (RAISED, Color32::from_rgb(66, 76, 91), INK),
        Kind::Danger => (RAISED, Color32::from_rgb(92, 44, 42), BAD),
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
    let glow = Shadow { offset: [0, 0], blur: 18, spread: 1, color: FIRE.gamma_multiply(0.55) };
    ui.painter().add(glow.as_shape(rect, 6.0));
    ui.painter().rect_filled(rect, 6.0, if resp.hovered() { FIRE_LIT } else { FIRE });
    ui.painter().text(pos2(rect.left() + 18.0, rect.center().y), Align2::LEFT_CENTER, icon::PLAY, icons(15.0), Color32::WHITE);
    ui.painter().galley(pos2(rect.left() + 43.0, rect.center().y - text.size().y / 2.0), text, Color32::WHITE);
    focus_ring(ui, &resp, rect);
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Play"));
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

/// A filled bar with its label above it.
pub fn meter(ui: &mut Ui, label: &str, value: &str, percent: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::hover());
    ui.painter().text(rect.left_top(), Align2::LEFT_TOP, label, bold(14.0), INK);
    ui.painter().text(rect.right_top(), Align2::RIGHT_TOP, value, body(13.0), DIM);
    let bar = Rect::from_min_max(pos2(rect.left(), rect.bottom() - 10.0), pos2(rect.right(), rect.bottom() - 2.0));
    ui.painter().rect_filled(bar, 4.0, RAISED);
    let full = Rect::from_min_size(bar.min, vec2(bar.width() * (percent / 100.0).clamp(0.0, 1.0), bar.height()));
    ui.painter().rect_filled(full, 4.0, if percent >= 90.0 { BAD } else { ACCENT });
}

pub fn focus_ring(ui: &Ui, resp: &Response, rect: Rect) {
    if resp.has_focus() {
        ui.painter().rect_stroke(rect.expand(2.0), 8.0, Stroke::new(2.0, INK), StrokeKind::Outside);
    }
}

/// A row of options where one is chosen. Returns the newly clicked one.
pub fn choice<T: Copy + PartialEq>(ui: &mut Ui, now: T, options: &[(T, &str)]) -> Option<T> {
    let mut picked = None;
    ui.spacing_mut().item_spacing.x = 4.0;
    for (value, label) in options {
        let on = *value == now;
        let text = ui.painter().layout_no_wrap(label.to_string(), bold(13.0), if on { INK } else { DIM });
        let (rect, resp) = ui.allocate_exact_size(text.size() + vec2(22.0, 0.0) + vec2(0.0, 34.0 - text.size().y), Sense::click());
        if on || resp.hovered() {
            ui.painter().rect_filled(rect, 6.0, if on { RAISED } else { CARD });
        }
        focus_ring(ui, &resp, rect);
        ui.painter().galley(rect.center() - text.size() / 2.0, text, INK);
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
    ui.painter().rect_filled(rect, 6.0, CARD);
    let edit = TextEdit::singleline(text)
        .id(Id::unique(id))
        .hint_text(RichText::new(hint).color(DIM))
        .frame(Frame::NONE)
        .align(Align2::LEFT_CENTER)
        .char_limit(limit);
    let inner = Rect::from_min_max(rect.min + vec2(34.0, 0.0), rect.max - vec2(10.0, 0.0));
    let resp = ui.put(inner, edit);
    ui.painter().text(pos2(rect.left() + 12.0, rect.center().y), Align2::LEFT_CENTER, glyph, icons(14.0), DIM);
    let line = if resp.has_focus() { ACCENT } else { LINE };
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
    Frame::new().fill(CARD).corner_radius(6.0).inner_margin(Margin::symmetric(14, 10)).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new(glyph).font(icons(16.0)).color(color));
            ui.add(Label::new(text).wrap());
        });
    });
}
