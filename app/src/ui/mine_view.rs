//! Scherm "Mijn reservaties": je reservaties van vandaag tot eind volgende week, per reeks aansluitende blokken met
//! hun check-in, annuleren en "Ik vertrek vroeger". Daaronder de Incheckwacht: waarschuwen voor je check-in sluit en,
//! als je dat kiest, je plaats vlak voor het te laat is zelf vrijgeven.
//! Lezen en annuleren gebeuren in een achtergrondtaak (`backend`); de wacht zelf draait in haar eigen draad (`guard`).
use super::theme::*;
use super::{confirm, confirm_pick, page, take, App, Job, Pick, Tab};
use super::status_view::state_text;
use crate::backend::{self, Cancelled, Mine};
use crate::checkin::{self, CheckIn, Resv, Series};
use crate::guard::{self, GuardEvent, GuardSeries, GuardState, Mode};
use crate::util::*;
use egui::{Align, Context, Layout, Ui};
use std::time::{Duration, Instant};

/// Zo vaak de lijst vanzelf opnieuw ophalen terwijl het tabblad open staat.
const REFRESH: Duration = Duration::from_secs(60);
/// Instelling: de vraag bij de eerste keer "Waarschuwen en vrijgeven" is bevestigd.
const RELEASE_OK: &str = "incheckwachtVrijgevenBevestigd";
/// Vanaf zoveel voor het einde van de check-in staat "Check in vóór …" in de waarschuwingskleur.
const SOON_MS: i64 = 15 * 60_000;

/// Een gevraagde annulering (het vraagvenster): de blokken van één reeks die nog niet voorbij zijn.
struct Ask { early: bool, what: String, ids: Vec<String>, picks: Vec<Pick>, buddies: Vec<String> }

/// Alles wat dit scherm onthoudt.
#[derive(Default)]
pub struct MineUi {
    /// Het tabblad stond vorig beeld al open (om te weten wanneer het opengaat).
    open: bool,
    data: Option<Mine>,
    /// (fout, sessie verlopen)
    err: Option<(String, bool)>,
    job: Option<Job<Result<Mine, (String, bool)>>>,
    loaded: Option<Instant>,
    ask: Option<Ask>,
    cancel_job: Option<Job<Result<Cancelled, String>>>,
    cancel_err: Option<String>,
    /// Instellingen van de Incheckwacht: wat net gekozen is (tot het bewaard is) en het resultaat.
    guard_job: Option<Job<Result<(), String>>>,
    guard_want: Option<(Mode, i64, bool)>,
    guard_err: Option<String>,
    /// Gevraagd: "Waarschuwen en vrijgeven" aanzetten (vraagvenster open), met deze tijd en "ook als de app gesloten is".
    ask_release: Option<(i64, bool)>,
    show_events: bool,
    /// Alleen voor schermafdrukken (BLOKMAP_UI=guarddemo): de nagebootste Incheckwacht.
    demo_guard: Option<GuardState>,
    demo_done: bool,
}
impl MineUi {
    /// Ligt er een vraagvenster van dit scherm open?
    pub(super) fn modal_open(&self) -> bool { self.ask.is_some() || self.ask_release.is_some() }
    /// Het tabblad is (niet meer) te zien: bij de volgende keer openen wordt de lijst ververst.
    pub(super) fn leave(&mut self) { self.open = false; self.ask = None; self.ask_release = None; }
    /// Voor de tests (`/api/state` → "ui"): wat het scherm toont.
    pub(super) fn summary(&self) -> serde_json::Value {
        let (n, b) = self.data.as_ref().map(|m| (m.series.len(), m.series.iter().map(|s| s.blocks.len()).sum::<usize>())).unwrap_or((0, 0));
        serde_json::json!({ "loaded": self.data.is_some(), "series": n, "blocks": b, "error": self.err.as_ref().map(|e| e.0.clone()), "dialog": self.modal_open() })
    }
}

