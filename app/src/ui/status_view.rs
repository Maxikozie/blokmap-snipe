//! Scherm 3: opvolgen. Aftelklok, de stappen, het resultaat per blok en de controle of alles klaar staat.
use super::theme::*;
use super::{page, App, Job};
use crate::backend;
use crate::engine::{self, Cfg, SavedResult, SlotResult};
use crate::util::*;
use crate::win;
use egui::{pos2, vec2, Align, Align2, Color32, Layout, Margin, Sense, Stroke, Ui};
use std::time::Duration;

/// De dag(en) van een keuze als tekst: één dag voluit, meerdere dagen kort.
pub(super) fn cfg_days_text(c: &Cfg) -> String {
    let l = c.day_list();
    match l.len() {
        0 => String::new(),
        1 => fmt_day_long(&l[0]),
        _ => join_nl(&l.iter().map(|d| fmt_day_short(d)).collect::<Vec<_>>()),
    }
}
/// De blokken die niet gelukt zijn (afgewezen of nooit aanvaard), als (dag, blok-id): om te volgen bij "Vrije plaatsen".
fn failed_blocks(results: &[SlotResult]) -> Vec<(String, i64)> {
    results.iter().filter(|r| !r.day.is_empty() && !crate::api::is_active(r.state.as_deref().unwrap_or(""))).map(|r| (r.day.clone(), r.id)).collect()
}
const FOLLOW_TIP: &str = "Opent Vrije plaatsen met deze blokken al aangevinkt. Komt er een plaats vrij, dan krijg je een melding. Starten doe je zelf.";
pub(super) fn state_text(state: Option<&str>, none: (&'static str, Option<Kind>)) -> (&'static str, Option<Kind>) {
    match state {
        Some("Created") => ("Gereserveerd", Some(Kind::Ok)),
        Some("Present") => ("Ingecheckt", Some(Kind::Ok)),
        Some("Queued") => ("In de wachtrij", Some(Kind::Info)),
        Some("Pending") => ("Wordt verwerkt", Some(Kind::Info)),
        Some("Rejected") => ("Niet gelukt", Some(Kind::Bad)),
        Some("Absent") => ("Afwezig", Some(Kind::Bad)),
        _ => none,
    }
}
/// De lijst "per blok", met een tussenkop per dag als er meerdere dagen zijn.
pub(super) fn results_list(ui: &mut Ui, results: &[SlotResult], none: (&'static str, Option<Kind>)) {
    let p = pal(ui.ctx());
    let mut days: Vec<&str> = results.iter().map(|r| r.day.as_str()).filter(|d| !d.is_empty()).collect();
    days.dedup();
    let multi = days.len() > 1;
    let mut prev = "";
    inner_frame(ui, Margin::symmetric(12, 2), false, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for (i, r) in results.iter().enumerate() {
            if multi && r.day != prev {
                if i > 0 { hline(ui); }
                ui.add_space(10.0);
                eyebrow(ui, &fmt_day_long(&r.day));
                ui.add_space(4.0);
            } else if i > 0 {
                hline(ui);
            }
            prev = &r.day;
            let (t, k) = state_text(r.state.as_deref(), none);
            let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::hover());
            let pt = ui.painter();
            pt.text(pos2(row.left(), row.center().y), Align2::LEFT_CENTER, &r.label, sb(13.5), p.text);
            status_at(pt, pos2(row.left() + 132.0, row.center().y), t, k, &p);
            let mut place = r.zone.clone().unwrap_or_default();
            if let Some(s) = r.seat_text() { if !place.is_empty() { place.push_str(" · "); } place.push_str(&format!("plaats {s}")); }
            if !place.is_empty() { pt.text(pos2(row.right(), row.center().y), Align2::RIGHT_CENTER, place, f(13.0), p.muted); }
        }
    });
}
fn pad2(n: i64) -> String { format!("{n:02}") }
/// Het grote getal (aftelklok of telling), in vaste breedte zodat het niet verspringt.
fn big_num(ui: &mut Ui, s: &str, size: f32, color: Color32) {
    // Cijfers van vaste breedte, anders verspringt de klok bij elke tik. De dubbele punt en de schuine streep krijgen minder plaats.
    let lay = |c: char| ui.painter().layout_no_wrap(c.to_string(), mono(size), color);
    let track = -size * 0.05;
    let cells: Vec<_> = s.chars().map(|c| { let g = lay(c); let w = g.size().x * if c.is_ascii_digit() { 1.0 } else { 0.62 }; (g, w) }).collect();
    let total = cells.iter().map(|(_, w)| w + track).sum::<f32>() - track;
    let h = cells.first().map(|(g, _)| g.size().y).unwrap_or(size);
    let (rect, _) = ui.allocate_exact_size(vec2(total.max(0.0), h), Sense::hover());
    let mut x = rect.left();
    for (g, w) in cells {
        ui.painter().galley(pos2(x + (w - g.size().x) / 2.0, rect.top()), g, color);
        x += w + track;
    }
}
/// Toestand van een telling: alles gelukt, een deel, of niets.
fn tally_kind(ok: usize, wait: usize, total: usize) -> Kind {
    if ok == total { Kind::Ok } else if ok > 0 || wait > 0 { Kind::Warn } else { Kind::Bad }
}

