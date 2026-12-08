//! Kleuren, lettertypes en de eigen bouwstenen van het venster.
//!
//! De vormgeving volgt één rustig systeem: neutrale grijzen met inktzwart als enige accent, haarlijnen in plaats van
//! schaduwen en gekleurde vlakken, één kleine afronding, en kleur alleen waar ze iets betekent (gelukt, mislukt, opgelet).
use egui::epaint::{PathShape, PathStroke};
use egui::text::{LayoutJob, TextFormat};
use egui::{pos2, vec2, Color32, Context, CornerRadius, CursorIcon, FontData, FontDefinitions, FontFamily, FontId, Frame, Margin, Painter, Pos2, Rect, Response, Sense, Shadow, Shape, Stroke, StrokeKind, Style, Theme, Ui, Vec2, Visuals};
use std::sync::Arc;

/// Afronding van knoppen, tegels en invoervelden.
pub const R: f32 = 6.0;
/// Afronding van kaarten.
pub const R_CARD: u8 = 8;
/// Afronding van vensters die boven de rest zweven.
pub const R_MODAL: u8 = 12;

#[derive(Clone, Copy)]
pub struct Pal {
    pub dark: bool,
    /// achtergrond van het venster
    pub bg: Color32,
    /// kaarten en knoppen
    pub surface: Color32,
    /// ingezonken vlak, aangewezen knop
    pub surface2: Color32,
    /// haarlijn
    pub line: Color32,
    /// sterkere lijn: randen van bedienbare dingen
    pub line2: Color32,
    pub text: Color32,
    pub muted: Color32,
    /// inkt: de hoofdknop en alles wat gekozen is
    pub accent: Color32,
    pub accent2: Color32,
    /// vulling van een gekozen tegel
    pub accent_soft: Color32,
    pub link: Color32,
    pub ok: Color32,
    pub warn: Color32,
    pub bad: Color32,
    pub bad_soft: Color32,
}
const fn c(hex: u32) -> Color32 { Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8) }
const LIGHT: Pal = Pal {
    dark: false, bg: c(0xfafafa), surface: c(0xffffff), surface2: c(0xf5f5f5), line: c(0xe6e6e6), line2: c(0xcfcfcf), text: c(0x171717), muted: c(0x666666),
    accent: c(0x171717), accent2: c(0x383838), accent_soft: c(0xf2f2f2), link: c(0x0068d6), ok: c(0x1f8a3d), warn: c(0xa35200), bad: c(0xcb2a2f), bad_soft: c(0xfff0f0),
};
const DARK: Pal = Pal {
    dark: true, bg: c(0x000000), surface: c(0x0a0a0a), surface2: c(0x161616), line: c(0x262626), line2: c(0x404040), text: c(0xededed), muted: c(0xa1a1a1),
    accent: c(0xededed), accent2: c(0xcfcfcf), accent_soft: c(0x1c1c1c), link: c(0x52a8ff), ok: c(0x62c073), warn: c(0xff990a), bad: c(0xff6166), bad_soft: c(0x2a0f10),
};
pub fn pal(ctx: &Context) -> Pal { if ctx.theme() == Theme::Dark { DARK } else { LIGHT } }
pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 { a.lerp_to_gamma(b, t.clamp(0.0, 1.0)) }
/// Tekstkleur op de accentkleur.
pub fn on_accent(p: &Pal) -> Color32 { if p.dark { c(0x0a0a0a) } else { Color32::WHITE } }

// ───────────────────────── lettertypes ─────────────────────────
// Geist (SIL Open Font License, zie assets/fonts/OFL.txt): gewoon 400, nadruk 500, koppen 600. Vetter komt niet voor.
pub fn f(size: f32) -> FontId { FontId::new(size, FontFamily::Proportional) }
pub fn sb(size: f32) -> FontId { FontId::new(size, FontFamily::Name("sb".into())) }
pub fn bold(size: f32) -> FontId { FontId::new(size, FontFamily::Name("bold".into())) }
/// Vaste breedte: tijden, tellers en het logboek.
pub fn mono(size: f32) -> FontId { FontId::new(size, FontFamily::Monospace) }
/// Koppen staan iets dichter op elkaar; hoe groter, hoe meer.
fn tracking(font: &FontId) -> f32 {
    if font.size >= 17.0 && font.family == FontFamily::Name("bold".into()) { -font.size * 0.022 } else { 0.0 }
}

