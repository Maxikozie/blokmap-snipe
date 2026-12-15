//! Scherm "Vrije plaatsen": blokken volgen die volzet zijn en een melding krijgen (of meteen reserveren) als er een plaats vrijkomt.
//! Twee toestanden: instellen (wat, wanneer, alleen melden of meteen reserveren) en opvolgen (de watcher loopt of is klaar).
use super::theme::*;
use super::{page, take, App, Job};
use crate::api::{self, Location};
use crate::engine::{self, CfgDay};
use crate::util::*;
use crate::watch::{self, OptDay, OptSlot, WatchCfg, WatchEvent, WatchState, WatchedSlot};
use egui::{pos2, vec2, Align, Align2, Context, Layout, Margin, Rect, Sense, Stroke, StrokeKind, Ui, Vec2};
use std::collections::BTreeSet;
use std::time::{Duration, Instant};

/// Alles wat dit scherm onthoudt.
#[derive(Default)]
pub struct WatchUi {
    /// Gekozen locatie (0 = nog niet ingevuld: dan die van "Reserveren").
    loc: i64,
    opts: Option<Result<Vec<OptDay>, String>>,
    opts_job: Option<Job<(i64, Result<Vec<OptDay>, String>)>>,
    opts_at: Option<Instant>,
    day_sel: BTreeSet<String>,
    slot_sel: BTreeSet<i64>,
    /// Blokken uit de bewaarde keuze die nog aangevinkt moeten worden zodra de lijst er is.
    want: Vec<i64>,
    prefilled: bool,
    /// Kijkvenster: begin ("nu" of een dag + uur) en einde ("tot het laatste blok voorbij is" of een dag + uur).
    from_later: bool,
    from_day: String,
    from_time: String,
    until_custom: bool,
    until_day: String,
    until_time: String,
    auto_book: bool,
    start_job: Option<Job<Result<(), String>>>,
    stop_job: Option<Job<()>>,
    err: Option<String>,
    /// De watcher is klaar, maar de gebruiker wil opnieuw instellen.
    editing: bool,
    show_events: bool,
    /// Alleen voor de tests: de knop "Start met kijken" is al eens vanzelf ingedrukt.
    went: bool,
}

fn loc_label(l: &Location) -> String { if l.city.is_empty() { l.name.clone() } else { format!("{} — {}", l.name, l.city) } }
/// "vandaag · wo 9 dec", "morgen · do 10 dec", "vr 11 dec"
fn day_label(day: &str) -> String {
    let today = today_bxl();
    if day == today { format!("vandaag · {}", fmt_day_short(day)) } else if day == add_days(&today, 1) { format!("morgen · {}", fmt_day_short(day)) } else { fmt_day_short(day) }
}
/// "9:15", "09:15" of "9u15" → (uur, minuut)
fn parse_hm(s: &str) -> Option<(u32, u32)> {
    let s = s.trim().to_lowercase().replace(['u', 'h', '.'], ":");
    let (h, m) = s.split_once(':').unwrap_or((s.as_str(), "0"));
    let (h, m) = (h.trim().parse::<u32>().ok()?, if m.trim().is_empty() { 0 } else { m.trim().parse::<u32>().ok()? });
    (h < 24 && m < 60).then_some((h, m))
}
/// Dag + uur op de klok van Brussel → ms.
fn bxl_to_ms(day: &str, hm: (u32, u32)) -> Option<i64> {
    let naive = parse_day(day)?.and_hms_opt(hm.0, hm.1, 0)?.and_utc().timestamp_millis();
    // Het verschil met UTC hangt af van het moment zelf (zomer- of wintertijd).
    Some(naive - bxl_offset_ms(naive - bxl_offset_ms(naive)))
}
fn blocks(n: usize) -> String { if n == 1 { "1 blok".into() } else { format!("{n} blokken") } }
/// "over 40 s", "over 3 min"
fn in_text(ms: i64) -> String {
    let s = (ms.max(0) + 999) / 1000;
    if s < 90 { format!("over {s} s") } else { format!("over {} min", (s + 30) / 60) }
}

impl App {
    pub(super) fn view_watch(&mut self, ui: &mut Ui, _body: Rect) {
        let ctx = ui.ctx().clone();
        self.watch_pump(&ctx);
        let st = if self.dbg("watchlive") { demo_state(self.dbg("watchbook")) } else { watch::snapshot() };
        let live = (st.running || (st.phase == "done" && st.cfg.is_some())) && !self.watch.editing;
        page(ui, 760.0, |ui| {
            ui.spacing_mut().item_spacing.y = 16.0;
            if live { self.watch_live(ui, &st); } else { self.watch_setup(ui); }
        });
        ctx.request_repaint_after(Duration::from_millis(if live { 500 } else { 2000 }));
    }

