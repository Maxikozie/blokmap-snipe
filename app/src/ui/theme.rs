//! Kleuren, lettertypes en de eigen bouwstenen van het venster.
use egui::epaint::{PathShape, PathStroke};
use egui::text::{LayoutJob, TextFormat};
use egui::{pos2, vec2, Color32, Context, CornerRadius, CursorIcon, FontData, FontDefinitions, FontFamily, FontId, Frame, Margin, Painter, Pos2, Rect, Response, Sense, Shadow, Shape, Stroke, StrokeKind, Style, Theme, Ui, Vec2, Visuals};
use std::sync::Arc;

#[derive(Clone, Copy)]
pub struct Pal {
    pub dark: bool,
    pub bg: Color32,
    pub surface: Color32,
    pub surface2: Color32,
    pub line: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub accent: Color32,
    pub accent2: Color32,
    pub accent_soft: Color32,
    pub ok: Color32,
    pub ok_soft: Color32,
    pub warn: Color32,
    pub warn_soft: Color32,
    pub bad: Color32,
    pub bad_soft: Color32,
    pub info: Color32,
    pub info_soft: Color32,
}
const fn c(hex: u32) -> Color32 { Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8) }
const LIGHT: Pal = Pal {
    dark: false, bg: c(0xf5f2f0), surface: c(0xffffff), surface2: c(0xfaf8f7), line: c(0xe6e0dc), text: c(0x1f1a18), muted: c(0x6f6560),
    accent: c(0xa84b4c), accent2: c(0x8e3c3d), accent_soft: c(0xf6e9e8), ok: c(0x2f7d55), ok_soft: c(0xe5f3eb), warn: c(0x9a6b00), warn_soft: c(0xfbf1d9),
    bad: c(0xb3261e), bad_soft: c(0xfbe6e4), info: c(0x2f5f9a), info_soft: c(0xe6eef8),
};
const DARK: Pal = Pal {
    dark: true, bg: c(0x151211), surface: c(0x201c1a), surface2: c(0x191615), line: c(0x352f2c), text: c(0xf2ece9), muted: c(0xa99f9a),
    accent: c(0xd06c6d), accent2: c(0xe08283), accent_soft: c(0x3a2424), ok: c(0x5cc08b), ok_soft: c(0x1d3327), warn: c(0xe2b33e), warn_soft: c(0x382d14),
    bad: c(0xef7a72), bad_soft: c(0x3d1f1d), info: c(0x7fb0ef), info_soft: c(0x1c2a3c),
};
pub fn pal(ctx: &Context) -> Pal { if ctx.theme() == Theme::Dark { DARK } else { LIGHT } }
pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 { a.lerp_to_gamma(b, t.clamp(0.0, 1.0)) }
/// Tekstkleur op de accentkleur.
pub fn on_accent(p: &Pal) -> Color32 { if p.dark { c(0x1b1211) } else { Color32::WHITE } }

// ───────────────────────── lettertypes ─────────────────────────
pub fn f(size: f32) -> FontId { FontId::new(size, FontFamily::Proportional) }
pub fn sb(size: f32) -> FontId { FontId::new(size, FontFamily::Name("sb".into())) }
pub fn bold(size: f32) -> FontId { FontId::new(size, FontFamily::Name("bold".into())) }
pub fn mono(size: f32) -> FontId { FontId::new(size, FontFamily::Monospace) }

