//! Scherm 1: inloggen. Standaard in de app zelf (ingebouwd venster); als reserve via een Edge-venster of met cookies.
use super::theme::*;
use super::{page, App, Job};
use crate::api;
use crate::login;
use crate::win;
use egui::{pos2, vec2, Align, Layout, Margin, Rect, Stroke, Ui, UiBuilder};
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
        page(ui, 600.0, |ui| self.login_home(ui));
        None
    }

    fn login_web(&mut self, ui: &mut Ui, body: Rect) -> Option<Rect> {
        let p = pal(ui.ctx());
        let bar = Rect::from_min_max(body.min, pos2(body.right(), body.top() + BAR_H));
        let area = web_area(body);
        ui.painter().rect_filled(bar, 0.0, p.bg);
        ui.painter().line_segment([bar.left_bottom(), bar.right_bottom()], Stroke::new(1.0, p.line));
        let (url, loading, busy) = match self.web.as_ref() { Some(w) => (w.url(), w.loading(), w.busy()), None => return None };
        let (mut back, mut restart) = (false, false);
        ui.scope_builder(UiBuilder::new().max_rect(bar.shrink2(vec2(14.0, 0.0))).layout(Layout::left_to_right(Align::Center)), |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            if icon_btn(ui, Icon::Back, "Terug", Btn::Ghost, !busy).clicked() { back = true; }
            ui.add_space(6.0);
            let (secure, host) = split_url(&url);
            if !host.is_empty() && !busy {
                icon_ui(ui, 14.0, Icon::Lock, if secure { p.muted } else { p.warn });
                text(ui, &host, mono(13.0), p.text);
                if loading { ui.add_space(2.0); spinner(ui, 14.0); }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if icon_btn(ui, Icon::Refresh, "Opnieuw beginnen", Btn::Ghost, !busy).clicked() { restart = true; }
            });
        });
        ui.painter().rect_filled(area, 0.0, p.surface);
        spinner_at(ui, area.center(), 24.0, p.accent, p.line);
        if back { self.web = None; return None; }
        if restart { if let Some(w) = self.web.as_ref() { w.restart(); w.focus(); } }
        if busy { None } else { Some(area) }
    }

    fn login_home(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let p = pal(&ctx);
        card(ui, 28, |ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 10.0;
                text(ui, "Inloggen bij Blokmap", bold(22.0), p.text);
                if let Some(msg) = self.login_msg.clone() { note(ui, Kind::Bad, &msg); }
                ui.add_space(6.0);
                if self.web_failed {
                    note(ui, Kind::Warn, "Het inlogvenster werkt niet op deze pc. Kies hieronder.");
                } else if button_ex(ui, "Inloggen", Btn::Primary, true, true, Some(ui.available_width()), Some(Icon::Login)).clicked() {
                    self.login_msg = None;
                    self.web_request = true;
                }
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    icon_ui(ui, 13.0, Icon::Lock, p.muted);
                    text(ui, "Je wachtwoord ziet de app nooit", f(12.5), p.muted);
                });
            });
            ui.add_space(14.0);
            hline(ui);
            ui.add_space(4.0);
            disclosure(ui, "Andere manieren", &mut self.alt_open);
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
            inner_frame(ui, Margin::same(16), false, |ui| {
                ui.horizontal(|ui| {
                    text(ui, "Edge-venster", sb(14.5), p.text).on_hover_text("Weigert Google of Microsoft de login in de app? Log dan in in een apart Edge-venster.");
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if button_ex(ui, "Openen", Btn::Plain, false, true, None, Some(Icon::External)).clicked() {
                            match login::start_window_login() {
                                Ok(()) => { self.edge_mode = true; self.edge_reading = false; self.login_msg = None; }
                                Err(e) => self.login_msg = Some(e.msg()),
                            }
                        }
                    });
                });
            });
        }
        inner_frame(ui, Margin::same(16), false, |ui| {
            ui.spacing_mut().item_spacing.y = 10.0;
            text(ui, "Met cookies", sb(14.5), p.text);
            numbered(ui, 1, |ui| {
                ui.horizontal(|ui| {
                    para(ui, "Log in op **blokmap.com**", 13.5, p.text);
                    if link(ui, "openen", 13.0).clicked() { win::open_url("https://blokmap.com"); }
                });
            });
            numbered(ui, 2, |ui| {
                ui.horizontal(|ui| {
                    para(ui, "Installeer **Cookie-Editor**", 13.5, p.text);
                    if link(ui, "Chrome", 13.0).clicked() { win::open_url("https://chromewebstore.google.com/detail/cookie-editor/hlkenndednhfkekhgcdicdfddnkalmdm"); }
                    text(ui, "·", f(13.0), p.muted);
                    if link(ui, "Edge", 13.0).clicked() { win::open_url("https://microsoftedge.microsoft.com/addons/detail/cookieeditor/neaplmfkghagebokkhpjpoebhdledlfi"); }
                });
            });
            numbered(ui, 3, |ui| { para(ui, "Cookie-Editor → **Export** → **JSON**", 13.5, p.text); });
            numbered(ui, 4, |ui| { para(ui, "Plak hieronder (**Ctrl + V**)", 13.5, p.text); });
            ui.add(egui::TextEdit::multiline(&mut self.cookie_text)
                .hint_text("[{\"name\":\"blokmap_access_token\",\"value\":\"eyJ…\"}, …]")
                .desired_rows(4).desired_width(f32::INFINITY).font(mono(12.5)).margin(egui::Margin::same(10)));
            let busy = self.manual_job.is_some();
            ui.horizontal(|ui| {
                if button_ex(ui, if busy { "Controleren…" } else { "Inloggen" }, Btn::Primary, false, !busy && !self.cookie_text.trim().is_empty(), None, Some(Icon::Login)).clicked() {
                    let t = self.cookie_text.clone();
                    self.manual_msg = None;
                    self.manual_job = Some(Job::spawn(&ctx, move || login::manual_login(&t)));
                }
                if busy { spinner(ui, 16.0); }
            });
            if let Some(m) = self.manual_msg.clone() { note(ui, Kind::Bad, &m); }
            note(ui, Kind::Warn, "Sluit daarna blokmap.com in je browser. Deel je cookies met **niemand**.");
            disclosure(ui, "Zonder extensie", &mut self.noext_open);
            if self.noext_open {
                numbered(ui, 1, |ui| { para(ui, "blokmap.com → **F12** → **Application** → **Cookies**", 13.0, p.text); });
                numbered(ui, 2, |ui| {
                    para(ui, "Kopieer beide tokens en plak:", 13.0, p.text);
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
                "nocookies" => { self.edge_mode = false; self.login_msg = Some("Nog niet ingelogd toen het Edge-venster dichtging.".into()); }
                "error" => { self.edge_mode = false; self.login_msg = Some(st.error.unwrap_or_else(|| "Inloggen mislukt.".into())); }
                _ => self.edge_mode = false,
            }
            return;
        }
        let reading = st.status == "reading" || self.edge_reading;
        card(ui, 24, |ui| {
            ui.spacing_mut().item_spacing.y = 12.0;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                spinner(ui, 18.0);
                text(ui, match (st.status, reading) { (_, true) => "Login overnemen…", ("waiting", _) => "Log in in het Edge-venster", _ => "Edge-venster openen…" }, bold(17.0), p.text);
            });
            if st.status == "waiting" && !reading {
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    if button_ex(ui, "Ik ben ingelogd", Btn::Primary, false, true, None, Some(Icon::Check)).clicked() { self.edge_reading = true; login::done(); }
                    if icon_btn(ui, Icon::Refresh, "Venster opnieuw openen", Btn::Plain, true).clicked() { let _ = login::start_window_login(); }
                    if icon_btn(ui, Icon::Cross, "Annuleren", Btn::Ghost, true).clicked() { login::cancel(); self.edge_mode = false; }
                });
            }
        });
    }
}