    /// Verwerkt wat er in de achtergrond klaar is en laadt wat het scherm nodig heeft.
    fn watch_pump(&mut self, ctx: &Context) {
        if self.watch.loc == 0 { self.watch.loc = self.loc; }
        if !self.watch.prefilled {
            // De keuze van de vorige keer staat al klaar.
            self.watch.prefilled = true;
            if let Some(c) = watch::load_cfg() {
                if c.loc > 0 { self.watch.loc = c.loc; }
                self.watch.auto_book = c.auto_book;
                self.watch.want = c.days.iter().flat_map(|d| d.slot_ids.iter().copied()).collect();
            }
        }
        if self.locations.is_empty() && self.loc_job.is_none() { self.loc_job = Some(Job::spawn(ctx, api::get_locations)); }
        if let Some((loc, r)) = take(&mut self.watch.opts_job) {
            if loc == self.watch.loc {
                if let Ok(days) = &r {
                    let can = |id: &i64| days.iter().flat_map(|d| d.slots.iter()).any(|s| s.id == *id && !s.mine);
                    self.watch.slot_sel.retain(|id| can(id));
                    for id in std::mem::take(&mut self.watch.want) { if can(&id) { self.watch.slot_sel.insert(id); } }
                    let chosen: Vec<String> = days.iter().filter(|d| d.slots.iter().any(|s| self.watch.slot_sel.contains(&s.id))).map(|d| d.day.clone()).collect();
                    self.watch.day_sel.retain(|d| days.iter().any(|x| &x.day == d));
                    self.watch.day_sel.extend(chosen);
                    // Maar één dag: die staat meteen open.
                    if days.len() == 1 { self.watch.day_sel.insert(days[0].day.clone()); }
                }
                if self.dbg("watchpick") && self.watch.slot_sel.is_empty() {
                    // Schermafdruk: de tweede dag met zijn volzette blokken aangevinkt.
                    if let Some(d) = r.as_ref().ok().and_then(|days| days.iter().rev().find(|d| d.slots.iter().any(|s| s.full() && !s.mine))) {
                        self.watch.day_sel.insert(d.day.clone());
                        self.watch.slot_sel.extend(d.slots.iter().filter(|s| s.full() && !s.mine).take(4).map(|s| s.id));
                        self.watch.auto_book = self.dbg("watchbook");
                    }
                }
                self.watch.opts = Some(r);
                self.watch.opts_at = Some(Instant::now());
            }
        }
        // De bezetting verandert: af en toe opnieuw ophalen zolang je aan het instellen bent.
        let stale = self.watch.opts_at.map(|t| t.elapsed() > Duration::from_secs(90)).unwrap_or(true);
        if stale && self.watch.opts_job.is_none() && !watch::running() { self.watch_load(ctx, false); }
        if let Some(r) = take(&mut self.watch.start_job) {
            match r {
                Ok(()) => { self.watch.err = None; self.watch.editing = false; self.toast("De app kijkt nu naar vrije plaatsen."); }
                Err(e) => self.watch.err = Some(e),
            }
        }
        if take(&mut self.watch.stop_job).is_some() { self.watch.opts_at = None; self.toast("Gestopt met kijken."); }
    }
    /// Opent "Vrije plaatsen" met deze locatie en precies deze blokken (dag, blok-id) aangevinkt, bv. de blokken die
    /// bij het reserveren niet lukten. Starten doe je zelf. Kijkt de app al, dan eerst dat stoppen.
    pub(super) fn watch_follow(&mut self, ctx: &Context, loc: i64, blocks: &[(String, i64)]) {
        self.tab = super::Tab::Watch;
        if watch::running() { self.toast("Er wordt al gekeken naar vrije plaatsen. Stop dat eerst om deze blokken te volgen."); return; }
        let w = &mut self.watch;
        w.loc = loc;
        w.prefilled = true;
        w.day_sel = blocks.iter().map(|(d, _)| d.clone()).collect();
        w.slot_sel.clear();
        w.want = blocks.iter().map(|(_, id)| *id).collect();
        w.auto_book = false;
        w.editing = true;
        w.err = None;
        self.watch_load(ctx, true);
    }
    fn watch_load(&mut self, ctx: &Context, clear: bool) {
        let loc = self.watch.loc;
        if clear { self.watch.opts = None; }
        self.watch.opts_at = Some(Instant::now());
        let demo = self.dbg("watchdemo");
        self.watch.opts_job = Some(Job::spawn(ctx, move || (loc, if demo { Ok(demo_options()) } else { watch::options(loc).map_err(|e| e.msg()) })));
    }

