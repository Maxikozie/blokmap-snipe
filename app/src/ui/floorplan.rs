//! Het grondplan van een locatie: de tekening van Blokmap met de zones erop, zodat je ziet waar een zone ligt
//! en je voorkeur op het plan zelf kan aanklikken. Werkt voor elke locatie met een grondplan op Blokmap.
use super::theme::*;
use crate::api::{self, GroundPlan, Zone};
use egui::epaint::{Mesh, PathShape, TextShape};
use egui::{pos2, vec2, Color32, ColorImage, Pos2, Rect, Sense, Stroke, StrokeKind, TextureFilter, TextureHandle, TextureOptions, Ui, Vec2};
use std::sync::LazyLock;

/// Langste zijde van het beeld waarin een tekening wordt omgezet (in pixels).
const RASTER: f32 = 1600.0;

/// Een verdieping, klaar om te tonen.
pub struct Floor {
    pub plan: GroundPlan,
    img: Option<ColorImage>,
    /// (donker thema?, textuur)
    tex: Option<(bool, TextureHandle)>,
}

/// Haalt de grondplannen en hun tekeningen op en zet ze om in een beeld. Draait in de achtergrond.
/// Een tekening die niet lukt, laat gewoon de zones zonder muren zien.
pub fn load(loc: i64) -> Vec<Floor> {
    let plans: Vec<GroundPlan> = api::get_ground_plans(loc).unwrap_or_default().into_iter().filter(|p| !p.areas.is_empty()).collect();
    std::thread::scope(|s| {
        let jobs: Vec<_> = plans.into_iter().map(|plan| s.spawn(move || {
            let img = match api::get_plan_svg(loc, plan.id) {
                Ok(svg) => raster(&svg, plan.width, plan.height),
                Err(e) => { crate::util::log(format!("grondplan {} niet geladen: {}", plan.id, e.msg())); None }
            };
            Floor { plan, img, tex: None }
        })).collect();
        jobs.into_iter().filter_map(|j| j.join().ok()).collect()
    })
}

/// Zet de SVG om in een beeld van de afmetingen van het plan, zoals de site: passend en gecentreerd.
fn raster(svg: &str, w: f32, h: f32) -> Option<ColorImage> {
    static FONTS: LazyLock<resvg::usvg::FontdbResolver> = LazyLock::new(resvg::usvg::FontdbResolver::system);
    let opt = resvg::usvg::Options { font_family: "Arial".into(), ..Default::default() };
    let res = resvg::usvg::Resolvers { font: &*FONTS, ..Default::default() };
    let tree = match resvg::usvg::Tree::from_str(svg, &opt, &res) {
        Ok(t) => t,
        Err(e) => { crate::util::log(format!("grondplan kon niet gelezen worden: {e}")); return None; }
    };
    let k = RASTER / w.max(h);
    let (pw, ph) = ((w * k).round().max(1.0) as u32, (h * k).round().max(1.0) as u32);
    let mut pix = resvg::tiny_skia::Pixmap::new(pw, ph)?;
    let ts = tree.size();
    let s = (w / ts.width()).min(h / ts.height());
    let (ox, oy) = ((w - ts.width() * s) / 2.0, (h - ts.height() * s) / 2.0);
    resvg::render(&tree, resvg::tiny_skia::Transform::from_row(s * k, 0.0, 0.0, s * k, ox * k, oy * k), &mut pix.as_mut());
    Some(ColorImage::from_rgba_premultiplied([pw as usize, ph as usize], pix.data()))
}

/// Welke verdieping je standaard ziet: die met je eerste keuze, anders die met de meeste kiesbare zones.
pub fn default_floor(floors: &[Floor], choosable: &[Zone], sel: &[i64]) -> Option<i64> {
    let on = |f: &Floor, id: i64| f.plan.areas.iter().any(|a| a.zone_id == id);
    sel.iter().find_map(|id| floors.iter().find(|f| on(f, *id)).map(|f| f.plan.id))
        .or_else(|| floors.iter().max_by_key(|f| choosable.iter().filter(|z| on(f, z.id)).count()).map(|f| f.plan.id))
}
/// Verdiepingen waarop minstens één zone van deze locatie ligt.
pub fn shown(floors: &[Floor], all: &[Zone]) -> Vec<usize> {
    (0..floors.len()).filter(|i| floors[*i].plan.areas.iter().any(|a| all.iter().any(|z| z.id == a.zone_id))).collect()
}