pub fn install(ctx: &Context) {
    let mut defs = FontDefinitions::default();
    let own: [(&str, &'static [u8]); 4] = [
        ("geist", include_bytes!("../../assets/fonts/Geist-Regular.ttf")),
        ("geist-md", include_bytes!("../../assets/fonts/Geist-Medium.ttf")),
        ("geist-sb", include_bytes!("../../assets/fonts/Geist-SemiBold.ttf")),
        ("geist-mono", include_bytes!("../../assets/fonts/GeistMono-Regular.ttf")),
    ];
    for (name, bytes) in own { defs.font_data.insert(name.to_string(), Arc::new(FontData::from_static(bytes))); }
    // Tekens die Geist niet heeft (pijltjes, symbolen) komen uit de lettertypes van Windows.
    let dir = std::path::PathBuf::from(std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into())).join("Fonts");
    let mut extra: Vec<String> = Vec::new();
    for (name, file) in [("segoe", "segoeui.ttf"), ("segoe-sym", "seguisym.ttf")] {
        if let Ok(bytes) = std::fs::read(dir.join(file)) {
            defs.font_data.insert(name.to_string(), Arc::new(FontData::from_owned(bytes)));
            extra.push(name.to_string());
        }
    }
    let base = defs.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let base_mono = defs.families.get(&FontFamily::Monospace).cloned().unwrap_or_default();
    let fam = |first: &[&str], tail: &[String]| -> Vec<String> {
        let mut v: Vec<String> = first.iter().map(|x| x.to_string()).collect();
        v.extend(extra.iter().cloned());
        v.extend(tail.iter().cloned());
        v
    };
    defs.families.insert(FontFamily::Proportional, fam(&["geist"], &base));
    defs.families.insert(FontFamily::Name("sb".into()), fam(&["geist-md", "geist"], &base));
    defs.families.insert(FontFamily::Name("bold".into()), fam(&["geist-sb", "geist"], &base));
    defs.families.insert(FontFamily::Monospace, fam(&["geist-mono", "geist"], &base_mono));
    ctx.set_fonts(defs);
    ctx.style_mut_of(Theme::Light, |s| apply_style(s, &LIGHT));
    ctx.style_mut_of(Theme::Dark, |s| apply_style(s, &DARK));
}
/// Lichte schaduw, alleen voor wat echt boven de rest zweeft (vraagvenster, keuzelijst).
pub fn float_shadow(p: &Pal) -> Shadow {
    Shadow { offset: [0, 10], blur: 30, spread: 0, color: Color32::from_black_alpha(if p.dark { 150 } else { 26 }) }
}
fn apply_style(s: &mut Style, p: &Pal) {
    let mut v = if p.dark { Visuals::dark() } else { Visuals::light() };
    v.panel_fill = p.bg;
    v.window_fill = p.surface;
    v.extreme_bg_color = p.surface;
    v.faint_bg_color = p.surface2;
    v.override_text_color = Some(p.text);
    v.hyperlink_color = p.link;
    v.selection.bg_fill = mix(p.surface, p.link, 0.3);
    v.selection.stroke = Stroke::new(1.0, p.accent);
    v.window_corner_radius = CornerRadius::same(R_MODAL);
    v.window_stroke = Stroke::new(1.0, p.line);
    v.window_shadow = float_shadow(p);
    v.popup_shadow = Shadow { offset: [0, 6], blur: 16, spread: 0, color: Color32::from_black_alpha(if p.dark { 130 } else { 20 }) };
    v.menu_corner_radius = CornerRadius::same(R_CARD);
    for w in [&mut v.widgets.noninteractive, &mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
        w.corner_radius = CornerRadius::same(R as u8);
        w.bg_stroke = Stroke::new(1.0, p.line2);
        w.fg_stroke = Stroke::new(1.0, p.text);
        w.bg_fill = p.surface;
        w.weak_bg_fill = p.surface;
    }
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, p.muted);
    v.widgets.hovered.weak_bg_fill = p.surface2;
    v.widgets.hovered.bg_fill = p.surface2;
    v.widgets.active.bg_stroke = Stroke::new(1.0, p.accent);
    v.widgets.active.weak_bg_fill = p.surface2;
    v.widgets.open.bg_stroke = Stroke::new(1.0, p.accent);
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, p.line);
    s.visuals = v;
    s.spacing.item_spacing = vec2(8.0, 8.0);
    s.spacing.button_padding = vec2(12.0, 8.0);
    s.spacing.interact_size.y = 32.0;
    s.spacing.scroll = egui::style::ScrollStyle::floating();
    s.spacing.scroll.active_handle_opacity = 0.28;
    s.spacing.scroll.interact_handle_opacity = 0.6;
    s.spacing.menu_margin = Margin::same(4);
    s.interaction.selectable_labels = false;
    s.animation_time = 0.1;
    use egui::TextStyle as T;
    s.text_styles = [(T::Small, f(12.5)), (T::Body, f(14.0)), (T::Button, f(14.0)), (T::Heading, bold(20.0)), (T::Monospace, mono(12.5))].into();
}