    // ───────────────────────── instellen ─────────────────────────
    fn watch_setup(&mut self, ui: &mut Ui) {
        let p = pal(ui.ctx());
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            text(ui, "Vrije plaatsen", bold(24.0), p.text);
            para(ui, "Volzet? Kies de blokken die je wil. De app meldt het zodra er een plaats vrijkomt.", 14.0, p.muted);
        });
        card(ui, 20, |ui| self.watch_sec_what(ui));
        card(ui, 20, |ui| self.watch_sec_start(ui));
    }

    /// De gekozen blokken, in volgorde van tijd.
    fn watch_chosen(&self) -> Vec<(String, OptSlot)> {
        let Some(Ok(days)) = &self.watch.opts else { return vec![] };
        days.iter().flat_map(|d| d.slots.iter().filter(|s| self.watch.slot_sel.contains(&s.id) && !s.mine).map(|s| (d.day.clone(), s.clone()))).collect()
    }

    fn watch_sec_what(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let p = pal(&ctx);
        ui.spacing_mut().item_spacing.y = 10.0;
        sec_head(ui, "Locatie", "");
        let cur = self.locations.iter().find(|l| l.id == self.watch.loc).map(loc_label).unwrap_or_else(|| "Laden…".into());
        let mut pick = None;
        egui::ComboBox::from_id_salt("watch-loc").selected_text(egui::RichText::new(cur).font(f(14.0)))
            .icon(|ui, rect, _, open| icon(ui.painter(), Rect::from_center_size(rect.center(), Vec2::splat(12.0)), if open { Icon::ChevUp } else { Icon::ChevDown }, pal(ui.ctx()).muted, 1.6))
            .width(ui.available_width().min(480.0)).height(340.0).show_ui(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                for l in &self.locations {
                    if ui.selectable_label(l.id == self.watch.loc, egui::RichText::new(loc_label(l)).font(f(14.0))).clicked() { pick = Some(l.id); }
                }
            });
        if let Some(id) = pick.filter(|id| *id != self.watch.loc) {
            self.watch.loc = id;
            self.watch.day_sel.clear();
            self.watch.slot_sel.clear();
            self.watch_load(&ctx, true);
        }
        ui.add_space(8.0);
        hline(ui);
        ui.add_space(8.0);
        let days = match self.watch.opts.clone() {
            None => { ui.horizontal(|ui| { spinner(ui, 18.0); text(ui, "Blokken laden…", f(14.0), p.muted); }); return; }
            Some(Err(e)) => {
                note(ui, Kind::Bad, &e);
                if button(ui, "Opnieuw proberen", Btn::Plain, false, self.watch.opts_job.is_none()).clicked() { self.watch_load(&ctx, true); }
                return;
            }
            Some(Ok(d)) => d,
        };
        if days.is_empty() {
            note(ui, Kind::Info, "Voor deze locatie is er nu geen dag waarvan de reservatie al open is. Een dag die nog moet openen, plan je bij **Reserveren**.");
            return;
        }
        let n = self.watch.slot_sel.len();
        sec_head_tip(ui, "Dagen en blokken", &if n > 0 { format!("{} gekozen", blocks(n)) } else { String::new() },
            "Je ziet de dagen waarvan de reservatie al open is. De cijfers komen van Blokmap en worden hier af en toe ververst. Een dag die nog moet openen, plan je bij **Reserveren**.");
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
            for d in &days {
                let on = self.watch.day_sel.contains(&d.day);
                if chip(ui, &day_label(&d.day), on).clicked() {
                    if on {
                        self.watch.day_sel.remove(&d.day);
                        for s in &d.slots { self.watch.slot_sel.remove(&s.id); }
                    } else {
                        self.watch.day_sel.insert(d.day.clone());
                    }
                }
            }
        });
        if self.watch.day_sel.is_empty() { text(ui, "Kies een dag om de blokken te zien.", f(13.0), p.muted); }
        for d in &days {
            if self.watch.day_sel.contains(&d.day) { self.watch_day(ui, d); }
        }
    }

    /// De blokken van één dag, met hun bezetting.
    fn watch_day(&mut self, ui: &mut Ui, d: &OptDay) {
        let p = pal(ui.ctx());
        let full: Vec<i64> = d.slots.iter().filter(|s| s.full() && !s.mine).map(|s| s.id).collect();
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            eyebrow(ui, &fmt_day_long(&d.day));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 14.0;
                if d.slots.iter().any(|s| self.watch.slot_sel.contains(&s.id)) && link(ui, "Wissen", 13.0).clicked() {
                    for s in &d.slots { self.watch.slot_sel.remove(&s.id); }
                }
                if !full.is_empty() && link(ui, &format!("Alle volzette ({})", full.len()), 13.0).clicked() { self.watch.slot_sel.extend(full.iter().copied()); }
            });
        });
        let gap = 8.0;
        let (cols, w) = grid_cols(ui.available_width(), 150.0, gap);
        for row in d.slots.chunks(cols) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for s in row {
                    let sel = self.watch.slot_sel.contains(&s.id) && !s.mine;
                    let (r, resp) = tile(ui, vec2(w, 52.0), sel, s.mine);
                    let op = if s.mine { 0.5 } else { 1.0 };
                    checkbox_at(ui, pos2(r.left() + 20.0, r.center().y), sel, resp.id);
                    let pt = ui.painter();
                    pt.text(pos2(r.left() + 38.0, r.center().y - 9.0), Align2::LEFT_CENTER, format!("{} – {}", s.start, s.end), sb(13.5), p.text.gamma_multiply(op));
                    let (label, dot) = if s.mine { ("heb je al".to_string(), None) } else {
                        match s.free {
                            Some(0) => ("volzet".to_string(), Some(p.bad)),
                            Some(n) => (format!("{n} vrij"), Some(p.ok)),
                            None => ("bezetting onbekend".to_string(), None),
                        }
                    };
                    let mut x = r.left() + 38.0;
                    if let Some(c) = dot { pt.circle_filled(pos2(x + 3.5, r.center().y + 10.5), 3.0, c.gamma_multiply(op)); x += 12.0; }
                    pt.text(pos2(x, r.center().y + 10.0), Align2::LEFT_CENTER, label, f(12.0), p.muted.gamma_multiply(op));
                    if resp.clicked() {
                        if s.mine { self.toast("Voor dit blok heb je al een reservatie."); }
                        else if sel { self.watch.slot_sel.remove(&s.id); }
                        else { self.watch.slot_sel.insert(s.id); }
                    }
                }
            });
        }
    }

    /// Het kijkvenster zoals het nu ingevuld is: (van, tot) in ms, of waarom het niet klopt.
    fn watch_window(&self, chosen: &[(String, OptSlot)]) -> Result<(i64, i64), String> {
        let w = &self.watch;
        let now = now_ms();
        let last = chosen.iter().map(|(_, s)| s.ends_at).max().unwrap_or(0);
        let from = if w.from_later {
            let hm = parse_hm(&w.from_time).ok_or("Vul bij “Van” een uur in, bv. 09:15.")?;
            bxl_to_ms(&w.from_day, hm).ok_or("Kies bij “Van” een dag.")?
        } else { now };
        let until = if w.until_custom {
            let hm = parse_hm(&w.until_time).ok_or("Vul bij “Tot” een uur in, bv. 12:00.")?;
            bxl_to_ms(&w.until_day, hm).ok_or("Kies bij “Tot” een dag.")?.min(last)
        } else { last };
        if until <= now { return Err("Het einde van het kijkvenster is al voorbij.".into()); }
        if from >= until { return Err("Het kijkvenster begint na zijn einde.".into()); }
        Ok((from.max(now), until))
    }
    /// De zonevoorkeur voor "Meteen reserveren": die van "Reserveren" (zelfde locatie), anders die van de laatste planning.
    fn watch_zones(&self) -> (Vec<i64>, Vec<String>) {
        if self.loc == self.watch.loc && !self.zone_sel.is_empty() {
            return self.zone_sel.iter().filter_map(|id| self.zones.iter().find(|z| z.id == *id).map(|z| (z.id, z.name.clone()))).take(api::MAX_ZONE_PREFS).unzip();
        }
        match engine::load_config().filter(|c| c.loc == self.watch.loc && c.zone_ids.len() == c.zone_names.len()) {
            Some(c) => (c.zone_ids, c.zone_names),
            None => (vec![], vec![]),
        }
    }

    fn watch_sec_start(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let p = pal(&ctx);
        ui.spacing_mut().item_spacing.y = 10.0;
        let chosen = self.watch_chosen();
        let today = today_bxl();
        let last_day = chosen.iter().map(|(d, _)| d.clone()).max().unwrap_or_else(|| today.clone());
        let mut day_opts: Vec<String> = Vec::new();
        let mut d = today.clone();
        while d <= last_day && day_opts.len() < 15 { day_opts.push(d.clone()); d = add_days(&d, 1); }
        if !day_opts.contains(&self.watch.from_day) { self.watch.from_day = today.clone(); }
        if !day_opts.contains(&self.watch.until_day) { self.watch.until_day = last_day.clone(); }

        sec_head_tip(ui, "Kijkvenster", "", "Van wanneer tot wanneer de app kijkt. Ze kijkt ongeveer elke minuut, en om de 10 seconden rond het moment waarop reservaties vervallen van wie niet incheckte. Je pc moet aan staan en online zijn.");
        let w = &mut self.watch;
        window_row(ui, "Van", "Nu", "Later", &mut w.from_later, &mut w.from_day, &mut w.from_time, "09:15", &day_opts, "watch-from");
        window_row(ui, "Tot", "Het laatste blok voorbij is", "Eerder", &mut w.until_custom, &mut w.until_day, &mut w.until_time, "12:00", &day_opts, "watch-until");
        ui.add_space(4.0);
        hline(ui);
        ui.add_space(4.0);
        let (zone_ids, zone_names) = self.watch_zones();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            if toggle(ui, self.watch.auto_book, "Meteen reserveren").clicked() { self.watch.auto_book = !self.watch.auto_book; }
            info_tip(ui, "Aan: de app neemt de plaats zelf zodra ze vrijkomt en meldt je het resultaat. Uit: je krijgt alleen een melding en reserveert zelf op blokmap.com. De app stuurt dan nooit een aanvraag.");
        });
        if self.watch.auto_book {
            note(ui, Kind::Warn, "Kom je niet opdagen in een zone met check-in, dan zet Blokmap je op **afwezig**. Zet dit alleen aan voor blokken waarop je zeker komt.");
            if !zone_names.is_empty() { text(ui, &format!("Met je zonevoorkeur: {}", zone_names.join(" → ")), f(13.0), p.muted); }
        }
        let now_free = chosen.iter().filter(|(_, s)| s.free.unwrap_or(0) > 0).count();
        if now_free > 0 {
            note(ui, Kind::Info, &format!("Op {} van je gekozen blokken is nu al plaats: {}.", now_free, if self.watch.auto_book { "de app reserveert die meteen" } else { "je krijgt meteen een melding" }));
        }
        let window = if chosen.is_empty() { Err(String::new()) } else { self.watch_window(&chosen) };
        if let Ok((from, until)) = &window {
            let from_txt = if *from <= now_ms() + 30_000 { "van nu".to_string() } else { format!("vanaf {}", fmt_when_short(*from)) };
            para(ui, &format!("De app kijkt **{from_txt}** tot **{}** naar {}.", fmt_when_short(*until), blocks(chosen.len())), 13.5, p.muted);
        } else if let Err(e) = &window {
            if !e.is_empty() { note(ui, Kind::Bad, e); }
        }
        if let Some(e) = self.watch.err.clone() { note(ui, Kind::Bad, &e); }
        let busy = self.watch.start_job.is_some();
        let label = if busy { "Bezig…" } else if chosen.is_empty() { "Kies eerst een blok" } else { "Start met kijken" };
        let bw = ui.available_width();
        // Alleen voor de tests (BLOKMAP_UI=watchpick,watchgo): zelf op de knop drukken.
        let auto_go = self.dbg("watchgo") && !self.watch.went && !busy && !watch::running();
        if button_ex(ui, label, Btn::Primary, true, window.is_ok() && !busy, Some(bw), None).clicked() || (auto_go && window.is_ok()) {
            self.watch.went = true;
            if let Ok((from_ms, until_ms)) = window {
                let mut days: Vec<CfgDay> = Vec::new();
                for (day, s) in &chosen {
                    if days.last().map(|d| &d.day) != Some(day) { days.push(CfgDay { day: day.clone(), ..Default::default() }); }
                    if let Some(d) = days.last_mut() { d.slot_ids.push(s.id); d.slot_labels.push(s.label()); }
                }
                let loc = self.watch.loc;
                let loc_name = self.locations.iter().find(|l| l.id == loc).map(|l| l.name.clone()).unwrap_or_else(|| format!("Locatie {loc}"));
                let auto_book = self.watch.auto_book;
                let cfg = WatchCfg { loc, loc_name, days, from_ms, until_ms, auto_book, zone_ids: if auto_book { zone_ids } else { vec![] }, zone_names: if auto_book { zone_names } else { vec![] }, saved_at: now_ms() };
                self.watch.err = None;
                self.watch.start_job = Some(Job::spawn(&ctx, move || watch::start(cfg)));
            }
        }
        text(ui, "Laat de app open; minimaliseren mag. Begint het kijkvenster later, dan start Windows de app zelf.", f(12.5), p.muted);
    }

    // ───────────────────────── opvolgen ─────────────────────────
    fn watch_live(&mut self, ui: &mut Ui, st: &WatchState) {
        let ctx = ui.ctx().clone();
        let p = pal(&ctx);
        let now = now_ms();
        let Some(cfg) = st.cfg.clone() else { return };
        let open: usize = st.slots.iter().filter(|s| matches!(s.status, "watching" | "free" | "booking")).count();
        card(ui, 24, |ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                match st.phase {
                    "waiting" => {
                        eyebrow(ui, "Ingesteld");
                        text(ui, &format!("Kijken begint {}", fmt_when_short(cfg.from_ms)), bold(22.0), p.text);
                        let sub = match st.task_at {
                            Some(t) => format!("Windows start de app zelf om {}. Je mag dit venster sluiten; laat je pc aan en aan de stroom.", fmt_hm(t)),
                            None => "Laat de app open tot dan; minimaliseren mag.".to_string(),
                        };
                        para(ui, &sub, 14.0, p.muted);
                    }
                    "done" => {
                        eyebrow(ui, "Klaar");
                        let booked = st.slots.iter().filter(|s| s.status == "booked").count();
                        text(ui, &if booked > 0 { format!("{} gereserveerd", blocks(booked)) } else { "Klaar met kijken".to_string() }, bold(22.0), p.text);
                        let why = st.events.iter().rev().find(|e| e.kind == "info").map(|e| e.text.clone()).unwrap_or_else(|| "De app kijkt niet meer.".to_string());
                        para(ui, &why, 14.0, p.muted);
                    }
                    _ => {
                        eyebrow(ui, if st.burst { "De app kijkt nu extra vaak" } else { "De app kijkt" });
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 10.0;
                            let (r, _) = ui.allocate_exact_size(Vec2::splat(12.0), Sense::hover());
                            let t = (ui.input(|i| i.time) * 2.4).sin() as f32 * 0.5 + 0.5;
                            ui.painter().circle_filled(r.center(), 5.0, mix(p.ok, p.surface, t * 0.55));
                            text(ui, &format!("{} in het oog", blocks(open)), bold(22.0), p.text);
                        });
                        let mut sub = match st.last_check { Some(t) => format!("Laatst gekeken om {}", fmt_time(t)), None => "Eerste keer kijken…".to_string() };
                        if let Some(n) = st.next_check.filter(|n| *n > now) { sub.push_str(&format!(" · opnieuw {}", in_text(n - now))); }
                        para(ui, &sub, 14.0, p.muted);
                    }
                }
                if let Some(e) = &st.error {
                    ui.add_space(6.0);
                    note(ui, Kind::Warn, &format!("Blokmap antwoordt even niet goed ({e}). De app probeert het vanzelf opnieuw."));
                }
                ui.add_space(12.0);
                hline(ui);
                ui.add_space(8.0);
                let mode = if cfg.auto_book { "meteen reserveren" } else { "alleen melden" };
                let until = if st.running { format!("  ·  tot {}", fmt_when_short(cfg.until_ms)) } else { String::new() };
                para(ui, &format!("{}  ·  {}{}", cfg.loc_name, mode, until), 13.5, p.muted);
                if st.running {
                    if let Some(r) = st.next_release.filter(|r| *r > now - 6 * 60_000) {
                        let day = bxl(r).format("%Y-%m-%d").to_string();
                        let when = if day == today_bxl() { format!("om {}", fmt_hm(r)) } else { format!("{} om {}", fmt_day_short(&day), fmt_hm(r)) };
                        text(ui, &format!("Reservaties van wie niet incheckt, vervallen {when}."), f(13.0), p.muted)
                            .on_hover_text("Rond dat moment kijkt de app om de 10 seconden in plaats van elke minuut.");
                    }
                }
            });
        });

        card(ui, 20, |ui| {
            ui.spacing_mut().item_spacing.y = 10.0;
            sec_head(ui, "Blokken", "");
            if st.slots.is_empty() {
                // Nog niets opgehaald: toon wat er gevolgd wordt.
                let slots: Vec<WatchedSlot> = cfg.days.iter().flat_map(|d| d.slot_ids.iter().zip(d.slot_labels.iter()).map(|(id, l)| WatchedSlot { id: *id, day: d.day.clone(), label: l.clone(), status: "watching", ..Default::default() })).collect();
                watched_list(ui, &slots);
            } else {
                watched_list(ui, &st.slots);
            }
            if cfg.auto_book && st.running { note(ui, Kind::Warn, "De app reserveert zodra er plaats is. Kom je niet opdagen in een zone met check-in, dan zet Blokmap je op **afwezig**."); }
            else if st.running { text(ui, "Je krijgt een Windows-melding. Reserveren doe je daarna zelf op blokmap.com.", f(12.5), p.muted); }
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if st.running {
                        if button(ui, if self.watch.stop_job.is_some() { "Stoppen…" } else { "Stoppen met kijken" }, Btn::Danger, false, self.watch.stop_job.is_none()).clicked() {
                            self.watch.stop_job = Some(Job::spawn(&ctx, watch::stop));
                        }
                        if st.slots.iter().any(|s| s.status == "free") && button(ui, "Blokmap openen", Btn::Primary, false, true).clicked() { crate::win::open_url("https://blokmap.com"); }
                    } else if button(ui, "Opnieuw instellen", Btn::Primary, false, true).clicked() {
                        self.watch.editing = true;
                        self.watch.opts_at = None;
                    }
                });
            });
        });

        if !st.events.is_empty() {
            card(ui, 20, |ui| {
                ui.spacing_mut().item_spacing.y = 10.0;
                ui.horizontal(|ui| {
                    text(ui, "Wat gebeurde er?", bold(15.0), p.text);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if st.events.len() > 3 && button(ui, if self.watch.show_events { "Minder tonen" } else { "Alles tonen" }, Btn::Ghost, false, true).clicked() { self.watch.show_events = !self.watch.show_events; }
                    });
                });
                let n = if self.watch.show_events { st.events.len() } else { 3 };
                let shown: Vec<&WatchEvent> = st.events.iter().rev().take(n).collect();
                ui.spacing_mut().item_spacing.y = 4.0;
                for e in shown {
                    let col = match e.kind { "failed" => p.bad, "booked" | "free" => p.text, _ => p.muted };
                    ui.add(egui::Label::new(egui::RichText::new(format!("{}  {}", fmt_time(e.at), e.text)).font(mono(12.0)).color(col)).wrap());
                }
            });
        }
    }
}