/// "Vandaag", "Morgen", anders "woensdag 16 december".
fn day_head(day: &str) -> String {
    let today = today_bxl();
    if day == today { "Vandaag".into() } else if day == add_days(&today, 1) { "Morgen".into() } else { fmt_day_long(day) }
}
/// "08:30–13:00"
fn hours(s: &Series) -> String { format!("{}–{}", s.blocks[0].start_time, s.blocks.last().map(|b| b.end_time.as_str()).unwrap_or("")) }
/// Zone en plaats van één blok: "Tafel C · plaats 12".
fn place(b: &Resv) -> String {
    let mut v: Vec<String> = Vec::new();
    if !b.zone_name.is_empty() { v.push(b.zone_name.clone()); }
    if let Some(s) = &b.seat { v.push(format!("plaats {s}")); }
    v.join(" · ")
}
/// "reservaties ophalen mislukt" → "Reservaties ophalen mislukt" (foutmeldingen uit `backend` als zin).
fn upper_first(s: &str) -> String { let mut c = s.chars(); c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default() }
/// De tweede regel van een reeks: zone(s), plaats(en) en met wie.
fn detail(s: &Series) -> String {
    let mut zones: Vec<String> = Vec::new();
    let mut seats: Vec<String> = Vec::new();
    for b in &s.blocks {
        if !b.zone_name.is_empty() && !zones.contains(&b.zone_name) { zones.push(b.zone_name.clone()); }
        if let Some(x) = &b.seat { if !seats.contains(x) { seats.push(x.clone()); } }
    }
    let mut v: Vec<String> = Vec::new();
    if !zones.is_empty() { v.push(join_nl(&zones)); }
    match seats.len() { 0 => {} 1 => v.push(format!("plaats {}", seats[0])), _ => v.push(format!("plaatsen {}", join_nl(&seats))) }
    if !s.buddies.is_empty() { v.push(format!("met {}", join_nl(&s.buddies))); }
    v.join(" · ")
}
/// De toestand van een reeks in één woord (zoals bij "Per blok").
fn series_state(s: &Series) -> (&'static str, Option<Kind>) {
    let st = match s.kind {
        checkin::Kind::Placed => if s.blocks.iter().any(|b| b.state == "Present") { "Present" } else { "Created" },
        checkin::Kind::Waiting => s.blocks[0].state.as_str(),
        checkin::Kind::Missed => "Absent",
    };
    state_text(Some(st), ("Onbekend", None))
}
/// Een regel met links tekst (mag over meerdere regels lopen) en rechts één knop of link (`right`; None: alleen tekst).
/// De knop komt eerst (rechts); de tekst krijgt de rest van de breedte en staat, als ze lager is dan de knop, in het
/// midden van de knophoogte (de hoogte van de tekst komt van het vorige beeld).
fn with_action(ui: &mut Ui, salt: &str, left: impl FnOnce(&mut Ui), right: Option<impl FnOnce(&mut Ui)>) {
    let Some(right) = right else { left(ui); return };
    let id = ui.scope_id().with(salt);
    let h_prev: f32 = ui.ctx().data(|d| d.get_temp(id)).unwrap_or(20.0);
    ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
        ui.spacing_mut().item_spacing.x = 16.0;
        let rh = ui.scope(right).response.rect.height();
        ui.with_layout(Layout::top_down(Align::Min), |ui| {
            ui.set_width(ui.available_width());
            let pad = ((rh - h_prev) / 2.0).max(0.0);
            ui.add_space(pad);
            let top = ui.cursor().top();
            left(ui);
            let h = ui.min_rect().bottom() - top;
            ui.ctx().data_mut(|d| d.insert_temp(id, h));
        });
    });
}

impl App {
    pub(super) fn view_mine(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let opened = !std::mem::replace(&mut self.mine.open, true);
        self.mine_pump(&ctx, opened);
        let g = self.guard_now();
        let data = self.mine.data.clone();
        let now = now_ms();
        page(ui, 760.0, |ui| {
            ui.spacing_mut().item_spacing.y = 16.0;
            self.mine_head(ui, data.as_ref());
            if let Some(e) = self.mine.cancel_err.clone() { note(ui, Kind::Bad, &e); }
            if let Some((e, expired)) = self.mine.err.clone() {
                note(ui, if expired { Kind::Warn } else { Kind::Bad }, &if expired { "Je sessie bij Blokmap is verlopen. Log opnieuw in om je reservaties te zien.".to_string() } else { format!("{}. Probeer het zo opnieuw.", upper_first(e.trim_end_matches('.'))) });
                if expired {
                    if button(ui, "Opnieuw inloggen", Btn::Primary, false, true).clicked() { self.to_login(Some("Je sessie is verlopen. Log opnieuw in.".into())); return; }
                } else if data.is_none() && button(ui, "Opnieuw proberen", Btn::Plain, false, self.mine.job.is_none()).clicked() {
                    self.mine_load(&ctx);
                }
            }
            match &data {
                None if self.mine.err.is_none() => { ui.horizontal(|ui| { spinner(ui, 18.0); text(ui, "Reservaties laden…", f(14.0), pal(ui.ctx()).muted); }); }
                None => {}
                Some(m) if m.series.is_empty() => self.mine_empty(ui),
                Some(m) => self.mine_list(ui, m, &g, now),
            }
            ui.add_space(4.0);
            self.guard_card(ui, &g, now);
            if self.dbg("bottom") { ui.scroll_to_cursor(Some(Align::BOTTOM)); } // schermafdruk van het onderste deel
        });
        // Klok en tijden op het scherm bijhouden; de lijst zelf ververst om de minuut.
        ctx.request_repaint_after(Duration::from_secs(1));
    }