// ───────────────────────── tekst ─────────────────────────
/// Tekst met **nadruk** erin.
pub fn job(text: &str, size: f32, color: Color32, strong: Color32) -> LayoutJob {
    let mut j = LayoutJob::default();
    for (i, part) in text.split("**").enumerate() {
        if part.is_empty() { continue; }
        let (font, col) = if i % 2 == 1 { (sb(size), strong) } else { (f(size), color) };
        j.append(part, 0.0, TextFormat { font_id: font, color: col, line_height: Some((size * 1.5).round()), ..Default::default() });
    }
    j
}
pub fn text(ui: &mut Ui, s: &str, font: FontId, color: Color32) -> Response {
    let t = tracking(&font);
    ui.add(egui::Label::new(egui::RichText::new(s).font(font).color(color).extra_letter_spacing(t)))
}
/// Klein opschrift in vaste breedte en hoofdletters, boven een getal of een lijst.
pub fn eyebrow(ui: &mut Ui, s: &str) -> Response {
    let p = pal(ui.ctx());
    ui.add(egui::Label::new(egui::RichText::new(s.to_uppercase()).font(mono(11.5)).color(p.muted).extra_letter_spacing(0.5)))
}
/// Lopende tekst met **nadruk**, loopt door over meerdere regels.
pub fn para(ui: &mut Ui, s: &str, size: f32, color: Color32) -> Response {
    let p = pal(ui.ctx());
    ui.add(egui::Label::new(job(s, size, color, if color == p.muted { p.text } else { color })).wrap())
}