/// Eén regel van het kijkvenster: opschrift, twee keuzes en (bij de tweede keuze) een dag en een uur.
#[allow(clippy::too_many_arguments)]
fn window_row(ui: &mut Ui, label: &str, a: &str, b: &str, custom: &mut bool, day: &mut String, time: &mut String, hint: &str, days: &[String], id: &str) {
    let p = pal(ui.ctx());
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let (r, _) = ui.allocate_exact_size(vec2(34.0, 28.0), Sense::hover());
        ui.painter().text(r.left_center(), Align2::LEFT_CENTER, label, f(13.5), p.muted);
        if chip(ui, a, !*custom).clicked() { *custom = false; }
        if chip(ui, b, *custom).clicked() { *custom = true; }
        if *custom {
            egui::ComboBox::from_id_salt(id).selected_text(egui::RichText::new(day_label(day)).font(f(13.5)))
                .icon(|ui, rect, _, open| icon(ui.painter(), Rect::from_center_size(rect.center(), Vec2::splat(12.0)), if open { Icon::ChevUp } else { Icon::ChevDown }, pal(ui.ctx()).muted, 1.6))
                .width(170.0).show_ui(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    for d in days {
                        if ui.selectable_label(d == day, egui::RichText::new(day_label(d)).font(f(13.5))).clicked() { *day = d.clone(); }
                    }
                });
            text(ui, "om", f(13.5), p.muted);
            let ok = time.trim().is_empty() || parse_hm(time).is_some();
            let edit = egui::TextEdit::singleline(time).hint_text(hint).desired_width(56.0).font(mono(13.0)).margin(Margin::symmetric(8, 6));
            let resp = ui.add(edit);
            if !ok { ui.painter().rect_stroke(resp.rect, R, Stroke::new(1.0, p.bad), StrokeKind::Inside); }
        }
    });
}

