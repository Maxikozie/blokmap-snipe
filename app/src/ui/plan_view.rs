//! Scherm 2: kiezen wat je wil reserveren, in drie stappen: waar en wanneer → extra's (vrienden, zones) → starten.
//! Elke stap heeft één hoofdknop, onderaan in een vaste balk. Je keuzes blijven bewaard als je terug gaat.
use super::status_view::{cfg_days_text, checklist, results_list};
use super::theme::*;
use super::{App, Job, Mode};
use super::floorplan;
use crate::api::{DaySlot, Location, UpcomingDay, Zone, MAX_FRIENDS, MAX_ZONE_PREFS};
use crate::backend::{self, Check, Scheduled};
use crate::engine::SavedResult;
use crate::util::*;
use egui::{pos2, vec2, Align, Align2, Color32, Context, CornerRadius, Layout, Margin, Rect, Stroke, StrokeKind, Ui, UiBuilder, Vec2};

/// Breedte van de kolom met de stappen.
const COL: f32 = 820.0;
/// Hoogte van de balk onderaan met de knoppen.
const FOOT_H: f32 = 68.0;
const STEPS: [&str; 3] = ["Waar en wanneer", "Extra's", "Starten"];

/// Wat er nu gekozen is.
pub(super) struct Choice {
    /// (dag, aantal blokken op die dag)
    days: Vec<(String, usize)>,
    labels: Vec<String>,
    rf: i64,
    total: usize,
    uneven: bool,
}
/// Wat `backend::save_config` nodig heeft.
type CfgArgs = (i64, Vec<String>, Vec<i64>, Vec<String>, Vec<String>, Vec<i64>, Vec<String>);
fn loc_label(l: &Location) -> String { if l.city.is_empty() { l.name.clone() } else { format!("{} — {}", l.name, l.city) } }
fn hour(s: &DaySlot) -> u32 { s.start.get(..2).and_then(|h| h.parse().ok()).unwrap_or(0) }
fn plural(n: usize, one: &str, many: &str) -> String { format!("{n} {}", if n == 1 { one } else { many }) }

impl App {
    pub(super) fn choice(&self) -> Option<Choice> {
        let Some(Ok(days)) = &self.days else { return None };
        let first = days.iter().find(|d| Some(&d.day) == self.cur_day.as_ref())?;
        let chosen: Vec<&DaySlot> = first.slots.iter().filter(|s| self.slots.contains(&s.id)).collect();
        if chosen.is_empty() { return None; }
        let labels: Vec<String> = chosen.iter().map(|s| s.label()).collect();
        // Per gekozen dag: hoeveel van de gekozen uren daar bestaan.
        let per: Vec<(String, usize)> = days.iter().filter(|d| self.day_sel.contains(&d.day))
            .map(|d| (d.day.clone(), if d.day == first.day { chosen.len() } else { d.slots.iter().filter(|s| labels.contains(&s.label())).count() }))
            .filter(|(_, n)| *n > 0).collect();
        let total = per.iter().map(|(_, n)| n).sum();
        let uneven = per.iter().any(|(_, n)| *n != chosen.len());
        Some(Choice { rf: parse_iso(&chosen[0].reservable_from).unwrap_or(0), days: per, labels, total, uneven })
    }

    /// De zones waaruit je kan kiezen: die waar je op minstens één gekozen dag kan reserveren.
    fn zone_options(&self) -> Vec<Zone> {
        self.zones.iter().filter(|z| self.day_sel.iter().any(|d| z.usable_on(d))).cloned().collect()
    }
    /// Valt er een zone te kiezen (minstens twee)?
    pub(super) fn has_zone_choice(&self) -> bool { self.zone_options().len() > 1 }
    /// De gekozen voorkeur (in volgorde), beperkt tot wat er te kiezen valt. Bij één zone valt er niets te kiezen.
    fn zone_choice(&self) -> Vec<Zone> {
        let opts = self.zone_options();
        if opts.len() < 2 { return vec![]; }
        self.zone_sel.iter().filter_map(|id| opts.iter().find(|z| z.id == *id).cloned()).take(MAX_ZONE_PREFS).collect()
    }
    /// Worden de vrienden of de zones nog geladen?
    pub(super) fn extra_loading(&self) -> bool { self.friends_job.is_some() || self.zones_job.is_some() || !self.friends_loaded }
    /// Valt er in stap 2 iets te kiezen?
    pub(super) fn has_extra(&self) -> bool { !self.friends.is_empty() || self.has_zone_choice() }
    /// Stap 2 wordt overgeslagen: alles geladen en niets te kiezen.
    fn skip_extra(&self) -> bool { !self.extra_loading() && !self.has_extra() }

    /// Naar een andere stap. Gaat terug naar stap 1 als er (nog) geen geldige keuze is.
    pub(super) fn go_step(&mut self, step: usize) {
        let mut step = step.min(2);
        if step > 0 && self.choice().is_none() { step = 0; }
        if step == 1 && self.skip_extra() { step = if self.plan_step == 2 { 0 } else { 2 }; }
        if step != self.plan_step {
            self.plan_step = step;
            self.plan_scroll_top = true;
            // Een test hoort bij de keuze van toen; na een wijziging opnieuw testen.
            if step != 2 { self.draft_checks = None; }
        }
    }

