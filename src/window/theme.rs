//! The app window's look: CopyThat's palette, type scale and capsule controls, with LAN Share's indigo as the accent.
//! Everything is placed by rectangle and drawn with the painter, so the window looks the same on every system.

use super::icons::{self, Icon};
use eframe::egui::{
    self, pos2, text::{LayoutJob, TextWrapping}, vec2, Align, Color32, CornerRadius, CursorIcon, FontData, FontDefinitions, FontFamily, FontId, Galley,
    Id, Painter, Pos2, Rect, Response, Sense, Shadow, Stroke, StrokeKind, TextFormat, Ui, WidgetInfo, Role,
};
use std::sync::{atomic::{AtomicBool, Ordering}, Arc};

const fn hex(rgb: u32) -> Color32 {
    Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

pub struct Palette {
    pub surface: Color32, // window, fields
    pub card: Color32,    // sidebar, panels
    pub hover: Color32,
    pub ink: Color32, // primary buttons, picked segment
    pub ink_hover: Color32,
    pub on_ink: Color32,
    pub accent: Color32,      // shapes
    pub accent_text: Color32, // small text and icons, 4.5:1 on every surface
    pub on_accent: Color32,
    pub soft: Color32, // accent tint behind icons
    pub border: Color32,
    pub strong: Color32, // button outlines
    pub active: Color32, // field outlines, switches that are off
    pub text: Color32,
    pub muted: Color32,
    pub ok: Color32,
    pub ok_soft: Color32,
    pub warn: Color32,
    pub warn_bg: Color32,
    pub err: Color32,
    pub dark: bool,
}

const LIGHT: Palette = Palette {
    surface: hex(0xFFFFFF), card: hex(0xF5F5F7), hover: hex(0xF0F0F3), ink: hex(0x1D1D1F), ink_hover: hex(0x424245), on_ink: hex(0xFFFFFF),
    accent: hex(0x4F46E5), accent_text: hex(0x4F46E5), on_accent: hex(0xFFFFFF), soft: hex(0xEEEDFD), border: hex(0xE8E8ED), strong: hex(0xD2D2D7), active: hex(0xB0B0B8),
    text: hex(0x1D1D1F), muted: hex(0x6E6E73), ok: hex(0x0B8A4A), ok_soft: hex(0xE3F4EB), warn: hex(0xA35200), warn_bg: hex(0xFFF4E0), err: hex(0xB91C1C), dark: false,
};
const DARK: Palette = Palette {
    surface: hex(0x1C1C1E), card: hex(0x161617), hover: hex(0x2C2C2E), ink: hex(0xF5F5F7), ink_hover: hex(0xD2D2D7), on_ink: hex(0x000000),
    accent: hex(0x8B8CF8), accent_text: hex(0xA5A6FA), on_accent: hex(0x000000), soft: hex(0x2A2A48), border: hex(0x2A2A2D), strong: hex(0x3A3A3D), active: hex(0x56565B),
    text: hex(0xF5F5F7), muted: hex(0xA1A1A6), ok: hex(0x34C77B), ok_soft: hex(0x20372D), warn: hex(0xFFB340), warn_bg: hex(0x3C2E1B), err: hex(0xFF6961), dark: true,
};
pub const LOGO: Color32 = hex(0x4F46E5);

static IS_DARK: AtomicBool = AtomicBool::new(false);
static CALM: AtomicBool = AtomicBool::new(false); // the system asks for reduced motion

pub fn c() -> &'static Palette {
    if IS_DARK.load(Ordering::Relaxed) { &DARK } else { &LIGHT }
}

pub fn set_calm(on: bool) {
    CALM.store(on, Ordering::Relaxed);
}

/// Inter on macOS and Linux, Segoe UI on Windows, as in CopyThat. Other scripts and emoji come from the system's fonts.
pub fn install_fonts(ctx: &egui::Context) {
    let windows = std::env::var_os("WINDIR").map(|d| std::path::PathBuf::from(d).join("Fonts"));
    let system = |name: &str| windows.as_ref().and_then(|d| std::fs::read(d.join(name)).ok());
    let (regular, semibold) = match (system("segoeui.ttf"), system("seguisb.ttf")) {
        (Some(r), Some(b)) => (FontData::from_owned(r), FontData::from_owned(b)),
        _ => (
            FontData::from_static(include_bytes!("../../assets/fonts/Inter-Regular.ttf")),
            FontData::from_static(include_bytes!("../../assets/fonts/Inter-SemiBold.ttf")),
        ),
    };
    let mut defs = FontDefinitions::default();
    defs.font_data.insert("regular".into(), Arc::new(regular));
    defs.font_data.insert("semibold".into(), Arc::new(semibold));
    let list = defs.families.entry(FontFamily::Proportional).or_default();
    list.insert(0, "regular".into());
    let mut bold = list.clone();
    bold.insert(0, "semibold".into());
    defs.families.insert(FontFamily::Name("semibold".into()), bold);
    ctx.set_fonts(defs);
}