/// Toestand van een gevolgd blok als tekst + kleur.
fn watched_text(s: &WatchedSlot) -> (String, Option<Kind>) {
    match s.status {
        "free" => (match s.free { Some(n) if n > 0 => format!("{n} vrij · gemeld"), _ => "Plaats vrij · gemeld".into() }, Some(Kind::Ok)),
        "booking" => ("Aanvraag verstuurd…".into(), Some(Kind::Info)),
        "booked" => ("Gereserveerd".into(), Some(Kind::Ok)),
        "mine" => ("Had je al".into(), None),
        "failed" => ("Reserveren lukte niet".into(), Some(Kind::Bad)),
        "ended" => ("Voorbij".into(), None),
        _ => (match s.free { Some(0) => "Volzet".into(), Some(n) => format!("{n} vrij"), None => "Wacht op cijfers".into() }, if s.free == Some(0) { Some(Kind::Warn) } else { None }),
    }
}
/// De lijst van gevolgde blokken, met een tussenkop per dag als er meerdere dagen zijn.
fn watched_list(ui: &mut Ui, slots: &[WatchedSlot]) {
    let p = pal(ui.ctx());
    let mut days: Vec<&str> = slots.iter().map(|s| s.day.as_str()).collect();
    days.dedup();
    let multi = days.len() > 1;
    let mut prev = "";
    inner_frame(ui, Margin::symmetric(12, 2), false, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for (i, s) in slots.iter().enumerate() {
            if multi && s.day != prev {
                if i > 0 { hline(ui); }
                ui.add_space(10.0);
                eyebrow(ui, &fmt_day_long(&s.day));
                ui.add_space(4.0);
            } else if i > 0 {
                hline(ui);
            }
            prev = &s.day;
            let (t, k) = watched_text(s);
            let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::hover());
            let pt = ui.painter();
            let head = if multi { s.label.clone() } else { format!("{} · {}", fmt_day_short(&s.day), s.label) };
            let g = pt.layout_no_wrap(head, sb(13.5), p.text);
            let x = row.left() + g.size().x.max(118.0) + 16.0;
            pt.galley(pos2(row.left(), row.center().y - g.size().y / 2.0), g, p.text);
            status_at(pt, pos2(x, row.center().y), &t, k, &p);
            let right = if !s.detail.is_empty() { s.detail.clone() } else { match (s.free, s.seats) { (Some(f), Some(n)) if s.status == "watching" && f > 0 => format!("{f} van {n} vrij"), _ => String::new() } };
            if !right.is_empty() {
                let col = if s.status == "failed" { p.bad } else { p.muted };
                let clip = Rect::from_min_max(pos2(x + 150.0, row.top()), row.max);
                pt.with_clip_rect(clip).text(pos2(row.right(), row.center().y), Align2::RIGHT_CENTER, right, f(13.0), col);
            }
        }
    });
}

