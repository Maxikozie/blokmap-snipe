//! De reservatie-motor: wachten, op het juiste moment versturen, opvolgen tot er een uitslag is.
use crate::api::{self, is_active, is_waiting, r_state, Offset, Slot};
use crate::util::*;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

// ───────────────────────── keuze (config.json) ─────────────────────────
fn de_ids<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<String>, D::Error> {
    let v: Vec<Value> = Deserialize::deserialize(d).unwrap_or_default();
    Ok(v.iter().filter_map(id_str).collect())
}
fn de_opt_id<'de, D: Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    let v: Value = Deserialize::deserialize(d).unwrap_or(Value::Null);
    Ok(id_str(&v))
}
#[derive(Clone, Serialize, Deserialize, Default, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct CfgDay {
    pub day: String,
    pub slot_ids: Vec<i64>,
    pub slot_labels: Vec<String>,
}
#[derive(Clone, Serialize, Deserialize, Default, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct Cfg {
    pub loc: i64,
    pub loc_name: String,
    pub day: String,
    pub days: Vec<CfgDay>,
    pub slot_ids: Vec<i64>,
    pub slot_labels: Vec<String>,
    #[serde(deserialize_with = "de_ids")]
    pub friend_ids: Vec<String>,
    pub friend_names: Vec<String>,
    /// Voorkeur voor zones, in volgorde (leeg = elke zone is goed).
    pub zone_ids: Vec<i64>,
    pub zone_names: Vec<String>,
    pub reservable_from: String,
    pub waiting_room_sec: f64,
    #[serde(deserialize_with = "de_opt_id")]
    pub profile_id: Option<String>,
    pub saved_at: i64,
}
impl Cfg {
    pub fn rf_ms(&self) -> Option<i64> { parse_iso(&self.reservable_from) }
    /// De gekozen dagen, elk met hun blokken. Een keuze met één dag (ook van een oudere versie) geeft één dag.
    pub fn days(&self) -> Vec<CfgDay> {
        let d: Vec<CfgDay> = self.days.iter().filter(|d| !d.day.is_empty() && !d.slot_ids.is_empty()).cloned().collect();
        if !d.is_empty() { return d; }
        if !self.day.is_empty() && !self.slot_ids.is_empty() {
            return vec![CfgDay { day: self.day.clone(), slot_ids: self.slot_ids.clone(), slot_labels: self.slot_labels.clone() }];
        }
        vec![]
    }
    pub fn day_list(&self) -> Vec<String> { self.days().into_iter().map(|d| d.day).collect() }
    pub fn valid(&self) -> bool {
        self.day.as_str() > today_bxl().as_str() && !self.slot_ids.is_empty() && self.rf_ms().map(|rf| rf + 25 * 60_000 > now_ms()).unwrap_or(false)
    }
}
pub fn load_config() -> Option<Cfg> {
    serde_json::from_value(read_json(&Files::config())?).ok()
}
pub fn valid_config() -> Option<Cfg> {
    load_config().filter(|c| c.valid())
}

// ───────────────────────── toestand ─────────────────────────
#[derive(Clone, Serialize, Deserialize, Default, Debug)]
#[serde(default)]
pub struct SlotResult {
    pub id: i64,
    pub day: String,
    pub label: String,
    pub state: Option<String>,
    pub zone: Option<String>,
    pub seat: Option<Value>,
}
impl SlotResult {
    pub fn seat_text(&self) -> Option<String> { self.seat.as_ref().and_then(id_str) }
}
#[derive(Clone, Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Engine {
    pub phase: &'static str,
    pub running: bool,
    #[serde(skip)]
    pub cfg: Option<Cfg>,
    pub rf: Option<i64>,
    pub draw_at: Option<i64>,
    pub fire_at: Option<i64>,
    pub results: Vec<SlotResult>,
    pub error: Option<String>,
    pub message: String,
    pub started_at: Option<i64>,
}
static ENGINE: Mutex<Engine> = Mutex::new(Engine { phase: "idle", running: false, cfg: None, rf: None, draw_at: None, fire_at: None, results: Vec::new(), error: None, message: String::new(), started_at: None });
static CANCEL: Mutex<Option<Arc<AtomicBool>>> = Mutex::new(None);
/// Wordt opgeroepen als de motor stopt (de app mag dan eventueel afsluiten).
static ON_DONE: Mutex<Option<fn()>> = Mutex::new(None);