    /// Verwerkt wat er in de achtergrond klaar is en haalt de lijst op als ze nodig is.
    fn mine_pump(&mut self, ctx: &Context, opened: bool) {
        if let Some(r) = take(&mut self.mine.job) {
            self.mine.loaded = Some(Instant::now());
            match r {
                Ok(m) => {
                    // Een reeks die de wacht nog volgt, is nu ingecheckt: laat de wacht opnieuw lezen (anders toont
                    // haar regel tot haar volgende lezing nog "geeft je plaats vrij").
                    if !self.mine_demo() && m.series.iter().any(|s| s.checkin == CheckIn::Done && guard::snapshot().series.iter().any(|g| g.key == s.key)) { guard::poke(); }
                    self.mine.data = Some(m);
                    self.mine.err = None;
                }
                Err(e) => { if e.1 { self.mine.data = None; } self.mine.err = Some(e); }
            }
            // Schermafdruk van het vraagvenster (BLOKMAP_UI=minecancel): het venster van een reeks met een buddy.
            if self.dbg("minecancel") && !self.mine.demo_done {
                self.mine.demo_done = true;
                let pick = self.mine.data.as_ref().and_then(|m| m.series.iter().find(|s| !s.buddies.is_empty() && s.blocks.len() > 1).or(m.series.first()).cloned());
                if let Some(s) = pick { self.ask_cancel(&s, false, now_ms()); }
            }
        }
        if let Some(r) = take(&mut self.mine.cancel_job) {
            match r {
                Ok(c) => { self.mine.cancel_err = None; self.toast(if c.gone.len() == 1 { "Geannuleerd: 1 blok." } else { "Geannuleerd." }); }
                Err(e) => self.mine.cancel_err = Some(e),
            }
            self.mine_load(ctx);
        }
        if let Some(r) = take(&mut self.mine.guard_job) {
            // De vraag bij de eerste keer "Waarschuwen en vrijgeven" telt pas als bevestigd als die stand echt bewaard is.
            if r.is_ok() && self.mine.guard_want.is_some_and(|w| w.0 == Mode::Release) { set_setting(RELEASE_OK, serde_json::json!(true)); }
            self.mine.guard_want = None;
            self.mine.guard_err = r.err();
        }
        if self.dbg("guardask") && !self.mine.demo_done {
            self.mine.demo_done = true;
            let g = self.guard_now();
            self.mine.ask_release = Some((g.lead_min, g.wake));
        }
        // Bij het openen van het tabblad (als de lijst niet net opgehaald is) en daarna om de minuut.
        let age = self.mine.loaded.map(|t| t.elapsed());
        let due = age.is_none_or(|a| a > REFRESH || (opened && a > Duration::from_secs(5)));
        if due && self.mine.job.is_none() && self.mine.cancel_job.is_none() { self.mine_load(ctx); }
    }
    fn mine_load(&mut self, ctx: &Context) {
        if self.mine.job.is_some() { return; }
        let demo = self.mine_demo();
        let guard = self.dbg("guarddemo");
        self.mine.job = Some(Job::spawn(ctx, move || if demo { Ok(demo_mine(guard)) } else { backend::read_reservations().map_err(|e| (e.msg(), e.is_expired())) }));
    }
    /// Voorbeeldgegevens in plaats van Blokmap (alleen voor schermafdrukken).
    fn mine_demo(&self) -> bool { ["minedemo", "minecancel", "guarddemo"].iter().any(|f| self.dbg(f)) }
    /// De toestand van de Incheckwacht (zonder netwerk; mag elk beeld).
    fn guard_now(&mut self) -> GuardState {
        if self.dbg("guarddemo") {
            if self.mine.demo_guard.is_none() { self.mine.demo_guard = self.mine.data.as_ref().map(demo_guard); }
            if let Some(g) = &self.mine.demo_guard { return g.clone(); }
        }
        guard::snapshot()
    }

