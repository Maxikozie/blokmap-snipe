//! Wat de app kan doen (plannen, testen, starten), gedeeld door het venster en de aansturing van buitenaf.
use crate::api::{self, Me, UpcomingDay};
use crate::engine::{self, Cfg, CfgDay};
use crate::login;
use crate::util::*;
use crate::watch;
use crate::win::{self, TaskInfo};
use serde::Serialize;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};

pub static AUTO: AtomicBool = AtomicBool::new(false);
pub static NO_WINDOW: AtomicBool = AtomicBool::new(false);
/// Gestart door de Windows-taak van "Vrije plaatsen" (`--watch`): het venster opent dan geminimaliseerd.
pub static WATCH_START: AtomicBool = AtomicBool::new(false);

// ───────────────────────── sessie ─────────────────────────
#[derive(Clone, Debug, Default)]
pub struct Session { pub me: Option<Me>, pub expired: bool, pub error: Option<String> }
pub fn session() -> Session {
    if api::load_cookie().is_empty() { return Session::default(); }
    match api::get_me() {
        Ok(me) => Session { me: Some(me), ..Default::default() },
        Err(e) if e.is_expired() => { api::clear_me(); Session { expired: true, ..Default::default() } }
        Err(e) => Session { error: Some(format!("Geen verbinding met Blokmap ({})", e.msg())), ..Default::default() },
    }
}
pub fn logout() -> Result<(), String> {
    if engine::running() { return Err("Er loopt een reservatie.".into()); }
    // Zonder login kan "Meteen reserveren" niets meer doen; alleen melden werkt wel verder.
    if watch::snapshot().cfg.is_some_and(|c| c.auto_book) && watch::running() { watch::stop(); }
    api::delete_cookie();
    api::clear_me();
    Ok(())
}