pub fn snapshot() -> Engine { lock(&ENGINE).clone() }
pub fn running() -> bool { lock(&ENGINE).running }
pub fn set_on_done(f: fn()) { *lock(&ON_DONE) = Some(f); }
pub fn cancel() {
    if let Some(t) = lock(&CANCEL).as_ref() { t.store(true, Ordering::SeqCst); }
}
pub fn reset() {
    let mut e = lock(&ENGINE);
    if !e.running {
        e.phase = "idle";
        e.results.clear();
        e.error = None;
        e.message.clear();
    }
}
fn set_phase(phase: &'static str, message: impl Into<String>) {
    let message = message.into();
    {
        let mut e = lock(&ENGINE);
        e.phase = phase;
        e.message = message.clone();
    }
    if !message.is_empty() { log(message); }
}
fn with<R>(f: impl FnOnce(&mut Engine) -> R) -> R { f(&mut lock(&ENGINE)) }

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct SavedResult {
    pub at: i64,
    pub cfg: Cfg,
    pub phase: String,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub message: String,
    #[serde(default)]
    pub results: Vec<SlotResult>,
}
pub fn last_result() -> Option<SavedResult> {
    serde_json::from_value(read_json(&Files::result())?).ok()
}
fn save_result(cfg: &Cfg) {
    let e = snapshot();
    let v = SavedResult { at: now_ms(), cfg: cfg.clone(), phase: e.phase.to_string(), error: e.error, message: e.message, results: e.results };
    if let Ok(s) = serde_json::to_string_pretty(&v) { let _ = write_atomic(&Files::result(), &s); }
}

// ───────────────────────── hulpjes ─────────────────────────
fn cancelled(tok: &AtomicBool) -> bool { tok.load(Ordering::SeqCst) }
fn sleep_until(t: i64, tok: &AtomicBool) -> Res<()> {
    loop {
        if cancelled(tok) { return Err(Fail::Cancelled); }
        let left = t - now_ms();
        if left <= 25 { break; }
        sleep_ms((left - 20).min(1000));
    }
    while now_ms() < t { std::hint::spin_loop(); } // laatste ms
    Ok(())
}
fn retry_net<T>(mut f: impl FnMut() -> Res<T>, tok: &AtomicBool, until_ms: i64, what: &str) -> Res<T> {
    let mut n: i64 = 0;
    loop {
        if cancelled(tok) { return Err(Fail::Cancelled); }
        match f() {
            Ok(v) => return Ok(v),
            Err(e @ (Fail::SessionExpired(_) | Fail::Cancelled)) => return Err(e),
            Err(e) => {
                n += 1;
                if now_ms() >= until_ms { return other(format!("{what}: {}", e.msg())); }
                if n == 1 || n % 10 == 0 { warn(format!("{what} mislukt ({}) — opnieuw proberen…", e.msg())); }
                sleep_ms((500 * n).min(5000).min(until_ms - now_ms()).max(100)); // nooit voorbij de uiterste tijd slapen
            }
        }
    }
}
/// De gekozen blokken uit de opgeslagen keuze, voor als Blokmap de openingsuren even niet wil geven.
fn slots_from_cfg(d: &CfgDay, reservable_from: &str) -> Vec<Slot> {
    d.slot_ids.iter().enumerate().map(|(i, id)| {
        let label = d.slot_labels.get(i).cloned().unwrap_or_default();
        let mut parts = label.split('–');
        let a = parts.next().filter(|s| !s.is_empty()).unwrap_or("00:00");
        let b = parts.next().filter(|s| !s.is_empty()).unwrap_or("00:00");
        Slot { id: *id, day: d.day.clone(), start_time: format!("{a}:00"), end_time: format!("{b}:00"), starts_at: String::new(), reservable_from: Some(reservable_from.to_string()) }
    }).collect()
}
/// Zoekt de gekozen blokken in de actuele openingsuren: op nummer, en anders op uur (als Blokmap ze opnieuw aanmaakte).
pub fn match_slots(d: &CfgDay, all: &[Slot]) -> Vec<Slot> {
    let mut out: Vec<Slot> = Vec::new();
    for (i, id) in d.slot_ids.iter().enumerate() {
        let mut s = all.iter().find(|x| x.id == *id);
        if s.is_none() {
            if let Some(label) = d.slot_labels.get(i).filter(|l| !l.is_empty()) {
                s = all.iter().find(|x| &x.label() == label);
                if let Some(x) = s { warn(format!("blok {label} heeft bij Blokmap een nieuw nummer ({id} → {})", x.id)); }
            }
        }
        if let Some(x) = s { if !out.iter().any(|o| o.id == x.id) { out.push(x.clone()); } }
    }
    out
}
fn has(code: &str, needles: &[&str]) -> bool {
    let c = code.to_ascii_lowercase();
    needles.iter().any(|n| c.contains(&n.to_ascii_lowercase()))
}
fn zone_name(x: &Value) -> Option<String> {
    let name = x.get("zone")?.get("name")?;
    name.get("nl").and_then(|v| v.as_str()).filter(|s| !s.is_empty()).or_else(|| name.as_str()).map(|s| s.to_string())
}

