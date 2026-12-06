//! Scherm 1: inloggen. Standaard in de app zelf (ingebouwd venster); als reserve via een Edge-venster of met cookies.
use super::theme::*;
use super::{page, App, Job};
use crate::api;
use crate::login;
use crate::win;
use egui::{pos2, vec2, Align, Align2, Layout, Rect, Sense, Stroke, Ui, UiBuilder};
use std::sync::OnceLock;

const BAR_H: f32 = 52.0;
/// De plaats van het ingebouwde inlogvenster binnen het scherm.
pub(super) fn web_area(body: Rect) -> Rect { Rect::from_min_max(pos2(body.left(), body.top() + BAR_H), body.max) }
fn can_edge() -> bool {
    static C: OnceLock<bool> = OnceLock::new();
    *C.get_or_init(|| win::find_browser().is_some())
}
/// (beveiligd?, sitenaam) van een adres.
fn split_url(url: &str) -> (bool, String) {
    let Some((scheme, rest)) = url.split_once("://") else { return (false, String::new()) };
    (scheme == "https", rest.split(['/', '?', '#']).next().unwrap_or("").to_string())
}

impl App {
    /// Geeft de rechthoek terug waar het ingebouwde inlogvenster moet staan (als het open is).
    pub(super) fn view_login(&mut self, ui: &mut Ui, body: Rect) -> Option<Rect> {
        if self.web.is_some() { return self.login_web(ui, body); }
        if self.edge_mode { page(ui, 640.0, |ui| self.login_edge(ui)); return None; }
        page(ui, 720.0, |ui| self.login_home(ui));
        None
    }