pub fn apply(ctx: &egui::Context, dark: bool) {
    IS_DARK.store(dark, Ordering::Relaxed);
    let c = c();
    let theme = if dark { egui::Theme::Dark } else { egui::Theme::Light };
    ctx.set_theme(theme);
    let mut v = theme.default_visuals();
    v.override_text_color = Some(c.text);
    v.weak_text_color = Some(c.muted);
    v.panel_fill = c.surface;
    v.window_fill = c.surface;
    v.extreme_bg_color = c.surface;
    v.hyperlink_color = c.accent_text;
    v.selection.bg_fill = c.accent.gamma_multiply(if dark { 0.45 } else { 0.22 });
    v.selection.stroke = Stroke::new(1.0, c.accent);
    v.text_cursor.stroke = Stroke::new(1.5, c.accent);
    v.popup_shadow = shadow();
    v.window_stroke = Stroke::new(1.0, c.strong);
    v.menu_corner_radius = CornerRadius::same(10);
    ctx.set_visuals_of(theme, v);
    ctx.global_style_mut(|s| {
        s.interaction.selectable_labels = false;
        s.spacing.scroll = egui::style::ScrollStyle {
            bar_width: 7.0, floating_width: 3.0, handle_min_length: 24.0, bar_inner_margin: 3.0,
            active_background_opacity: 0.0, interact_background_opacity: 0.0, active_handle_opacity: 0.45, interact_handle_opacity: 0.75,
            ..egui::style::ScrollStyle::floating()
        };
        s.text_styles.insert(egui::TextStyle::Body, FontId::proportional(14.0));
        s.text_styles.insert(egui::TextStyle::Small, FontId::proportional(12.5)); // tooltips
    });
}

pub fn shadow() -> Shadow {
    Shadow { offset: [0, 10], blur: 32, spread: 0, color: Color32::from_black_alpha(if c().dark { 110 } else { 36 }) }
}

// ---- text ----

/// The type scale. Pick by role, not by eye.
pub const TITLE: f32 = 22.0;
pub const HEADLINE: f32 = 15.0;
pub const BODY: f32 = 14.0;
pub const LABEL: f32 = 13.5; // chips, file names, links
pub const SMALL: f32 = 12.5; // everything muted

#[derive(Clone, Copy, PartialEq)]
pub enum Weight {
    Regular,
    Semibold,
}
pub use Weight::{Regular as R, Semibold as S};

pub fn font(size: f32, w: Weight) -> FontId {
    FontId::new(size, if w == S { FontFamily::Name("semibold".into()) } else { FontFamily::Proportional })
}

/// Text in at most `rows` lines of `width`, cut with "…".
pub fn layout(p: &Painter, s: &str, size: f32, w: Weight, color: Color32, width: f32, rows: usize) -> Arc<Galley> {
    let format = TextFormat { extra_letter_spacing: if size >= BODY { -0.012 * size } else { 0.0 }, ..TextFormat::simple(font(size, w), color) };
    let mut job = LayoutJob::single_section(s.to_string(), format);
    job.wrap = TextWrapping { max_width: width.max(0.0), max_rows: rows, break_anywhere: rows == 1, overflow_character: Some('…') };
    p.layout_job(job)
}