// ───────────────────────── start / stop ─────────────────────────
/// Start de motor in een eigen draad. Fout als er al een reservatie loopt.
pub fn start(cfg: Cfg) -> Res<()> {
    let tok = Arc::new(AtomicBool::new(false));
    {
        let mut e = lock(&ENGINE);
        if e.running { return other("Er loopt al een reservatie."); }
        e.running = true;
        e.cfg = Some(cfg.clone());
        e.results.clear();
        e.error = None;
        e.started_at = Some(now_ms());
        e.rf = cfg.rf_ms();
        e.draw_at = None;
        e.fire_at = None;
        *lock(&CANCEL) = Some(tok.clone());
    }
    std::thread::Builder::new().name("motor".into()).spawn(move || run(cfg, tok)).map_err(|e| {
        lock(&ENGINE).running = false;
        Fail::Other(format!("de motor kon niet starten ({e})"))
    })?;
    Ok(())
}
fn run(cfg: Cfg, tok: Arc<AtomicBool>) {
    let awake = crate::win::KeepAwake::start();
    let res = (|| -> Res<()> {
        let mut attempt = 1;
        loop {
            let once = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| engine_once(&cfg, &tok)))
                .unwrap_or_else(|p| {
                    let m = p.downcast_ref::<&str>().map(|s| s.to_string()).or_else(|| p.downcast_ref::<String>().cloned()).unwrap_or_else(|| "onbekend".into());
                    other(format!("interne fout: {m}"))
                });
            match once {
                Ok(()) => return Ok(()),
                Err(e @ (Fail::Cancelled | Fail::SessionExpired(_) | Fail::Stop(_))) => return Err(e),
                Err(e) => {
                    // Onverwachte fout: zolang het nog zin heeft opnieuw beginnen. Wat al aangevraagd is, wordt herkend.
                    let rf = with(|e| e.rf).unwrap_or(0);
                    if attempt >= 4 || now_ms() > rf + 20 * 60_000 { return Err(e); }
                    error(format!("onverwachte fout ({}) — de app begint opnieuw (poging {})", e.msg(), attempt + 1));
                    sleep_ms(3000);
                    if cancelled(&tok) { return Err(Fail::Cancelled); }
                    attempt += 1;
                }
            }
        }
    })();
    match res {
        Ok(()) => save_result(&cfg),
        Err(Fail::Cancelled) => set_phase("idle", "Geannuleerd."),
        Err(e) => {
            with(|x| x.error = Some(e.msg()));
            set_phase("error", format!("Fout: {}", e.msg()));
            save_result(&cfg);
        }
    }
    with(|e| e.running = false);
    *lock(&CANCEL) = None;
    drop(awake);
    let done = *lock(&ON_DONE);
    if let Some(f) = done { f(); }
}

