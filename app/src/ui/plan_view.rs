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
        ui.spacing_mut().item_spacing.y = 16.0;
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
                text(ui, "Vorige reservatie", bold(15.0), p.text);
                ui.add_space(4.0);
                if !last.results.is_empty() { badge(ui, &format!("{ok}/{}", last.results.len()), Some(if ok == last.results.len() { Kind::Ok } else if ok > 0 { Kind::Warn } else { Kind::Bad })); }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if icon_button(ui, Icon::Cross, "Verbergen").clicked() { self.last_dismissed = true; }
                });
            });
            text(ui, &format!("{} · {}", last.cfg.loc_name, cfg_days_text(&last.cfg)), f(13.0), p.muted);
            if let Some(e) = &last.error { note(ui, Kind::Bad, e); }
            if !last.results.is_empty() { results_list(ui, &last.results, ("Niet gelukt", Some(Kind::Bad))); }
        });
    }

    fn sec_days(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        ui.spacing_mut().item_spacing.y = 10.0;
        let cur = self.locations.iter().find(|l| l.id == self.loc).map(loc_label).unwrap_or_else(|| "…".into());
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
        sec_head(ui, "Dagen", "");
        match self.days.clone() {
            None => { spinner(ui, 18.0); }
            Some(Err(e)) => {
                note(ui, Kind::Bad, &e);
                if icon_btn(ui, Icon::Refresh, "Opnieuw proberen", Btn::Plain, true).clicked() { self.load_days(&ctx); }
            }
            Some(Ok(days)) if days.is_empty() => note(ui, Kind::Info, "Geen dagen om te plannen."),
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
                    let resp = if other && !sel { resp.on_hover_text("Opent op een ander moment") } else { resp };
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
                    self.toast("Andere opening: keuze vervangen");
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
        ui.spacing_mut().item_spacing.y = 10.0;
        sec_head(ui, "Blokken", "");
        // Blokken van de eerste dag die op een andere gekozen dag niet bestaan (andere openingsuren).
        let lacks: Vec<String> = sel_days.iter().filter(|x| x.day != d.day && d.slots.iter().any(|s| !x.slots.iter().any(|y| y.label() == s.label()))).map(|x| fmt_day_short(&x.day)).collect();
        if !lacks.is_empty() { note(ui, Kind::Info, &format!("Andere openingsuren op {}.", join_nl(&lacks))); }
        let mut quick: Option<&str> = None;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
            let all = self.slots.len() == d.slots.len();
            let is = |f: &dyn Fn(u32) -> bool| !self.slots.is_empty() && d.slots.iter().all(|s| self.slots.contains(&s.id) == f(hour(s)));
            if chip(ui, "Hele dag", all).clicked() { quick = Some("all"); }
            if chip(ui, "Voormiddag", !all && is(&|h| h < 12)).clicked() { quick = Some("am"); }
            if chip(ui, "Namiddag", !all && is(&|h| (12..17).contains(&h))).clicked() { quick = Some("pm"); }
            if chip(ui, "Avond", !all && is(&|h| h >= 17)).clicked() { quick = Some("ev"); }
            if !self.slots.is_empty() && icon_button(ui, Icon::Cross, "Wissen").clicked() { quick = Some("none"); }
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
    }

    // ───────────────────────── stap 2: extra's ─────────────────────────
    fn step_extra(&mut self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing.y = 16.0;
        if !self.friends.is_empty() { card(ui, 20, |ui| self.sec_friends(ui)); }
        let zones = self.zone_options();
        if zones.len() > 1 { card(ui, 20, |ui| self.sec_zones(ui, &zones)); }
        if self.extra_loading() { spinner(ui, 16.0); }
    }

    fn sec_friends(&mut self, ui: &mut Ui) {
        let p = pal(ui.ctx());
        ui.spacing_mut().item_spacing.y = 10.0;
        let n = self.friend_sel.len();
        sec_head(ui, "Vrienden", &format!("{n}/{MAX_FRIENDS}"));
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
                        else if full { self.toast(format!("Max. {MAX_FRIENDS} vrienden")); }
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
        ui.horizontal(|ui| {
            ui.spacing_mut().interact_size.y = 0.0;
            text(ui, "Zones", bold(15.0), p.text).on_hover_text("In volgorde van voorkeur");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if n > 0 && icon_button(ui, Icon::Cross, "Wissen").clicked() { self.zone_sel.clear(); }
                text(ui, &format!("{n}/{MAX_ZONE_PREFS}"), f(12.5), p.muted);
            });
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
                    if icon_btn(ui, Icon::Expand, "Groter", Btn::Plain, true).clicked() { self.plan_big = true; }
                });
            });
            if let Some(&i) = shown.iter().find(|&&i| Some(self.floors[i].plan.id) == self.floor_tab) {
                let max = vec2(ui.available_width(), 440.0);
                if let Some(id) = floorplan::show(ui, &mut self.floors[i], zones, &all, &sel, max) { clicked = Some(id); }
            }
        } else if self.floors_job.is_some() {
            spinner(ui, 16.0);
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
            self.toast(format!("Max. {MAX_ZONE_PREFS} zones"));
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
                    text(ui, &format!("{}/{MAX_ZONE_PREFS}", sel.len()), f(13.0), p.muted);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if icon_button(ui, Icon::Cross, "Sluiten").clicked() { close = true; }
                    });
                });
                if loading { spinner(ui, 16.0); }
                floorplan::floor_tabs(ui, &self.floors, &shown, &mut self.floor_tab);
                if let Some(&i) = shown.iter().find(|&&i| Some(self.floors[i].plan.id) == self.floor_tab) {
                    clicked = floorplan::show(ui, &mut self.floors[i], &zones, &all, &sel, vec2(w, h));
                }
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

        // ── samenvatting ──
        card(ui, 20, |ui| {
            ui.spacing_mut().item_spacing.y = 12.0;
            let multi = c.days.len() > 1;
            let loc = self.locations.iter().find(|l| l.id == self.loc).map(|l| l.name.clone()).unwrap_or_else(|| format!("Locatie {}", self.loc));
            kv_row(ui, "Locatie", &loc);
            let days = if multi { c.days.iter().map(|(d, n)| if c.uneven { format!("{} ({n})", fmt_day_long(d)) } else { fmt_day_long(d) }).collect::<Vec<_>>().join("\n") } else { fmt_day_long(&c.days[0].0) };
            kv_row(ui, if multi { "Dagen" } else { "Dag" }, &days);
            kv_row(ui, "Blokken", &c.labels.join("  ·  "));
            let fr: Vec<String> = self.friends.iter().filter(|f| self.friend_sel.contains(&f.id)).map(|f| f.name.clone()).collect();
            if !fr.is_empty() { kv_row(ui, "Met", &fr.join(", ")); }
            let zc = self.zone_choice();
            if !zc.is_empty() { kv_row(ui, "Zones", &zc.iter().map(|z| z.name.clone()).collect::<Vec<_>>().join(" → ")); }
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
        if let Some(m) = mode_tiles(ui, self.mode, &format!("start om {}", fmt_hm(c.rf - 10 * 60_000)), "aftelklok") { self.mode = m; }

        // ── test ──
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            let busy = self.draft_job.is_some();
            let tip = "Login, blokken, klok en pc nakijken, met een proefaanvraag. Er wordt niets gereserveerd.";
            if button_ex(ui, if busy { "Testen…" } else { "Testen" }, Btn::Plain, false, !busy && self.submit_job.is_none(), None, Some(Icon::Check)).on_hover_text(tip).clicked() { self.start_draft_check(&ctx, &c); }
            if busy { spinner(ui, 16.0); }
        });
        if let Some(checks) = &self.draft_checks { checklist(ui, checks); }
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
            (0, None) => if self.cur_day.is_some() { "Kies een blok".to_string() } else { "Kies een dag".to_string() },
            (0, Some(c)) => format!("{} · {}", plural(c.days.len(), "dag", "dagen"), plural(c.total, "blok", "blokken")),
            (1, _) => {
                let (nf, nz) = (self.friend_sel.len(), self.zone_choice().len());
                if nf + nz == 0 { String::new() } else {
                    let mut v = Vec::new();
                    if nf > 0 { v.push(plural(nf, "vriend", "vrienden")); }
                    if nz > 0 { v.push(plural(nz, "zone", "zones")); }
                    v.join(" · ")
                }
            }
            (_, Some(c)) => fmt_when_short(c.rf),
            _ => String::new(),
        };
        let (label, lead, enabled) = match step {
            0 => ("Verder", Icon::Next, choice.is_some()),
            1 => (if self.friend_sel.is_empty() && self.zone_choice().is_empty() { "Overslaan" } else { "Verder" }, Icon::Next, choice.is_some()),
            _ => (if busy { "Bezig…" } else if self.submit_err.is_some() { "Opnieuw" } else if self.mode == Mode::Auto { "Plannen" } else { "Start" }, if self.mode == Mode::Auto { Icon::Clock } else { Icon::Play }, choice.is_some() && !busy),
        };
        let (mut next, mut back) = (false, false);
        ui.scope_builder(UiBuilder::new().max_rect(inner).layout(Layout::left_to_right(Align::Center)), |ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            if step > 0 && icon_btn(ui, Icon::Back, "Terug", Btn::Ghost, !busy).clicked() { back = true; }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 14.0;
                if button_ex(ui, label, Btn::Primary, true, enabled, Some(130.0), Some(lead)).clicked() { next = true; }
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
/// Regel in de samenvatting: naam links, waarde rechts.
fn kv_row(ui: &mut Ui, label: &str, value: &str) {
    let p = pal(ui.ctx());
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        let (lab, _) = ui.allocate_exact_size(vec2(KV_W, 21.0), egui::Sense::hover());
        ui.painter().text(lab.left_center(), Align2::LEFT_CENTER, label, f(13.0), p.muted);
        ui.vertical(|ui| { ui.set_width(ui.available_width()); para(ui, value, 14.0, p.text); });
    });
}