// ───────────────────────── planning ─────────────────────────
#[derive(Clone, Debug, Default)]
pub struct Plan { pub cfg: Option<Cfg>, pub task: Option<TaskInfo> }
impl Plan {
    pub fn scheduled(&self) -> bool { self.cfg.is_some() && self.task.is_some() }
}
pub fn plan() -> Plan {
    // Zonder geldige keuze is er niets gepland: dan hoeft Windows niet ondervraagd te worden (dat duurt even).
    match engine::valid_config() {
        Some(cfg) => Plan { cfg: Some(cfg), task: win::task_info() },
        None => Plan::default(),
    }
}
/// Bewaart de keuze. Eén dag of meerdere; de blokken kies je op één dag, voor de andere dagen gelden dezelfde uren.
pub fn save_config(loc: i64, wanted_days: &[String], slot_ids: &[i64], friend_ids: &[String], friend_names: &[String], zone_ids: &[i64], zone_names: &[String]) -> Result<Cfg, String> {
    // Met te veel vrienden weigert Blokmap de hele groep; de app zou dan alleen voor jou reserveren.
    if friend_ids.len() > api::MAX_FRIENDS { return Err(format!("Je kan hoogstens {} vrienden meenemen, net zoals op Blokmap.", api::MAX_FRIENDS)); }
    let days = api::get_upcoming_days(loc).map_err(|e| e.msg())?;
    let mut wanted: Vec<String> = wanted_days.to_vec();
    wanted.sort();
    wanted.dedup();
    let chosen: Vec<&UpcomingDay> = wanted.iter().filter_map(|x| days.iter().find(|d| &d.day == x)).collect();
    if chosen.is_empty() || chosen.len() != wanted.len() {
        return Err(if wanted.len() > 1 { "Een van deze dagen kan je niet (meer) kiezen." } else { "Deze dag kan je niet (meer) kiezen." }.into());
    }
    let labels: Vec<String> = chosen.iter().flat_map(|d| d.slots.iter()).filter(|s| slot_ids.contains(&s.id)).map(|s| s.label()).collect();
    let mut per_day: Vec<(CfgDay, Option<i64>)> = Vec::new();
    for d in &chosen {
        let sl: Vec<&api::DaySlot> = d.slots.iter().filter(|s| slot_ids.contains(&s.id) || (chosen.len() > 1 && labels.contains(&s.label()))).collect();
        if sl.is_empty() { continue; }
        let rfs: Vec<Option<i64>> = sl.iter().map(|s| parse_iso(&s.reservable_from)).collect();
        let rf = if rfs.iter().all(|r| r.is_some()) { rfs.iter().flatten().max().copied() } else { None };
        per_day.push((CfgDay { day: d.day.clone(), slot_ids: sl.iter().map(|s| s.id).collect(), slot_labels: sl.iter().map(|s| s.label()).collect() }, rf));
    }
    if per_day.is_empty() { return Err("Kies minstens één blok.".into()); }
    let rf = per_day[0].1;
    if per_day.iter().any(|(_, r)| match (r, rf) { (Some(a), Some(b)) => (a - b).abs() > 1000, _ => true }) {
        return Err("Deze dagen openen niet op hetzelfde moment. Plan ze apart.".into());
    }
    let rf = rf.unwrap_or(0);
    let l = api::get_location(loc).map_err(|e| e.msg())?;
    let me = api::me().or_else(|| api::get_me().ok());
    // Zonevoorkeur: alleen zones die op de gekozen dagen bestaan, hoogstens zes. Lukt het ophalen niet, dan zoals gekozen.
    let (zone_ids, zone_names): (Vec<i64>, Vec<String>) = match api::get_zones(loc) {
        Ok(all) => {
            let usable: Vec<i64> = zone_ids.iter().copied().filter(|id| per_day.iter().any(|(d, _)| all.iter().any(|z| z.id == *id && z.usable_on(&d.day)))).collect();
            api::zone_prefs(&usable, None, "").into_iter().filter_map(|id| all.iter().find(|z| z.id == id).map(|z| (z.id, z.name.clone()))).unzip()
        }
        Err(_) => api::zone_prefs(zone_ids, None, "").into_iter()
            .map(|id| (id, zone_ids.iter().position(|x| *x == id).and_then(|i| zone_names.get(i)).cloned().unwrap_or_else(|| format!("Zone {id}")))).unzip(),
    };
    let cfg = Cfg {
        loc,
        loc_name: l.name.clone(),
        day: per_day[0].0.day.clone(),
        days: per_day.iter().map(|(d, _)| d.clone()).collect(),
        slot_ids: per_day.iter().flat_map(|(d, _)| d.slot_ids.clone()).collect(),
        slot_labels: per_day.iter().flat_map(|(d, _)| d.slot_labels.clone()).collect(),
        friend_ids: friend_ids.to_vec(),
        friend_names: friend_names.to_vec(),
        zone_ids,
        zone_names,
        reservable_from: to_iso(rf),
        waiting_room_sec: l.waiting_room_sec.unwrap_or(0.0),
        profile_id: me.map(|m| m.id),
        saved_at: now_ms(),
    };
    let s = serde_json::to_string_pretty(&cfg).map_err(|e| e.to_string())?;
    write_atomic(&Files::config(), &s).map_err(|e| format!("Je keuze bewaren mislukte ({e})"))?;
    Ok(cfg)
}

#[derive(Clone, Debug, PartialEq)]
pub enum Scheduled { Now, Task(String) }
/// "Automatisch": plant de Windows-taak (of start meteen als de opening al heel dichtbij is).
pub fn schedule() -> Result<Scheduled, String> {
    let Some(cfg) = engine::valid_config() else { return Err("Geen geldige keuze.".into()) };
    if engine::running() { return Err("Er loopt al een reservatie in dit venster.".into()); }
    let rf = cfg.rf_ms().unwrap_or(0);
    if rf - 10 * 60_000 < now_ms() + 2 * 60_000 {
        engine::start(cfg).map_err(|e| e.msg())?;
        return Ok(Scheduled::Now);
    }
    let when = win::schedule_task(rf).map_err(|e| e.msg())?;
    win::start_awake_helper(rf + 45 * 60_000);
    Ok(Scheduled::Task(when))
}
/// "In dit venster wachten".
pub fn wait_here() -> Result<(), String> {
    let Some(cfg) = engine::valid_config() else { return Err("Geen geldige keuze.".into()) };
    win::unschedule_task();
    win::stop_awake_helper();
    engine::start(cfg).map_err(|e| e.msg())
}
pub fn cancel_plan() {
    win::unschedule_task();
    win::stop_awake_helper();
    engine::cancel();
    log("planning geannuleerd");
}
/// Start van de geplande taak (`--auto`). Geeft terug of de motor nu loopt door deze oproep.
pub fn auto_start() -> bool {
    if engine::running() { return false; }
    let Some(cfg) = engine::valid_config() else { warn("automatische start: geen geldige planning gevonden"); return false; };
    // Een reservestart van de taak mag een afgewerkte reservatie niet opnieuw beginnen.
    if let Some(last) = engine::last_result() {
        if last.phase == "done" && last.cfg.day == cfg.day && last.cfg.saved_at == cfg.saved_at { log("automatische start: deze reservatie is al afgewerkt"); return false; }
    }
    engine::start(cfg).is_ok()
}
/// Zelfherstel: staat er een planning maar draait de wakker-hou-helper niet (bv. na herstart), start hem opnieuw.
pub fn ensure_awake_helper() {
    let Some(cfg) = engine::valid_config() else { return };
    let until = cfg.rf_ms().unwrap_or(0) + 45 * 60_000;
    if win::awake_alive() || win::task_info().is_none() { return; }
    win::start_awake_helper(until);
    log(format!("wakker-houden hersteld tot {}", fmt_time(until)));
}