    fn login_web(&mut self, ui: &mut Ui, body: Rect) -> Option<Rect> {
        let p = pal(ui.ctx());
        let bar = Rect::from_min_max(body.min, pos2(body.right(), body.top() + BAR_H));
        let area = web_area(body);
        ui.painter().rect_filled(bar, 0.0, p.surface2);
        ui.painter().line_segment([bar.left_bottom(), bar.right_bottom()], Stroke::new(1.0, p.line));
        let (url, loading, busy) = match self.web.as_ref() { Some(w) => (w.url(), w.loading(), w.busy()), None => return None };
        let (mut back, mut restart) = (false, false);
        ui.scope_builder(UiBuilder::new().max_rect(bar.shrink2(vec2(14.0, 0.0))).layout(Layout::left_to_right(Align::Center)), |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            if button_ex(ui, "Terug", Btn::Ghost, false, !busy, None, Some(Icon::Back)).clicked() { back = true; }
            ui.add_space(6.0);
            let (secure, host) = split_url(&url);
            if !host.is_empty() && !busy {
                icon_ui(ui, 15.0, Icon::Lock, if secure { p.ok } else { p.warn });
                text(ui, &host, sb(13.5), p.text);
                if loading { ui.add_space(2.0); spinner(ui, 14.0); }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if button(ui, "Opnieuw beginnen", Btn::Ghost, false, !busy).clicked() { restart = true; }
                if ui.available_width() > 430.0 { text(ui, "Log in zoals altijd. De app merkt vanzelf wanneer je klaar bent.", f(12.5), p.muted); }
            });
        });
        ui.painter().rect_filled(area, 0.0, p.surface);
        spinner_at(ui, area.center() - vec2(0.0, 20.0), 34.0, p.accent, p.accent_soft);
        ui.painter().text(area.center() + vec2(0.0, 24.0), Align2::CENTER_CENTER, if busy { "Je login overnemen…" } else { "Blokmap laden…" }, sb(15.0), p.text);
        if back { self.web = None; return None; }
        if restart { if let Some(w) = self.web.as_ref() { w.restart(); w.focus(); } }
        if busy { None } else { Some(area) }
    }

    fn login_home(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let p = pal(&ctx);
        card(ui, 30, |ui| {
            ui.vertical_centered(|ui| {
                ui.spacing_mut().item_spacing.y = 12.0;
                ui.add_space(6.0);
                let (r, _) = ui.allocate_exact_size(vec2(68.0, 68.0), Sense::hover());
                ui.painter().rect_filled(r, 20.0, p.accent_soft);
                icon(ui.painter(), r.shrink(19.0), Icon::Login, p.accent, 2.4);
                ui.add_space(2.0);
                text(ui, "Log in met je Blokmap-account", bold(24.0), p.text);
                ui.scope(|ui| {
                    ui.set_max_width(520.0);
                    para(ui, "Zo kan de app straks **namens jou** reserveren. Je logt in op de echte Blokmap-site, hier in de app. Je wachtwoord komt nooit bij de app zelf terecht.", 14.5, p.muted);
                });
                if let Some(msg) = self.login_msg.clone() {
                    ui.scope(|ui| { ui.set_max_width(520.0); note(ui, Kind::Bad, &msg); });
                }
                ui.add_space(4.0);
                if self.web_failed {
                    ui.scope(|ui| { ui.set_max_width(520.0); note(ui, Kind::Warn, "Het ingebouwde inlogvenster werkt niet op deze pc. Gebruik een van de manieren hieronder."); });
                } else if button_ex(ui, "Inloggen op Blokmap", Btn::Primary, true, true, None, Some(Icon::Login)).clicked() {
                    self.login_msg = None;
                    self.web_request = true;
                }
                text(ui, "Met Google, je UGent-account (Microsoft) of e-mail: net zoals op de site.", f(12.5), p.muted);
                ui.add_space(4.0);
            });
            ui.add_space(10.0);
            hline(ui);
            ui.add_space(4.0);
            disclosure(ui, "Lukt het niet? Andere manieren om in te loggen", &mut self.alt_open);
            if self.alt_open {
                ui.add_space(6.0);
                self.login_alternatives(ui);
            }
        });
    }

    fn login_alternatives(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let p = pal(&ctx);
        ui.spacing_mut().item_spacing.y = 10.0;
        if can_edge() {
            egui::Frame::new().fill(p.surface2).stroke(Stroke::new(1.0, p.line)).corner_radius(egui::CornerRadius::same(12)).inner_margin(egui::Margin::same(16)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                text(ui, "Inloggen in een Edge-venster", sb(15.0), p.text);
                para(ui, "Weigert Google of Microsoft de login in de app? Dan opent er een gewoon Edge-venster (met een eigen profiel, los van je gewone browser). Daar log je in; de app neemt je login over als je klaar bent.", 13.5, p.muted);
                ui.add_space(2.0);
                if button(ui, "Edge-venster openen", Btn::Plain, false, true).clicked() {
                    match login::start_window_login() {
                        Ok(()) => { self.edge_mode = true; self.edge_reading = false; self.login_msg = None; }
                        Err(e) => self.login_msg = Some(e.msg()),
                    }
                }
            });
        }
        egui::Frame::new().fill(p.surface2).stroke(Stroke::new(1.0, p.line)).corner_radius(egui::CornerRadius::same(12)).inner_margin(egui::Margin::same(16)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 10.0;
            text(ui, "Inloggen met cookies (handmatig)", sb(15.0), p.text);
            note(ui, Kind::Info, "**Wat zijn cookies?** Als je inlogt op een website, bewaart je browser een soort digitaal toegangsbewijs: een cookie. Met dat bewijs weet Blokmap dat jij het bent. Door het hier te plakken, kan de app voor jou reserveren.");
            numbered(ui, 1, |ui| {
                para(ui, "Open blokmap.com in je gewone browser (Chrome of Edge) en **log in**.", 13.5, p.text);
                if link(ui, "blokmap.com openen", 13.0).clicked() { win::open_url("https://blokmap.com"); }
            });
            numbered(ui, 2, |ui| {
                para(ui, "Installeer de gratis extensie **Cookie-Editor** en klik op \"Toevoegen\".", 13.5, p.text);
                ui.horizontal(|ui| {
                    ui.spacing_mut().interact_size.y = 0.0;
                    if link(ui, "Voor Chrome", 13.0).clicked() { win::open_url("https://chromewebstore.google.com/detail/cookie-editor/hlkenndednhfkekhgcdicdfddnkalmdm"); }
                    text(ui, "·", f(13.0), p.muted);
                    if link(ui, "Voor Edge", 13.0).clicked() { win::open_url("https://microsoftedge.microsoft.com/addons/detail/cookieeditor/neaplmfkghagebokkhpjpoebhdledlfi"); }
                });
            });
            numbered(ui, 3, |ui| { para(ui, "Ga terug naar het tabblad van blokmap.com. Klik rechtsboven op het **puzzelstukje** en dan op **Cookie-Editor**.", 13.5, p.text); });
            numbered(ui, 4, |ui| { para(ui, "Klik onderaan op **Export** en kies **JSON**. Je cookies staan nu op je klembord (je ziet \"Copied\").", 13.5, p.text); });
            numbered(ui, 5, |ui| { para(ui, "Klik in het vak hieronder, druk op **Ctrl + V** en klik op **Inloggen met cookies**.", 13.5, p.text); });
            ui.add(egui::TextEdit::multiline(&mut self.cookie_text)
                .hint_text("Plak hier je cookies, bv. [{\"name\":\"blokmap_access_token\",\"value\":\"eyJ…\"}, …]")
                .desired_rows(4).desired_width(f32::INFINITY).font(mono(12.5)).margin(egui::Margin::same(10)));
            let busy = self.manual_job.is_some();
            ui.horizontal(|ui| {
                if button(ui, if busy { "Controleren…" } else { "Inloggen met cookies" }, Btn::Primary, false, !busy && !self.cookie_text.trim().is_empty()).clicked() {
                    let t = self.cookie_text.clone();
                    self.manual_msg = None;
                    self.manual_job = Some(Job::spawn(&ctx, move || login::manual_login(&t)));
                }
                if busy { spinner(ui, 16.0); }
            });
            if let Some(m) = self.manual_msg.clone() { note(ui, Kind::Bad, &m); }
            note(ui, Kind::Warn, "**Belangrijk:** sluit daarna blokmap.com in je browser en open het niet meer tot je reservatie klaar is. Anders kan Blokmap je sessie ongeldig maken. Deel je cookies met niemand: wie ze heeft, is jou op Blokmap.");
            disclosure(ui, "Geen extensie willen installeren?", &mut self.noext_open);
            if self.noext_open {
                numbered(ui, 1, |ui| { para(ui, "Open blokmap.com, log in en druk op **F12**.", 13.0, p.text); });
                numbered(ui, 2, |ui| { para(ui, "Kies bovenaan **Application** (of **Toepassing**, eventueel via **»**), links **Cookies** → **https://blokmap.com**.", 13.0, p.text); });
                numbered(ui, 3, |ui| { para(ui, "Kopieer de waarde (kolom Value) van **blokmap_access_token** en van **blokmap_refresh_token**.", 13.0, p.text); });
                numbered(ui, 4, |ui| {
                    para(ui, "Plak ze zo in het vak:", 13.0, p.text);
                    text(ui, "blokmap_access_token=WAARDE1; blokmap_refresh_token=WAARDE2", mono(12.0), p.muted);
                });
            }
        });
    }

    /// Reserve-manier: inloggen in een los Edge-venster.
    fn login_edge(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let p = pal(&ctx);
        let st = login::state();
        ctx.request_repaint_after(std::time::Duration::from_millis(300));
        if !st.active {
            match st.status {
                "ok" => { if let Some(me) = api::me() { self.after_login(&ctx, me); return; } self.edge_mode = false; }
                "nocookies" => { self.edge_mode = false; self.login_msg = Some("Je was nog niet ingelogd op Blokmap toen het Edge-venster dichtging. Probeer opnieuw en klik pas op \"Ik ben ingelogd\" als je je Blokmap-overzicht ziet.".into()); }
                "error" => { self.edge_mode = false; self.login_msg = Some(st.error.unwrap_or_else(|| "Inloggen mislukt. Probeer opnieuw.".into())); }
                _ => self.edge_mode = false,
            }
            return;
        }
        let reading = st.status == "reading" || self.edge_reading;
        card(ui, 28, |ui| {
            ui.spacing_mut().item_spacing.y = 12.0;
            ui.horizontal(|ui| {
                spinner(ui, 22.0);
                text(ui, match (st.status, reading) { (_, true) => "Je login overnemen…", ("waiting", _) => "Log in in het Edge-venster dat net opende", _ => "Edge-venster openen…" }, sb(17.0), p.text);
            });
            if st.status == "waiting" && !reading {
                numbered(ui, 1, |ui| { para(ui, "Log in op Blokmap zoals altijd (Google, UGent/Microsoft of e-mail). Zie je het venster niet? Kijk in je taakbalk.", 13.5, p.text); });
                numbered(ui, 2, |ui| { para(ui, "Zie je je Blokmap-overzicht? Klik dan hieronder op **Ik ben ingelogd**. Het Edge-venster gaat dan vanzelf dicht. Zelf sluiten mag ook.", 13.5, p.text); });
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    if button(ui, "Ik ben ingelogd", Btn::Primary, false, true).clicked() { self.edge_reading = true; login::done(); }
                    if button(ui, "Venster opnieuw openen", Btn::Plain, false, true).clicked() { let _ = login::start_window_login(); }
                    if button(ui, "Annuleren", Btn::Ghost, false, true).clicked() { login::cancel(); self.edge_mode = false; }
                });
            }
        });
    }
}