// ───────────────────────── voorbeeldgegevens (alleen voor schermafdrukken: BLOKMAP_UI=watchdemo) ─────────────────────────
fn demo_options() -> Vec<OptDay> {
    let today = today_bxl();
    (0..3).map(|k| {
        let day = add_days(&today, k);
        let slots = (0..9).map(|i| {
            let (a, b) = ([8, 10, 11, 13, 14, 16, 17, 19, 20][i], [10, 11, 13, 14, 16, 17, 19, 20, 22][i]);
            let half = |h: i32, i: usize| if matches!(i, 2 | 4 | 6 | 8) { format!("{h:02}:30") } else { format!("{h:02}:00") };
            let (start, end) = (half(a, i), if i == 0 { "10:00".to_string() } else { half(b, i + 1) });
            let starts_at = bxl_to_ms(&day, parse_hm(&start).unwrap_or((8, 0))).unwrap_or(0);
            let free = if k == 1 { if i < 7 { 0 } else { 3 } } else { [12, 0, 4, 0, 0, 7, 21, 30, 44][i] };
            OptSlot { id: 1000 * (k + 1) + i as i64, start, end, starts_at, ends_at: starts_at + 90 * 60_000, seats: Some(206), free: Some(free), mine: k == 1 && i == 2 }
        }).filter(|s| s.ends_at > now_ms()).collect();
        OptDay { day, slots }
    }).collect()
}
fn demo_state(booked: bool) -> WatchState {
    let now = now_ms();
    let day = add_days(&today_bxl(), 1);
    let slot = |i: i64, label: &str, status: &'static str, free: i64, detail: &str| WatchedSlot { id: 2000 + i, day: day.clone(), label: label.into(), starts_at: 0, ends_at: 0, seats: Some(206), free: Some(free), status, detail: detail.into() };
    let mut slots = vec![slot(0, "08:00–10:00", "watching", 0, ""), slot(1, "10:00–11:30", "watching", 0, ""), slot(3, "13:00–14:30", "free", 2, ""), slot(4, "14:30–16:00", "mine", 0, "")];
    let mut events = vec![
        WatchEvent { at: now - 41 * 60_000, kind: "info", text: "Kijken gestart: 4 blokken.".into() },
        WatchEvent { at: now - 40 * 60_000, kind: "info", text: "14:30–16:00 had je al: overgeslagen.".into() },
        WatchEvent { at: now - 3 * 60_000, kind: "free", text: "Plaats vrij op 13:00–14:30 (2 vrij).".into() },
    ];
    if booked {
        slots[2] = slot(3, "13:00–14:30", "booked", 0, "Tafel C · plaats 4");
        slots[1] = slot(1, "10:00–11:30", "failed", 1, "je hebt op dat uur al een reservatie");
        events.push(WatchEvent { at: now - 2 * 60_000, kind: "booked", text: "Gereserveerd: 13:00–14:30 (Tafel C, plaats 4).".into() });
    }
    let cfg = WatchCfg { loc: 70, loc_name: "Mock Bibliotheek".into(), days: vec![], from_ms: now - 41 * 60_000, until_ms: now + 20 * 3_600_000, auto_book: booked, zone_ids: vec![], zone_names: vec![], saved_at: now };
    WatchState { running: true, phase: "watching", cfg: Some(cfg), slots, last_check: Some(now - 22_000), next_check: Some(now + 38_000), checks: 41, burst: false, next_release: Some(now + 25 * 60_000), error: None, task_at: None, events }
}