    fn mine_head(&mut self, ui: &mut Ui, data: Option<&Mine>) {
        let ctx = ui.ctx().clone();
        let p = pal(&ctx);
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            ui.horizontal(|ui| {
                text(ui, "Mijn reservaties", bold(24.0), p.text);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    let busy = self.mine.job.is_some();
                    if icon_button(ui, Icon::Refresh, "Vernieuwen").clicked() && !busy { self.mine_load(&ctx); }
                    let when = if busy { "bijwerken…".to_string() } else { data.map(|m| format!("bijgewerkt {}", fmt_hm(m.fetched_at))).unwrap_or_default() };
                    text(ui, &when, f(12.5), p.muted);
                });
            });
            para(ui, "Je reservaties van vandaag tot en met volgende week, zoals Blokmap ze kent.", 14.0, p.muted);
        });
    }

    fn mine_empty(&mut self, ui: &mut Ui) {
        let p = pal(ui.ctx());
        card(ui, 20, |ui| {
            ui.spacing_mut().item_spacing.y = 12.0;
            para(ui, "Je hebt geen reservaties voor de komende dagen.", 14.0, p.text);
            if button(ui, "Een reservatie plannen", Btn::Plain, false, true).clicked() { self.tab = Tab::Book; }
        });
    }

    /// De reeksen, per dag onder een kopje.
    fn mine_list(&mut self, ui: &mut Ui, m: &Mine, g: &GuardState, now: i64) {
        let mut list: Vec<&Series> = m.series.iter().collect();
        list.sort_by(|a, b| (&a.day, a.blocks[0].starts_at).cmp(&(&b.day, b.blocks[0].starts_at)));
        let mut days: Vec<&str> = list.iter().map(|s| s.day.as_str()).collect();
        days.dedup();
        for day in days {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 8.0;
                eyebrow(ui, &day_head(day));
                for s in list.iter().filter(|s| s.day == day) { ui.push_id(&s.key, |ui| self.series_card(ui, s, g, now)); }
            });
        }
    }

    /// Eén reeks: waar en wanneer, de toestand, de check-in, en wat je ermee kan.
    fn series_card(&mut self, ui: &mut Ui, s: &Series, g: &GuardState, now: i64) {
        let ctx = ui.ctx().clone();
        let p = pal(&ctx);
        let n = s.blocks.len();
        let end = s.blocks.iter().map(|b| b.ends_at).max().unwrap_or(0);
        let running = s.blocks[0].starts_at <= now && now < end;
        let later = s.blocks.iter().any(|b| b.starts_at > now);
        let early = s.checkin == CheckIn::Done && running && later;
        card(ui, 18, |ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            // Kop links (loopt bij een lange naam door op een volgende regel), toestand rechts.
            let mut head = format!("{} · {}", s.loc_name, hours(s));
            if n > 1 { head.push_str(&format!(" · {n} blokken")); }
            let (t, k) = series_state(s);
            with_action(ui, "head", |ui| { ui.add(egui::Label::new(egui::RichText::new(&head).font(sb(14.5)).color(p.text)).wrap()); }, Some(|ui: &mut Ui| { badge(ui, t, k); }));
            let d = detail(s);
            if !d.is_empty() { text(ui, &d, f(13.0), p.muted); }
            ui.add_space(6.0);
            // check-in, en rechts annuleren (niet meer als elk blok voorbij is)
            let action = match s.kind {
                checkin::Kind::Missed => None,
                _ if end <= now => None,
                _ if early => Some("Ik vertrek vroeger"),
                _ => Some("Annuleren"),
            };
            let busy = self.mine.cancel_job.is_some();
            let mut ask = false;
            with_action(ui, "checkin", |ui| checkin_line(ui, s, now), action.map(|a| |ui: &mut Ui| { ask = button(ui, a, Btn::Plain, false, !busy).clicked(); }));
            if ask { self.ask_cancel(s, early, now); }
            // De Incheckwacht voor deze reeks: alleen zolang de eigen, verse lijst van dit tabblad nog een open check-in
            // toont (de lijst van de wacht kan ouder zijn, bv. net na het inchecken).
            if let Some(gs) = g.series.iter().find(|x| x.key == s.key).filter(|x| g.active && g.mode != Mode::Off && x.closes > now && s.kind == checkin::Kind::Placed && matches!(s.checkin, CheckIn::Window { .. })) {
                self.guard_line(ui, g, gs, now);
            }
        });
    }
    /// Wat de Incheckwacht met deze reeks doet, met "Niet vrijgeven" of "Toch vrijgeven" erbij, onder een lijn.
    /// Niets te zeggen (alleen waarschuwen, en de waarschuwing is voorbij): geen lijn.
    fn guard_line(&mut self, ui: &mut Ui, g: &GuardState, gs: &GuardSeries, now: i64) {
        let ctx = ui.ctx().clone();
        let p = pal(&ctx);
        let busy = self.mine.guard_job.is_some();
        let warn_txt = (!gs.warned && gs.warn_at > now).then(|| format!("De Incheckwacht waarschuwt je om **{}** als je dan nog niet ingecheckt bent.", fmt_hm(gs.warn_at)));
        if g.mode != Mode::Release && warn_txt.is_none() { return; }
        ui.add_space(6.0);
        hline(ui);
        ui.add_space(6.0);
        let mut hold = None;
        if g.mode == Mode::Release && gs.hold {
            // Kwam de waarschuwing al, dan komt er geen meer: niets beloven.
            let t = if gs.warned { "De Incheckwacht geeft deze reservatie niet vrij." } else { "De Incheckwacht geeft deze reservatie niet vrij. De waarschuwing krijg je wel." };
            with_action(ui, "guard", |ui| { para(ui, t, 13.5, p.muted); }, Some(|ui: &mut Ui| {
                if link(ui, "Toch vrijgeven", 13.5).on_hover_text("De Incheckwacht waarschuwt je eerst opnieuw en geeft daarna je eerstvolgende blok vrij als je niet incheckt.").clicked() && !busy { hold = Some(false); }
            }));
        } else if g.mode == Mode::Release && gs.will_release {
            with_action(ui, "guard", |ui| { let t = match &gs.release_block {
                Some(b) => format!("De Incheckwacht geeft je blok **{b}** vrij om **{}** als je niet incheckt. De blokken erna blijven staan.", fmt_hm(gs.release_at)),
                None => format!("De Incheckwacht geeft je plaats vrij om **{}** als je niet incheckt.", fmt_hm(gs.release_at)),
            };
            para(ui, &t, 13.5, p.text); }, Some(|ui: &mut Ui| {
                let tip = if gs.warned { "De app geeft je plaats dan niet zelf vrij. Check je niet op tijd in, dan zet Blokmap je toch op afwezig." } else { "De app geeft je plaats dan niet zelf vrij. Check je niet op tijd in, dan zet Blokmap je toch op afwezig. De waarschuwing krijg je wel nog." };
                if button(ui, "Niet vrijgeven", Btn::Plain, false, !busy).on_hover_text(tip).clicked() { hold = Some(true); }
            }));
        } else if g.mode == Mode::Release {
            let why = gs.why_not.clone().unwrap_or_default();
            let mut t = warn_txt.map(|w| format!("{w} ")).unwrap_or_default();
            t.push_str(&format!("De app geeft deze reservatie niet zelf vrij ({why})."));
            para(ui, &t, 13.5, p.muted);
        } else if let Some(w) = warn_txt {
            para(ui, &w, 13.5, p.muted);
        }
        if let Some(h) = hold { self.guard_hold(&ctx, &gs.key, h); }
    }

    /// Opent het vraagvenster om (een deel van) een reeks te annuleren.
    /// Bij "Ik vertrek vroeger" alleen de blokken die nog moeten beginnen (het blok waarin je zit, blijft staan), allemaal
    /// aangevinkt. Bij "Annuleren" staat niets aangevinkt: meestal wil je maar een paar blokken kwijt ("Alle blokken").
    fn ask_cancel(&mut self, s: &Series, early: bool, now: i64) {
        let blocks: Vec<&Resv> = s.blocks.iter().filter(|b| b.ends_at > now && (!early || b.starts_at > now)).collect();
        if blocks.is_empty() { self.toast(if early { "Er is geen later blok meer om vrij te geven." } else { "Deze reservatie is al voorbij." }); return; }
        let picks = blocks.iter().map(|b| {
            let mut det = place(b);
            if b.starts_at <= now { det = if det.is_empty() { "nu bezig".into() } else { format!("nu bezig · {det}") }; }
            Pick { label: format!("{}–{}", b.start_time, b.end_time), detail: det, on: early }
        }).collect();
        let day = if s.day == today_bxl() { "vandaag".to_string() } else { fmt_day_long(&s.day) };
        self.mine.ask = Some(Ask { early, what: format!("{} · {day}", s.loc_name), ids: blocks.iter().map(|b| b.id.clone()).collect(), picks, buddies: s.buddies.clone() });
    }

    /// De vraagvensters van dit scherm (annuleren, en de eerste keer "Waarschuwen en vrijgeven").
    pub(super) fn mine_overlays(&mut self, ctx: &Context) {
        if let Some(mut a) = self.mine.ask.take() {
            let mut choice = 0;
            let (title, body, danger) = if a.early {
                ("Vroeger vertrekken", format!("**{}**. De blokken die nog moeten beginnen, geef je vrij; het blok waarin je nu zit, blijft staan. Je plaats komt meteen vrij voor iemand anders. Dat kan je niet ongedaan maken.", a.what), "Blokken vrijgeven")
            } else {
                ("Reservatie annuleren", format!("**{}**. Vink aan wat je wil annuleren. Je plaats komt meteen vrij voor iemand anders. Dat kan je niet ongedaan maken.", a.what), "Reservatie annuleren")
            };
            let buddy = if a.buddies.is_empty() { String::new() } else { format!("Je reserveerde samen met {}. De app annuleert alleen jouw reservatie; of Blokmap die van hen laat staan, is niet zeker. Laat het hen weten.", join_nl(&a.buddies)) };
            confirm_pick(ctx, "mine-cancel", title, &body, &mut a.picks, &buddy, "Terug", danger, &mut choice);
            match choice {
                1 | 3 => {}
                2 => {
                    let ids: Vec<String> = a.ids.iter().zip(a.picks.iter()).filter(|(_, k)| k.on).map(|(id, _)| id.clone()).collect();
                    self.mine.cancel_err = None;
                    let demo = self.mine_demo();
                    self.mine.cancel_job = Some(Job::spawn(ctx, move || if demo { Err("Dit is een voorbeeld: er werd niets geannuleerd.".to_string()) } else { backend::cancel(&ids) }));
                }
                _ => self.mine.ask = Some(a),
            }
        }
        if let Some((lead, wake)) = self.mine.ask_release {
            let mut choice = 0;
            let body = format!("Check je niet in, dan geeft de app **{lead} minuten voor het einde van de check-in** het eerstvolgende blok zelf vrij, zodat iemand anders het kan gebruiken. De blokken erna blijven staan: daarvoor check je in rond de start van het volgende blok, en de app waarschuwt je opnieuw. Eerst krijg je een melding met het uur; kies je dan **Niet vrijgeven**, dan geeft de app niets vrij (inchecken moet je wel nog op tijd). Verbergt Windows die melding (bv. met Niet storen), dan merkt de app dat niet en geeft ze het blok toch vrij.\n\nDe wacht werkt alleen terwijl de app draait of door Windows gestart wordt. Ze kijkt dan naar al je Blokmap-reservaties van deze en volgende week, ook die van blokmap.com of je gsm. Reservaties samen met vrienden, en reservaties waarover de app iets niet zeker weet, geeft ze nooit vrij: daarvoor krijg je alleen een melding.");
            confirm(ctx, "guard-release", "Waarschuwen en vrijgeven?", &body, "Terug", "Vrijgeven aanzetten", &mut choice);
            match choice {
                1 | 3 => self.mine.ask_release = None,
                2 => {
                    self.mine.ask_release = None;
                    self.guard_set(ctx, Mode::Release, lead, wake);
                }
                _ => {}
            }
        }
    }

    // ───────────────────────── Incheckwacht ─────────────────────────
    fn guard_card(&mut self, ui: &mut Ui, g: &GuardState, now: i64) {
        let ctx = ui.ctx().clone();
        let p = pal(&ctx);
        card(ui, 20, |ui| {
            ui.spacing_mut().item_spacing.y = 10.0;
            sec_head(ui, "Incheckwacht", if g.active { "staat aan" } else { "" });
            para(ui, "Check je in een zone met check-in niet op tijd in, dan zet Blokmap je op afwezig en komt je plaats vrij. De Incheckwacht waarschuwt je vooraf en kan je plaats zelf vrijgeven vlak voor het te laat is.", 13.5, p.muted);
            let (mode, lead, wake) = self.mine.guard_want.unwrap_or((g.mode, g.lead_min, g.wake));
            let sel = match mode { Mode::Off => 0, Mode::Warn => 1, Mode::Release => 2 };
            if let Some(i) = segmented(ui, &["Uit", "Waarschuwen", "Waarschuwen en vrijgeven"], sel, &[]) {
                let to = [Mode::Off, Mode::Warn, Mode::Release][i];
                let asked = setting(RELEASE_OK).and_then(|v| v.as_bool()).unwrap_or(false);
                if to == Mode::Release && !asked { self.mine.ask_release = Some((lead, wake)); } else { self.guard_set(&ctx, to, lead, wake); }
            }
            if mode == Mode::Release {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    text(ui, "Vrijgeven", f(13.5), p.muted);
                    let cur = match lead { 3 => 0, 10 => 2, _ => 1 };
                    if let Some(i) = segmented(ui, &["3 min", "5 min", "10 min"], cur, &[]) { self.guard_set(&ctx, mode, [3, 5, 10][i], wake); }
                    text(ui, "voor het einde van de check-in", f(13.5), p.muted);
                });
            }
            if mode != Mode::Off {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    if toggle(ui, wake, "Ook als de app gesloten is").clicked() { self.guard_set(&ctx, mode, lead, !wake); }
                    info_tip(ui, "Windows start de app dan vlak voor het moment en wekt je pc uit slaapstand. Laat je pc aan de stroom.");
                });
                if let Some(t) = g.task_at.filter(|t| wake && *t > now) { text(ui, &format!("Windows start de app zelf om {}.", fmt_when_short(t)), f(12.5), p.muted); }
            }
            text(ui, "De app kan niet voor jou inchecken: dat doe je zelf, met de QR-code ter plaatse.", f(12.5), p.muted);
            if let Some(e) = &self.mine.guard_err { note(ui, Kind::Bad, e); }
            if let Some(w) = &g.why_inactive { note(ui, Kind::Warn, w); }
            if let Some(e) = &g.task_error { note(ui, Kind::Warn, e); }
            if let Some(e) = &g.error { note(ui, Kind::Info, &format!("Blokmap antwoordt even niet goed ({e}). De Incheckwacht probeert het vanzelf opnieuw.")); }
            if !g.events.is_empty() {
                ui.add_space(2.0);
                hline(ui);
                ui.add_space(2.0);
                ui.horizontal(|ui| {
                    text(ui, "Wat gebeurde er?", sb(14.0), p.text);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if g.events.len() > 3 && link(ui, if self.mine.show_events { "Minder tonen" } else { "Alles tonen" }, 13.5).clicked() { self.mine.show_events = !self.mine.show_events; }
                    });
                });
                let n = if self.mine.show_events { g.events.len() } else { 3 };
                ui.spacing_mut().item_spacing.y = 6.0;
                for e in g.events.iter().rev().take(n) { event_line(ui, e); }
            }
        });
    }
    fn guard_set(&mut self, ctx: &Context, mode: Mode, lead: i64, wake: bool) {
        if self.mine.guard_job.is_some() { return; }
        self.mine.guard_err = None;
        if let Some(d) = self.mine.demo_guard.as_mut() { d.mode = mode; d.lead_min = lead; d.wake = wake; return; }
        self.mine.guard_want = Some((mode, lead, wake));
        self.mine.guard_job = Some(Job::spawn(ctx, move || guard::set(mode, lead, wake)));
    }
    fn guard_hold(&mut self, ctx: &Context, key: &str, hold: bool) {
        if self.mine.guard_job.is_some() { return; }
        if let Some(d) = self.mine.demo_guard.as_mut() {
            if let Some(x) = d.series.iter_mut().find(|x| x.key == key) { x.hold = hold; x.will_release = !hold; }
            return;
        }
        let key = key.to_string();
        self.mine.guard_job = Some(Job::spawn(ctx, move || guard::set_hold(&key, hold)));
    }
}