/// De uitslag van "Test of alles klaar staat": een vinkje of een kruisje per punt.
pub(super) fn checklist(ui: &mut Ui, checks: &[backend::Check]) {
    let p = pal(ui.ctx());
    inner_frame(ui, Margin::symmetric(12, 12), false, |ui| {
        ui.spacing_mut().item_spacing.y = 8.0;
        for c in checks {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                ui.vertical(|ui| { ui.add_space(3.0); icon_ui(ui, 14.0, if c.ok { Icon::Check } else { Icon::Cross }, if c.ok { p.ok } else { p.bad }); });
                ui.vertical(|ui| { ui.set_width(ui.available_width()); para(ui, &c.text, 13.5, p.text); });
            });
        }
    });
}

impl App {
    pub(super) fn view_status(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let p = pal(&ctx);
        let e = engine::snapshot();
        let active = e.running || matches!(e.phase, "done" | "error");
        let scheduled = !active && self.plan.scheduled();
        if !active && !scheduled {
            if let Some(last) = self.last_shown() {
                page(ui, 720.0, |ui| self.result_only(ui, &last));
                return;
            }
            if self.plan_job.is_none() && self.last_plan_refresh.elapsed() > Duration::from_millis(800) { self.refresh_plan(&ctx); }
            spinner_at(ui, ui.max_rect().center(), 28.0, p.accent, p.line);
            return;
        }
        if scheduled && self.plan_job.is_none() && self.last_plan_refresh.elapsed() > Duration::from_secs(60) { self.refresh_plan(&ctx); }
        let cfg: Option<Cfg> = e.cfg.clone().or_else(|| self.plan.cfg.clone());
        let now = now_ms();
        let cfg_rf = cfg.as_ref().and_then(|c| c.rf_ms()).unwrap_or(0);
        let rf = if active { e.rf.unwrap_or(cfg_rf) } else { cfg_rf };
        let draw_at = e.draw_at.unwrap_or(rf + (cfg.as_ref().map(|c| c.waiting_room_sec).unwrap_or(0.0) * 1000.0) as i64);
        let start_at = self.plan.task.as_ref().and_then(|t| t.next);
        let ph = if active { e.phase } else { "scheduled" };
        let idx: i32 = match ph { "scheduled" | "starting" | "waiting" => 0, "preparing" | "armed" => 1, "firing" => 2, "queued" | "processing" => 3, "done" => 4, _ => -1 };
        let left = (rf - now).max(0);
        let finished = matches!(ph, "done" | "error");
        // Een fout met de sessie: dan is "Opnieuw inloggen" de hoofdknop.
        let session_err = ph == "error" && e.error.as_deref().map(|x| { let l = x.to_lowercase(); l.contains("sessie") || l.contains("ingelogd") || l.contains("log opnieuw") }).unwrap_or(false);

        page(ui, 760.0, |ui| {
            ui.spacing_mut().item_spacing.y = 16.0;
            // ── de grote klok, wat er gepland is en de knoppen ──
            let mut relogin = false;
            card(ui, 24, |ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                let label = |ui: &mut Ui, s: &str| { eyebrow(ui, s); };
                if ph == "done" {
                    let ok = e.results.iter().filter(|r| matches!(r.state.as_deref(), Some("Created" | "Present"))).count();
                    let wait = e.results.iter().filter(|r| matches!(r.state.as_deref(), Some("Queued" | "Pending"))).count();
                    label(ui, "Klaar");
                    big_num(ui, &format!("{ok}/{}", e.results.len()), 56.0, p.text);
                    badge(ui, &format!("blokken gereserveerd{}", if wait > 0 { format!(" · {wait} nog in behandeling bij Blokmap") } else { String::new() }), Some(tally_kind(ok, wait, e.results.len())));
                } else if ph == "error" {
                    let err = e.error.clone().unwrap_or_else(|| "Onbekende fout".into());
                    label(ui, "Er ging iets mis");
                    ui.add_space(6.0);
                    note(ui, Kind::Bad, &err);
                    if session_err {
                        ui.add_space(6.0);
                        if button(ui, "Opnieuw inloggen", Btn::Primary, false, true).clicked() { relogin = true; }
                    }
                } else if left > 0 {
                    label(ui, if matches!(ph, "armed" | "preparing") { "Bijna! Reservatie vertrekt over" } else { "Reservatie vertrekt over" });
                    let (h, m, s) = (left / 3_600_000, left / 60_000 % 60, left / 1000 % 60);
                    big_num(ui, &if h > 0 { format!("{h}:{}:{}", pad2(m), pad2(s)) } else { format!("{}:{}", pad2(m), pad2(s)) }, 56.0, p.text);
                    text(ui, &fmt_when(rf), f(14.0), p.muted);
                } else if ph == "queued" && draw_at > now {
                    let l2 = draw_at - now;
                    label(ui, "In de wachtrij — loting over");
                    big_num(ui, &format!("{}:{}", pad2(l2 / 60_000), pad2(l2 / 1000 % 60)), 56.0, p.text);
                    text(ui, &format!("Blokmap verdeelt de plaatsen om {}", fmt_hm(draw_at)), f(14.0), p.muted);
                } else {
                    label(ui, "Bezig");
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 12.0;
                        spinner(ui, 22.0);
                        text(ui, if ph == "firing" { "Reservatie wordt verstuurd…" } else { "Blokmap verwerkt je reservatie…" }, bold(18.0), p.text);
                    });
                    ui.add_space(6.0);
                }
                if let Some(c) = &cfg {
                    ui.add_space(14.0);
                    let n = c.days().iter().map(|d| d.slot_ids.len()).sum::<usize>();
                    para(ui, &format!("**{}**  ·  {}  ·  {} {}", c.loc_name, cfg_days_text(c), n, if n == 1 { "blok" } else { "blokken" }), 13.5, p.muted);
                }
                // Wat je nu moet doen (of laten): kort, en alleen zolang het ertoe doet.
                if !finished && idx <= 0 {
                    let hint = if scheduled { "Je mag dit venster sluiten. Laat je pc aan en aan de stroom." } else { "Laat dit venster open (minimaliseren mag) en je pc aan en aan de stroom." };
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        text(ui, hint, f(13.0), p.muted);
                        info_tip(ui, if scheduled { "Een Windows-taak start de app 10 minuten vóór de opening. Lukt dat niet, dan probeert Windows het nog een paar keer. Niet afsluiten, niet herstarten en niet afmelden; vergrendelen mag." } else { "Sluit je de app, dan wordt er niets gereserveerd. De app houdt je pc wakker; niet afsluiten, niet herstarten en niet afmelden." });
                    });
                }
                ui.add_space(14.0);
                hline(ui);
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if finished {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let kind = if session_err { Btn::Plain } else { Btn::Primary };
                            if button(ui, "Nieuwe reservatie", kind, false, true).clicked() {
                                engine::reset();
                                self.last_dismissed = true;
                                self.plan = backend::Plan::default();
                                self.plan_step = 0;
                                if self.me.is_some() { self.enter_plan(&ctx); } else { self.to_login(None); }
                            }
                            if ph == "done" && self.me.is_some() {
                                if let Some((loc, blocks)) = cfg.as_ref().map(|c| (c.loc, failed_blocks(&e.results))).filter(|(_, b)| !b.is_empty()) {
                                    if button(ui, "Volg deze blokken bij Vrije plaatsen", Btn::Plain, false, true).on_hover_text(FOLLOW_TIP).clicked() { self.watch_follow(&ctx, loc, &blocks); }
                                }
                            }
                        });
                    } else {
                        let busy = self.check_job.is_some();
                        if button(ui, if busy { "Testen…" } else if self.checks.is_some() { "Opnieuw testen" } else { "Test of alles klaar staat" }, Btn::Plain, false, !busy).clicked() { self.check_job = Some(Job::spawn(&ctx, backend::check)); }
                        if busy { spinner(ui, 16.0); }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if button(ui, "Planning annuleren", Btn::Danger, false, self.cancel_job.is_none()).clicked() { self.confirm_cancel = true; }
                        });
                    }
                });
                if !finished {
                    if let Some((checks, _)) = &self.checks { ui.add_space(8.0); checklist(ui, checks); }
                }
            });
            if relogin { engine::reset(); self.to_login(None); return; }

            // ── per blok ──
            if !e.results.is_empty() {
                card(ui, 20, |ui| {
                    ui.spacing_mut().item_spacing.y = 10.0;
                    sec_head(ui, "Per blok", "");
                    results_list(ui, &e.results, ("Nog niet verstuurd", None));
                    if ph == "done" {
                        note(ui, Kind::Info, "Inchecken: scan ter plaatse de **QR-code**, één keer per reeks aansluitende blokken. Tot wanneer dat kan, zie je bij **Mijn reservaties**. Kan je niet komen? **Annuleer op tijd**, ook dat kan daar.");
                    }
                });
            }

            // ── het verloop: één regel per stap, de uitleg zit achter de regel ──
            let step0 = if scheduled || matches!(ph, "waiting" | "starting") {
                match (scheduled, start_at) { (true, Some(_)) => "App start vanzelf", _ => "Wachten" }
            } else { "Gestart" };
            let steps: [(&str, String, String); 5] = [
                (step0, match (scheduled, start_at) { (true, Some(s)) => fmt_hm(s), _ => String::new() },
                    if scheduled { "De Windows-taak start de app vanzelf. Je mag dit venster sluiten.".into() } else { "De app wacht in dit venster op de opening.".into() }),
                ("Sessie verversen", fmt_time(rf - 90_000), "Verse login en de klok gelijkzetten met die van Blokmap.".into()),
                ("Reservatie versturen", fmt_time(rf), "De wachtzaal gaat open en je reservatie gaat de wachtrij in.".into()),
                ("Loting", fmt_hm(draw_at), "Blokmap verdeelt de plaatsen onder iedereen in de wachtrij.".into()),
                ("Resultaat", String::new(), "Je ziet per blok of het gelukt is.".into()),
            ];
            card(ui, 20, |ui| {
                ui.spacing_mut().item_spacing.y = 10.0;
                sec_head(ui, "Verloop", "");
                let x0 = ui.cursor().left();
                let mut dots: Vec<egui::Pos2> = Vec::new();
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    for (i, (title, when, tip)) in steps.iter().enumerate() {
                        let done = idx > i as i32 || ph == "done";
                        let cur = idx == i as i32 && !done;
                        let (row, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
                        let c = pos2(x0 + 10.0, row.center().y);
                        dots.push(c);
                        let pt = ui.painter();
                        if done {
                            pt.circle_filled(c, 9.0, p.accent);
                            icon(pt, egui::Rect::from_center_size(c, vec2(9.0, 9.0)), Icon::Check, on_accent(&p), 1.6);
                        } else if cur {
                            pt.circle_stroke(c, 8.5, Stroke::new(1.5, p.accent));
                            pt.circle_filled(c, 3.5, p.accent);
                        } else {
                            pt.circle_stroke(c, 8.5, Stroke::new(1.0, p.line2));
                        }
                        let g = pt.text(pos2(x0 + 32.0, row.center().y), Align2::LEFT_CENTER, *title, sb(14.0), if done || cur { p.text } else { p.muted });
                        if !when.is_empty() { pt.text(pos2(row.right(), row.center().y), Align2::RIGHT_CENTER, when, mono(12.5), p.muted); }
                        // klein "i" achter de titel: de uitleg van deze stap
                        let ir = egui::Rect::from_center_size(pos2(g.right() + 12.0, row.center().y), vec2(14.0, 14.0));
                        icon(pt, ir, Icon::Info, if resp.hovered() { p.text } else { p.line2 }, 1.2);
                        resp.on_hover_text(tip.as_str());
                    }
                });
                for (i, w) in dots.windows(2).enumerate() {
                    let done = idx > i as i32 || ph == "done";
                    ui.painter().line_segment([pos2(w[0].x, w[0].y + 11.0), pos2(w[1].x, w[1].y - 11.0)], Stroke::new(1.0, if done { p.accent } else { p.line2 }));
                }
            });

            // ── logboek ──
            card(ui, 16, |ui| {
                ui.spacing_mut().item_spacing.y = 10.0;
                ui.horizontal(|ui| {
                    let mut open = self.show_log;
                    ui.scope(|ui| { ui.set_width(200.0); disclosure(ui, "Wat gebeurt er?", &mut open); });
                    self.show_log = open;
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if self.show_log && link(ui, "Map met logboek openen", 13.0).clicked() { win::open_data_dir(); }
                    });
                });
                if self.show_log {
                    inner_frame(ui, Margin::same(12), true, |ui| {
                        egui::ScrollArea::vertical().id_salt("log").max_height(230.0).auto_shrink([false, true]).stick_to_bottom(true).show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 3.0;
                            let lines = log_tail(120);
                            if lines.is_empty() { text(ui, "Nog niets gebeurd.", mono(12.0), p.muted); }
                            for l in lines {
                                let col = match l.level { "error" => p.bad, "warn" => p.warn, _ => p.muted };
                                ui.add(egui::Label::new(egui::RichText::new(format!("{}  {}", fmt_time(l.t), l.msg)).font(mono(12.0)).color(col)).wrap());
                            }
                        });
                    });
                } else if !e.message.is_empty() && e.running {
                    para(ui, &e.message, 13.0, p.muted);
                }
            });
        });
    }

    /// Geen planning en geen lopende reservatie, wel een recent resultaat.
    fn result_only(&mut self, ui: &mut Ui, last: &SavedResult) {
        let ctx = ui.ctx().clone();
        let p = pal(&ctx);
        card(ui, 24, |ui| {
            ui.spacing_mut().item_spacing.y = 12.0;
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                eyebrow(ui, "Laatste reservatie");
                let ok = last.results.iter().filter(|r| matches!(r.state.as_deref(), Some("Created" | "Present"))).count();
                if !last.results.is_empty() {
                    big_num(ui, &format!("{ok}/{}", last.results.len()), 48.0, p.text);
                    badge(ui, "blokken gereserveerd", Some(tally_kind(ok, 0, last.results.len())));
                    ui.add_space(4.0);
                }
                para(ui, &format!("{} · {} · afgewerkt om {}", last.cfg.loc_name, cfg_days_text(&last.cfg), fmt_hm(last.at)), 13.5, p.muted);
            });
            if let Some(e) = &last.error { note(ui, Kind::Bad, e); }
            if !last.results.is_empty() { results_list(ui, &last.results, ("Niet gelukt", Some(Kind::Bad))); }
            ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                if button(ui, "Nieuwe reservatie", Btn::Primary, false, true).clicked() {
                    self.last_dismissed = true;
                    self.plan_step = 0;
                    if self.me.is_some() { self.enter_plan(&ctx); } else { self.to_login(None); }
                }
                let blocks = failed_blocks(&last.results);
                if last.phase == "done" && self.me.is_some() && !blocks.is_empty() && button(ui, "Volg deze blokken bij Vrije plaatsen", Btn::Plain, false, true).on_hover_text(FOLLOW_TIP).clicked() {
                    self.watch_follow(&ctx, last.cfg.loc, &blocks);
                }
            });
        });
    }
}