// ───────────────────────── "Test of alles klaar staat" ─────────────────────────
#[derive(Clone, Serialize, Debug)]
pub struct Check { pub ok: bool, pub text: String }
pub fn check() -> Vec<Check> { check_inner(false) }
/// Dezelfde controle, maar vóór het plannen (stap "Starten") op de keuze die net bewaard is met `save_config`:
/// de automatische start bestaat dan nog niet en telt dus niet als fout.
pub fn check_draft() -> Vec<Check> { check_inner(true) }
fn check_inner(draft: bool) -> Vec<Check> {
    let mut checks: Vec<Check> = Vec::new();
    let mut add = |ok: bool, text: String| checks.push(Check { ok, text });
    let cfg = engine::load_config();
    let valid = cfg.as_ref().map(|c| c.valid()).unwrap_or(false);
    let cfg = cfg.unwrap_or_default();
    let rf = cfg.rf_ms().unwrap_or(0);
    let me = match api::get_me() {
        Ok(me) => { add(true, format!("Ingelogd als {}", me.name)); Some(me) }
        Err(e) => { add(false, e.msg()); None }
    };
    if me.is_some() && valid {
        if let Some(rexp) = api::token_exp("blokmap_refresh_token") {
            let fine = rexp > rf + 30 * 60_000;
            add(fine, if fine { format!("Je login blijft geldig tot {}", fmt_when(rexp)) } else { "Je login verloopt voor de reservatie opent. Log uit en log opnieuw in.".into() });
        }
    }
    let days = if valid { cfg.days() } else { vec![] };
    let multi = days.len() > 1;
    let mut slots: Option<Vec<api::Slot>> = None;
    if valid {
        let got = (|| -> Res<Vec<api::Slot>> {
            let mut s = Vec::new();
            for d in &days { s.extend(engine::match_slots(d, &api::get_slots(cfg.loc, &d.day)?)); }
            Ok(s)
        })();
        match got {
            Ok(s) => {
                let n_want: usize = days.iter().map(|d| d.slot_ids.len()).sum();
                let on = if multi { format!("{} dagen ({})", days.len(), days.iter().map(|d| fmt_day_short(&d.day)).collect::<Vec<_>>().join(", ")) } else { cfg.day.clone() };
                add(s.len() == n_want, format!("{}/{} gekozen blokken gevonden op {on}", s.len(), n_want));
                slots = Some(s);
            }
            Err(e) => add(false, e.msg()),
        }
    } else {
        add(false, "Geen geldige keuze opgeslagen.".into());
    }
    // Zonevoorkeur: bestaan de gekozen zones nog?
    let mut zones_now: Option<Vec<api::Zone>> = None;
    if valid && !cfg.zone_ids.is_empty() {
        match api::get_zones(cfg.loc) {
            Ok(all) => {
                let name = |i: usize, id: &i64| all.iter().find(|z| z.id == *id).map(|z| z.name.clone()).or_else(|| cfg.zone_names.get(i).cloned()).unwrap_or_else(|| format!("zone {id}"));
                let (mut keep, mut gone) = (Vec::new(), Vec::new());
                for (i, id) in cfg.zone_ids.iter().enumerate() {
                    if days.iter().any(|d| all.iter().any(|z| z.id == *id && z.usable_on(&d.day))) { keep.push(name(i, id)); } else { gone.push(name(i, id)); }
                }
                if gone.is_empty() {
                    add(true, format!("Voorkeur voor zones: {}", keep.join(" → ")));
                } else {
                    add(false, format!("Deze voorkeurzone(s) bestaan niet meer en worden overgeslagen: {}.{}", gone.join(", "), if keep.is_empty() { " Je krijgt dan een plaats in eender welke zone.".to_string() } else { format!(" Wel nog: {}.", keep.join(" → ")) }));
                }
                zones_now = Some(all);
            }
            Err(e) => add(false, format!("Je voorkeurzones konden niet nagekeken worden ({}). De app gebruikt je opgeslagen voorkeur.", e.msg())),
        }
    }
    // Proefaanvraag: exact de aanvragen van straks, één per dag. VEILIG: alleen voor een gekozen dag en alleen
    // zolang die nog niet reserveerbaar is, dus Blokmap kan ze enkel weigeren met "nog niet open".
    if let (Some(me), true, Some(slots), false) = (&me, valid, &slots, engine::running()) {
        if !slots.is_empty() {
            let (mut ok_days, mut at) = (0, None::<i64>);
            let today = today_bxl();
            for d in &days {
                let sl: Vec<&api::Slot> = slots.iter().filter(|s| s.day == d.day).collect();
                let safe = !sl.is_empty() && d.day > today && sl.iter().all(|s| s.rf_ms().map(|r| r > now_ms() + probe_margin_ms()).unwrap_or(false));
                if !safe { continue; }
                let for_day = if multi { format!(" voor {}", fmt_day_short(&d.day)) } else { String::new() };
                let ids: Vec<i64> = sl.iter().map(|s| s.id).collect();
                let zone_ids = api::zone_prefs(&cfg.zone_ids, zones_now.as_deref(), &d.day);
                let url = format!("/locations/{}/reservations/{}", cfg.loc, me.id);
                let mut res = api::post(&url, api::probe_body(&ids, &cfg.friend_ids, &zone_ids), 15_000);
                // Wijst Blokmap de aanvraag met zonevoorkeur af, dan doet de app het straks zonder: dat hier ook zo nakijken.
                if let Ok(r) = &res {
                    let c = r.code().to_ascii_lowercase();
                    if !zone_ids.is_empty() && !r.ok() && !c.contains("notreservableyet") && !c.contains("friend") && !c.contains("grouptoolarge") {
                        add(false, format!("Blokmap aanvaardt je zonevoorkeur{for_day} niet ({}). De app reserveert dan zonder voorkeur.", if r.code().is_empty() { format!("HTTP {}", r.status) } else { r.code().to_string() }));
                        res = api::post(&url, api::probe_body(&ids, &cfg.friend_ids, &[]), 15_000);
                    }
                }
                match res {
                    Ok(r) => {
                        let c = r.code().to_ascii_lowercase();
                        if c.contains("notreservableyet") {
                            ok_days += 1;
                            if let Some(a) = r.data.get("info").and_then(|i| i.get("reservableFrom")).and_then(parse_iso_v) { at = Some(a); }
                        } else if r.ok() {
                            add(true, format!("Blokmap heeft je aanvraag{for_day} nu al aanvaard. Kijk op blokmap.com."));
                        } else if c.contains("friend") || c.contains("grouptoolarge") {
                            add(false, format!("Blokmap weigert je vrienden{for_day} ({}). De app zal dan alleen voor jou reserveren.", r.code()));
                        } else {
                            add(false, format!("Proefaanvraag{for_day}: onverwacht antwoord van Blokmap ({})", if r.code().is_empty() { format!("HTTP {}", r.status) } else { r.code().to_string() }));
                        }
                    }
                    Err(e) => add(false, format!("Proefaanvraag{for_day} mislukt: {}", e.msg())),
                }
            }
            if ok_days > 0 {
                add(true, format!(
                    "Proefaanvraag gelukt{}: Blokmap herkent je aanvraag en opent {}",
                    if multi { format!(" voor {ok_days} van de {} dagen", days.len()) } else { String::new() },
                    at.map(|a| format!("om {}", fmt_hm(a))).unwrap_or_else(|| "later".into())
                ));
            }
        }
    }
    let off = api::server_offset();
    add(off.n > 0 && off.offset.abs() < 120_000.0, if off.n > 0 { format!("Klok van je pc wijkt {:.1} s af van Blokmap (wordt automatisch gecorrigeerd)", off.offset / 1000.0) } else { "Klokverschil met Blokmap niet kunnen meten (geen verbinding?)".into() });
    let sys = win::sys_info();
    let task = win::active_task(&sys);
    if engine::running() {
        add(true, "De app wacht in dit venster: laat het open tot de reservatie klaar is".into());
    } else if let Some(t) = &task {
        add(true, format!("Automatische start gepland om {}{}", fmt_full(t.next.unwrap_or(0)), if t.triggers > 1 { format!(" (+ {} reservestarts)", t.triggers - 1) } else { String::new() }));
        let same = std::path::Path::new(&t.exe).to_string_lossy().to_lowercase() == win::self_exe().to_string_lossy().to_lowercase();
        if !same { add(false, "De geplande start verwijst naar een andere map (app verplaatst?). Annuleer de planning en plan opnieuw.".into()); }
        if valid {
            let alive = win::awake_alive();
            if !alive { win::start_awake_helper(rf + 45 * 60_000); log("wakker-houden hersteld"); }
            add(true, if alive { "Je pc wordt wakker gehouden tot na de reservatie" } else { "Het wakker houden van je pc is opnieuw gestart" }.into());
        }
    } else if valid && sys.failed && !draft {
        add(false, "Windows gaf geen antwoord over de geplande start. Probeer de test zo meteen opnieuw.".into());
    } else if valid && !draft {
        add(false, "Er is geen automatische start gepland. Plan je reservatie opnieuw.".into());
    }
    if let Some(b) = sys.battery {
        let on_battery = matches!(b, 1 | 4 | 5);
        add(!on_battery, if on_battery { "Je laptop draait op batterij: steek de lader in en laat hem aan de stroom" } else { "Je laptop hangt aan de stroom" }.into());
        if let Some(lid) = sys.lid {
            let stays_on = lid[if on_battery { 1 } else { 0 }] == 0;
            add(stays_on, if stays_on { "Klep dichtdoen mag: je pc blijft dan gewoon aan" } else { "Laat de klep OPEN: met de klep dicht gaat je pc slapen. (Of zet in Windows bij \"Het sluiten van het deksel\" de keuze \"Niets doen\".)" }.into());
        }
    }
    checks
}