// ───────────────────────── pictogrammen ─────────────────────────
#[derive(Clone, Copy, PartialEq)]
pub enum Icon { Check, Cross, Info, Warn, ChevDown, ChevUp, Target, Login, Back, Lock }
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
        Icon::Lock => {
            painter.rect_stroke(Rect::from_min_max(at(0.18, 0.46), at(0.82, 0.90)), r.width() * 0.10, st, StrokeKind::Middle);
            line(&[(0.32, 0.46), (0.32, 0.29), (0.39, 0.17), (0.5, 0.12), (0.61, 0.17), (0.68, 0.29), (0.68, 0.46)]);
        }
    }
}
pub fn icon_ui(ui: &mut Ui, size: f32, ic: Icon, color: Color32) -> Response {
    let (r, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    icon(ui.painter(), r, ic, color, (size / 10.0).clamp(1.4, 2.2));
    resp
}
pub fn spinner(ui: &mut Ui, size: f32) {
    let p = pal(ui.ctx());
    let (r, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    spinner_at(ui, r.center(), size, p.accent, p.line);
}
pub fn spinner_at(ui: &Ui, center: Pos2, size: f32, color: Color32, track: Color32) {
    let w = (size / 10.0).clamp(1.5, 3.0);
    let rad = size / 2.0 - w / 2.0;
    ui.painter().circle_stroke(center, rad, Stroke::new(w, track));
    let t = ui.input(|i| i.time) as f32 * 6.6;
    let pts: Vec<Pos2> = (0..=18).map(|i| { let a = t + i as f32 / 18.0 * std::f32::consts::PI * 0.7; center + vec2(a.cos(), a.sin()) * rad }).collect();
    ui.painter().add(Shape::Path(PathShape::line(pts, PathStroke::new(w, color))));
    ui.ctx().request_repaint();
}

// ───────────────────────── bouwstenen ─────────────────────────
/// Vlak met een haarlijn eromheen. Geen schaduw: de lijn volstaat.
pub fn card<T>(ui: &mut Ui, pad: i8, add: impl FnOnce(&mut Ui) -> T) -> T {
    let p = pal(ui.ctx());
    Frame::new().fill(p.surface).stroke(Stroke::new(1.0, p.line)).corner_radius(CornerRadius::same(R_CARD)).inner_margin(Margin::same(pad))
        .show(ui, |ui| { ui.set_width(ui.available_width()); add(ui) }).inner
}
/// Kader binnen een kaart (lijst, logboek, stappen): een haarlijn, desgewenst licht gevuld.
pub fn inner_frame<T>(ui: &mut Ui, pad: Margin, filled: bool, add: impl FnOnce(&mut Ui) -> T) -> T {
    let p = pal(ui.ctx());
    Frame::new().fill(if filled { p.surface2 } else { Color32::TRANSPARENT }).stroke(Stroke::new(1.0, p.line)).corner_radius(CornerRadius::same(R as u8)).inner_margin(pad)
        .show(ui, |ui| { ui.set_width(ui.available_width()); add(ui) }).inner
}
#[derive(Clone, Copy, PartialEq)]
pub enum Kind { Info, Warn, Bad, Ok }
pub fn kind_color(p: &Pal, kind: Option<Kind>) -> Color32 {
    match kind { Some(Kind::Ok) => p.ok, Some(Kind::Bad) => p.bad, Some(Kind::Warn) => p.warn, Some(Kind::Info) => p.link, None => p.line2 }
}
/// Mededeling: pictogram in de kleur van de soort, tekst (**nadruk** kan) en een haarlijn. Alleen een fout krijgt een tint.
pub fn note(ui: &mut Ui, kind: Kind, s: &str) {
    let p = pal(ui.ctx());
    let ic = match kind { Kind::Info => Icon::Info, Kind::Warn => Icon::Warn, Kind::Bad => Icon::Cross, Kind::Ok => Icon::Check };
    let bad = kind == Kind::Bad;
    Frame::new().fill(if bad { p.bad_soft } else { Color32::TRANSPARENT }).stroke(Stroke::new(1.0, if bad { mix(p.line, p.bad, 0.4) } else { p.line })).corner_radius(CornerRadius::same(R as u8)).inner_margin(Margin::symmetric(12, 10)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            ui.vertical(|ui| { ui.add_space(3.0); icon_ui(ui, 15.0, ic, kind_color(&p, Some(kind))); });
            ui.vertical(|ui| { ui.set_width(ui.available_width()); ui.add(egui::Label::new(job(s, 13.5, p.text, p.text)).wrap()); });
        });
    });
}
#[derive(Clone, Copy, PartialEq)]
pub enum Btn { Primary, Plain, Ghost, Danger }
pub fn button(ui: &mut Ui, label: &str, kind: Btn, big: bool, enabled: bool) -> Response {
    button_ex(ui, label, kind, big, enabled, None, None)
}
/// Knop (32 px hoog, groot 40 px); `width` vult een vaste breedte, `lead` zet een pictogram voor de tekst.
pub fn button_ex(ui: &mut Ui, label: &str, kind: Btn, big: bool, enabled: bool, width: Option<f32>, lead: Option<Icon>) -> Response {
    let p = pal(ui.ctx());
    let font = if big { sb(14.5) } else { sb(13.5) };
    let (pad_x, height) = if big { (18.0, 40.0) } else { (12.0, 32.0) };
    let galley = ui.painter().layout_no_wrap(label.to_owned(), font, Color32::PLACEHOLDER);
    let ic = if lead.is_some() { galley.size().y + 6.0 } else { 0.0 };
    let mut size = vec2(galley.size().x + pad_x * 2.0 + ic, height);
    if let Some(w) = width { size.x = w.max(size.x); }
    let (rect, resp) = ui.allocate_exact_size(size, if enabled { Sense::click() } else { Sense::hover() });
    let h = ui.ctx().animate_bool_with_time(resp.id.with("h"), resp.hovered() && enabled, 0.1);
    let (fill, stroke, fg) = match kind {
        Btn::Primary => (mix(p.accent, p.accent2, h), Color32::TRANSPARENT, on_accent(&p)),
        Btn::Plain => (mix(p.surface, p.surface2, h), mix(p.line2, p.muted, h * 0.6), p.text),
        Btn::Ghost => (mix(Color32::TRANSPARENT, p.accent_soft, h), Color32::TRANSPARENT, mix(p.muted, p.text, h)),
        Btn::Danger => (mix(p.surface, p.bad_soft, h), mix(p.line2, p.bad, h * 0.6), p.bad),
    };
    let op = if enabled { 1.0 } else { 0.4 };
    ui.painter().rect_filled(rect, R, fill.gamma_multiply(op));
    if stroke != Color32::TRANSPARENT { ui.painter().rect_stroke(rect, R, Stroke::new(1.0, stroke.gamma_multiply(op)), StrokeKind::Inside); }
    let x0 = rect.center().x - (galley.size().x + ic) / 2.0;
    if let Some(i) = lead {
        let s = galley.size().y - 3.0;
        icon(ui.painter(), Rect::from_min_size(pos2(x0, rect.center().y - s / 2.0), Vec2::splat(s)), i, fg.gamma_multiply(op), 1.6);
    }
    ui.painter().galley(pos2(x0 + ic, rect.center().y - galley.size().y / 2.0), galley, fg.gamma_multiply(op));
    if resp.hovered() && enabled { ui.ctx().set_cursor_icon(CursorIcon::PointingHand); }
    resp
}
/// Tekstlink.
pub fn link(ui: &mut Ui, label: &str, size: f32) -> Response {
    let p = pal(ui.ctx());
    let galley = ui.painter().layout_no_wrap(label.to_owned(), f(size), Color32::PLACEHOLDER);
    let (rect, resp) = ui.allocate_exact_size(galley.size(), Sense::click());
    ui.painter().galley(rect.min, galley, p.link);
    if resp.hovered() {
        let y = rect.bottom() - 1.0;
        ui.painter().line_segment([pos2(rect.left(), y), pos2(rect.right(), y)], Stroke::new(1.0, p.link));
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    resp
}
/// Klein keuzeknopje ("Hele dag", "Voormiddag", …).
pub fn chip(ui: &mut Ui, label: &str, on: bool) -> Response {
    let p = pal(ui.ctx());
    let galley = ui.painter().layout_no_wrap(label.to_owned(), sb(13.0), Color32::PLACEHOLDER);
    let (rect, resp) = ui.allocate_exact_size(vec2(galley.size().x + 22.0, 28.0), Sense::click());
    let h = ui.ctx().animate_bool_with_time(resp.id.with("h"), resp.hovered(), 0.1);
    let (fill, line, fg) = if on { (p.accent, p.accent, on_accent(&p)) } else { (mix(p.surface, p.surface2, h), mix(p.line2, p.muted, h * 0.6), p.text) };
    ui.painter().rect_filled(rect, R, fill);
    ui.painter().rect_stroke(rect, R, Stroke::new(1.0, line), StrokeKind::Inside);
    ui.painter().galley(rect.center() - galley.size() / 2.0, galley, fg);
    if resp.hovered() { ui.ctx().set_cursor_icon(CursorIcon::PointingHand); }
    resp
}
/// Toestand als gekleurde stip met tekst, op een vaste plaats.
pub fn status_at(painter: &Painter, left_center: Pos2, label: &str, kind: Option<Kind>, p: &Pal) {
    painter.circle_filled(left_center + vec2(4.0, 0.5), 3.5, kind_color(p, kind));
    let col = if kind.is_some() { p.text } else { p.muted };
    let g = painter.layout_no_wrap(label.to_owned(), f(13.0), col);
    painter.galley(pos2(left_center.x + 15.0, left_center.y - g.size().y / 2.0), g, col);
}
/// Toestand als gekleurde stip met tekst.
pub fn badge(ui: &mut Ui, label: &str, kind: Option<Kind>) -> Response {
    let p = pal(ui.ctx());
    let g = ui.painter().layout_no_wrap(label.to_owned(), f(13.0), Color32::PLACEHOLDER);
    let (rect, resp) = ui.allocate_exact_size(vec2(g.size().x + 15.0, g.size().y), Sense::hover());
    status_at(ui.painter(), rect.left_center(), label, kind, &p);
    resp
}
/// Klein kadertje met een woord erin ("aanbevolen"); geeft de breedte terug.
pub fn tag_at(painter: &Painter, left_center: Pos2, label: &str, p: &Pal) -> f32 {
    let g = painter.layout_no_wrap(label.to_owned(), mono(10.5), p.muted);
    let r = Rect::from_min_size(pos2(left_center.x, left_center.y - (g.size().y + 6.0) / 2.0), g.size() + vec2(12.0, 6.0));
    painter.rect_stroke(r, 4.0, Stroke::new(1.0, p.line2), StrokeKind::Inside);
    painter.galley(r.center() - g.size() / 2.0, g, p.muted);
    r.width()
}
/// Rondje met een letter (gebruiker of vriend).
pub fn avatar_at(painter: &Painter, center: Pos2, name: &str, size: f32, p: &Pal) {
    painter.circle_filled(center, size / 2.0, p.surface2);
    painter.circle_stroke(center, size / 2.0 - 0.5, Stroke::new(1.0, p.line2));
    let ch = name.trim().chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_else(|| "?".into());
    let g = painter.layout_no_wrap(ch, sb(size * 0.46), p.text);
    painter.galley(center - g.size() / 2.0, g, p.text);
}
pub fn avatar(ui: &mut Ui, name: &str, size: f32) -> Response {
    let p = pal(ui.ctx());
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    avatar_at(ui.painter(), rect.center(), name, size, &p);
    resp
}
/// Kader van een aanklikbare tegel. Geeft (rechthoek, respons) terug; de inhoud teken je er zelf in.
pub fn tile(ui: &mut Ui, size: Vec2, selected: bool, dim: bool) -> (Rect, Response) {
    let p = pal(ui.ctx());
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let h = ui.ctx().animate_bool_with_time(resp.id.with("h"), resp.hovered(), 0.1);
    let s = ui.ctx().animate_bool_with_time(resp.id.with("s"), selected, 0.1);
    let op = if dim { 0.42 } else { 1.0 };
    let fill = mix(mix(p.surface, p.surface2, h), p.accent_soft, s);
    let line = mix(mix(p.line2, p.muted, h * 0.6), p.accent, s);
    ui.painter().rect_filled(rect, R, fill.gamma_multiply(op));
    ui.painter().rect_stroke(rect, R, Stroke::new(1.0, line.gamma_multiply(op)), StrokeKind::Inside);
    if resp.hovered() { ui.ctx().set_cursor_icon(CursorIcon::PointingHand); }
    (rect, resp)
}
/// Vinkvakje binnen een tegel.
pub fn checkbox_at(ui: &Ui, center: Pos2, on: bool, id: egui::Id) {
    let p = pal(ui.ctx());
    let s = ui.ctx().animate_bool_with_time(id.with("cb"), on, 0.1);
    let r = Rect::from_center_size(center, Vec2::splat(16.0));
    ui.painter().rect_filled(r, 4.0, mix(p.surface, p.accent, s));
    ui.painter().rect_stroke(r, 4.0, Stroke::new(1.0, mix(p.line2, p.accent, s)), StrokeKind::Inside);
    if s > 0.05 { icon(ui.painter(), r.shrink(3.0), Icon::Check, on_accent(&p).gamma_multiply(s), 1.7); }
}
/// Vakje met een volgnummer (stap, plaats in een volgorde). `on` = gevuld.
pub fn num_box(painter: &Painter, center: Pos2, n: usize, on: bool, p: &Pal) {
    let r = Rect::from_center_size(center, Vec2::splat(20.0));
    if on { painter.rect_filled(r, 4.0, p.accent); } else { painter.rect_stroke(r, 4.0, Stroke::new(1.0, p.line2), StrokeKind::Inside); }
    let col = if on { on_accent(p) } else { p.muted };
    let g = painter.layout_no_wrap(n.to_string(), mono(11.5), col);
    painter.galley(r.center() - g.size() / 2.0, g, col);
}
/// Verdeelt de breedte in kolommen van minstens `min_w`.
pub fn grid_cols(avail: f32, min_w: f32, gap: f32) -> (usize, f32) {
    let cols = (((avail + gap) / (min_w + gap)).floor() as usize).max(1);
    (cols, (avail - gap * (cols as f32 - 1.0)) / cols as f32)
}
/// Gecentreerde kolom met een maximale breedte.
pub fn centered<T>(ui: &mut Ui, max_w: f32, add: impl FnOnce(&mut Ui) -> T) -> T {
    let avail = ui.available_width();
    let w = avail.min(max_w);
    let pad = ((avail - w) / 2.0).max(0.0);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.add_space(pad);
        ui.vertical(|ui| { ui.set_width(w); ui.spacing_mut().item_spacing.x = 8.0; add(ui) }).inner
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
    let galley = ui.painter().layout_no_wrap(title.to_owned(), sb(14.0), Color32::PLACEHOLDER);
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), galley.size().y + 14.0), Sense::click());
    if resp.clicked() { *open = !*open; }
    let ir = Rect::from_center_size(pos2(rect.left() + 7.0, rect.center().y), Vec2::splat(12.0));
    icon(ui.painter(), ir, if *open { Icon::ChevUp } else { Icon::ChevDown }, if resp.hovered() { p.text } else { p.muted }, 1.6);
    ui.painter().galley(pos2(rect.left() + 22.0, rect.center().y - galley.size().y / 2.0), galley, p.text);
    if resp.hovered() { ui.ctx().set_cursor_icon(CursorIcon::PointingHand); }
    resp
}
/// Genummerde stap ("1  Open blokmap.com …").
pub fn numbered(ui: &mut Ui, n: usize, add: impl FnOnce(&mut Ui)) {
    let p = pal(ui.ctx());
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 12.0;
        let (r, _) = ui.allocate_exact_size(vec2(20.0, 22.0), Sense::hover());
        num_box(ui.painter(), r.center(), n, false, &p);
        ui.vertical(|ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 4.0;
            ui.spacing_mut().interact_size.y = 0.0;
            add(ui);
        });
    });
}
/// Kopje van een onderdeel: titel en rechts een korte tekst.
pub fn sec_head(ui: &mut Ui, title: &str, right: &str) {
    let p = pal(ui.ctx());
    // Een rij is standaard zo hoog als een knop; hier volstaat de hoogte van de tekst.
    ui.scope(|ui| {
        ui.spacing_mut().interact_size.y = 0.0;
        ui.horizontal(|ui| {
            text(ui, title, bold(15.0), p.text);
            if !right.is_empty() {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| { text(ui, right, f(12.5), p.muted); });
            }
        });
    });
}
/// Inhoud met een marge links en rechts.
pub fn inset<T>(ui: &mut Ui, left: f32, right: f32, add: impl FnOnce(&mut Ui) -> T) -> T {
    let w = (ui.available_width() - left - right).max(50.0);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.add_space(left);
        ui.vertical(|ui| { ui.set_width(w); ui.spacing_mut().item_spacing.x = 8.0; add(ui) }).inner
    }).inner
}