pub fn install(ctx: &Context) {
    let mut defs = FontDefinitions::default();
    let dir = std::path::PathBuf::from(std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into())).join("Fonts");
    let mut load = |name: &str, file: &str| -> Option<String> {
        let bytes = std::fs::read(dir.join(file)).ok()?;
        defs.font_data.insert(name.to_string(), Arc::new(FontData::from_owned(bytes)));
        Some(name.to_string())
    };
    let reg = load("segoe", "segoeui.ttf");
    let semi = load("segoe-sb", "seguisb.ttf");
    let bd = load("segoe-b", "segoeuib.ttf");
    let sym = load("segoe-sym", "seguisym.ttf");
    let mn = load("consolas", "consola.ttf");
    let base = defs.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let base_mono = defs.families.get(&FontFamily::Monospace).cloned().unwrap_or_default();
    let fam = |first: &[&Option<String>], tail: &[String]| -> Vec<String> {
        let mut v: Vec<String> = first.iter().filter_map(|x| (*x).clone()).collect();
        if let Some(s) = &sym { v.push(s.clone()); }
        v.extend(tail.iter().cloned());
        v
    };
    defs.families.insert(FontFamily::Proportional, fam(&[&reg], &base));
    defs.families.insert(FontFamily::Name("sb".into()), fam(&[&semi, &reg], &base));
    defs.families.insert(FontFamily::Name("bold".into()), fam(&[&bd, &semi, &reg], &base));
    defs.families.insert(FontFamily::Monospace, fam(&[&mn, &reg], &base_mono));
    ctx.set_fonts(defs);
    ctx.style_mut_of(Theme::Light, |s| apply_style(s, &LIGHT));
    ctx.style_mut_of(Theme::Dark, |s| apply_style(s, &DARK));
}
fn apply_style(s: &mut Style, p: &Pal) {
    let mut v = if p.dark { Visuals::dark() } else { Visuals::light() };
    v.panel_fill = p.bg;
    v.window_fill = p.surface;
    v.extreme_bg_color = p.surface;
    v.faint_bg_color = p.surface2;
    v.override_text_color = Some(p.text);
    v.hyperlink_color = p.accent;
    v.selection.bg_fill = mix(p.surface, p.accent, 0.28);
    v.selection.stroke = Stroke::new(1.0, p.accent);
    v.window_corner_radius = CornerRadius::same(16);
    v.window_stroke = Stroke::new(1.0, p.line);
    v.window_shadow = Shadow { offset: [0, 16], blur: 48, spread: 0, color: Color32::from_black_alpha(if p.dark { 140 } else { 60 }) };
    v.popup_shadow = Shadow { offset: [0, 8], blur: 24, spread: 0, color: Color32::from_black_alpha(if p.dark { 120 } else { 40 }) };
    v.menu_corner_radius = CornerRadius::same(10);
    for w in [&mut v.widgets.noninteractive, &mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
        w.corner_radius = CornerRadius::same(9);
        w.bg_stroke = Stroke::new(1.0, p.line);
        w.fg_stroke = Stroke::new(1.0, p.text);
        w.bg_fill = p.surface2;
        w.weak_bg_fill = p.surface2;
    }
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, mix(p.line, p.accent, 0.6));
    v.widgets.hovered.weak_bg_fill = mix(p.surface2, p.accent_soft, 0.6);
    v.widgets.hovered.bg_fill = mix(p.surface2, p.accent_soft, 0.6);
    v.widgets.active.bg_stroke = Stroke::new(1.0, p.accent);
    v.widgets.active.weak_bg_fill = p.accent_soft;
    v.widgets.open.bg_stroke = Stroke::new(1.0, p.accent);
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, p.line);
    s.visuals = v;
    s.spacing.item_spacing = vec2(10.0, 8.0);
    s.spacing.button_padding = vec2(12.0, 8.0);
    s.spacing.interact_size.y = 34.0;
    s.spacing.scroll = egui::style::ScrollStyle::floating();
    s.spacing.scroll.active_handle_opacity = 0.28;
    s.spacing.scroll.interact_handle_opacity = 0.6;
    s.spacing.menu_margin = Margin::same(6);
    s.interaction.selectable_labels = false;
    s.animation_time = 0.12;
    use egui::TextStyle as T;
    s.text_styles = [(T::Small, f(12.5)), (T::Body, f(14.5)), (T::Button, f(14.5)), (T::Heading, bold(22.0)), (T::Monospace, mono(12.5))].into();
}