/// De check-in van een reeks in één regel, met een pictogram ervoor.
fn checkin_line(ui: &mut Ui, s: &Series, now: i64) {
    let p = pal(ui.ctx());
    let n = s.blocks.len();
    // Het vroegst mogelijke einde: is het anker niet zeker, dan kan de check-in vroeger sluiten dan berekend. Nooit
    // een vast uur tonen dat te laat kan zijn.
    let unsure = |closes: i64| s.earliest_closes.filter(|e| *e < closes);
    let (ic, col, t, font) = match (s.kind, s.checkin) {
        (checkin::Kind::Missed, _) => (Icon::Cross, p.bad, "Check-in gemist — Blokmap gaf je plaats vrij".to_string(), f(13.5)),
        (checkin::Kind::Waiting, _) => (Icon::Info, p.muted, "Nog geen plaats toegewezen".to_string(), f(13.5)),
        (_, CheckIn::Done) => (Icon::Check, p.ok, if n > 1 { format!("Ingecheckt voor alle {n} blokken") } else { "Ingecheckt".to_string() }, f(13.5)),
        (_, CheckIn::NotNeeded) => (Icon::Check, p.muted, "Geen check-in nodig in deze zone".to_string(), f(13.5)),
        (_, CheckIn::Window { closes, .. }) if now >= closes => (Icon::Cross, p.bad, if unsure(closes).is_some() { "De check-in is voorbij".to_string() } else { format!("De check-in sloot om {}", fmt_hm(closes)) }, f(13.5)),
        (_, CheckIn::Window { closes, .. }) if unsure(closes).is_some_and(|e| now >= e) => (Icon::Warn, p.warn, "Check zo snel mogelijk in: de app weet niet zeker tot wanneer het kan".to_string(), sb(13.5)),
        (_, CheckIn::Window { closes, .. }) if unsure(closes).is_some() => {
            let e = unsure(closes).unwrap_or(closes);
            let soon = e - now <= SOON_MS;
            (if soon { Icon::Warn } else { Icon::Info }, if soon { p.warn } else { p.text }, format!("Check in vóór {} (vroegst mogelijke einde, niet zeker)", fmt_hm(e)), sb(13.5))
        }
        (_, CheckIn::Window { opens, closes }) if now < opens => (Icon::Info, p.muted, format!("Inchecken kan van {} tot {}", fmt_hm(opens), fmt_hm(closes)), f(13.5)),
        (_, CheckIn::Window { closes, .. }) => {
            let soon = closes - now <= SOON_MS;
            (if soon { Icon::Warn } else { Icon::Info }, if soon { p.warn } else { p.text }, format!("Check in vóór {}", fmt_hm(closes)), sb(13.5))
        }
        // Niet gekend (zones niet te lezen, of een later blok met een check-in die niet te berekenen is): niets
        // beloven, wel de regel niet leeg laten.
        (_, CheckIn::Unknown) => (Icon::Info, p.muted, "Tot wanneer je kan inchecken, is niet gekend".to_string(), f(13.5)),
    };
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        icon_ui(ui, 14.0, ic, col);
        let tc = if col == p.muted { p.muted } else if col == p.ok { p.text } else { col };
        text(ui, &t, font, tc);
    });
}
/// Eén gebeurtenis van de Incheckwacht: tijd (met de dag als het niet vandaag was) en tekst.
fn event_line(ui: &mut Ui, e: &GuardEvent) {
    let p = pal(ui.ctx());
    let day = bxl(e.at).format("%Y-%m-%d").to_string();
    let when = if day == today_bxl() { fmt_hm(e.at) } else { format!("{} {}", fmt_day_short(&day), fmt_hm(e.at)) };
    let col = match e.kind.as_str() { "error" => p.bad, "missed" => p.warn, "warn" | "release" => p.text, _ => p.muted };
    ui.add(egui::Label::new(egui::RichText::new(format!("{when}  {}", e.text)).font(mono(12.0)).color(col)).wrap());
}