// ───────────────────────── aansturing van buitenaf (tweede start van de exe, tests) ─────────────────────────
pub fn state_json() -> Value {
    let e = engine::snapshot();
    let mut ev = serde_json::to_value(&e).unwrap_or(Value::Null);
    ev["cfg"] = match &e.cfg { Some(c) => json!({ "locName": c.loc_name, "day": c.day, "days": c.day_list() }), None => Value::Null };
    json!({
        "me": api::me(), "engine": ev, "login": login::state(), "log": log_tail(120), "now": now_ms(),
        "watch": watch::snapshot(),
        "auto": AUTO.load(Ordering::SeqCst), "canWindowLogin": win::find_browser().is_some(), "last": engine::last_result(), "version": VERSION,
    })
}
fn strs(v: Option<&Value>) -> Vec<String> {
    v.and_then(|a| a.as_array()).map(|a| a.iter().filter_map(id_str).collect()).unwrap_or_default()
}
fn ok_or(r: Result<Value, String>) -> Value {
    match r { Ok(v) => v, Err(e) => json!({ "ok": false, "error": e }) }
}
/// Eén opdracht van buitenaf. Geeft (statuscode, antwoord).
pub fn dispatch(method: &str, path: &str, body: &Value) -> (u16, Value) {
    let (p, query) = path.split_once('?').unwrap_or((path, ""));
    let q = |k: &str| query.split('&').find_map(|kv| kv.strip_prefix(&format!("{k}="))).unwrap_or("").to_string();
    let fail = |e: Fail| {
        if e.is_expired() { api::clear_me(); }
        (if e.is_expired() { 401 } else { 500 }, json!({ "error": e.msg(), "expired": e.is_expired() }))
    };
    let v = match (method, p) {
        ("GET", "/api/ping") => json!({ "ok": true, "pid": std::process::id() }),
        ("POST", "/api/show") => { crate::show_window(); json!({ "ok": true }) }
        ("POST", "/api/auto") => json!({ "ok": true, "started": auto_start() }),
        ("GET", "/api/state") => state_json(),
        ("GET", "/api/session") => {
            let s = session();
            match (&s.me, s.expired, &s.error) {
                (Some(me), _, _) => json!({ "loggedIn": true, "me": me }),
                (_, true, _) => json!({ "loggedIn": false, "expired": true }),
                (_, _, Some(e)) => json!({ "loggedIn": false, "error": e }),
                _ => json!({ "loggedIn": false }),
            }
        }
        ("POST", "/api/login/window") => match login::start_window_login() { Ok(()) => json!({ "ok": true }), Err(e) => return fail(e) },
        ("POST", "/api/login/done") => { login::done(); json!({ "ok": true }) }
        ("POST", "/api/login/cancel") => { login::cancel(); json!({ "ok": true }) }
        ("POST", "/api/login/manual") => ok_or(login::manual_login(body.get("text").and_then(|t| t.as_str()).unwrap_or("")).map(|me| json!({ "ok": true, "me": me }))),
        ("POST", "/api/logout") => ok_or(logout().map(|_| json!({ "ok": true }))),
        ("GET", "/api/locations") => json!({ "locations": api::get_locations() }),
        ("GET", "/api/days") => match api::get_upcoming_days(q("loc").parse().unwrap_or(0)) { Ok(d) => json!({ "days": d }), Err(e) => return fail(e) },
        ("GET", "/api/zones") => match api::get_zones(q("loc").parse().unwrap_or(0)) { Ok(z) => json!({ "zones": z }), Err(e) => return fail(e) },
        ("GET", "/api/friends") => match api::get_friends() { Ok(f) => json!({ "friends": f }), Err(e) => return fail(e) },
        ("GET", "/api/plan") => json!({ "cfg": engine::valid_config(), "task": win::task_info(), "awakePid": win::awake_helper_pid() }),
        ("POST", "/api/config") => {
            let mut days = strs(body.get("days"));
            if days.is_empty() { if let Some(d) = body.get("day").and_then(id_str) { days.push(d); } }
            let slot_ids: Vec<i64> = body.get("slotIds").and_then(|a| a.as_array()).map(|a| a.iter().filter_map(|x| x.as_i64()).collect()).unwrap_or_default();
            let loc = body.get("loc").and_then(|l| l.as_i64()).unwrap_or(0);
            let zone_ids: Vec<i64> = body.get("zoneIds").and_then(|a| a.as_array()).map(|a| a.iter().filter_map(|x| x.as_i64()).collect()).unwrap_or_default();
            ok_or(save_config(loc, &days, &slot_ids, &strs(body.get("friendIds")), &strs(body.get("friendNames")), &zone_ids, &strs(body.get("zoneNames"))).map(|cfg| json!({ "ok": true, "cfg": cfg })))
        }
        ("POST", "/api/check") => json!({ "checks": check() }),
        ("POST", "/api/schedule") => ok_or(schedule().map(|s| match s { Scheduled::Now => json!({ "ok": true, "mode": "now" }), Scheduled::Task(w) => json!({ "ok": true, "mode": "task", "when": w }) })),
        ("POST", "/api/wait") => ok_or(wait_here().map(|_| json!({ "ok": true }))),
        ("POST", "/api/cancel") => { cancel_plan(); json!({ "ok": true }) }
        ("POST", "/api/reset") => { engine::reset(); json!({ "ok": true }) }
        // Vrije plaatsen
        ("GET", "/api/watch/options") => match watch::options(q("loc").parse().unwrap_or(0)) { Ok(d) => json!({ "days": d }), Err(e) => return fail(e) },
        ("GET", "/api/watch/state") => json!({ "watch": watch::snapshot(), "saved": watch::load_cfg() }),
        ("POST", "/api/watch/start") => match serde_json::from_value::<watch::WatchCfg>(body.clone()) {
            Ok(cfg) => ok_or(watch::start(cfg).map(|_| json!({ "ok": true, "watch": watch::snapshot() }))),
            Err(e) => json!({ "ok": false, "error": format!("ongeldige keuze ({e})") }),
        },
        ("POST", "/api/watch/stop") => { watch::stop(); json!({ "ok": true }) }
        ("POST", "/api/watch/resume") => json!({ "ok": true, "running": watch::resume() }),
        _ => return (404, json!({ "error": "not found" })),
    };
    (200, v)
}