/// One line with its baseline at `y`. Returns where it is.
pub fn text(p: &Painter, x: f32, y: f32, s: &str, size: f32, w: Weight, color: Color32, width: f32) -> Rect {
    line(p, pos2(x, y), 0.0, s, size, w, color, width)
}
pub fn text_right(p: &Painter, x: f32, y: f32, s: &str, size: f32, w: Weight, color: Color32) -> Rect {
    line(p, pos2(x, y), 1.0, s, size, w, color, f32::INFINITY)
}
pub fn text_center(p: &Painter, x: f32, y: f32, s: &str, size: f32, w: Weight, color: Color32, width: f32) -> Rect {
    line(p, pos2(x, y), 0.5, s, size, w, color, width)
}
fn line(p: &Painter, at: Pos2, align: f32, s: &str, size: f32, w: Weight, color: Color32, width: f32) -> Rect {
    let g = layout(p, &s.replace(['\n', '\r', '\t'], " "), size, w, color, width, 1);
    let baseline = g.rows.first().and_then(|r| r.row.glyphs.first().map(|c| r.pos.y + c.pos.y)).unwrap_or(size);
    let pos = pos2(at.x - g.size().x * align, at.y - baseline);
    let rect = Rect::from_min_size(pos, g.size());
    p.galley(pos, g, color);
    rect
}

pub fn width(p: &Painter, s: &str, size: f32, w: Weight) -> f32 {
    layout(p, s, size, w, Color32::PLACEHOLDER, f32::INFINITY, 1).size().x
}

// ---- motion ----

/// A critically damped spring over 0.35 s, as in CopyThat. 0 at `since`, 1 when settled.
pub fn settle(ctx: &egui::Context, since: f64) -> f32 {
    const K: f32 = std::f32::consts::TAU / 0.3 * 0.35;
    let t = ((ctx.input(|i| i.time) - since) as f32 / 0.35).clamp(0.0, 1.0);
    if t < 1.0 {
        ctx.request_repaint();
    }
    let raw = |x: f32| 1.0 - (1.0 + K * x) * (-K * x).exp();
    raw(t) / raw(1.0)
}

/// Where a sliding selection is, in items. It starts from wherever it was, and jumps with reduced motion.
fn slide(ctx: &egui::Context, id: Id, to: usize) -> f32 {
    let (from, target, since) = ctx.data(|d| d.get_temp::<(f32, f32, f64)>(id)).unwrap_or((to as f32, to as f32, f64::NEG_INFINITY));
    let at = if since.is_finite() { from + (target - from) * settle(ctx, since) } else { target };
    let next = match target == to as f32 {
        true => (from, target, since),
        false if CALM.load(Ordering::Relaxed) => (to as f32, to as f32, f64::NEG_INFINITY),
        false => (at, to as f32, ctx.input(|i| i.time)),
    };
    ctx.data_mut(|d| d.insert_temp(id, next));
    if next.2 == since { at } else { next.0 }
}

/// How much of its hover look a control shows, 0 to 1: it fades in and out instead of blinking.
pub fn hover(ui: &Ui, resp: &Response) -> f32 {
    let over = resp.hovered() && ui.is_enabled();
    if CALM.load(Ordering::Relaxed) { f32::from(u8::from(over)) } else { ui.ctx().animate_bool_with_time(resp.id.with("over"), over, 0.11) }
}

/// The hover background of a row.
pub fn hover_rect(ui: &Ui, resp: &Response, r: Rect, radius: u8) {
    let t = hover(ui, resp);
    if t > 0.0 { rect(ui.painter(), r, radius, c().hover.gamma_multiply(t), None) }
}

/// From 0 to 1 within `seconds` after `since`.
pub fn ramp(ctx: &egui::Context, since: std::time::Instant, seconds: f32) -> f32 {
    let t = if CALM.load(Ordering::Relaxed) { 1.0 } else { (since.elapsed().as_secs_f32() / seconds).min(1.0) };
    if t < 1.0 { ctx.request_repaint() }
    1.0 - (1.0 - t).powi(3)
}

// ---- shapes and controls ----

pub fn rect(p: &Painter, r: Rect, radius: u8, fill: Color32, stroke: Option<Color32>) {
    p.rect(r, CornerRadius::same(radius), fill, stroke.map_or(Stroke::NONE, |s| Stroke::new(1.0, s)), StrokeKind::Inside);
}

pub fn hairline(p: &Painter, x: f32, y: f32, width: f32) {
    p.rect_filled(Rect::from_min_size(pos2(x, y), vec2(width, 1.0)), 0.0, c().border);
}

pub fn icon(p: &Painter, r: Rect, which: Icon, color: Color32) {
    icons::paint(p, r, which, color, 1.35 * (r.width() / 18.0).max(0.9));
}

/// An icon on a tinted square: a folder, a file, or (green) a device.
pub fn tile(p: &Painter, r: Rect, which: Icon, device: bool) {
    let c = c();
    rect(p, r, (r.width() * 0.27) as u8, if device { c.ok_soft } else { c.soft }, None);
    icon(p, Rect::from_center_size(r.center(), r.size() * 0.48), which, if device { c.ok } else { c.accent_text });
}