/// Tekent één verdieping, zo groot als past in `max`. Geeft de zone terug waarop geklikt is (alleen kiesbare).
/// `choosable`: zones die je op je gekozen dag(en) kan kiezen; `all`: alle zones (voor de namen).
pub fn show(ui: &mut Ui, floor: &mut Floor, choosable: &[Zone], all: &[Zone], sel: &[i64], max: Vec2) -> Option<i64> {
    let p = pal(ui.ctx());
    let pad = 12.0;
    let (w, h) = (floor.plan.width, floor.plan.height);
    let s = ((max.x - 2.0 * pad) / w).min((max.y - 2.0 * pad) / h).max(0.01);
    let (outer, resp) = ui.allocate_exact_size(vec2(max.x, h * s + 2.0 * pad), Sense::click());
    let painter = ui.painter_at(outer);
    painter.rect_filled(outer, R, p.surface);
    painter.rect_stroke(outer, R, Stroke::new(1.0, p.line), StrokeKind::Inside);
    let plan_rect = Rect::from_center_size(outer.center(), vec2(w * s, h * s));

    // de tekening (muren): in het donkere thema omgekeerd, en wat zachter dan de zones
    if floor.tex.as_ref().map(|t| t.0) != Some(p.dark) {
        if let Some(img) = &floor.img {
            let mut im = img.clone();
            if p.dark {
                for px in im.pixels_mut().iter_mut() {
                    let a = px.a();
                    *px = Color32::from_rgba_premultiplied(a.saturating_sub(px.r()), a.saturating_sub(px.g()), a.saturating_sub(px.b()), a);
                }
            }
            let opts = TextureOptions { mipmap_mode: Some(TextureFilter::Linear), ..TextureOptions::LINEAR };
            floor.tex = Some((p.dark, ui.ctx().load_texture(format!("grondplan-{}", floor.plan.id), im, opts)));
        }
    }
    if let Some((_, tex)) = &floor.tex {
        painter.image(tex.id(), plan_rect, Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), Color32::from_white_alpha(if p.dark { 150 } else { 120 }));
    }

    let to = |pt: &[f32; 2]| plan_rect.min + vec2(pt[0] * s, pt[1] * s);
    let hover_pos = resp.hover_pos();
    let mut hovered: Option<(i64, bool)> = None;
    for a in &floor.plan.areas {
        let pts: Vec<Pos2> = a.points.iter().map(to).collect();
        if hover_pos.is_some_and(|hp| inside(&pts, hp)) {
            hovered = Some((a.zone_id, choosable.iter().any(|z| z.id == a.zone_id)));
        }
    }
    for a in &floor.plan.areas {
        let Some(zone) = all.iter().find(|z| z.id == a.zone_id) else { continue };
        let pts: Vec<Pos2> = a.points.iter().map(to).collect();
        let ok = choosable.iter().any(|z| z.id == zone.id);
        let rank = sel.iter().position(|id| *id == zone.id).filter(|_| ok);
        let hov = hovered.is_some_and(|(id, _)| id == zone.id) && ok;
        // Zelfde taal als de lijst: gekozen = lichte vulling, inktkader en het nummer van je keuze.
        let (fill, line, width, fg) = match (ok, rank) {
            (false, _) => (p.surface2, p.line, 1.0, p.muted.gamma_multiply(0.7)),
            (true, Some(_)) => (mix(p.surface, p.accent, if p.dark { 0.16 } else { 0.08 }), p.accent, 2.0, p.text),
            (true, None) if hov => (p.accent_soft, p.text, 1.0, p.text),
            (true, None) => (p.surface, mix(p.line2, p.muted, 0.35), 1.0, p.text),
        };
        fill_poly(&painter, &pts, fill);
        painter.add(PathShape::closed_line(pts.clone(), Stroke::new(width, line)));
        label(&painter, &pts, &zone.name, rank, fg, &p);
    }

    let mut clicked = None;
    if let Some((id, ok)) = hovered {
        let zone = all.iter().find(|z| z.id == id);
        if ok { ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand); }
        if let Some(z) = zone {
            let rank = sel.iter().position(|x| *x == id).filter(|_| ok);
            let name = z.name.clone();
            let seats = z.seats;
            resp.clone().on_hover_ui_at_pointer(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                text(ui, &name, sb(13.5), p.text);
                let sub = match (ok, rank) {
                    (false, _) => "Niet te kiezen op je gekozen dag".to_string(),
                    (true, Some(r)) => format!("Je {}e keuze · klik om weg te halen", r + 1),
                    (true, None) => format!("{} · klik om te kiezen", if seats == 1 { "1 plaats".to_string() } else { format!("{seats} plaatsen") }),
                };
                text(ui, &sub, f(12.5), p.muted);
            });
        }
        if ok && resp.clicked() { clicked = Some(id); }
    }
    clicked
}