// ───────────────────────── één doorloop ─────────────────────────
struct SubmitRes { ok: bool, reason: Option<String>, refused: bool, sent: Vec<i64> }
struct Run<'a> {
    cfg: &'a Cfg,
    tok: &'a AtomicBool,
    /// De actuele zones van de locatie (None = niet kunnen ophalen).
    zones: Option<Vec<api::Zone>>,
    /// Blokmap wees een aanvraag met zonevoorkeur af: verder zonder.
    no_zones: bool,
    slots: Vec<Slot>,
    by_id: HashMap<i64, Slot>,
    ids: HashSet<i64>,
    day_set: HashSet<String>,
    multi: bool,
    me_id: String,
    off: Offset,
    rf: i64,
    wr: f64,
    fire_at: i64,
}
impl Run<'_> {
    fn show_results(&self, map: &HashMap<i64, Value>) {
        let results: Vec<SlotResult> = self.slots.iter().map(|s| {
            let x = map.get(&s.id);
            SlotResult {
                id: s.id,
                day: s.day.clone(),
                label: s.label(),
                state: x.map(|x| r_state(x).to_string()).filter(|s| !s.is_empty()),
                zone: x.and_then(zone_name),
                seat: x.and_then(|x| x.get("seatNumber")).filter(|v| !v.is_null()).cloned(),
            }
        }).collect();
        with(|e| e.results = results);
    }
    fn day_of(&self, id: i64) -> &str { self.by_id.get(&id).map(|s| s.day.as_str()).unwrap_or("") }
    fn publish_times(&self) {
        with(|e| { e.rf = Some(self.rf); e.draw_at = Some(self.rf + (self.wr * 1000.0) as i64); e.fire_at = Some(self.fire_at); });
    }
    fn draw_at(&self) -> i64 { self.rf + (self.wr * 1000.0) as i64 }

    fn submit(&mut self, want: &[i64], friend_ids: &[String], mut deadline: i64) -> Res<SubmitRes> {
        let (mut posts, mut unknown, mut net_err, mut busy, mut dup_blind, mut early) = (0, 0, 0i64, 0i64, 0, 0);
        let mut friends: Vec<String> = friend_ids.to_vec();
        let mut pending: Vec<i64> = want.to_vec();
        // De zonevoorkeur gaat mee zoals de site ze verstuurt, maar mag een reservatie nooit tegenhouden.
        let mut zones: Vec<i64> = match want.first() {
            Some(id) if !self.no_zones => api::zone_prefs(&self.cfg.zone_ids, self.zones.as_deref(), self.day_of(*id)),
            _ => vec![],
        };
        while !pending.is_empty() && posts < 400 && now_ms() < deadline {
            if cancelled(self.tok) { return Err(Fail::Cancelled); }
            // Eén aanvraag gaat altijd over één dag, en alleen over een dag die gekozen is.
            let req_day = self.day_of(pending[0]).to_string();
            for id in &pending {
                let d = self.day_of(*id);
                if !self.day_set.contains(d) || d != req_day { return Err(Fail::Stop("VEILIGHEID: blok op een andere dag — gestopt.".into())); }
            }
            let t0 = now_ms();
            let r = match api::post(&format!("/locations/{}/reservations/{}", self.cfg.loc, self.me_id), api::probe_body(&pending, &friends, &zones), 30_000) {
                Ok(r) => r,
                Err(e @ Fail::SessionExpired(_)) => return Err(e),
                Err(e) => {
                    net_err += 1;
                    if net_err <= 3 || net_err % 10 == 0 { warn(format!("netwerkfout bij versturen ({}) — opnieuw", e.msg())); }
                    // Kwam de aanvraag toch aan, dan antwoordt Blokmap de volgende keer "Duplicate" en dat wordt herkend.
                    sleep_ms(if net_err == 1 { 60 } else { (400 * net_err).min(3000) });
                    continue;
                }
            };
            posts += 1;
            let c = r.code().to_string();
            log(format!(
                "POST {}{} blok(ken){}{}: HTTP {}{} ({} ms)",
                if self.multi { format!("{req_day} · ") } else { String::new() },
                pending.len(),
                if friends.is_empty() { String::new() } else { format!(" + {} vriend(en)", friends.len()) },
                if zones.is_empty() { String::new() } else { format!(" + voorkeur voor {} zone(s)", zones.len()) },
                r.status,
                if c.is_empty() { String::new() } else { format!(" {c}") },
                now_ms() - t0
            ));
            if r.ok() {
                if let Some(a) = r.data.as_array() {
                    let st: Vec<&str> = a.iter().map(r_state).filter(|s| !s.is_empty()).collect();
                    log(format!("Blokmap aanvaardt de aanvraag: {}", if st.is_empty() { "ok".to_string() } else { st.join(", ") }));
                }
                return Ok(SubmitRes { ok: true, reason: None, refused: false, sent: pending });
            }
            if r.status == 429 {
                sleep_ms(match r.retry_after { Some(ra) if ra.is_finite() && ra > 0.0 => ((ra * 1000.0) as i64).min(10_000), _ => 2000 });
                continue;
            }
            if r.status >= 500 || r.status == 408 { busy += 1; sleep_ms((600 + 200 * busy).min(5000)); continue; }
            if has(&c, &["NotReservableYet"]) {
                let at = r.data.get("info").and_then(|i| i.get("reservableFrom")).and_then(parse_iso_v);
                let off = self.off.offset as i64;
                if let Some(at) = at.filter(|at| at - off - now_ms() > 15_000) {
                    // Blokmap heeft het openingsuur verlegd: gewoon meeschuiven.
                    if at - off - now_ms() > 6 * 3_600_000 {
                        return Ok(SubmitRes { ok: false, refused: true, sent: vec![], reason: Some(format!("Blokmap opent de reservatie pas om {}", fmt_full(at))) });
                    }
                    warn(format!("Blokmap opent de reservatie pas om {} — de app wacht daarop", fmt_time(at)));
                    self.rf = at;
                    self.fire_at = self.rf - self.off.lo as i64 + 60;
                    self.publish_times();
                    deadline = deadline.max(self.rf + 20 * 60_000);
                    set_phase("armed", format!("Klaar. Versturen om {}.", fmt_time(self.rf)));
                    sleep_until(self.fire_at, self.tok)?;
                    set_phase("firing", "Reservatie versturen…");
                    continue;
                }
                // Net te vroeg: kort wachten en opnieuw. Blijft dat duren (klok van Blokmap wijkt af van wat gemeten is), dan trager.
                early += 1;
                match at {
                    Some(at) => {
                        // Blokmap zegt in zijn antwoord zelf hoe laat het daar is (op de seconde): minstens zo lang nog wachten.
                        let by_srv = r.date.map(|srv| at - srv - 1000).unwrap_or(0);
                        let by_meas = at - self.off.lo as i64 + 60 - now_ms();
                        sleep_ms(by_srv.max(by_meas).min(5000).max(if early > 12 { 1000 } else { 200 }));
                    }
                    None => sleep_ms(300),
                }
                continue;
            }
            if has(&c, &["Duplicate"]) && !has(&c, &["Friend"]) {
                let have = match retry_net(|| api::my_reservations(&self.me_id, &req_day), self.tok, now_ms() + 15_000, "Reservaties ophalen") {
                    Ok(list) => Some(api::best_per_slot(&list, &self.ids)),
                    Err(e @ (Fail::Cancelled | Fail::SessionExpired(_))) => return Err(e),
                    Err(_) => None,
                };
                let Some(have) = have else {
                    // niet kunnen nakijken: nog even proberen, daarna aannemen dat het klopt
                    dup_blind += 1;
                    if dup_blind >= 3 { log("Blokmap zegt dat je deze blokken al hebt"); return Ok(SubmitRes { ok: true, reason: None, refused: false, sent: pending }); }
                    sleep_ms(1500);
                    continue;
                };
                let before = pending.len();
                pending.retain(|id| !have.get(id).map(|x| is_active(r_state(x))).unwrap_or(false));
                if pending.is_empty() { log("Blokmap zegt dat je deze blokken al hebt"); return Ok(SubmitRes { ok: true, reason: None, refused: false, sent: vec![] }); }
                if pending.len() < before { log(format!("sommige blokken had je al — nog {} te versturen", pending.len())); continue; }
                // Geen van deze blokken staat bij mij: dan botst er één met een andere reservatie op hetzelfde uur.
                let st: String = r.data.get("info").and_then(|i| i.get("startTime")).and_then(|v| v.as_str()).unwrap_or("").chars().take(5).collect();
                let clash: Vec<i64> = if st.is_empty() { vec![] } else { pending.iter().copied().filter(|id| self.by_id.get(id).map(|s| s.start() == st).unwrap_or(false)).collect() };
                if !clash.is_empty() && clash.len() < pending.len() {
                    pending.retain(|id| !clash.contains(id));
                    warn(format!("om {st} heb je al een andere reservatie — verder met de andere {} blok(ken)", pending.len()));
                    continue;
                }
                warn(format!("Blokmap zegt dat je op dit moment al een reservatie hebt ({c})"));
                return Ok(SubmitRes { ok: false, reason: Some(c), refused: true, sent: vec![] });
            }
            if has(&c, &["Friend", "GroupTooLarge"]) && !friends.is_empty() {
                warn(format!("probleem met vrienden ({c}) — opnieuw zonder vrienden"));
                friends.clear();
                continue;
            }
            if has(&c, &["TooLong"]) && pending.len() > 1 {
                let half = pending.len().div_ceil(2);
                warn(format!("te lang in één keer — opgesplitst in {half} + {} blokken", pending.len() - half));
                let a = self.submit(&pending[..half], &friends, deadline)?;
                let b = self.submit(&pending[half..], &friends, deadline)?;
                let mut sent = a.sent;
                sent.extend(b.sent);
                return Ok(SubmitRes { ok: a.ok || b.ok, reason: a.reason.or(b.reason), refused: a.refused && b.refused, sent });
            }
            if has(&c, &["Full"]) && pending.len() > 1 {
                // Eén vol blok mag de rest niet tegenhouden: elk blok apart aanvragen.
                warn("minstens één blok is volzet — elk blok wordt apart aangevraagd");
                let (mut reason, mut refused) = (c.clone(), true);
                let mut sent: Vec<i64> = Vec::new();
                for id in pending.clone() {
                    let x = self.submit(&[id], &friends, deadline)?;
                    sent.extend(x.sent);
                    if !x.ok { if let Some(r) = x.reason.filter(|r| !r.is_empty()) { reason = r; } }
                    if !x.refused { refused = false; }
                }
                return Ok(SubmitRes { ok: !sent.is_empty(), reason: Some(reason), refused: refused && sent.is_empty(), sent });
            }
            // Elk ander "nee" dan volzet kan aan de zonevoorkeur liggen (zone verdwenen, regels veranderd): eerst nog eens zonder.
            if !zones.is_empty() && !has(&c, &["Full"]) {
                warn(format!("Blokmap aanvaardt de aanvraag met je zonevoorkeur niet ({}) — opnieuw zonder voorkeur", if c.is_empty() { format!("HTTP {}", r.status) } else { c.clone() }));
                zones.clear();
                self.no_zones = true;
                continue;
            }
            if has(&c, &["Full", "NotReservableAnymore", "Overlap", "TooShort", "TooLong", "Blacklist", "Acl", "Forbidden", "Disabled", "OutOfBounds"]) || r.status == 403 {
                let m = r.data.get("message").and_then(|v| v.as_str()).filter(|s| !s.is_empty()).map(|m| format!("— {m}")).unwrap_or_default();
                error(format!("Blokmap weigert: {} {m}", if c.is_empty() { r.status.to_string() } else { c.clone() }));
                return Ok(SubmitRes { ok: false, reason: Some(if c.is_empty() { r.status.to_string() } else { c }), refused: true, sent: vec![] });
            }
            unknown += 1;
            warn(format!("onbekend antwoord: {}", r.text.chars().take(200).collect::<String>()));
            if unknown == 2 && !friends.is_empty() { warn("nog eens proberen zonder vrienden"); friends.clear(); continue; }
            if unknown >= 8 { return Ok(SubmitRes { ok: false, reason: Some(if c.is_empty() { r.status.to_string() } else { c }), refused: false, sent: vec![] }); }
            sleep_ms((1000 * unknown as i64).min(10_000));
        }
        Ok(SubmitRes { ok: false, reason: Some(if pending.is_empty() { "niets meer te doen" } else { "te veel pogingen / te laat" }.to_string()), refused: false, sent: vec![] })
    }

    /// Volgen: Queued (wachtrij/loting) en Pending (verwerking) tot er een uitslag is.
    fn track(&self, until: i64, expect: &[i64], day_list: &[String]) -> Res<HashMap<i64, Value>> {
        let mut map: HashMap<i64, Value> = HashMap::new();
        let mut got = false;
        let grace = now_ms() + 45_000; // een pas aanvaarde aanvraag is soms niet meteen zichtbaar
        loop {
            if cancelled(self.tok) { return Err(Fail::Cancelled); }
            match api::my_reservations_days(&self.me_id, day_list) {
                Ok(list) => { map = api::best_per_slot(&list, &self.ids); got = true; self.show_results(&map); }
                Err(e @ Fail::SessionExpired(_)) => return Err(e),
                Err(_) => {}
            }
            let any_waiting = map.values().any(|x| is_waiting(r_state(x)));
            if map.values().any(|x| r_state(x) == "Queued") { set_phase("queued", ""); } else if any_waiting { set_phase("processing", ""); }
            let missing = expect.iter().any(|id| !map.contains_key(id));
            if got && !any_waiting && !(missing && now_ms() < grace) { return Ok(map); }
            if now_ms() > until { return Ok(map); }
            sleep_ms(if (self.draw_at() - now_ms()).abs() < 30_000 { 2000 } else { 4000 });
        }
    }
}