/// A clickable area with a hand cursor, a focus ring and a name for screen readers.
pub fn click(ui: &Ui, r: Rect, id: Id, label: &str, radius: u8) -> Response {
    let resp = ui.interact(r, id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), label));
    if resp.has_focus() {
        ui.painter().rect_stroke(r.expand(2.0), CornerRadius::same(radius.saturating_add(2)), Stroke::new(2.0, c().accent), StrokeKind::Middle);
    }
    resp
}

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Primary,
    Plain,
    Danger,
}

pub fn button_width(p: &Painter, label: &str, icon: bool, kind: Kind) -> f32 {
    (width(p, label, BODY, if kind == Kind::Primary { S } else { R }) + if icon { 22.0 } else { 0.0 } + 32.0).ceil()
}

/// A capsule button that fills `r`.
pub fn button(ui: &Ui, r: Rect, label: &str, mark: Option<Icon>, kind: Kind) -> Response {
    let c = c();
    let resp = click(ui, r, ui.scope_id().with(("button", label, r.min.round().x as i32, r.min.round().y as i32)), label, 16);
    let (down, over) = (resp.is_pointer_button_down_on(), hover(ui, &resp));
    let (fill, edge, fg) = match kind {
        Kind::Primary => (c.ink.lerp_to_gamma(c.ink_hover, over), None, c.on_ink),
        Kind::Plain => (c.surface.lerp_to_gamma(c.hover, over), Some(c.strong), c.text),
        Kind::Danger => (c.surface.lerp_to_gamma(c.hover, over), Some(c.strong), c.err),
    };
    let shown = if down { r.shrink(1.0) } else { r };
    let p = ui.painter();
    rect(p, shown, (r.height() / 2.0) as u8, fill, edge);
    let weight = if kind == Kind::Primary { S } else { R };
    let w = width(p, label, BODY, weight) + if mark.is_some() { 22.0 } else { 0.0 };
    let mut x = r.center().x - w / 2.0;
    if let Some(m) = mark {
        icon(p, Rect::from_min_size(pos2(x - 1.0, r.center().y - 8.0), vec2(16.0, 16.0)), m, fg);
        x += 22.0;
    }
    text(p, x, r.center().y + 5.0, label, BODY, weight, fg, r.right() - x - 8.0);
    resp
}

/// A button as wide as its label, from `x` to the right (or, with `right`, to the left).
pub fn button_at(ui: &Ui, x: f32, y: f32, right: bool, label: &str, mark: Option<Icon>, kind: Kind) -> (Response, Rect) {
    let w = button_width(ui.painter(), label, mark.is_some(), kind);
    let r = Rect::from_min_size(pos2(if right { x - w } else { x }, y), vec2(w, 32.0));
    (button(ui, r, label, mark, kind), r)
}

pub fn icon_button(ui: &Ui, center: Pos2, which: Icon, hint: &str) -> Response {
    let r = Rect::from_center_size(center, vec2(32.0, 32.0));
    let resp = click(ui, r, ui.scope_id().with(("icon", hint, center.round().x as i32, center.round().y as i32)), hint, 16);
    let c = c();
    let over = hover(ui, &resp);
    if over > 0.0 {
        rect(ui.painter(), r, 16, if c.dark { c.strong } else { c.border }.gamma_multiply(over), None);
    }
    icon(ui.painter(), Rect::from_center_size(center, vec2(17.0, 17.0)), which, c.muted.lerp_to_gamma(c.text, over));
    resp.on_hover_text(hint)
}

/// A text link; `right` aligns its end to `x`.
pub fn link(ui: &Ui, x: f32, y: f32, right: bool, label: &str, color: Color32) -> Response {
    let w = width(ui.painter(), label, SMALL, R);
    let r = Rect::from_min_max(pos2(if right { x - w } else { x }, y - 13.0), pos2(if right { x } else { x + w }, y + 5.0));
    let resp = click(ui, r.expand2(vec2(4.0, 3.0)), ui.scope_id().with(("link", label)), label, 4);
    let t = text(ui.painter(), r.left(), y, label, SMALL, R, color, f32::INFINITY);
    if resp.hovered() {
        ui.painter().hline(t.x_range(), y + 2.5, Stroke::new(1.0, color));
    }
    resp
}