/// Naam (en plaats in je volgorde) in het vlak, zo groot als past. Past ze liggend niet maar staand wel, dan staand.
fn label(painter: &egui::Painter, pts: &[Pos2], name: &str, rank: Option<usize>, color: Color32, p: &Pal) {
    let bb = Rect::from_points(pts);
    let c = centroid(pts).filter(|c| inside(pts, *c)).unwrap_or(bb.center());
    // ruimte rond het midden: de breedte van het vlak op die hoogte, en de hoogte op die breedte
    let (x0, x1) = span(pts, c, true);
    let (y0, y1) = span(pts, c, false);
    let (bw, bh) = (((x1 - x0) * 0.86).max(0.0), ((y1 - y0) * 0.86).max(0.0));
    let center = pos2((x0 + x1) / 2.0, (y0 + y1) / 2.0);
    // Met een keuze staat er een nummervakje voor de naam; past dat samen niet, dan alleen het vakje.
    let bx = if rank.is_some() { 22.0 } else { 0.0 };
    let g = painter.layout_no_wrap(name.to_string(), sb(12.0), color);
    let (gw, gh) = (g.size().x.max(1.0), g.size().y.max(1.0));
    let flat = (12.0 * (bw - bx) / gw).min(12.0 * bh * 0.95 / gh).min(13.0);
    let tall = (12.0 * (bh - bx) / gw).min(12.0 * bw * 0.95 / gh).min(13.0);
    let (size, rotate) = if flat >= 8.0 || flat >= tall { (flat, false) } else { (tall, true) };
    if size >= 7.5 {
        let g = painter.layout_no_wrap(name.to_string(), sb(size), color);
        let half = g.size() / 2.0;
        if rotate {
            let top = center.y + half.x + bx / 2.0;
            if let Some(r) = rank { num_box(painter, pos2(center.x, top - half.x * 2.0 - 12.0), r + 1, true, p); }
            painter.add(TextShape::new(pos2(center.x - half.y, top), g, color).with_angle(-std::f32::consts::FRAC_PI_2));
        } else {
            let left = center.x - half.x - bx / 2.0;
            if let Some(r) = rank { num_box(painter, pos2(left + 10.0, center.y), r + 1, true, p); }
            painter.add(TextShape::new(pos2(left + bx, center.y - half.y), g, color));
        }
    } else if let Some(r) = rank {
        if bw >= 14.0 && bh >= 14.0 { num_box(painter, center, r + 1, true, p); }
    }
}

