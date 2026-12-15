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
pub enum Icon { Check, Cross, Info, Warn, ChevDown, ChevUp, Target, Login, Logout, Back, Next, Lock, Sun, Moon, GitHub, Refresh, Help, Download, Plus, Trash, Bell, Stop, External, Expand, Folder, Clock, Monitor, Play, Leave }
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
        Icon::Logout => {
            line(&[(0.38, 0.12), (0.20, 0.12), (0.12, 0.20), (0.12, 0.80), (0.20, 0.88), (0.38, 0.88)]);
            line(&[(0.38, 0.5), (0.88, 0.5)]);
            line(&[(0.67, 0.29), (0.88, 0.5), (0.67, 0.71)]);
        }
        Icon::Refresh => {
            // Cirkel met een opening rechtsboven en een pijlpunt aan het einde (met de klok mee).
            let (a0, a1) = (-1.05f32, 4.45f32);
            let pts: Vec<(f32, f32)> = (0..=24).map(|i| { let a = a0 + (a1 - a0) * i as f32 / 24.0; (0.5 + a.cos() * 0.34, 0.5 + a.sin() * 0.34) }).collect();
            line(&pts);
            let (e, d) = ((0.5 + a1.cos() * 0.34, 0.5 + a1.sin() * 0.34), (-a1.sin(), a1.cos()));
            let n = (-d.1, d.0);
            line(&[(e.0 - d.0 * 0.2 + n.0 * 0.13, e.1 - d.1 * 0.2 + n.1 * 0.13), e, (e.0 - d.0 * 0.2 - n.0 * 0.13, e.1 - d.1 * 0.2 - n.1 * 0.13)]);
        }
        Icon::Back => { line(&[(0.82, 0.5), (0.2, 0.5)]); line(&[(0.45, 0.25), (0.2, 0.5), (0.45, 0.75)]); }
        Icon::Next => { line(&[(0.18, 0.5), (0.8, 0.5)]); line(&[(0.55, 0.25), (0.8, 0.5), (0.55, 0.75)]); }
        Icon::Help => {
            painter.circle_stroke(r.center(), r.width() * 0.42, st);
            line(&[(0.37, 0.40), (0.39, 0.32), (0.45, 0.27), (0.52, 0.26), (0.59, 0.29), (0.63, 0.35), (0.62, 0.42), (0.56, 0.47), (0.51, 0.51), (0.5, 0.58)]);
            painter.circle_filled(at(0.5, 0.71), w * 0.72, color);
        }
        Icon::Download => {
            line(&[(0.5, 0.14), (0.5, 0.62)]);
            line(&[(0.30, 0.43), (0.5, 0.63), (0.70, 0.43)]);
            line(&[(0.16, 0.66), (0.16, 0.86), (0.84, 0.86), (0.84, 0.66)]);
        }
        Icon::Plus => { line(&[(0.5, 0.18), (0.5, 0.82)]); line(&[(0.18, 0.5), (0.82, 0.5)]); }
        Icon::Trash => {
            line(&[(0.14, 0.26), (0.86, 0.26)]);
            line(&[(0.38, 0.26), (0.38, 0.14), (0.62, 0.14), (0.62, 0.26)]);
            line(&[(0.24, 0.26), (0.30, 0.88), (0.70, 0.88), (0.76, 0.26)]);
            line(&[(0.43, 0.42), (0.43, 0.72)]);
            line(&[(0.57, 0.42), (0.57, 0.72)]);
        }
        Icon::Bell => {
            line(&[(0.16, 0.72), (0.26, 0.60), (0.26, 0.44), (0.30, 0.31), (0.40, 0.21), (0.5, 0.18), (0.60, 0.21), (0.70, 0.31), (0.74, 0.44), (0.74, 0.60), (0.84, 0.72), (0.16, 0.72)]);
            line(&[(0.41, 0.80), (0.5, 0.87), (0.59, 0.80)]);
            line(&[(0.5, 0.10), (0.5, 0.18)]);
        }
        Icon::Stop => { painter.rect_stroke(Rect::from_min_max(at(0.24, 0.24), at(0.76, 0.76)), r.width() * 0.08, st, StrokeKind::Middle); }
        Icon::External => {
            line(&[(0.44, 0.18), (0.18, 0.18), (0.18, 0.82), (0.82, 0.82), (0.82, 0.56)]);
            line(&[(0.48, 0.52), (0.84, 0.16)]);
            line(&[(0.58, 0.16), (0.84, 0.16), (0.84, 0.42)]);
        }
        Icon::Expand => {
            line(&[(0.16, 0.40), (0.16, 0.16), (0.40, 0.16)]);
            line(&[(0.60, 0.16), (0.84, 0.16), (0.84, 0.40)]);
            line(&[(0.84, 0.60), (0.84, 0.84), (0.60, 0.84)]);
            line(&[(0.40, 0.84), (0.16, 0.84), (0.16, 0.60)]);
        }
        Icon::Folder => {
            painter.add(Shape::Path(PathShape::closed_line(vec![at(0.12, 0.80), at(0.12, 0.22), at(0.40, 0.22), at(0.49, 0.32), at(0.88, 0.32), at(0.88, 0.80)], PathStroke::new(w, color))));
        }
        Icon::Clock => {
            painter.circle_stroke(r.center(), r.width() * 0.42, st);
            line(&[(0.5, 0.26), (0.5, 0.5), (0.67, 0.60)]);
        }
        Icon::Monitor => {
            painter.rect_stroke(Rect::from_min_max(at(0.10, 0.16), at(0.90, 0.68)), r.width() * 0.06, st, StrokeKind::Middle);
            line(&[(0.5, 0.68), (0.5, 0.84)]);
            line(&[(0.32, 0.85), (0.68, 0.85)]);
        }
        Icon::Play => {
            painter.add(Shape::Path(PathShape::closed_line(vec![at(0.30, 0.18), at(0.82, 0.5), at(0.30, 0.82)], PathStroke::new(w, color))));
        }
        Icon::Leave => {
            // Deur met een pijl naar buiten.
            line(&[(0.56, 0.30), (0.56, 0.14), (0.16, 0.14), (0.16, 0.86), (0.56, 0.86), (0.56, 0.70)]);
            line(&[(0.40, 0.5), (0.88, 0.5)]);
            line(&[(0.70, 0.32), (0.88, 0.5), (0.70, 0.68)]);
        }
        Icon::Lock => {
            painter.rect_stroke(Rect::from_min_max(at(0.18, 0.46), at(0.82, 0.90)), r.width() * 0.10, st, StrokeKind::Middle);
            line(&[(0.32, 0.46), (0.32, 0.29), (0.39, 0.17), (0.5, 0.12), (0.61, 0.17), (0.68, 0.29), (0.68, 0.46)]);
        }
        Icon::Sun => {
            painter.circle_stroke(r.center(), r.width() * 0.19, st);
            for i in 0..8 {
                let a = i as f32 * std::f32::consts::FRAC_PI_4;
                let (s, c) = a.sin_cos();
                line(&[(0.5 + c * 0.32, 0.5 + s * 0.32), (0.5 + c * 0.44, 0.5 + s * 0.44)]);
            }
        }
        Icon::Moon => {
            // Sikkel: de buitenste cirkel min een verschoven cirkel, als één omtrek.
            let (c1, r1) = (vec2(0.5, 0.5), 0.36f32);
            let (c2, r2) = (vec2(0.70, 0.32), 0.30f32);
            let d = (c2 - c1).length();
            let a = (r1 * r1 - r2 * r2 + d * d) / (2.0 * d);
            let h = (r1 * r1 - a * a).max(0.0).sqrt();
            let u = (c2 - c1) / d;
            let m = c1 + u * a;
            let n = vec2(-u.y, u.x);
            let (p1, p2) = (m + n * h, m - n * h);
            let ang = |c: Vec2, q: Vec2| (q.y - c.y).atan2(q.x - c.x);
            let tau = std::f32::consts::TAU;
            // Boog van q1 naar q2 op cirkel (c, rad): de richting waarvan het midden `keep` voldoet.
            let arc = |c: Vec2, rad: f32, q1: Vec2, q2: Vec2, keep: &dyn Fn(Vec2) -> bool| -> Vec<Vec2> {
                let (s, e) = (ang(c, q1), ang(c, q2));
                let mut fwd = e - s;
                if fwd < 0.0 { fwd += tau; }
                let span = if keep(c + vec2((s + fwd / 2.0).cos(), (s + fwd / 2.0).sin()) * rad) { fwd } else { fwd - tau };
                (0..=24).map(|i| { let t = s + span * i as f32 / 24.0; c + vec2(t.cos(), t.sin()) * rad }).collect()
            };
            let outer = arc(c1, r1, p1, p2, &|q| (q - c2).length() > r2);
            let inner = arc(c2, r2, p2, p1, &|q| (q - c1).length() < r1);
            let pts: Vec<Pos2> = outer.iter().chain(inner.iter().skip(1).take(23)).map(|q| at(q.x, q.y)).collect();
            painter.add(Shape::Path(PathShape::closed_line(pts, PathStroke::new(w, color))));
        }
        Icon::GitHub => {
            if let Some(tex) = github_texture(painter.ctx()) {
                painter.image(tex.id(), r, Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), color);
            }
        }
    }
}