// ───────────────────────── tekst ─────────────────────────
/// Tekst met **vet** erin.
pub fn job(text: &str, size: f32, color: Color32, strong: Color32) -> LayoutJob {
    let mut j = LayoutJob::default();
    for (i, part) in text.split("**").enumerate() {
        if part.is_empty() { continue; }
        let (font, col) = if i % 2 == 1 { (sb(size), strong) } else { (f(size), color) };
        j.append(part, 0.0, TextFormat { font_id: font, color: col, line_height: Some(size * 1.45), ..Default::default() });
    }
    j
}
pub fn text(ui: &mut Ui, s: &str, font: FontId, color: Color32) -> Response {
    ui.add(egui::Label::new(egui::RichText::new(s).font(font).color(color)))
}
/// Lopende tekst met **vet**, loopt door over meerdere regels.
pub fn para(ui: &mut Ui, s: &str, size: f32, color: Color32) -> Response {
    let p = pal(ui.ctx());
    ui.add(egui::Label::new(job(s, size, color, if color == p.muted { p.text } else { color })).wrap())
}

// ───────────────────────── pictogrammen ─────────────────────────
#[derive(Clone, Copy, PartialEq)]
pub enum Icon { Check, Cross, Info, Warn, ChevDown, ChevUp, Target, Login, Back, Help, Clock, Calendar, People, Pin, Lock }
pub fn icon(painter: &Painter, r: Rect, ic: Icon, color: Color32, w: f32) {
    let at = |x: f32, y: f32| pos2(r.left() + x * r.width(), r.top() + y * r.height());
    let st = Stroke::new(w, color);
    let line = |pts: &[(f32, f32)]| { painter.add(Shape::Path(PathShape::line(pts.iter().map(|(x, y)| at(*x, *y)).collect(), PathStroke::new(w, color)))); };
    match ic {
        Icon::Check => line(&[(0.18, 0.54), (0.41, 0.76), (0.83, 0.27)]),
        Icon::Cross => { line(&[(0.25, 0.25), (0.75, 0.75)]); line(&[(0.75, 0.25), (0.25, 0.75)]); }
        Icon::Info => {
            painter.circle_stroke(r.center(), r.width() * 0.42, st);
            line(&[(0.5, 0.47), (0.5, 0.70)]);
            painter.circle_filled(at(0.5, 0.32), w * 0.72, color);
        }
        Icon::Warn => {
            painter.add(Shape::Path(PathShape::closed_line(vec![at(0.5, 0.12), at(0.94, 0.86), at(0.06, 0.86)], PathStroke::new(w, color))));
            line(&[(0.5, 0.40), (0.5, 0.60)]);
            painter.circle_filled(at(0.5, 0.73), w * 0.72, color);
        }
        Icon::ChevDown => line(&[(0.25, 0.38), (0.5, 0.64), (0.75, 0.38)]),
        Icon::ChevUp => line(&[(0.25, 0.62), (0.5, 0.36), (0.75, 0.62)]),
        Icon::Target => {
            painter.circle_stroke(r.center(), r.width() * 0.31, st);
            for (a, b) in [((0.5, 0.06), (0.5, 0.23)), ((0.5, 0.77), (0.5, 0.94)), ((0.06, 0.5), (0.23, 0.5)), ((0.77, 0.5), (0.94, 0.5))] { line(&[a, b]); }
            painter.circle_filled(r.center(), w * 0.62, color);
        }
        Icon::Login => {
            line(&[(0.62, 0.12), (0.80, 0.12), (0.88, 0.20), (0.88, 0.80), (0.80, 0.88), (0.62, 0.88)]);
            line(&[(0.12, 0.5), (0.62, 0.5)]);
            line(&[(0.42, 0.29), (0.63, 0.5), (0.42, 0.71)]);
        }
        Icon::Back => { line(&[(0.82, 0.5), (0.2, 0.5)]); line(&[(0.45, 0.25), (0.2, 0.5), (0.45, 0.75)]); }
        Icon::Help => {
            painter.circle_stroke(r.center(), r.width() * 0.42, st);
            line(&[(0.38, 0.40), (0.40, 0.33), (0.47, 0.28), (0.55, 0.28), (0.62, 0.33), (0.63, 0.41), (0.57, 0.48), (0.5, 0.53), (0.5, 0.60)]);
            painter.circle_filled(at(0.5, 0.72), w * 0.72, color);
        }
        Icon::Clock => { painter.circle_stroke(r.center(), r.width() * 0.42, st); line(&[(0.5, 0.26), (0.5, 0.5), (0.67, 0.6)]); }
        Icon::Calendar => {
            painter.rect_stroke(Rect::from_min_max(at(0.12, 0.2), at(0.88, 0.88)), r.width() * 0.12, st, StrokeKind::Middle);
            line(&[(0.12, 0.42), (0.88, 0.42)]);
            line(&[(0.32, 0.10), (0.32, 0.28)]);
            line(&[(0.68, 0.10), (0.68, 0.28)]);
        }
        Icon::People => {
            painter.circle_stroke(at(0.38, 0.33), r.width() * 0.16, st);
            line(&[(0.10, 0.86), (0.12, 0.70), (0.22, 0.60), (0.54, 0.60), (0.64, 0.70), (0.66, 0.86)]);
            line(&[(0.66, 0.19), (0.74, 0.26), (0.74, 0.40), (0.66, 0.47)]);
            line(&[(0.76, 0.62), (0.86, 0.70), (0.90, 0.86)]);
        }
        Icon::Pin => {
            line(&[(0.5, 0.92), (0.24, 0.52), (0.22, 0.36), (0.30, 0.20), (0.5, 0.10), (0.70, 0.20), (0.78, 0.36), (0.76, 0.52), (0.5, 0.92)]);
            painter.circle_stroke(at(0.5, 0.38), r.width() * 0.10, st);
        }
        Icon::Lock => {
            painter.rect_stroke(Rect::from_min_max(at(0.18, 0.46), at(0.82, 0.90)), r.width() * 0.10, st, StrokeKind::Middle);
            line(&[(0.32, 0.46), (0.32, 0.29), (0.39, 0.17), (0.5, 0.12), (0.61, 0.17), (0.68, 0.29), (0.68, 0.46)]);
        }
    }
}
pub fn icon_ui(ui: &mut Ui, size: f32, ic: Icon, color: Color32) -> Response {
    let (r, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    icon(ui.painter(), r, ic, color, (size / 9.0).clamp(1.5, 2.6));
    resp
}
pub fn spinner(ui: &mut Ui, size: f32) {
    let p = pal(ui.ctx());
    let (r, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    spinner_at(ui, r.center(), size, p.accent, p.accent_soft);
}
pub fn spinner_at(ui: &Ui, center: Pos2, size: f32, color: Color32, track: Color32) {
    let w = (size / 7.5).clamp(2.0, 4.0);
    let rad = size / 2.0 - w / 2.0;
    ui.painter().circle_stroke(center, rad, Stroke::new(w, track));
    let t = ui.input(|i| i.time) as f32 * 6.6;
    let pts: Vec<Pos2> = (0..=18).map(|i| { let a = t + i as f32 / 18.0 * std::f32::consts::PI * 0.7; center + vec2(a.cos(), a.sin()) * rad }).collect();
    ui.painter().add(Shape::Path(PathShape::line(pts, PathStroke::new(w, color))));
    ui.ctx().request_repaint();
}

// ───────────────────────── bouwstenen ─────────────────────────
pub fn soft_shadow(p: &Pal) -> Shadow {
    Shadow { offset: [0, 6], blur: 22, spread: 0, color: Color32::from_black_alpha(if p.dark { 70 } else { 16 }) }
}
/// Wit vlak met zachte schaduw.
pub fn card<R>(ui: &mut Ui, pad: i8, add: impl FnOnce(&mut Ui) -> R) -> R {
    let p = pal(ui.ctx());
    Frame::new().fill(p.surface).stroke(Stroke::new(1.0, p.line)).corner_radius(CornerRadius::same(16)).inner_margin(Margin::same(pad)).shadow(soft_shadow(&p))
        .show(ui, |ui| { ui.set_width(ui.available_width()); add(ui) }).inner
}
#[derive(Clone, Copy, PartialEq)]
pub enum Kind { Info, Warn, Bad, Ok }
/// Gekleurd kader met pictogram en tekst (**vet** kan).
pub fn note(ui: &mut Ui, kind: Kind, s: &str) {
    let p = pal(ui.ctx());
    let (bg, fg, ic) = match kind {
        Kind::Info => (p.info_soft, p.info, Icon::Info),
        Kind::Warn => (p.warn_soft, p.warn, Icon::Warn),
        Kind::Bad => (p.bad_soft, p.bad, Icon::Cross),
        Kind::Ok => (p.ok_soft, p.ok, Icon::Check),
    };
    Frame::new().fill(bg).corner_radius(CornerRadius::same(12)).inner_margin(Margin::symmetric(14, 11)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            ui.vertical(|ui| { ui.add_space(2.0); icon_ui(ui, 17.0, ic, fg); });
            ui.vertical(|ui| { ui.set_width(ui.available_width()); ui.add(egui::Label::new(job(s, 13.5, p.text, p.text)).wrap()); });
        });
    });
}
#[derive(Clone, Copy, PartialEq)]
pub enum Btn { Primary, Plain, Ghost, Danger }
pub fn button(ui: &mut Ui, label: &str, kind: Btn, big: bool, enabled: bool) -> Response {
    button_ex(ui, label, kind, big, enabled, None, None)
}
/// Knop; `width` vult een vaste breedte, `lead` zet een pictogram voor de tekst.
pub fn button_ex(ui: &mut Ui, label: &str, kind: Btn, big: bool, enabled: bool, width: Option<f32>, lead: Option<Icon>) -> Response {
    let p = pal(ui.ctx());
    let font = if big { sb(15.5) } else { sb(14.0) };
    let pad = if big { vec2(24.0, 13.0) } else { vec2(15.0, 8.5) };
    let galley = ui.painter().layout_no_wrap(label.to_owned(), font, Color32::PLACEHOLDER);
    let ic = if lead.is_some() { galley.size().y + 7.0 } else { 0.0 };
    let mut size = galley.size() + pad * 2.0 + vec2(ic, 0.0);
    if let Some(w) = width { size.x = w.max(size.x); }
    let (rect, resp) = ui.allocate_exact_size(size, if enabled { Sense::click() } else { Sense::hover() });
    let h = ui.ctx().animate_bool_with_time(resp.id.with("h"), resp.hovered() && enabled, 0.12);
    let down = resp.is_pointer_button_down_on() && enabled;
    let (fill, stroke, fg) = match kind {
        Btn::Primary => (mix(p.accent, p.accent2, h), Color32::TRANSPARENT, on_accent(&p)),
        Btn::Plain => (mix(p.surface, p.surface2, h), mix(p.line, p.muted, h * 0.5), p.text),
        Btn::Ghost => (mix(Color32::TRANSPARENT, if p.dark { c(0x2a2523) } else { c(0xefeae7) }, h), Color32::TRANSPARENT, p.text),
        Btn::Danger => (mix(p.surface, p.bad_soft, h), mix(p.line, p.bad, h * 0.6), p.bad),
    };
    let op = if enabled { 1.0 } else { 0.45 };
    let rect = if down { rect.translate(vec2(0.0, 1.0)) } else { rect };
    let rad = if big { 12.0 } else { 10.0 };
    ui.painter().rect_filled(rect, rad, fill.gamma_multiply(op));
    if stroke != Color32::TRANSPARENT { ui.painter().rect_stroke(rect, rad, Stroke::new(1.0, stroke.gamma_multiply(op)), StrokeKind::Inside); }
    let total = galley.size().x + ic;
    let x0 = rect.center().x - total / 2.0;
    if let Some(i) = lead {
        let s = galley.size().y - 2.0;
        icon(ui.painter(), Rect::from_min_size(pos2(x0, rect.center().y - s / 2.0), Vec2::splat(s)), i, fg.gamma_multiply(op), 1.9);
    }
    ui.painter().galley(pos2(x0 + ic, rect.center().y - galley.size().y / 2.0), galley, fg.gamma_multiply(op));
    if resp.hovered() && enabled { ui.ctx().set_cursor_icon(CursorIcon::PointingHand); }
    resp
}
/// Tekstlink.
pub fn link(ui: &mut Ui, label: &str, size: f32) -> Response {
    let p = pal(ui.ctx());
    let galley = ui.painter().layout_no_wrap(label.to_owned(), sb(size), Color32::PLACEHOLDER);
    let (rect, resp) = ui.allocate_exact_size(galley.size(), Sense::click());
    let col = if resp.hovered() { p.accent2 } else { p.accent };
    let y = rect.bottom() - 1.0;
    ui.painter().galley(rect.min, galley, col);
    if resp.hovered() {
        ui.painter().line_segment([pos2(rect.left(), y), pos2(rect.right(), y)], Stroke::new(1.0, col));
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    resp
}
/// Rond keuzeknopje ("Hele dag", "Voormiddag", …).
pub fn chip(ui: &mut Ui, label: &str, on: bool) -> Response {
    let p = pal(ui.ctx());
    let galley = ui.painter().layout_no_wrap(label.to_owned(), sb(13.0), Color32::PLACEHOLDER);
    let (rect, resp) = ui.allocate_exact_size(galley.size() + vec2(26.0, 13.0), Sense::click());
    let h = ui.ctx().animate_bool_with_time(resp.id.with("h"), resp.hovered(), 0.12);
    let (fill, line, fg) = if on { (p.accent_soft, p.accent, p.accent) } else { (mix(p.surface, p.surface2, h), mix(p.line, p.muted, h * 0.5), p.text) };
    ui.painter().rect_filled(rect, rect.height() / 2.0, fill);
    ui.painter().rect_stroke(rect, rect.height() / 2.0, Stroke::new(1.0, line), StrokeKind::Inside);
    ui.painter().galley(rect.center() - galley.size() / 2.0, galley, fg);
    if resp.hovered() { ui.ctx().set_cursor_icon(CursorIcon::PointingHand); }
    resp
}
pub fn badge(ui: &mut Ui, label: &str, kind: Option<Kind>) -> Response {
    let p = pal(ui.ctx());
    let (bg, fg) = match kind {
        Some(Kind::Ok) => (p.ok_soft, p.ok),
        Some(Kind::Bad) => (p.bad_soft, p.bad),
        Some(Kind::Info) => (p.info_soft, p.info),
        Some(Kind::Warn) => (p.warn_soft, p.warn),
        None => (p.line, p.muted),
    };
    let galley = ui.painter().layout_no_wrap(label.to_owned(), sb(12.0), Color32::PLACEHOLDER);
    let (rect, resp) = ui.allocate_exact_size(galley.size() + vec2(18.0, 7.0), Sense::hover());
    ui.painter().rect_filled(rect, rect.height() / 2.0, bg);
    ui.painter().galley(rect.center() - galley.size() / 2.0, galley, fg);
    resp
}
/// Rondje met een letter (gebruiker of vriend).
pub fn avatar(ui: &mut Ui, name: &str, size: f32) -> Response {
    let p = pal(ui.ctx());
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    ui.painter().circle_filled(rect.center(), size / 2.0, p.accent_soft);
    let ch = name.trim().chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_else(|| "?".into());
    let g = ui.painter().layout_no_wrap(ch, bold(size * 0.46), p.accent);
    ui.painter().galley(rect.center() - g.size() / 2.0, g, p.accent);
    resp
}
/// Kader van een aanklikbare tegel. Geeft (rechthoek, respons) terug; de inhoud teken je er zelf in.
pub fn tile(ui: &mut Ui, size: Vec2, selected: bool, dim: bool) -> (Rect, Response) {
    let p = pal(ui.ctx());
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let h = ui.ctx().animate_bool_with_time(resp.id.with("h"), resp.hovered(), 0.12);
    let s = ui.ctx().animate_bool_with_time(resp.id.with("s"), selected, 0.14);
    let op = if dim { 0.42 } else { 1.0 };
    let fill = mix(mix(p.surface2, p.surface, h), p.accent_soft, s);
    let line = mix(mix(p.line, p.accent, h * 0.75), p.accent, s);
    ui.painter().rect_filled(rect, 12.0, fill.gamma_multiply(op));
    ui.painter().rect_stroke(rect, 12.0, Stroke::new(1.5, line.gamma_multiply(op)), StrokeKind::Inside);
    if resp.hovered() { ui.ctx().set_cursor_icon(CursorIcon::PointingHand); }
    (rect, resp)
}
/// Vinkvakje binnen een tegel.
pub fn checkbox_at(ui: &Ui, center: Pos2, on: bool, id: egui::Id) {
    let p = pal(ui.ctx());
    let s = ui.ctx().animate_bool_with_time(id.with("cb"), on, 0.14);
    let r = Rect::from_center_size(center, Vec2::splat(18.0));
    ui.painter().rect_filled(r, 5.0, mix(p.surface, p.accent, s));
    ui.painter().rect_stroke(r, 5.0, Stroke::new(1.5, mix(mix(p.line, p.muted, 0.35), p.accent, s)), StrokeKind::Inside);
    if s > 0.05 { icon(ui.painter(), r.shrink(2.5), Icon::Check, on_accent(&p).gamma_multiply(s), 2.0); }
}
/// Verdeelt de breedte in kolommen van minstens `min_w`.
pub fn grid_cols(avail: f32, min_w: f32, gap: f32) -> (usize, f32) {
    let cols = (((avail + gap) / (min_w + gap)).floor() as usize).max(1);
    (cols, (avail - gap * (cols as f32 - 1.0)) / cols as f32)
}
/// Gecentreerde kolom met een maximale breedte.
pub fn centered<R>(ui: &mut Ui, max_w: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    let avail = ui.available_width();
    let w = avail.min(max_w);
    let pad = ((avail - w) / 2.0).max(0.0);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.add_space(pad);
        ui.vertical(|ui| { ui.set_width(w); ui.spacing_mut().item_spacing.x = 10.0; add(ui) }).inner
    }).inner
}
/// Dun scheidingslijntje.
pub fn hline(ui: &mut Ui) {
    let p = pal(ui.ctx());
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(r, 0.0, p.line);
}
/// Uitklapbare kop met een pijltje.
pub fn disclosure(ui: &mut Ui, title: &str, open: &mut bool) -> Response {
    let p = pal(ui.ctx());
    let galley = ui.painter().layout_no_wrap(title.to_owned(), sb(14.5), Color32::PLACEHOLDER);
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), galley.size().y + 14.0), Sense::click());
    if resp.clicked() { *open = !*open; }
    let col = if resp.hovered() { p.accent } else { p.text };
    let ir = Rect::from_center_size(pos2(rect.left() + 8.0, rect.center().y), Vec2::splat(14.0));
    icon(ui.painter(), ir, if *open { Icon::ChevUp } else { Icon::ChevDown }, col, 1.9);
    ui.painter().galley(pos2(rect.left() + 24.0, rect.center().y - galley.size().y / 2.0), galley, col);
    if resp.hovered() { ui.ctx().set_cursor_icon(CursorIcon::PointingHand); }
    resp
}
/// Genummerde stap ("1  Open blokmap.com …").
pub fn numbered(ui: &mut Ui, n: usize, add: impl FnOnce(&mut Ui)) {
    let p = pal(ui.ctx());
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 12.0;
        let (r, _) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::hover());
        ui.painter().circle_filled(r.center(), 12.0, p.accent_soft);
        let g = ui.painter().layout_no_wrap(n.to_string(), sb(12.5), p.accent);
        ui.painter().galley(r.center() - g.size() / 2.0, g, p.accent);
        ui.vertical(|ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 4.0;
            ui.add_space(2.0);
            add(ui);
        });
    });
}
/// Kopje van een onderdeel: pictogram in een gekleurd vakje, titel en rechts een korte tekst.
pub fn sec_head(ui: &mut Ui, ic: Icon, title: &str, right: &str) {
    let p = pal(ui.ctx());
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        let (r, _) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::hover());
        ui.painter().rect_filled(r, 9.0, p.accent_soft);
        icon(ui.painter(), r.shrink(7.5), ic, p.accent, 1.8);
        text(ui, title, sb(16.0), p.text);
        if !right.is_empty() {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| { text(ui, right, f(12.5), p.muted); });
        }
    });
}
/// Inhoud met een marge links en rechts.
pub fn inset<R>(ui: &mut Ui, left: f32, right: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    let w = (ui.available_width() - left - right).max(50.0);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.add_space(left);
        ui.vertical(|ui| { ui.set_width(w); ui.spacing_mut().item_spacing.x = 10.0; add(ui) }).inner
    }).inner
}