    pub(super) fn view_plan(&mut self, ui: &mut Ui, body: Rect) {
        // Keuze ondertussen ongeldig geworden (bv. dagen opnieuw geladen)? Dan terug naar stap 1.
        if self.plan_step > 0 && self.choice().is_none() && self.days.is_some() { self.plan_step = 0; }
        if self.plan_step == 1 && self.skip_extra() { self.plan_step = 2; }
        let foot = Rect::from_min_max(pos2(body.left(), body.bottom() - FOOT_H), body.max);
        let content = Rect::from_min_max(body.min, pos2(body.right(), foot.top()));
        ui.scope_builder(UiBuilder::new().max_rect(content), |ui| {
            ui.set_clip_rect(content);
            let mut sa = egui::ScrollArea::vertical().id_salt(("plan-step", self.plan_step)).auto_shrink([false, false]);
            if std::mem::take(&mut self.plan_scroll_top) { sa = sa.vertical_scroll_offset(0.0); }
            sa.show(ui, |ui| {
                let w = (ui.available_width() - 44.0).min(COL);
                ui.add_space(22.0);
                centered(ui, w, |ui| {
                    let skipped = [false, self.skip_extra(), false];
                    if let Some(s) = step_indicator(ui, &STEPS, self.plan_step, &skipped) { self.go_step(s); }
                    ui.add_space(14.0);
                    match self.plan_step {
                        0 => self.step_where(ui),
                        1 => self.step_extra(ui),
                        _ => self.step_start(ui),
                    }
                });
                ui.add_space(28.0);
                if self.dbg("bottom") { ui.scroll_to_cursor(Some(Align::BOTTOM)); } // schermafdruk van het onderste deel
            });
        });
        self.plan_footer(ui, foot);
    }

    // ───────────────────────── stap 1: waar en wanneer ─────────────────────────
    fn step_where(&mut self, ui: &mut Ui) {
        let p = pal(ui.ctx());
        ui.spacing_mut().item_spacing.y = 16.0;
        text(ui, "Wat wil je reserveren?", bold(24.0), p.text);
        if let Some(last) = self.last_shown() { self.last_banner(ui, &last); }
        card(ui, 20, |ui| self.sec_days(ui));
        if self.cur_day.is_some() { card(ui, 20, |ui| self.sec_slots(ui)); }
    }