/// Het officiële GitHub-logo (de octocat), als SVG-pad op 16×16.
const GITHUB_MARK: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" width="16" height="16"><path fill="#ffffff" d="M8 0c4.42 0 8 3.58 8 8a8.013 8.013 0 0 1-5.45 7.59c-.4.08-.55-.17-.55-.38 0-.27.01-1.13.01-2.2 0-.75-.25-1.23-.54-1.48 1.78-.2 3.65-.88 3.65-3.95 0-.88-.31-1.59-.82-2.15.08-.2.36-1.02-.08-2.12 0 0-.67-.22-2.2.82-.64-.18-1.32-.27-2-.27-.68 0-1.36.09-2 .27-1.53-1.03-2.2-.82-2.2-.82-.44 1.1-.16 1.92-.08 2.12-.51.56-.82 1.28-.82 2.15 0 3.06 1.86 3.75 3.64 3.95-.23.2-.44.55-.51 1.07-.46.21-1.61.55-2.33-.66-.15-.24-.6-.83-1.23-.82-.67.01-.27.38.01.53.34.19.73.9.82 1.13.16.45.68 1.31 2.69.94 0 .67.01 1.3.01 1.49 0 .21-.15.45-.55.38A7.995 7.995 0 0 1 0 8c0-4.42 3.58-8 8-8Z"/></svg>"##;
/// Het GitHub-logo als witte textuur (één keer omgezet met resvg); getekend met een kleur uit het palet erover.
fn github_texture(ctx: &Context) -> Option<egui::TextureHandle> {
    let id = egui::Id::unique("github-mark");
    if let Some(t) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(id)) { return Some(t); }
    let tree = resvg::usvg::Tree::from_str(GITHUB_MARK, &resvg::usvg::Options::default(), &resvg::usvg::Resolvers::default()).ok()?;
    let px = 64u32;
    let mut pix = resvg::tiny_skia::Pixmap::new(px, px)?;
    let k = px as f32 / tree.size().width();
    resvg::render(&tree, resvg::tiny_skia::Transform::from_scale(k, k), &mut pix.as_mut());
    let img = egui::ColorImage::from_rgba_premultiplied([px as usize, px as usize], pix.data());
    let tex = ctx.load_texture("github-mark", img, egui::TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(id, tex.clone()));
    Some(tex)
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
/// (vulling, rand, voorgrond) van een knop, `h` = hoe ver de muis erover is (0..1).
fn btn_colors(p: &Pal, kind: Btn, h: f32) -> (Color32, Color32, Color32) {
    match kind {
        Btn::Primary => (mix(p.accent, p.accent2, h), Color32::TRANSPARENT, on_accent(p)),
        Btn::Plain => (mix(p.surface, p.surface2, h), mix(p.line2, p.muted, h * 0.6), p.text),
        Btn::Ghost => (mix(Color32::TRANSPARENT, p.accent_soft, h), Color32::TRANSPARENT, mix(p.muted, p.text, h)),
        Btn::Danger => (mix(p.surface, p.bad_soft, h), mix(p.line2, p.bad, h * 0.6), p.bad),
    }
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
    let (fill, stroke, fg) = btn_colors(&p, kind, h);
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
/// Aanklikbare regel met een vinkvakje over de volle breedte (keuzelijst in een vraagvenster): links de tekst, rechts
/// een korte toevoeging. De aanroeper zet de waarde om bij `.clicked()`.
pub fn check_row(ui: &mut Ui, on: bool, label: &str, detail: &str) -> Response {
    let p = pal(ui.ctx());
    let (r, resp) = tile(ui, vec2(ui.available_width(), 40.0), on, false);
    checkbox_at(ui, pos2(r.left() + 20.0, r.center().y), on, resp.id);
    let g = ui.painter().layout_no_wrap(label.to_owned(), sb(13.5), p.text);
    let (x, gw) = (r.left() + 38.0, g.size().x);
    ui.painter().galley(pos2(x, r.center().y - g.size().y / 2.0), g, p.text);
    if !detail.is_empty() {
        let clip = Rect::from_min_max(pos2(x + gw + 16.0, r.top()), pos2(r.right() - 12.0, r.bottom()));
        ui.painter().with_clip_rect(clip).text(pos2(clip.right(), r.center().y), egui::Align2::RIGHT_CENTER, detail, f(13.0), p.muted);
    }
    resp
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
#[allow(dead_code)]
pub fn inset<T>(ui: &mut Ui, left: f32, right: f32, add: impl FnOnce(&mut Ui) -> T) -> T {
    let w = (ui.available_width() - left - right).max(50.0);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.add_space(left);
        ui.vertical(|ui| { ui.set_width(w); ui.spacing_mut().item_spacing.x = 8.0; add(ui) }).inner
    }).inner
}