// ───────────────────────── voorbeeldgegevens (alleen voor schermafdrukken: BLOKMAP_UI=minedemo, guarddemo) ─────────────────────────
fn demo_block(i: u32, state: &str, day: &str, start: i64, end: i64, zone: (i64, &str), seat: u32, buddies: &[&str]) -> Resv {
    let (a, b) = (fmt_hm(start), fmt_hm(end));
    Resv {
        id: format!("00000000-0000-4000-8000-{i:012}"), state: state.into(), day: day.into(), starts_at: crate::api::bxl_ms(day, &a).unwrap_or(start), ends_at: crate::api::bxl_ms(day, &b).unwrap_or(end),
        start_time: a, end_time: b, slot_id: Some(800 + i as i64), zone_id: Some(zone.0), zone_name: zone.1.into(), seat: Some(seat.to_string()),
        loc_id: Some(70), loc_name: "Universiteitsbibliotheek Boekentoren".into(), created_at: Some(start - 86_400_000), buddies: buddies.iter().map(|s| s.to_string()).collect(),
    }
}
/// Reeksen in verschillende toestanden, rond het uur van nu. `guard`: de reeksen voor de schermafdruk van de Incheckwacht.
fn demo_mine(guard: bool) -> Mine {
    let now = now_ms();
    let t0 = now - now.rem_euclid(5 * 60_000);
    let m = 60_000;
    let today = today_bxl();
    let tom = add_days(&today, 1);
    let at = |hm: &str| crate::api::bxl_ms(&tom, hm).unwrap_or(0);
    let (c, a, z) = ((152, "Tafel C"), (150, "Tafel A"), (36, "Oude leeszaal"));
    let rows = if guard {
        vec![
            demo_block(1, "Created", &today, t0 + 15 * m, t0 + 105 * m, c, 12, &[]),
            demo_block(2, "Created", &today, t0 + 105 * m, t0 + 195 * m, c, 12, &[]),
            demo_block(3, "Created", &tom, at("08:30"), at("10:00"), a, 4, &["Jan"]),
            demo_block(4, "Created", &tom, at("10:00"), at("11:30"), a, 4, &["Jan"]),
            demo_block(5, "Created", &tom, at("13:00"), at("14:30"), c, 7, &[]),
            demo_block(6, "Created", &tom, at("17:00"), at("18:30"), z, 31, &[]),
        ]
    } else {
        vec![
            demo_block(1, "Absent", &today, t0 - 300 * m, t0 - 210 * m, a, 4, &[]),
            demo_block(2, "Present", &today, t0 - 120 * m, t0 - 30 * m, c, 12, &[]),
            demo_block(3, "Created", &today, t0 - 30 * m, t0 + 60 * m, c, 12, &[]),
            demo_block(4, "Created", &today, t0 + 60 * m, t0 + 150 * m, c, 12, &[]),
            demo_block(5, "Created", &today, t0 + 180 * m, t0 + 270 * m, a, 9, &[]),
            demo_block(6, "Created", &tom, at("08:30"), at("10:00"), a, 4, &["Jan"]),
            demo_block(7, "Created", &tom, at("10:00"), at("11:30"), a, 4, &["Jan"]),
            demo_block(8, "Queued", &tom, at("13:00"), at("14:30"), c, 0, &[]),
            demo_block(9, "Created", &tom, at("17:00"), at("18:30"), z, 31, &[]),
        ].into_iter().map(|mut r| { if r.state == "Queued" { r.seat = None; r.zone_name.clear(); } r }).collect()
    };
    let rules = std::collections::HashMap::from([
        (152, checkin::ZoneRule { scannable: true, scan_start_sec: 1800, scan_end_sec: 1800 }),
        (150, checkin::ZoneRule { scannable: true, scan_start_sec: 1800, scan_end_sec: 1800 }),
        (36, checkin::ZoneRule { scannable: false, scan_start_sec: 0, scan_end_sec: 0 }),
    ]);
    Mine { series: checkin::series(rows, &rules, &Default::default()), fetched_at: now, server_now: Some(now), clock_skew: Some(0), clock_lag: 0, me_id: "me-1".into() }
}
/// De Incheckwacht op "vrijgeven", bij de reeksen van `demo_mine(true)`: één die ze vrijgeeft, één met een buddy
/// (alleen waarschuwen), één met "Niet vrijgeven", en wat gebeurtenissen van gisteren en vandaag.
fn demo_guard(m: &Mine) -> GuardState {
    let now = now_ms();
    let series = m.series.iter().filter_map(|s| {
        let CheckIn::Window { closes, .. } = s.checkin else { return None };
        let hold = s.blocks[0].start_time == "13:00";
        let why = if !s.buddies.is_empty() { Some(format!("je reserveerde samen met {}", join_nl(&s.buddies))) } else if hold { Some("je koos ‘Niet vrijgeven’".into()) } else { None };
        Some(GuardSeries { key: s.key.clone(), loc_name: s.loc_name.clone(), day: s.day.clone(), label: hours(s), warn_at: (closes - 15 * 60_000).max(s.anchor), release_at: closes - 5 * 60_000, closes, hold, warned: false, will_release: why.is_none(), release_block: (s.blocks.len() > 1).then(|| format!("{}–{}", s.blocks[0].start_time, s.blocks[0].end_time)), why_not: why })
    }).collect();
    let y = now - 86_400_000;
    let ev = |at: i64, kind: &str, text: &str| GuardEvent { at, kind: kind.into(), text: text.into() };
    let events = vec![
        ev(y - 5 * 3_600_000, "info", "Incheckwacht: waarschuwen en vrijgeven, 5 min voor het einde van de check-in."),
        ev(y - 3_600_000, "warn", "Nog niet ingecheckt: Universiteitsbibliotheek Boekentoren 13:00–14:30. Check in vóór 13:30. Vrijgeven om 13:25."),
        ev(y - 3_000_000, "release", "Plaats vrijgegeven: Universiteitsbibliotheek Boekentoren 13:00–14:30. Je was niet ingecheckt."),
        ev(now - 40 * 60_000, "info", "Niet vrijgeven: Universiteitsbibliotheek Boekentoren 13:00–14:30. De waarschuwing krijg je wel nog."),
    ];
    GuardState { mode: Mode::Release, lead_min: 5, wake: true, active: true, why_inactive: None, series, events, task_at: Some(now + 3 * 3_600_000), task_error: None, last_read: Some(now), next_at: Some(now + 3 * 3_600_000), error: None }
}