/// Binnen de veelhoek? (straal naar rechts tellen)
fn inside(pts: &[Pos2], q: Pos2) -> bool {
    let mut inn = false;
    let n = pts.len();
    for i in 0..n {
        let (a, b) = (pts[i], pts[(i + 1) % n]);
        if (a.y > q.y) != (b.y > q.y) && q.x < a.x + (q.y - a.y) / (b.y - a.y) * (b.x - a.x) { inn = !inn; }
    }
    inn
}
/// Zwaartepunt van de oppervlakte.
fn centroid(pts: &[Pos2]) -> Option<Pos2> {
    let (mut a, mut cx, mut cy) = (0.0f32, 0.0f32, 0.0f32);
    for i in 0..pts.len() {
        let (p0, p1) = (pts[i], pts[(i + 1) % pts.len()]);
        let cr = p0.x * p1.y - p1.x * p0.y;
        a += cr;
        cx += (p0.x + p1.x) * cr;
        cy += (p0.y + p1.y) * cr;
    }
    (a.abs() > 1e-3).then(|| pos2(cx / (3.0 * a), cy / (3.0 * a)))
}
/// Waar een horizontale (of verticale) lijn door `c` de veelhoek binnenkomt en verlaat, rond `c`.
fn span(pts: &[Pos2], c: Pos2, horizontal: bool) -> (f32, f32) {
    // (langs de lijn, dwars op de lijn)
    let ax = |q: Pos2| if horizontal { (q.x, q.y) } else { (q.y, q.x) };
    let (ca, cc) = ax(c);
    let (mut lo, mut hi) = (f32::NEG_INFINITY, f32::INFINITY);
    for i in 0..pts.len() {
        let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
        let ((a1, a2), (b1, b2)) = (ax(a), ax(b));
        if (a2 > cc) == (b2 > cc) { continue; }
        let x = a1 + (cc - a2) / (b2 - a2) * (b1 - a1);
        if x <= ca { lo = lo.max(x) } else { hi = hi.min(x) }
    }
    if lo.is_finite() && hi.is_finite() { (lo, hi) } else { (ca, ca) }
}
/// Vult een (eventueel holle) veelhoek door hem in driehoeken te knippen.
fn fill_poly(painter: &egui::Painter, pts: &[Pos2], color: Color32) {
    let n = pts.len();
    if n < 3 { return; }
    let area: f32 = (0..n).map(|i| { let (a, b) = (pts[i], pts[(i + 1) % n]); a.x * b.y - b.x * a.y }).sum();
    let mut idx: Vec<usize> = if area > 0.0 { (0..n).collect() } else { (0..n).rev().collect() };
    let mut mesh = Mesh::default();
    for q in pts { mesh.colored_vertex(*q, color); }
    let cross = |a: Pos2, b: Pos2, c: Pos2| (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
    let mut guard = 0;
    while idx.len() > 3 && guard < n * n {
        guard += 1;
        let m = idx.len();
        let mut cut = false;
        for i in 0..m {
            let (ia, ib, ic) = (idx[(i + m - 1) % m], idx[i], idx[(i + 1) % m]);
            let (a, b, c) = (pts[ia], pts[ib], pts[ic]);
            if cross(a, b, c) <= 0.0 { continue; } // hol hoekpunt
            let tri = [a, b, c];
            if idx.iter().any(|&j| j != ia && j != ib && j != ic && in_tri(&tri, pts[j])) { continue; }
            mesh.add_triangle(ia as u32, ib as u32, ic as u32);
            idx.remove(i);
            cut = true;
            break;
        }
        if !cut { break; } // vreemde vorm: wat overblijft als waaier vullen
    }
    for i in 1..idx.len().saturating_sub(1) { mesh.add_triangle(idx[0] as u32, idx[i] as u32, idx[i + 1] as u32); }
    painter.add(mesh);
}
fn in_tri(t: &[Pos2; 3], q: Pos2) -> bool {
    let s = |a: Pos2, b: Pos2| (b.x - a.x) * (q.y - a.y) - (b.y - a.y) * (q.x - a.x);
    let (d1, d2, d3) = (s(t[0], t[1]), s(t[1], t[2]), s(t[2], t[0]));
    !((d1 < 0.0 || d2 < 0.0 || d3 < 0.0) && (d1 > 0.0 || d2 > 0.0 || d3 > 0.0))
}
/// Klein knopje om tussen verdiepingen te wisselen; toont alleen iets bij meer dan één.
pub fn floor_tabs(ui: &mut Ui, floors: &[Floor], idx: &[usize], cur: &mut Option<i64>) {
    if idx.len() < 2 { return; }
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        for &i in idx {
            let f = &floors[i];
            let name = if f.plan.name.is_empty() { format!("Plan {}", i + 1) } else { f.plan.name.clone() };
            if chip(ui, &name, *cur == Some(f.plan.id)).clicked() { *cur = Some(f.plan.id); }
        }
    });
}