/// A switch whose right edge is at `x`. True when it was clicked.
pub fn toggle(ui: &Ui, x: f32, y: f32, label: &str, on: bool) -> bool {
    let r = Rect::from_min_size(pos2(x - 40.0, y), vec2(40.0, 22.0));
    let resp = ui.interact(r, ui.scope_id().with(("toggle", label)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    resp.widget_info(|| WidgetInfo::selected(Role::CheckBox, ui.is_enabled(), on, label));
    let c = c();
    let t = if CALM.load(Ordering::Relaxed) { f32::from(u8::from(on)) } else { ui.ctx().animate_bool_responsive(resp.id, on) };
    let p = ui.painter();
    rect(p, r, 11, c.active.lerp_to_gamma(c.accent, t), None);
    p.circle_filled(pos2(egui::lerp(r.left() + 11.0..=r.right() - 11.0, t), r.center().y), 8.0, Color32::WHITE);
    if resp.has_focus() {
        p.rect_stroke(r.expand(2.0), CornerRadius::same(13), Stroke::new(2.0, c.accent), StrokeKind::Middle);
    }
    resp.clicked()
}

/// A track with one picked segment. Returns a newly clicked one.
pub fn segmented(ui: &Ui, r: Rect, name: &str, labels: &[&str], picked: usize) -> Option<usize> {
    let c = c();
    let p = ui.painter();
    rect(p, r, 17, c.card, if c.dark { Some(c.border) } else { None });
    let inner = r.shrink(3.0);
    let w = inner.width() / labels.len() as f32;
    let seg = |i: f32| Rect::from_min_size(pos2(inner.left() + w * i, inner.top()), vec2(w, inner.height()));
    let id = ui.scope_id().with(("segmented", name));
    let mut clicked = None;
    for (i, label) in labels.iter().enumerate() {
        let resp = click(ui, seg(i as f32), id.with(i), &format!("{name}: {label}"), 14);
        if resp.hovered() && i != picked {
            rect(p, seg(i as f32), 14, c.hover, None);
        }
        if resp.clicked() && i != picked {
            clicked = Some(i);
        }
        text_center(p, seg(i as f32).center().x, r.center().y + 5.0, label, LABEL, R, c.text, w);
    }
    // labels are drawn again in the ink block's colour, clipped to it, so each changes colour exactly at the block's edge
    let ink = seg(slide(ui.ctx(), id, picked));
    rect(p, ink, 14, c.ink, None);
    let on_ink = p.with_clip_rect(ink.intersect(p.clip_rect()));
    for (i, label) in labels.iter().enumerate() {
        text_center(&on_ink, seg(i as f32).center().x, r.center().y + 5.0, label, LABEL, S, c.on_ink, w);
    }
    clicked
}

/// The sidebar's picked item: where its background is, in items.
pub fn nav_position(ctx: &egui::Context, to: usize) -> f32 {
    slide(ctx, Id::unique("nav"), to)
}

/// A picture that fills `r`, cropped rather than stretched, with rounded corners. A new one fades in.
pub fn cover(p: &Painter, r: Rect, radius: u8, pic: &super::Picture) {
    let (have, want) = (pic.tex.aspect_ratio(), r.aspect_ratio());
    let uv = if have > want { vec2(want / have, 1.0) } else { vec2(1.0, have / want) };
    let tint = Color32::WHITE.gamma_multiply(ramp(p.ctx(), pic.since, 0.22));
    p.add(egui::epaint::RectShape::filled(r, CornerRadius::same(radius), tint).with_texture(pic.tex.id(), Rect::from_center_size(pos2(0.5, 0.5), uv)));
}

/// A centred icon, title and hint for a list with nothing in it.
pub fn empty(ui: &Ui, area: Rect, which: Icon, title: &str, hint: &str) {
    let (c, p, mid) = (c(), ui.painter(), area.center() - vec2(0.0, 20.0));
    p.circle_filled(mid, 24.0, c.card);
    icon(p, Rect::from_center_size(mid, vec2(20.0, 20.0)), which, c.muted);
    text_center(p, mid.x, mid.y + 50.0, title, HEADLINE, S, c.text, area.width());
    let format = TextFormat::simple(font(SMALL, R), c.muted);
    let mut job = LayoutJob::single_section(hint.to_string(), format);
    job.wrap.max_width = area.width().min(360.0);
    job.halign = Align::Center;
    p.galley(pos2(mid.x, mid.y + 60.0), p.layout_job(job), c.muted);
}