/// Eén volledige doorloop. Alleen de sessie en het versturen zelf zijn onmisbaar; al de rest
/// (openingsuren, locatie, profiel, bestaande reservaties) mag mislukken zonder dat het versturen stopt.
fn engine_once(cfg: &Cfg, tok: &AtomicBool) -> Res<()> {
    let days = cfg.days();
    if days.is_empty() { return Err(Fail::Stop("Geen geldige keuze. Kies opnieuw.".into())); }
    let today = today_bxl();
    for d in &days {
        if d.day <= today { return Err(Fail::Stop(format!("VEILIGHEID: {} is vandaag of voorbij — er wordt niets gereserveerd.", d.day))); }
    }
    let day_list: Vec<String> = days.iter().map(|d| d.day.clone()).collect();
    let day_set: HashSet<String> = day_list.iter().cloned().collect();
    let multi = day_list.len() > 1;
    let n_want: usize = days.iter().map(|d| d.slot_ids.len()).sum();
    set_phase("starting", format!("Start: {} · {} · {} blok(ken)", cfg.loc_name, day_list.join(", "), n_want));
    let cfg_rf = cfg.rf_ms();

    // 1. De blokken (per gekozen dag)
    let fetched = retry_net(
        || { let mut o = Vec::new(); for d in &days { o.push(api::get_slots(cfg.loc, &d.day)?); } Ok(o) },
        tok,
        (cfg_rf.unwrap_or(0) - 120_000).max(now_ms() + 20_000),
        "Openingsuren ophalen",
    );
    let slots: Vec<Slot> = match fetched {
        Ok(per_day) => {
            let s: Vec<Slot> = days.iter().zip(per_day.iter()).flat_map(|(d, all)| match_slots(d, all)).collect();
            if s.is_empty() { return Err(Fail::Stop("De gekozen blokken bestaan niet meer. Kies opnieuw.".into())); }
            if s.len() < n_want { warn(format!("{} gekozen blok(ken) bestaan niet meer — de andere worden wel aangevraagd", n_want - s.len())); }
            s
        }
        Err(Fail::Cancelled) => return Err(Fail::Cancelled),
        Err(e) => {
            warn(format!("openingsuren niet beschikbaar ({}) — verder met je opgeslagen keuze", e.msg()));
            days.iter().flat_map(|d| slots_from_cfg(d, &cfg.reservable_from)).collect()
        }
    };
    for s in &slots { if !day_set.contains(&s.day) { return Err(Fail::Stop("VEILIGHEID: blok op een andere dag — gestopt.".into())); } }
    let by_id: HashMap<i64, Slot> = slots.iter().map(|s| (s.id, s.clone())).collect();
    let ids: HashSet<i64> = by_id.keys().copied().collect();
    let rf = slots.iter().filter_map(|s| s.rf_ms()).max().or(cfg_rf);
    let Some(rf) = rf else { return Err(Fail::Stop("Het openingsuur van de reservaties is onbekend. Kies opnieuw.".into())); };
    with(|e| e.rf = Some(rf));

    // 2. Wachtzaal (voor het uur van de loting)
    let mut wr = if cfg.waiting_room_sec.is_finite() { cfg.waiting_room_sec } else { 0.0 };
    match retry_net(|| api::get_location(cfg.loc), tok, now_ms() + 20_000, "Locatie ophalen") {
        Ok(loc) => { if let Some(w) = loc.waiting_room_sec { wr = w; } }
        Err(Fail::Cancelled) => return Err(Fail::Cancelled),
        Err(_) => {}
    }
    with(|e| e.draw_at = Some(rf + (wr * 1000.0) as i64));
    if now_ms() > rf + 25 * 60_000 { return Err(Fail::Stop(format!("Het venster opende al om {} — te laat, gestopt.", fmt_time(rf)))); }

    let mut run = Run { cfg, tok, zones: None, no_zones: false, slots, by_id, ids, day_set, multi, me_id: String::new(), off: Offset { offset: 0.0, lo: -400.0, hi: 400.0, n: 0, inconsistent: false }, rf, wr, fire_at: rf };
    run.show_results(&HashMap::new());

    // 3. Wachten tot 90 s voor de opening, dan verse sessie + klok
    if rf - 90_000 > now_ms() {
        set_phase("waiting", format!("Wachten tot {}…", fmt_time(rf - 90_000)));
        sleep_until(rf - 90_000, tok)?;
    }
    set_phase("preparing", "Sessie verversen en klok gelijkzetten…");
    retry_net(|| api::ensure_fresh_session(rf.max(now_ms()) + 5 * 60_000), tok, rf + 20 * 60_000, "Sessie verversen")?;
    let saved_id = cfg.profile_id.clone().filter(|s| !s.is_empty());
    let me_until = if saved_id.is_some() { (rf - 15_000).max(now_ms() + 6000) } else { rf + 20 * 60_000 };
    run.me_id = match retry_net(api::get_me, tok, me_until, "Profiel ophalen") {
        Ok(me) => { log(format!("ingelogd als {}", me.username)); me.id }
        Err(e @ (Fail::Cancelled | Fail::SessionExpired(_))) => return Err(e),
        Err(e) => match saved_id {
            Some(id) => { warn(format!("profiel ophalen lukte niet ({}) — verder met het opgeslagen profiel", e.msg())); id }
            None => return Err(e),
        },
    };
    let off = api::server_offset();
    run.off = off;
    // Versturen zodra de klok van Blokmap zeker op het openingsuur staat (ondergrens van het klokverschil + kleine marge).
    run.fire_at = rf - off.lo as i64 + 60;
    with(|e| e.fire_at = Some(run.fire_at));
    if off.n > 0 {
        log(format!("klokverschil met Blokmap: {} ms (± {} ms) — versturen om {}", off.offset.round(), ((off.hi - off.lo) / 2.0).round(), fmt_time(rf)));
    } else {
        warn(format!("klokverschil met Blokmap niet kunnen meten — versturen om {} volgens de klok van je pc", fmt_time(rf)));
    }

    // De zones van nu: een voorkeur voor een zone die niet meer bestaat, wordt niet meegestuurd (mag het versturen nooit tegenhouden).
    // Is het openingsuur al heel dichtbij, dan wordt er niet meer op gewacht.
    run.zones = if cfg.zone_ids.is_empty() || now_ms() > rf - 15_000 { None } else {
        match retry_net(|| api::get_zones(cfg.loc), tok, (rf - 15_000).min(now_ms() + 10_000), "Zones ophalen") {
            Ok(z) => Some(z),
            Err(Fail::Cancelled) => return Err(Fail::Cancelled),
            Err(e) => { warn(format!("zones niet kunnen nakijken ({}) — je opgeslagen voorkeur wordt gebruikt", e.msg())); None }
        }
    };
    if let Some(all) = &run.zones {
        let gone: Vec<String> = cfg.zone_ids.iter().enumerate().filter(|(_, id)| !days.iter().any(|d| all.iter().any(|z| z.id == **id && z.usable_on(&d.day))))
            .map(|(i, id)| cfg.zone_names.get(i).cloned().unwrap_or_else(|| id.to_string())).collect();
        if !gone.is_empty() { warn(format!("voorkeurzone(s) bestaan niet meer en worden overgeslagen: {}", gone.join(", "))); }
    }

    // 4. Wat heb ik al? (mag het versturen nooit tegenhouden)
    let mut pre: HashMap<i64, Value> = HashMap::new();
    match retry_net(|| api::my_reservations_days(&run.me_id, &day_list), tok, (run.fire_at - 3000).max(now_ms() + 2500), "Reservaties ophalen") {
        Ok(list) => pre = api::best_per_slot(&list, &run.ids),
        Err(e @ (Fail::Cancelled | Fail::SessionExpired(_))) => return Err(e),
        Err(e) => warn(format!("bestaande reservaties niet kunnen nakijken ({}) — er wordt toch verstuurd", e.msg())),
    }
    run.show_results(&pre);
    set_phase("armed", format!("Klaar. Versturen om {}.", fmt_time(rf)));
    if run.fire_at - now_ms() > 2500 {
        sleep_until(run.fire_at - 1500, tok)?;
        let loc = cfg.loc;
        std::thread::spawn(move || api::warm_connection(loc, 1200)); // verbinding klaarzetten
    }
    sleep_until(run.fire_at, tok)?;

    // 5. Versturen: per dag één aanvraag, zoals de site zelf doet, in volgorde van de dagen. Een weigering voor
    // de ene dag houdt de andere dagen niet tegen.
    set_phase("firing", "Reservatie versturen…");
    let want_all: Vec<i64> = run.slots.iter().map(|s| s.id).filter(|id| !pre.get(id).map(|x| is_active(r_state(x))).unwrap_or(false)).collect();
    let mut sent_ok = false;
    let mut sent: Vec<i64> = Vec::new();
    let mut refused_ids: HashSet<i64> = HashSet::new();
    if want_all.is_empty() { log("Je had alle blokken al."); }
    for day in &day_list {
        let want: Vec<i64> = want_all.iter().copied().filter(|id| run.day_of(*id) == day).collect();
        if want.is_empty() { continue; }
        let deadline = run.rf + 20 * 60_000;
        let res = match run.submit(&want, &cfg.friend_ids, deadline) {
            Ok(r) => r,
            Err(Fail::SessionExpired(_)) if sent_ok => return Err(Fail::Stop("Een deel van je aanvragen is verstuurd, maar daarna verliep je sessie. Kijk op blokmap.com wat je hebt.".into())),
            Err(e) => return Err(e),
        };
        if res.ok { sent_ok = true; }
        sent.extend(res.sent.iter().copied());
        if res.refused { refused_ids.extend(want.iter().copied()); }
        if !res.ok { error(format!("Versturen mislukt{}: {}", if multi { format!(" voor {day}") } else { String::new() }, res.reason.unwrap_or_default())); }
    }

    // 6. Volgen tot er een uitslag is, daarna één tweede poging voor wat afgewezen werd
    let follow = (|| -> Res<HashMap<i64, Value>> {
        let draw = run.draw_at();
        if draw > now_ms() { set_phase("queued", format!("In de wachtrij. Loting om {}.", fmt_time(draw))); } else { set_phase("processing", "Wordt verwerkt…"); }
        let mut fin = run.track(run.draw_at().max(now_ms()) + 15 * 60_000, &sent, &day_list)?;
        let lost: Vec<i64> = run.slots.iter().map(|s| s.id).filter(|id| match fin.get(id).map(r_state) {
            Some("Rejected") => true,
            Some(s) if !s.is_empty() => false,
            _ => !refused_ids.contains(id),
        }).collect();
        if !lost.is_empty() && now_ms() < run.rf + 45 * 60_000 {
            log(format!("{} blok(ken) niet gelukt — nog één poging voor plaatsen die vrijkwamen", lost.len()));
            set_phase("firing", "Tweede poging voor de afgewezen blokken…");
            for day in &day_list {
                let lost_day: Vec<i64> = lost.iter().copied().filter(|id| run.day_of(*id) == day).collect();
                if lost_day.is_empty() { continue; }
                // Eerst zoals de site het zelf doet ("Opnieuw proberen"): de afgewezen aanvraag opnieuw indienen.
                let rej: Vec<&Value> = lost_day.iter().filter_map(|id| fin.get(id)).filter(|x| r_state(x) == "Rejected" && x.get("id").map(|v| !v.is_null()).unwrap_or(false)).collect();
                let mut requeued: HashSet<i64> = HashSet::new();
                if !rej.is_empty() {
                    let body = Value::Array(rej.iter().map(|x| x["id"].clone()).collect());
                    match api::post("/reservations/requeue", body, 30_000) {
                        Ok(r) => {
                            log(format!("afgewezen blok(ken){} opnieuw ingediend: HTTP {}{}", if multi { format!(" van {day}") } else { String::new() }, r.status, if r.code().is_empty() { String::new() } else { format!(" {}", r.code()) }));
                            if r.ok() { requeued = rej.iter().filter_map(|x| api::r_slot(x)).collect(); }
                        }
                        Err(e @ Fail::SessionExpired(_)) => return Err(e),
                        Err(e) => warn(format!("opnieuw indienen mislukt ({})", e.msg())),
                    }
                }
                let rest: Vec<i64> = lost_day.into_iter().filter(|id| !requeued.contains(id)).collect();
                if !rest.is_empty() { run.submit(&rest, &[], now_ms() + 3 * 60_000)?; }
            }
            set_phase("processing", "");
            fin = run.track(now_ms() + 10 * 60_000, &[], &day_list)?;
        }
        Ok(fin)
    })();
    let fin = match follow {
        Ok(f) => f,
        Err(Fail::SessionExpired(_)) if sent_ok => return Err(Fail::Stop("Je aanvraag is verstuurd, maar daarna verliep je sessie. Kijk op blokmap.com of je een plaats hebt.".into())),
        Err(e) => return Err(e),
    };
    run.show_results(&fin);
    let st: Vec<&str> = run.slots.iter().map(|s| fin.get(&s.id).map(r_state).unwrap_or("")).collect();
    let ok_n = st.iter().filter(|x| matches!(**x, "Created" | "Present")).count();
    let wait_n = st.iter().filter(|x| is_waiting(x)).count();
    set_phase("done", format!("{ok_n}/{} blokken gereserveerd{}.", run.slots.len(), if wait_n > 0 { format!(", {wait_n} nog in behandeling") } else { String::new() }));
    Ok(())
}