/// De twee keuzetegels "Automatisch" en "In dit venster", naast elkaar als het past: pictogram, naam en één woordje.
fn mode_tiles(ui: &mut Ui, mode: Mode, auto_desc: &str, wait_desc: &str) -> Option<Mode> {
    let p = pal(ui.ctx());
    let avail = ui.available_width();
    let side = avail >= 520.0;
    let w = if side { (avail - 10.0) / 2.0 } else { avail };
    let mut pick = None;
    let mut one = |ui: &mut Ui, sel: bool, ic: Icon, title: &str, desc: &str, tip: &str, m: Mode| {
        let (r, resp) = tile(ui, vec2(w, 60.0), sel, false);
        let c = pos2(r.left() + 20.0, r.center().y);
        ui.painter().circle_stroke(c, 7.5, Stroke::new(1.0, if sel { p.accent } else { p.line2 }));
        if sel { ui.painter().circle_filled(c, 4.0, p.accent); }
        icon(ui.painter(), Rect::from_center_size(pos2(r.left() + 50.0, r.center().y), Vec2::splat(20.0)), ic, if sel { p.text } else { p.muted }, 1.6);
        ui.painter().text(pos2(r.left() + 72.0, r.center().y - 9.0), Align2::LEFT_CENTER, title, sb(14.0), p.text);
        ui.painter().text(pos2(r.left() + 72.0, r.center().y + 10.0), Align2::LEFT_CENTER, desc, f(12.5), p.muted);
        if resp.on_hover_text(tip).clicked() { pick = Some(m); }
    };
    let auto_tip = "Een Windows-taak start de app 10 minuten vooraf. Venster mag dicht; pc aan en aan de stroom.";
    let wait_tip = "Laat dit venster open (minimaliseren mag); pc aan en aan de stroom.";
    let mut both = |ui: &mut Ui| {
        one(ui, mode == Mode::Auto, Icon::Clock, "Automatisch", auto_desc, auto_tip, Mode::Auto);
        one(ui, mode == Mode::Wait, Icon::Monitor, "In dit venster", wait_desc, wait_tip, Mode::Wait);
    };
    if side { ui.horizontal(|ui| { ui.spacing_mut().item_spacing.x = 10.0; both(ui); }); } else { both(ui); }
    pick
}