    fn last_banner(&mut self, ui: &mut Ui, last: &SavedResult) {
        let p = pal(ui.ctx());
        card(ui, 20, |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            let ok = last.results.iter().filter(|r| matches!(r.state.as_deref(), Some("Created" | "Present"))).count();
            ui.horizontal(|ui| {
                text(ui, "Je laatste reservatie", bold(15.0), p.text);
                ui.add_space(4.0);
                if !last.results.is_empty() { badge(ui, &format!("{ok}/{} gelukt", last.results.len()), Some(if ok == last.results.len() { Kind::Ok } else if ok > 0 { Kind::Warn } else { Kind::Bad })); }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if button(ui, "Verbergen", Btn::Ghost, false, true).clicked() { self.last_dismissed = true; }
                });
            });
            para(ui, &format!("{} · {} · afgewerkt {}", last.cfg.loc_name, cfg_days_text(&last.cfg), fmt_when_short(last.at)), 13.0, p.muted);
            if let Some(e) = &last.error { note(ui, Kind::Bad, e); }
            if !last.results.is_empty() { results_list(ui, &last.results, ("Niet gelukt", Some(Kind::Bad))); }
        });
    }

    fn sec_days(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let p = pal(&ctx);
        ui.spacing_mut().item_spacing.y = 10.0;
        sec_head(ui, "Locatie", "");
        let cur = self.locations.iter().find(|l| l.id == self.loc).map(loc_label).unwrap_or_else(|| "Laden…".into());
        let mut pick = None;
        egui::ComboBox::from_id_salt("loc").selected_text(egui::RichText::new(cur).font(f(14.0))).icon(|ui, rect, _, open| icon(ui.painter(), egui::Rect::from_center_size(rect.center(), egui::Vec2::splat(12.0)), if open { Icon::ChevUp } else { Icon::ChevDown }, pal(ui.ctx()).muted, 1.6)).width(ui.available_width().min(480.0)).height(340.0).show_ui(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            for l in &self.locations {
                if ui.selectable_label(l.id == self.loc, egui::RichText::new(loc_label(l)).font(f(14.0))).clicked() { pick = Some(l.id); }
            }
        });
        if let Some(id) = pick.filter(|id| *id != self.loc) {
            self.loc = id;
            self.day_sel.clear();
            self.slots.clear();
            self.zone_sel.clear();
            self.cur_day = None;
            self.load_days(&ctx);
        }
        ui.add_space(8.0);
        hline(ui);
        ui.add_space(8.0);
        let n = self.day_sel.len();
        sec_head_tip(ui, "Dagen", &if n > 1 { format!("{n} dagen gekozen") } else { String::new() },
            "Je ziet enkel dagen waarvan de reservatie **nog moet openen**. Meerdere dagen kiezen kan, als ze op **hetzelfde moment** openen. Een dag die op een ander moment opent, plan je apart.");
        match self.days.clone() {
            None => { ui.horizontal(|ui| { spinner(ui, 18.0); text(ui, "Dagen laden…", f(14.0), p.muted); }); }
            Some(Err(e)) => {
                note(ui, Kind::Bad, &e);
                if button(ui, "Opnieuw proberen", Btn::Plain, false, true).clicked() { self.load_days(&ctx); }
            }
            Some(Ok(days)) if days.is_empty() => note(ui, Kind::Info, "Geen dagen waarvan de reservatie nog moet openen. Kies een andere locatie of probeer later opnieuw."),
            Some(Ok(days)) => self.day_grid(ui, &days),
        }
    }

    fn day_grid(&mut self, ui: &mut Ui, days: &[UpcomingDay]) {
        let p = pal(ui.ctx());
        let gap = 8.0;
        let (cols, w) = grid_cols(ui.available_width(), 148.0, gap);
        let first_rf = days.iter().find(|d| self.day_sel.contains(&d.day)).map(|d| d.rf_ms());
        let mut clicked: Option<&UpcomingDay> = None;
        ui.spacing_mut().item_spacing.y = gap;
        for row in days.chunks(cols) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for d in row {
                    let sel = self.day_sel.contains(&d.day);
                    let other = first_rf.map(|r| r != d.rf_ms()).unwrap_or(false);
                    let (r, resp) = tile(ui, vec2(w, 84.0), sel, other && !sel);
                    let op = if other && !sel { 0.5 } else { 1.0 };
                    let date = parse_day(&d.day);
                    let (wd, dt) = date.map(|x| (wd_long(x).to_string(), format!("{} {}", chrono::Datelike::day(&x), mon_short(x)))).unwrap_or_else(|| (String::new(), d.day.clone()));
                    let pt = ui.painter();
                    pt.text(r.min + vec2(12.0, 10.0), Align2::LEFT_TOP, wd, f(12.5), p.muted.gamma_multiply(op));
                    pt.text(r.min + vec2(12.0, 28.0), Align2::LEFT_TOP, dt, bold(18.0), p.text.gamma_multiply(op));
                    pt.text(r.min + vec2(12.0, 59.0), Align2::LEFT_TOP, format!("opent {}", fmt_when_short(d.rf_ms())), f(11.5), p.muted.gamma_multiply(op));
                    checkbox_at(ui, pos2(r.right() - 20.0, r.top() + 20.0), sel, resp.id);
                    let resp = if other && !sel { resp.on_hover_text("Opent op een ander moment dan je gekozen dag. Aanklikken vervangt je keuze.") } else { resp };
                    if resp.clicked() { clicked = Some(d); }
                }
            });
        }
        if let Some(d) = clicked {
            if self.day_sel.contains(&d.day) {
                self.day_sel.remove(&d.day);
            } else {
                if first_rf.map(|r| r != d.rf_ms()).unwrap_or(false) {
                    self.day_sel.clear();
                    self.toast("Deze dag opent op een ander moment. Die plan je apart, dus je vorige keuze is vervangen.");
                }
                self.day_sel.insert(d.day.clone());
            }
            self.sync_day();
        }
    }

    fn sec_slots(&mut self, ui: &mut Ui) {
        let p = pal(ui.ctx());
        let Some(Ok(days)) = self.days.clone() else { return };
        let Some(d) = days.iter().find(|d| Some(&d.day) == self.cur_day.as_ref()) else { return };
        let sel_days: Vec<&UpcomingDay> = days.iter().filter(|x| self.day_sel.contains(&x.day)).collect();
        let multi = sel_days.len() > 1;
        ui.spacing_mut().item_spacing.y = 10.0;
        sec_head_tip(ui, "Blokken", &format!("{} van {} gekozen", self.slots.len(), d.slots.len()),
            "Elk blok is een **aparte reservatie**. Kies alleen de blokken waarop je echt komt. Kies je meerdere dagen, dan geldt je keuze voor elke gekozen dag.");
        let lead = if multi { format!("Voor elke gekozen dag: {}", join_nl(&sel_days.iter().map(|x| fmt_day_short(&x.day)).collect::<Vec<_>>())) } else { format!("Voor {}", fmt_day_long(&d.day)) };
        text(ui, &lead, f(13.0), p.muted);
        // Blokken van de eerste dag die op een andere gekozen dag niet bestaan (andere openingsuren).
        let lacks: Vec<String> = sel_days.iter().filter(|x| x.day != d.day && d.slots.iter().any(|s| !x.slots.iter().any(|y| y.label() == s.label()))).map(|x| fmt_day_short(&x.day)).collect();
        if !lacks.is_empty() { note(ui, Kind::Info, &format!("Op {} zijn de openingsuren anders. Blokken die daar niet bestaan, vallen voor die dag weg.", join_nl(&lacks))); }
        let mut quick: Option<&str> = None;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
            let all = self.slots.len() == d.slots.len();
            let is = |f: &dyn Fn(u32) -> bool| !self.slots.is_empty() && d.slots.iter().all(|s| self.slots.contains(&s.id) == f(hour(s)));
            if chip(ui, "Hele dag", all).clicked() { quick = Some("all"); }
            if chip(ui, "Voormiddag", !all && is(&|h| h < 12)).clicked() { quick = Some("am"); }
            if chip(ui, "Namiddag", !all && is(&|h| (12..17).contains(&h))).clicked() { quick = Some("pm"); }
            if chip(ui, "Avond", !all && is(&|h| h >= 17)).clicked() { quick = Some("ev"); }
            if !self.slots.is_empty() && link(ui, "Wissen", 13.0).clicked() { quick = Some("none"); }
        });
        if let Some(q) = quick {
            self.slots = d.slots.iter().filter(|s| { let h = hour(s); match q { "all" => true, "am" => h < 12, "pm" => (12..17).contains(&h), "ev" => h >= 17, _ => false } }).map(|s| s.id).collect();
        }
        let gap = 8.0;
        let (cols, w) = grid_cols(ui.available_width(), 138.0, gap);
        ui.spacing_mut().item_spacing.y = gap;
        for row in d.slots.chunks(cols) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for s in row {
                    let sel = self.slots.contains(&s.id);
                    let (r, resp) = tile(ui, vec2(w, 40.0), sel, false);
                    checkbox_at(ui, pos2(r.left() + 20.0, r.center().y), sel, resp.id);
                    ui.painter().text(pos2(r.left() + 38.0, r.center().y), Align2::LEFT_CENTER, format!("{} – {}", s.start, s.end), sb(13.5), p.text);
                    if resp.clicked() { if sel { self.slots.remove(&s.id); } else { self.slots.insert(s.id); } }
                }
            });
        }
        ui.add_space(2.0);
        note(ui, Kind::Warn, "Kom je niet opdagen in een zone met check-in, dan zet Blokmap je op **afwezig**. Kan je toch niet? Annuleer op tijd bij **Mijn reservaties**.");
    }

    // ───────────────────────── stap 2: extra's ─────────────────────────
    fn step_extra(&mut self, ui: &mut Ui) {
        let p = pal(ui.ctx());
        ui.spacing_mut().item_spacing.y = 16.0;
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            text(ui, "Extra's", bold(24.0), p.text);
            text(ui, "Allebei optioneel. Niets nodig? Sla deze stap over.", f(14.0), p.muted);
        });
        if !self.friends.is_empty() { card(ui, 20, |ui| self.sec_friends(ui)); }
        let zones = self.zone_options();
        if zones.len() > 1 { card(ui, 20, |ui| self.sec_zones(ui, &zones)); }
        if self.extra_loading() {
            ui.horizontal(|ui| { spinner(ui, 16.0); text(ui, if self.friends.is_empty() && zones.len() < 2 { "Vrienden en zones laden…" } else { "Nog even laden…" }, f(13.5), p.muted); });
        }
    }

    fn sec_friends(&mut self, ui: &mut Ui) {
        let p = pal(ui.ctx());
        ui.spacing_mut().item_spacing.y = 10.0;
        let n = self.friend_sel.len();
        sec_head_tip(ui, "Samen met vrienden", &if n > 0 { format!("{n} van {MAX_FRIENDS} gekozen") } else { format!("hoogstens {MAX_FRIENDS}") },
            "Je reserveert dan ook voor hen, naast elkaar als het kan. Zij hoeven zelf niet te reserveren en gebruiken deze app dus **niet** ook voor dezelfde blokken. Inchecken doet wel ieder voor zich.");
        let gap = 8.0;
        let (cols, w) = grid_cols(ui.available_width(), 190.0, gap);
        let friends = self.friends.clone();
        ui.spacing_mut().item_spacing.y = gap;
        for row in friends.chunks(cols) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for fr in row {
                    let sel = self.friend_sel.contains(&fr.id);
                    let full = !sel && self.friend_sel.len() >= MAX_FRIENDS;
                    let (r, resp) = tile(ui, vec2(w, 44.0), sel, full);
                    let mut pt = ui.painter().clone();
                    if full { pt.multiply_opacity(0.45); }
                    avatar_at(&pt, pos2(r.left() + 24.0, r.center().y), &fr.name, 24.0, &p);
                    let name = pt.layout(fr.name.clone(), f(14.0), p.text, f32::INFINITY);
                    let clip = Rect::from_min_max(pos2(r.left() + 44.0, r.top()), pos2(r.right() - 36.0, r.bottom()));
                    pt.with_clip_rect(clip).galley(pos2(clip.left(), r.center().y - name.size().y / 2.0), name, p.text);
                    checkbox_at(ui, pos2(r.right() - 20.0, r.center().y), sel, resp.id);
                    if resp.clicked() {
                        if sel { self.friend_sel.remove(&fr.id); }
                        else if full { self.toast(format!("Je kan hoogstens {MAX_FRIENDS} vrienden meenemen, net zoals op Blokmap. Klik er een weg om een andere te kiezen.")); }
                        else { self.friend_sel.insert(fr.id.clone()); }
                    }
                }
            });
        }
    }

    fn sec_zones(&mut self, ui: &mut Ui, zones: &[Zone]) {
        let p = pal(ui.ctx());
        ui.spacing_mut().item_spacing.y = 10.0;
        let sel: Vec<i64> = self.zone_choice().iter().map(|z| z.id).collect();
        let n = sel.len();
        sec_head_tip(ui, "Voorkeur voor een zone", &if n > 0 { format!("{n} van {MAX_ZONE_PREFS} gekozen") } else { format!("hoogstens {MAX_ZONE_PREFS}") },
            &format!("Klik tot {MAX_ZONE_PREFS} zones aan **in volgorde van voorkeur**, op het plan of in de lijst. Blokmap zoekt eerst een plaats in je eerste keuze, dan in de volgende. Zijn ze allemaal vol, dan krijg je een plaats in een andere zone. Kies je niets, dan is elke zone goed. Grijze vlakken kan je op je gekozen dag niet kiezen."));
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            if n > 0 {
                let order: Vec<String> = sel.iter().filter_map(|id| zones.iter().find(|z| z.id == *id)).map(|z| z.name.clone()).collect();
                para(ui, &format!("Jouw volgorde: **{}**", order.join(" → ")), 13.0, p.muted);
                if link(ui, "Wissen", 13.0).clicked() { self.zone_sel.clear(); }
            } else {
                text(ui, "Klik zones aan in volgorde van voorkeur.", f(13.0), p.muted);
            }
        });
        let mut clicked: Option<i64> = None;
        let all = self.zones.clone();
        let shown = floorplan::shown(&self.floors, &all);
        if !shown.is_empty() {
            if !self.floor_tab.is_some_and(|id| shown.iter().any(|&i| self.floors[i].plan.id == id)) {
                self.floor_tab = floorplan::default_floor(&self.floors, zones, &sel);
            }
            ui.horizontal(|ui| {
                floorplan::floor_tabs(ui, &self.floors, &shown, &mut self.floor_tab);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if button(ui, "Groter tonen", Btn::Plain, false, true).clicked() { self.plan_big = true; }
                });
            });
            if let Some(&i) = shown.iter().find(|&&i| Some(self.floors[i].plan.id) == self.floor_tab) {
                let max = vec2(ui.available_width(), 440.0);
                if let Some(id) = floorplan::show(ui, &mut self.floors[i], zones, &all, &sel, max) { clicked = Some(id); }
            }
        } else if self.floors_job.is_some() {
            ui.horizontal(|ui| { spinner(ui, 16.0); text(ui, "Grondplan laden…", f(13.0), p.muted); });
        }
        let full = n >= MAX_ZONE_PREFS;
        let gap = 8.0;
        let (cols, w) = grid_cols(ui.available_width(), 138.0, gap);
        ui.spacing_mut().item_spacing.y = gap;
        for row in zones.chunks(cols) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for z in row {
                    let rank = sel.iter().position(|id| *id == z.id);
                    let (r, resp) = tile(ui, vec2(w, 50.0), rank.is_some(), full && rank.is_none());
                    let op = if full && rank.is_none() { 0.5 } else { 1.0 };
                    let c = pos2(r.left() + 22.0, r.center().y);
                    match rank {
                        Some(i) => num_box(ui.painter(), c, i + 1, true, &p),
                        None => { ui.painter().rect_stroke(Rect::from_center_size(c, Vec2::splat(20.0)), 4.0, Stroke::new(1.0, p.line2.gamma_multiply(op)), StrokeKind::Inside); }
                    }
                    let clip = Rect::from_min_max(pos2(r.left() + 42.0, r.top()), pos2(r.right() - 8.0, r.bottom()));
                    let pt = ui.painter().with_clip_rect(clip);
                    pt.text(pos2(clip.left(), r.center().y - 8.0), Align2::LEFT_CENTER, &z.name, sb(13.5), p.text.gamma_multiply(op));
                    pt.text(pos2(clip.left(), r.center().y + 10.0), Align2::LEFT_CENTER, if z.seats == 1 { "1 plaats".to_string() } else { format!("{} plaatsen", z.seats) }, f(11.5), p.muted.gamma_multiply(op));
                    if resp.clicked() { clicked = Some(z.id); }
                }
            });
        }
        if let Some(id) = clicked { self.click_zone(id); }
    }

    /// Een zone aan- of afklikken (in de lijst of op het grondplan).
    fn click_zone(&mut self, id: i64) {
        let sel: Vec<i64> = self.zone_choice().iter().map(|z| z.id).collect();
        if sel.contains(&id) {
            self.zone_sel.retain(|x| *x != id);
        } else if sel.len() >= MAX_ZONE_PREFS {
            self.toast(format!("Je koos al {MAX_ZONE_PREFS} zones, het maximum. Klik er een weg om een andere te kiezen."));
        } else {
            // Wat niet (meer) te kiezen valt, telt niet mee in de volgorde.
            self.zone_sel = sel;
            self.zone_sel.push(id);
        }
    }

    /// Het grondplan in een groot venster.
    pub(super) fn plan_modal(&mut self, ctx: &Context) {
        let p = pal(ctx);
        let screen = ctx.content_rect();
        let w = (screen.width() - 64.0).min(1100.0);
        let h = (screen.height() - 190.0).max(240.0);
        let zones = self.zone_options();
        let all = self.zones.clone();
        let sel: Vec<i64> = self.zone_choice().iter().map(|z| z.id).collect();
        let shown = floorplan::shown(&self.floors, &all);
        let loading = shown.is_empty() && (self.floors_job.is_some() || self.zones_job.is_some());
        if (shown.is_empty() || zones.len() < 2) && !loading { self.plan_big = false; return; }
        if !self.floor_tab.is_some_and(|id| shown.iter().any(|&i| self.floors[i].plan.id == id)) {
            self.floor_tab = floorplan::default_floor(&self.floors, &zones, &sel);
        }
        let (mut close, mut clicked) = (false, None);
        let r = egui::Modal::new(egui::Id::unique("grondplan-groot"))
            .backdrop_color(Color32::from_black_alpha(if p.dark { 150 } else { 90 }))
            .frame(egui::Frame::new().fill(p.surface).stroke(Stroke::new(1.0, p.line)).corner_radius(CornerRadius::same(R_MODAL)).inner_margin(Margin::same(20)).shadow(float_shadow(&p)))
            .show(ctx, |ui| {
                ui.set_width(w);
                ui.spacing_mut().item_spacing.y = 10.0;
                ui.horizontal(|ui| {
                    text(ui, "Grondplan", bold(18.0), p.text);
                    ui.add_space(8.0);
                    text(ui, &format!("{} van {MAX_ZONE_PREFS} gekozen", sel.len()), f(13.0), p.muted);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if button(ui, "Sluiten", Btn::Plain, false, true).clicked() { close = true; }
                    });
                });
                if loading { ui.horizontal(|ui| { spinner(ui, 16.0); text(ui, "Grondplan laden…", f(13.0), p.muted); }); }
                floorplan::floor_tabs(ui, &self.floors, &shown, &mut self.floor_tab);
                if let Some(&i) = shown.iter().find(|&&i| Some(self.floors[i].plan.id) == self.floor_tab) {
                    clicked = floorplan::show(ui, &mut self.floors[i], &zones, &all, &sel, vec2(w, h));
                }
                let order: Vec<String> = sel.iter().filter_map(|id| all.iter().find(|z| z.id == *id)).map(|z| z.name.clone()).collect();
                para(ui, &if order.is_empty() { "Klik de zones aan in volgorde van voorkeur.".to_string() } else { format!("Jouw volgorde: **{}**", order.join(" → ")) }, 13.0, p.muted);
            });
        if close || r.should_close() { self.plan_big = false; }
        if let Some(id) = clicked { self.click_zone(id); }
    }

    // ───────────────────────── stap 3: starten ─────────────────────────
    fn step_start(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let p = pal(&ctx);
        let Some(c) = self.choice() else { return };
        ui.spacing_mut().item_spacing.y = 16.0;
        text(ui, "Klaar om te plannen", bold(24.0), p.text);

        // ── samenvatting ──
        card(ui, 20, |ui| {
            ui.spacing_mut().item_spacing.y = 12.0;
            let multi = c.days.len() > 1;
            let loc = self.locations.iter().find(|l| l.id == self.loc).map(|l| l.name.clone()).unwrap_or_else(|| format!("Locatie {}", self.loc));
            kv_row(ui, "Locatie", &loc, "");
            let days = if multi { c.days.iter().map(|(d, n)| if c.uneven { format!("{} ({n} blokken)", fmt_day_long(d)) } else { fmt_day_long(d) }).collect::<Vec<_>>().join("\n") } else { fmt_day_long(&c.days[0].0) };
            kv_row(ui, if multi { "Dagen" } else { "Dag" }, &days, "");
            let extra = if multi { format!("{}samen {} reservaties", if c.uneven { "" } else { "elke dag · " }, c.total) } else { plural(c.total, "reservatie", "reservaties") };
            kv_row(ui, "Blokken", &c.labels.join("  ·  "), &extra);
            let fr: Vec<String> = self.friends.iter().filter(|f| self.friend_sel.contains(&f.id)).map(|f| f.name.clone()).collect();
            if !fr.is_empty() { kv_row(ui, "Met", &fr.join(", "), ""); }
            let zc = self.zone_choice();
            if !zc.is_empty() { kv_row(ui, if zc.len() == 1 { "Voorkeurzone" } else { "Voorkeurzones" }, &zc.iter().enumerate().map(|(i, z)| format!("{}. {}", i + 1, z.name)).collect::<Vec<_>>().join("  ·  "), "als er plaats is"); }
            hline(ui);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                ui.set_min_height(28.0);
                let (lab, _) = ui.allocate_exact_size(vec2(KV_W, 20.0), egui::Sense::hover());
                ui.painter().text(lab.left_center(), Align2::LEFT_CENTER, "Reserveert op", f(13.0), p.muted);
                text(ui, &fmt_when(c.rf), bold(18.0), p.text);
            });
        });

        // ── hoe starten ──
        card(ui, 20, |ui| {
            ui.spacing_mut().item_spacing.y = 10.0;
            sec_head_tip(ui, "Hoe moet de app starten?", "",
                "**Automatisch**: een Windows-taak start de app 10 minuten vóór de opening; lukt dat niet, dan probeert Windows het nog een paar keer. **In dit venster wachten**: je ziet een aftelklok en laat het venster open (minimaliseren mag). In beide gevallen houdt de app je pc wakker.");
            let a = format!("Start zichzelf om {}. Je mag dit venster sluiten.", fmt_hm(c.rf - 10 * 60_000));
            let b = "Je ziet een aftelklok. Laat dit venster open.";
            if let Some(m) = mode_tiles(ui, self.mode, &a, b) { self.mode = m; }
            text(ui, "In beide gevallen: laat je pc aan en aan de stroom.", f(12.5), p.muted);
        });

        // ── test ──
        card(ui, 20, |ui| {
            ui.spacing_mut().item_spacing.y = 10.0;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                text(ui, "Staat alles klaar?", bold(15.0), p.text);
                info_tip(ui, "De app kijkt je login, je blokken, de klok en je pc na, en doet een proefaanvraag die Blokmap nog weigert omdat de reservatie niet open is. Er wordt niets gereserveerd.");
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let busy = self.draft_job.is_some();
                    if busy { spinner(ui, 16.0); }
                    let label = if busy { "Testen…" } else if self.draft_checks.is_some() { "Opnieuw testen" } else { "Test of alles klaar staat" };
                    if button(ui, label, Btn::Plain, false, !busy && self.submit_job.is_none()).clicked() { self.start_draft_check(&ctx, &c); }
                });
            });
            if let Some(checks) = &self.draft_checks { checklist(ui, checks); }
        });
        if let Some(e) = self.submit_err.clone() { note(ui, Kind::Bad, &e); }
    }

    /// Bewaart de huidige keuze en test ze (stap 3), zonder te plannen.
    pub(super) fn start_draft_check(&mut self, ctx: &Context, c: &Choice) {
        let (loc, days, slots, fids, fnames, zids, znames) = self.cfg_args(c);
        self.draft_checks = None;
        self.draft_job = Some(Job::spawn(ctx, move || match backend::save_config(loc, &days, &slots, &fids, &fnames, &zids, &znames) {
            Ok(_) => backend::check_draft(),
            Err(e) => vec![Check { ok: false, text: e }],
        }));
    }

    // ───────────────────────── balk onderaan ─────────────────────────
    fn plan_footer(&mut self, ui: &mut Ui, foot: Rect) {
        let ctx = ui.ctx().clone();
        let p = pal(&ctx);
        ui.painter().rect_filled(foot, 0.0, p.surface);
        ui.painter().line_segment([foot.left_top(), foot.right_top()], Stroke::new(1.0, p.line));
        let w = (foot.width() - 44.0).min(COL);
        let inner = Rect::from_center_size(foot.center(), vec2(w, foot.height()));
        let choice = self.choice();
        let step = self.plan_step;
        let busy = self.submit_job.is_some();
        // tekst links: wat je tot nu toe koos
        let summary = match (step, &choice) {
            (0, None) => if self.cur_day.is_some() { "Kies minstens één blok".to_string() } else { "Kies een dag".to_string() },
            (0, Some(c)) => format!("{} · {}", plural(c.days.len(), "dag", "dagen"), plural(c.total, "blok", "blokken")),
            (1, _) => {
                let (nf, nz) = (self.friend_sel.len(), self.zone_choice().len());
                if nf + nz == 0 { "Niets gekozen".into() } else {
                    let mut v = Vec::new();
                    if nf > 0 { v.push(plural(nf, "vriend", "vrienden")); }
                    if nz > 0 { v.push(plural(nz, "zone", "zones")); }
                    v.join(" · ")
                }
            }
            (_, Some(c)) => format!("Reserveert op {}", fmt_when_short(c.rf)),
            _ => String::new(),
        };
        let (label, enabled) = match step {
            0 => ("Verder", choice.is_some()),
            1 => (if self.friend_sel.is_empty() && self.zone_choice().is_empty() { "Overslaan" } else { "Verder" }, choice.is_some()),
            _ => (if busy { "Bezig…" } else if self.submit_err.is_some() { "Opnieuw proberen" } else if self.mode == Mode::Auto { "Reservatie plannen" } else { "Start met wachten" }, choice.is_some() && !busy),
        };
        let (mut next, mut back) = (false, false);
        ui.scope_builder(UiBuilder::new().max_rect(inner).layout(Layout::left_to_right(Align::Center)), |ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            if step > 0 && button_ex(ui, "Terug", Btn::Ghost, false, !busy, None, Some(Icon::Back)).clicked() { back = true; }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 14.0;
                if button_ex(ui, label, Btn::Primary, true, enabled, Some(150.0), None).clicked() { next = true; }
                if busy { spinner(ui, 18.0); }
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    ui.add(egui::Label::new(egui::RichText::new(summary).font(f(13.5)).color(p.muted)).truncate());
                });
            });
        });
        if back { self.go_step(if step == 2 && self.skip_extra() { 0 } else { step.saturating_sub(1) }); }
        if next {
            match step {
                0 => self.go_step(1),
                1 => self.go_step(2),
                _ => if let Some(c) = &choice { self.submit(&ctx, c); },
            }
        }
    }

    fn cfg_args(&self, c: &Choice) -> CfgArgs {
        let days: Vec<String> = c.days.iter().map(|(d, _)| d.clone()).collect();
        let slots: Vec<i64> = self.slots.iter().copied().collect();
        let (fids, fnames): (Vec<String>, Vec<String>) = self.friends.iter().filter(|f| self.friend_sel.contains(&f.id)).map(|f| (f.id.clone(), f.name.clone())).unzip();
        let (zids, znames): (Vec<i64>, Vec<String>) = self.zone_choice().into_iter().map(|z| (z.id, z.name)).unzip();
        (self.loc, days, slots, fids, fnames, zids, znames)
    }

    pub(super) fn submit(&mut self, ctx: &Context, c: &Choice) {
        let (loc, days, slots, fids, fnames, zids, znames) = self.cfg_args(c);
        let mode = self.mode;
        self.submit_err = None;
        self.submit_job = Some(Job::spawn(ctx, move || {
            backend::save_config(loc, &days, &slots, &fids, &fnames, &zids, &znames)?;
            match mode {
                Mode::Auto => backend::schedule(),
                Mode::Wait => backend::wait_here().map(|_| Scheduled::Now),
            }
        }));
    }
}