// ───────────────────────── stappen en keuzes ─────────────────────────
/// Knop met alleen een pictogram (32×32, zonder rand) en uitleg als je erover beweegt.
pub fn icon_button(ui: &mut Ui, ic: Icon, tip: &str) -> Response { icon_btn(ui, ic, tip, Btn::Ghost, true) }
/// Knop met alleen een pictogram (32×32) in de stijl van `button`, met uitleg als je erover beweegt.
pub fn icon_btn(ui: &mut Ui, ic: Icon, tip: &str, kind: Btn, enabled: bool) -> Response {
    let p = pal(ui.ctx());
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(32.0), if enabled { Sense::click() } else { Sense::hover() });
    let h = ui.ctx().animate_bool_with_time(resp.id.with("h"), resp.hovered() && enabled, 0.1);
    let (fill, stroke, fg) = btn_colors(&p, kind, h);
    let op = if enabled { 1.0 } else { 0.4 };
    ui.painter().rect_filled(rect, R, fill.gamma_multiply(op));
    if stroke != Color32::TRANSPARENT { ui.painter().rect_stroke(rect, R, Stroke::new(1.0, stroke.gamma_multiply(op)), StrokeKind::Inside); }
    let s = match (ic, kind) { (Icon::GitHub, _) => 17.0, (_, Btn::Ghost) => 18.0, _ => 16.0 };
    icon(ui.painter(), Rect::from_center_size(rect.center(), Vec2::splat(s)), ic, fg.gamma_multiply(op), 1.5);
    if resp.hovered() && enabled { ui.ctx().set_cursor_icon(CursorIcon::PointingHand); }
    resp.on_hover_text(tip)
}
/// Schakelaar met een tekst erachter. De aanroeper zet de waarde om bij `.clicked()`.
pub fn toggle(ui: &mut Ui, on: bool, label: &str) -> Response {
    let p = pal(ui.ctx());
    let galley = ui.painter().layout_no_wrap(label.to_owned(), f(14.0), Color32::PLACEHOLDER);
    let (rect, resp) = ui.allocate_exact_size(vec2(34.0 + 10.0 + galley.size().x, galley.size().y.max(20.0)), Sense::click());
    let t = ui.ctx().animate_bool_with_time(resp.id.with("t"), on, 0.12);
    let h = resp.hovered();
    let track = Rect::from_min_size(pos2(rect.left(), rect.center().y - 10.0), vec2(34.0, 20.0));
    ui.painter().rect_filled(track, 10.0, mix(if h { p.surface2 } else { p.surface }, p.accent, t));
    ui.painter().rect_stroke(track, 10.0, Stroke::new(1.0, mix(if h { p.muted } else { p.line2 }, p.accent, t)), StrokeKind::Inside);
    let knob = pos2(track.left() + 10.0 + 14.0 * t, track.center().y);
    ui.painter().circle_filled(knob, 7.0, mix(p.muted, on_accent(&p), t));
    ui.painter().galley(pos2(track.right() + 10.0, rect.center().y - galley.size().y / 2.0), galley, p.text);
    if h { ui.ctx().set_cursor_icon(CursorIcon::PointingHand); }
    resp
}
/// Gesegmenteerde keuze (tabbladen): geeft de index terug waarop geklikt is. `dots[i]` zet een stipje na de tekst
/// (bv. "loopt nog"); `dots` mag korter zijn dan `labels`.
pub fn segmented(ui: &mut Ui, labels: &[&str], sel: usize, dots: &[bool]) -> Option<usize> {
    let p = pal(ui.ctx());
    let font = sb(13.5);
    let galleys: Vec<_> = labels.iter().map(|l| ui.painter().layout_no_wrap((*l).to_owned(), font.clone(), Color32::PLACEHOLDER)).collect();
    let dot_w = |i: usize| if dots.get(i).copied().unwrap_or(false) { 12.0 } else { 0.0 };
    let widths: Vec<f32> = galleys.iter().enumerate().map(|(i, g)| g.size().x + 28.0 + dot_w(i)).collect();
    let pad = 3.0;
    let (outer, _) = ui.allocate_exact_size(vec2(widths.iter().sum::<f32>() + pad * 2.0, 34.0), Sense::hover());
    ui.painter().rect_filled(outer, R + 1.0, p.surface2);
    ui.painter().rect_stroke(outer, R + 1.0, Stroke::new(1.0, p.line), StrokeKind::Inside);
    let mut x = outer.left() + pad;
    let mut clicked = None;
    for (i, g) in galleys.into_iter().enumerate() {
        let r = Rect::from_min_size(pos2(x, outer.top() + pad), vec2(widths[i], outer.height() - pad * 2.0));
        x += widths[i];
        let resp = ui.interact(r, ui.scope_id().with(("seg", labels[i])), Sense::click());
        let on = i == sel;
        if on {
            ui.painter().rect_filled(r, R - 1.0, p.surface);
            ui.painter().rect_stroke(r, R - 1.0, Stroke::new(1.0, p.line2), StrokeKind::Inside);
        } else if resp.hovered() {
            ui.painter().rect_filled(r, R - 1.0, p.accent_soft);
        }
        let col = if on || resp.hovered() { p.text } else { p.muted };
        let gx = r.center().x - (g.size().x + dot_w(i)) / 2.0;
        let gy = r.center().y - g.size().y / 2.0;
        if dot_w(i) > 0.0 { ui.painter().circle_filled(pos2(gx + g.size().x + 8.0, r.center().y), 3.0, p.ok); }
        ui.painter().galley(pos2(gx, gy), g, col);
        if resp.hovered() && !on { ui.ctx().set_cursor_icon(CursorIcon::PointingHand); }
        if resp.clicked() && !on { clicked = Some(i); }
    }
    clicked
}
/// Stappenbalk: "1 Waar en wanneer — 2 Extra — 3 Starten". Stappen vóór `cur` zijn klaar (vinkje) en aanklikbaar;
/// `skipped[i]` toont een stap als overgeslagen (niet aanklikbaar). Geeft de aangeklikte stap terug.
pub fn step_indicator(ui: &mut Ui, labels: &[&str], cur: usize, skipped: &[bool]) -> Option<usize> {
    let p = pal(ui.ctx());
    let n = labels.len();
    let galleys: Vec<_> = labels.iter().map(|l| ui.painter().layout_no_wrap((*l).to_owned(), sb(13.5), Color32::PLACEHOLDER)).collect();
    let item_w: Vec<f32> = galleys.iter().map(|g| 22.0 + 8.0 + g.size().x).collect();
    let avail = ui.available_width();
    let gap = ((avail - item_w.iter().sum::<f32>()) / (n.max(2) - 1) as f32).clamp(24.0, 72.0);
    let total = item_w.iter().sum::<f32>() + gap * (n as f32 - 1.0);
    let (outer, _) = ui.allocate_exact_size(vec2(total.min(avail), 28.0), Sense::hover());
    let mut x = outer.left();
    let mut clicked = None;
    for (i, g) in galleys.into_iter().enumerate() {
        let r = Rect::from_min_size(pos2(x, outer.top()), vec2(item_w[i], outer.height()));
        let skip = skipped.get(i).copied().unwrap_or(false);
        let done = i < cur && !skip;
        let can = done;
        let resp = ui.interact(r.expand(4.0), ui.scope_id().with(("step", i)), if can { Sense::click() } else { Sense::hover() });
        let hov = can && resp.hovered();
        let c = pos2(r.left() + 11.0, r.center().y);
        let pt = ui.painter();
        if i == cur {
            pt.circle_filled(c, 11.0, p.accent);
            let t = pt.layout_no_wrap((i + 1).to_string(), mono(12.0), on_accent(&p));
            pt.galley(c - t.size() / 2.0, t, on_accent(&p));
        } else if done {
            pt.circle_filled(c, 11.0, if hov { p.surface2 } else { p.accent_soft });
            pt.circle_stroke(c, 10.5, Stroke::new(1.0, if hov { p.muted } else { p.line2 }));
            icon(pt, Rect::from_center_size(c, Vec2::splat(11.0)), Icon::Check, p.text, 1.6);
        } else {
            pt.circle_stroke(c, 10.5, Stroke::new(1.0, p.line2));
            if skip { pt.line_segment([c - vec2(4.0, 0.0), c + vec2(4.0, 0.0)], Stroke::new(1.4, p.muted)); }
            else {
                let t = pt.layout_no_wrap((i + 1).to_string(), mono(12.0), p.muted);
                pt.galley(c - t.size() / 2.0, t, p.muted);
            }
        }
        let col = if i == cur || hov { p.text } else if done { mix(p.muted, p.text, 0.5) } else { p.muted };
        let gy = r.center().y - g.size().y / 2.0;
        let gw = g.size().x;
        pt.galley(pos2(r.left() + 30.0, gy), g, col);
        if hov {
            let y = gy + 18.0;
            pt.line_segment([pos2(r.left() + 30.0, y), pos2(r.left() + 30.0 + gw, y)], Stroke::new(1.0, p.line2));
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        if i + 1 < n {
            let y = outer.center().y;
            let (a, b) = (r.right() + 10.0, r.right() + gap - 10.0);
            if b > a { ui.painter().line_segment([pos2(a, y), pos2(b, y)], Stroke::new(1.0, if i < cur { p.line2 } else { p.line })); }
        }
        if skip { resp.clone().on_hover_text("Niets om te kiezen voor deze locatie"); }
        if can && resp.clicked() { clicked = Some(i); }
        x += item_w[i] + gap;
    }
    clicked
}
