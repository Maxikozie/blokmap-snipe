//! Scherm 3: opvolgen. Aftelklok, de stappen, het resultaat per blok en de controle of alles klaar staat.
use super::theme::*;
use super::{page, App, Job};
use crate::backend;
use crate::engine::{self, Cfg, SavedResult, SlotResult};
use crate::util::*;
use crate::win;
use egui::{pos2, vec2, Align, Align2, Layout, Sense, Stroke, Ui};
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
fn state_text(state: Option<&str>, none: (&'static str, Option<Kind>)) -> (&'static str, Option<Kind>) {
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
    egui::Frame::new().fill(p.surface2).stroke(Stroke::new(1.0, p.line)).corner_radius(egui::CornerRadius::same(12)).inner_margin(egui::Margin::symmetric(14, 8)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 0.0;
        for (i, r) in results.iter().enumerate() {
            if multi && r.day != prev {
                ui.add_space(if i == 0 { 4.0 } else { 10.0 });
                text(ui, &fmt_day_long(&r.day), sb(12.5), p.muted);
                ui.add_space(2.0);
            } else if i > 0 {
                hline(ui);
            }
            prev = &r.day;
            let (t, k) = state_text(r.state.as_deref(), none);
            let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::hover());
            let pt = ui.painter();
            pt.text(pos2(row.left(), row.center().y), Align2::LEFT_CENTER, &r.label, sb(14.0), p.text);
            let (bg, fg) = match k {
                Some(Kind::Ok) => (p.ok_soft, p.ok),
                Some(Kind::Bad) => (p.bad_soft, p.bad),
                Some(Kind::Info) => (p.info_soft, p.info),
                Some(Kind::Warn) => (p.warn_soft, p.warn),
                None => (p.line, p.muted),
            };
            let g = pt.layout_no_wrap(t.to_owned(), sb(12.0), fg);
            let br = egui::Rect::from_min_size(pos2(row.left() + 118.0, row.center().y - (g.size().y + 7.0) / 2.0), g.size() + vec2(18.0, 7.0));
            pt.rect_filled(br, br.height() / 2.0, bg);
            pt.galley(br.center() - g.size() / 2.0, g, fg);
            let mut place = r.zone.clone().unwrap_or_default();
            if let Some(s) = r.seat_text() { if !place.is_empty() { place.push_str(" · "); } place.push_str(&format!("plaats {s}")); }
            if !place.is_empty() { pt.text(pos2(row.right(), row.center().y), Align2::RIGHT_CENTER, place, f(13.0), p.muted); }
        }
    });
}
fn pad2(n: i64) -> String { format!("{n:02}") }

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
            spinner_at(ui, ui.max_rect().center(), 34.0, p.accent, p.accent_soft);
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

        page(ui, 760.0, |ui| {
            ui.spacing_mut().item_spacing.y = 16.0;
            // ── de grote klok ──
            let mut relogin = false;
            card(ui, 30, |ui| {
                ui.vertical_centered(|ui| {
                    ui.spacing_mut().item_spacing.y = 6.0;
                    let label = |ui: &mut Ui, s: &str| { text(ui, &s.to_uppercase(), sb(12.0), p.muted); };
                    if ph == "done" {
                        let ok = e.results.iter().filter(|r| matches!(r.state.as_deref(), Some("Created" | "Present"))).count();
                        let wait = e.results.iter().filter(|r| matches!(r.state.as_deref(), Some("Queued" | "Pending"))).count();
                        label(ui, "Klaar");
                        text(ui, &format!("{ok}/{}", e.results.len()), bold(62.0), if ok > 0 { p.ok } else if wait > 0 { p.text } else { p.bad });
                        text(ui, &format!("blokken gereserveerd{}", if wait > 0 { format!(" · {wait} nog in behandeling bij Blokmap") } else { String::new() }), f(15.0), p.muted);
                    } else if ph == "error" {
                        let err = e.error.clone().unwrap_or_else(|| "Onbekende fout".into());
                        label(ui, "Er ging iets mis");
                        ui.add_space(6.0);
                        note(ui, Kind::Bad, &err);
                        let l = err.to_lowercase();
                        if l.contains("sessie") || l.contains("ingelogd") || l.contains("log opnieuw") {
                            ui.add_space(6.0);
                            if button(ui, "Opnieuw inloggen", Btn::Primary, false, true).clicked() { relogin = true; }
                        }
                    } else if left > 0 {
                        label(ui, if matches!(ph, "armed" | "preparing") { "Bijna! Reservatie vertrekt over" } else { "Reservatie vertrekt over" });
                        let (h, m, s) = (left / 3_600_000, left / 60_000 % 60, left / 1000 % 60);
                        text(ui, &if h > 0 { format!("{h}:{}:{}", pad2(m), pad2(s)) } else { format!("{}:{}", pad2(m), pad2(s)) }, bold(62.0), p.text);
                        text(ui, &fmt_when(rf), f(15.0), p.muted);
                    } else if ph == "queued" && draw_at > now {
                        let l2 = draw_at - now;
                        label(ui, "In de wachtrij — loting over");
                        text(ui, &format!("{}:{}", pad2(l2 / 60_000), pad2(l2 / 1000 % 60)), bold(62.0), p.info);
                        text(ui, &format!("Blokmap verdeelt de plaatsen om {}", fmt_hm(draw_at)), f(15.0), p.muted);
                    } else {
                        label(ui, "Bezig");
                        ui.add_space(12.0);
                        spinner(ui, 40.0);
                        ui.add_space(10.0);
                        text(ui, if ph == "firing" { "Reservatie wordt verstuurd…" } else { "Blokmap verwerkt je reservatie…" }, f(15.0), p.muted);
                    }
                    if let Some(c) = &cfg {
                        ui.add_space(8.0);
                        let n = c.days().iter().map(|d| d.slot_ids.len()).sum::<usize>();
                        ui.scope(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            let line = format!("{}  ·  {}  ·  {} {}", c.loc_name, cfg_days_text(c), n, if n == 1 { "blok" } else { "blokken" });
                            badge(ui, &line, None);
                        });
                    }
                });
            });
            if relogin { engine::reset(); self.to_login(None); return; }

            // ── de stappen ──
            let step0 = if scheduled || matches!(ph, "waiting" | "starting") {
                match (scheduled, start_at) { (true, Some(s)) => format!("Gepland — app start om {}", fmt_hm(s)), _ => "Wachten".into() }
            } else { "Gestart".into() };
            let steps: [(String, String); 5] = [
                (step0, if scheduled { "Je mag dit venster sluiten. Laat je pc aan en aan de stroom.".into() } else if idx <= 0 && ph != "done" { "Laat dit venster open (minimaliseren mag) en laat je pc aan en aan de stroom.".into() } else { "De app is op tijd gestart.".into() }),
                ("Sessie verversen".into(), format!("Om {}: verse login en klok gelijkzetten met Blokmap", fmt_time(rf - 90_000))),
                ("Reservatie versturen".into(), format!("Om {}: de wachtzaal gaat open en je reservatie gaat de wachtrij in", fmt_time(rf))),
                ("Loting".into(), format!("Om {} verdeelt Blokmap de plaatsen onder iedereen in de wachtrij", fmt_hm(draw_at))),
                ("Resultaat".into(), "Je ziet hier per blok of het gelukt is".into()),
            ];
            card(ui, 24, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                let mut dots: Vec<egui::Pos2> = Vec::new();
                for (i, (title, sub)) in steps.iter().enumerate() {
                    let done = idx > i as i32 || ph == "done";
                    let cur = idx == i as i32 && !done;
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = 14.0;
                        let (r, _) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::hover());
                        dots.push(r.center());
                        let pt = ui.painter();
                        if done {
                            pt.circle_filled(r.center(), 13.0, p.ok);
                            icon(pt, r.shrink(7.5), Icon::Check, p.surface, 2.2);
                        } else if cur {
                            let t = (ui.input(|i| i.time) * 2.2).sin() as f32 * 0.5 + 0.5;
                            pt.circle_filled(r.center(), 13.0 + 4.0 * t, p.accent.gamma_multiply(0.16 * (1.0 - t * 0.5)));
                            pt.circle_filled(r.center(), 13.0, p.accent);
                            pt.text(r.center(), Align2::CENTER_CENTER, (i + 1).to_string(), sb(13.0), on_accent(&p));
                        } else {
                            pt.circle_filled(r.center(), 13.0, p.surface2);
                            pt.circle_stroke(r.center(), 12.5, Stroke::new(1.0, p.line));
                            pt.text(r.center(), Align2::CENTER_CENTER, (i + 1).to_string(), sb(13.0), p.muted);
                        }
                        ui.vertical(|ui| {
                            ui.set_width(ui.available_width());
                            ui.spacing_mut().item_spacing.y = 1.0;
                            ui.add_space(3.0);
                            text(ui, title, sb(14.5), if done || cur { p.text } else { p.muted });
                            para(ui, sub, 13.0, p.muted);
                            ui.add_space(if i + 1 < steps.len() { 16.0 } else { 0.0 });
                        });
                    });
                }
                for (i, w) in dots.windows(2).enumerate() {
                    let done = idx > i as i32 || ph == "done";
                    ui.painter().line_segment([pos2(w[0].x, w[0].y + 17.0), pos2(w[1].x, w[1].y - 17.0)], Stroke::new(2.0, if done { p.ok } else { p.line }));
                }
            });

            // ── per blok ──
            if !e.results.is_empty() {
                card(ui, 22, |ui| {
                    ui.spacing_mut().item_spacing.y = 10.0;
                    sec_head(ui, Icon::Clock, "Per blok", "");
                    results_list(ui, &e.results, ("Nog niet verstuurd", None));
                    if ph == "done" {
                        note(ui, Kind::Info, "Check je reservatie op blokmap.com. Inchecken doe je door de **QR-code op je tafel** te scannen, vanaf 5 minuten vóór tot 30 minuten na de start van je blok. Kan je niet komen? **Annuleer op tijd**, anders krijg je een strike.");
                    }
                });
            }

            // ── controle + knoppen ──
            let finished = matches!(ph, "done" | "error");
            card(ui, 22, |ui| {
                ui.spacing_mut().item_spacing.y = 10.0;
                if !finished {
                    sec_head(ui, Icon::Check, "Staat alles klaar?", "");
                    para(ui, "De app kijkt je login, je blokken, de klok en je pc na, en doet een proefaanvraag die Blokmap nog weigert omdat de reservatie niet open is.", 13.0, p.muted);
                    if let Some((checks, _)) = &self.checks {
                        egui::Frame::new().fill(p.surface2).stroke(Stroke::new(1.0, p.line)).corner_radius(egui::CornerRadius::same(12)).inner_margin(egui::Margin::symmetric(14, 12)).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.spacing_mut().item_spacing.y = 8.0;
                            for c in checks {
                                ui.horizontal_top(|ui| {
                                    ui.spacing_mut().item_spacing.x = 10.0;
                                    ui.vertical(|ui| { ui.add_space(2.0); icon_ui(ui, 16.0, if c.ok { Icon::Check } else { Icon::Cross }, if c.ok { p.ok } else { p.bad }); });
                                    ui.vertical(|ui| { ui.set_width(ui.available_width()); para(ui, &c.text, 13.5, p.text); });
                                });
                            }
                        });
                    }
                }
                ui.horizontal(|ui| {
                    if finished {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if button(ui, "Nieuwe reservatie", Btn::Primary, false, true).clicked() {
                                engine::reset();
                                self.last_dismissed = true;
                                self.plan = backend::Plan::default();
                                if self.me.is_some() { self.enter_plan(&ctx); } else { self.to_login(None); }
                            }
                        });
                    } else {
                        let busy = self.check_job.is_some();
                        if button(ui, if busy { "Testen…" } else { "Test of alles klaar staat" }, Btn::Plain, false, !busy).clicked() { self.check_job = Some(Job::spawn(&ctx, backend::check)); }
                        if busy { spinner(ui, 16.0); }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if button(ui, "Planning annuleren", Btn::Danger, false, self.cancel_job.is_none()).clicked() { self.confirm_cancel = true; }
                        });
                    }
                });
            });

            // ── logboek ──
            card(ui, 22, |ui| {
                ui.spacing_mut().item_spacing.y = 10.0;
                ui.horizontal(|ui| {
                    text(ui, "Wat gebeurt er?", sb(16.0), p.text);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if button(ui, if self.show_log { "Details verbergen" } else { "Details tonen" }, Btn::Ghost, false, true).clicked() { self.show_log = !self.show_log; }
                        if self.show_log && link(ui, "Map met logboek openen", 13.0).clicked() { win::open_data_dir(); }
                    });
                });
                if self.show_log {
                    egui::Frame::new().fill(p.surface2).stroke(Stroke::new(1.0, p.line)).corner_radius(egui::CornerRadius::same(10)).inner_margin(egui::Margin::same(12)).show(ui, |ui| {
                        ui.set_width(ui.available_width());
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
        card(ui, 28, |ui| {
            ui.spacing_mut().item_spacing.y = 12.0;
            ui.vertical_centered(|ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                text(ui, "LAATSTE RESERVATIE", sb(12.0), p.muted);
                let ok = last.results.iter().filter(|r| matches!(r.state.as_deref(), Some("Created" | "Present"))).count();
                if !last.results.is_empty() { text(ui, &format!("{ok}/{}", last.results.len()), bold(54.0), if ok > 0 { p.ok } else { p.bad }); }
                para(ui, &format!("{} · {} · afgewerkt om {}", last.cfg.loc_name, cfg_days_text(&last.cfg), fmt_hm(last.at)), 14.5, p.muted);
            });
            if let Some(e) = &last.error { note(ui, Kind::Bad, e); }
            if !last.results.is_empty() { results_list(ui, &last.results, ("Niet gelukt", Some(Kind::Bad))); }
            ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                if button(ui, "Nieuwe reservatie", Btn::Primary, false, true).clicked() {
                    self.last_dismissed = true;
                    if self.me.is_some() { self.enter_plan(&ctx); } else { self.to_login(None); }
                }
            });
        });
    }
}