/// Breedte van de kolom met de namen in de samenvatting.
const KV_W: f32 = 132.0;
/// Regel in de samenvatting: naam links, waarde rechts (eventueel met een kleine toevoeging eronder).
fn kv_row(ui: &mut Ui, label: &str, value: &str, extra: &str) {
    let p = pal(ui.ctx());
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        let (lab, _) = ui.allocate_exact_size(vec2(KV_W, 21.0), egui::Sense::hover());
        ui.painter().text(lab.left_center(), Align2::LEFT_CENTER, label, f(13.0), p.muted);
        ui.vertical(|ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 2.0;
            para(ui, value, 14.0, p.text);
            if !extra.is_empty() { text(ui, extra, f(12.5), p.muted); }
        });
    });
}

/// De twee keuzetegels "Automatisch" en "In dit venster wachten", naast elkaar als het past.
fn mode_tiles(ui: &mut Ui, mode: Mode, auto_desc: &str, wait_desc: &str) -> Option<Mode> {
    let p = pal(ui.ctx());
    let avail = ui.available_width();
    let side = avail >= 520.0;
    let w = if side { (avail - 10.0) / 2.0 } else { avail };
    let ga = ui.painter().layout(auto_desc.to_owned(), f(12.5), p.muted, w - 52.0);
    let gw = ui.painter().layout(wait_desc.to_owned(), f(12.5), p.muted, w - 52.0);
    let h = if side { ga.size().y.max(gw.size().y) + 50.0 } else { 0.0 };
    let mut pick = None;
    let mut one = |ui: &mut Ui, sel: bool, title: &str, tag: Option<&str>, g: std::sync::Arc<egui::Galley>, m: Mode| {
        let (r, resp) = tile(ui, vec2(w, if side { h } else { g.size().y + 50.0 }), sel, false);
        let c = pos2(r.left() + 20.0, r.top() + 22.0);
        ui.painter().circle_stroke(c, 7.5, Stroke::new(1.0, if sel { p.accent } else { p.line2 }));
        if sel { ui.painter().circle_filled(c, 4.0, p.accent); }
        let t = ui.painter().text(pos2(r.left() + 38.0, r.top() + 22.0), Align2::LEFT_CENTER, title, sb(14.0), p.text);
        if let Some(tag) = tag { tag_at(ui.painter(), pos2(t.right() + 8.0, r.top() + 22.0), tag, &p); }
        ui.painter().galley(pos2(r.left() + 38.0, r.top() + 38.0), g, p.muted);
        if resp.clicked() { pick = Some(m); }
    };
    if side {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            one(ui, mode == Mode::Auto, "Automatisch", Some("aanbevolen"), ga, Mode::Auto);
            one(ui, mode == Mode::Wait, "In dit venster wachten", None, gw, Mode::Wait);
        });
    } else {
        one(ui, mode == Mode::Auto, "Automatisch", Some("aanbevolen"), ga, Mode::Auto);
        one(ui, mode == Mode::Wait, "In dit venster wachten", None, gw, Mode::Wait);
    }
    pick
}
