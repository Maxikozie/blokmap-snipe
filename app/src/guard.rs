//! Incheckwacht: waarschuwt voor een check-in sluit en kan je plaats op tijd vrijgeven.
//!
//! Drie lagen:
//! - het bewaarde bestand (`incheckwacht.json`): instellingen en wat de wacht per reeks onthoudt;
//! - `decide`: een zuivere functie die per reeks zegt wat er nu moet gebeuren (waarschuwen, vrijgeven, …);
//! - de draad: leest bij Blokmap, doet wat `decide` zegt, toont meldingen en houdt de Windows-taak bij.
//!
//! VEILIGHEID: vrijgeven (= je eigen reservatie annuleren) gebeurt alleen als elke regel van `may_release` klopt,
//! op een lezing van enkele seconden ervoor. Bij twijfel doet de wacht niets: een gemiste vrijgave is wat er zonder
//! de app ook gebeurt, een verkeerde vrijgave neemt een plaats af van iemand die wel kwam. De app checkt nooit zelf in.
//!
//! De wacht werkt alleen terwijl de app draait (ook als de Windows-taak ze startte). Ze leest dan zelf al je
//! reservaties van deze en volgende week, ook die van blokmap.com of je gsm. Wat ze niet zeker weet, geeft ze nooit
//! vrij: daarvoor is er alleen een melding.
use crate::api;
use crate::backend::{self, Mine};
use crate::checkin::{CheckIn, Kind, Resv, Series};
use crate::util::*;
use crate::win;
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Mutex, MutexGuard, TryLockError};

// ───────────────────────── het bestand ─────────────────────────
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    /// Uit: geen enkele oproep, geen taak.
    #[default]
    Off,
    /// Alleen waarschuwen.
    Warn,
    /// Waarschuwen en vlak voor het einde van de check-in je plaats vrijgeven.
    Release,
}
/// Een onbekende of kapotte waarde in het bestand betekent "uit" (de veilige kant).
fn de_mode<'de, D: Deserializer<'de>>(d: D) -> Result<Mode, D::Error> {
    Ok(match serde_json::Value::deserialize(d)?.as_str() { Some("warn") => Mode::Warn, Some("release") => Mode::Release, _ => Mode::Off })
}

/// Wat de wacht over één reeks onthoudt (sleutel = `checkin::Series::key`). Welke reservatie dat is, zeggen `ids`:
/// de sleutel alleen (dag, locatie, start) kan na annuleren en opnieuw boeken bij een andere reservatie horen.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SeriesMem {
    /// De blokken (reservatie-ids) van de reeks, eerste blok eerst. Leeg = onbekend (ouder bestand).
    pub ids: Vec<String>,
    /// Wanneer de (eerste) waarschuwing kwam (ook als de melding niet getoond kon worden).
    pub warned: Option<i64>,
    /// Wanneer een getoonde waarschuwing aankondigde dat de app je plaats vrijgeeft. Alleen daarna mag ze dat ook
    /// doen, en alleen voor de blokken in `ids`.
    pub announced: Option<i64>,
    /// Het vrijgavetijdstip dat die waarschuwing noemde: nooit vroeger vrijgeven.
    pub release_at: Option<i64>,
    /// Een aankondiging kon niet getoond worden (dan opnieuw proberen, niet te vaak).
    pub warn_failed: Option<i64>,
    /// De melding "einde check-in niet gekend" is gegeven.
    pub noted: bool,
    /// "Niet vrijgeven": wel waarschuwen, nooit vrijgeven.
    pub hold: bool,
    pub released: bool,
    pub missed: bool,
    pub attempts: u32,
    /// Te laat of mislukt: gemeld, de wacht probeert niet meer vrij te geven.
    pub late: bool,
    /// Tot wanneer dit nodig is (einde van de reeks); een dag later valt het weg.
    pub until: i64,
}
/// Dit blok niet opnieuw laten boeken door "Vrije plaatsen": je gaf het zelf vrij.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NoRebook { pub day: String, pub slot: i64, pub until: i64 }
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GuardEvent {
    pub at: i64,
    /// "warn" | "release" | "missed" | "error" | "info"
    pub kind: String,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GuardFile {
    #[serde(deserialize_with = "de_mode")]
    pub mode: Mode,
    /// Zoveel minuten voor het einde van de check-in geeft de wacht vrij: 3, 5 of 10.
    pub lead_min: i64,
    /// Ook als de app gesloten is (Windows-taak die de pc wekt).
    pub wake: bool,
    /// Profiel-id van wie de wacht aanzette; voor iemand anders werkt ze niet.
    pub owner: Option<String>,
    pub series: BTreeMap<String, SeriesMem>,
    /// Reservatie-id → wanneer de app ze voor het eerst zag (ms). Nodig als Blokmap geen `createdAt` geeft.
    pub seen: BTreeMap<String, i64>,
    pub norebook: Vec<NoRebook>,
    /// Oudste eerst, hoogstens 30.
    pub events: Vec<GuardEvent>,
    pub task_at: Option<i64>,
    /// De exe die de taak start (werd de app verplaatst, dan opnieuw plannen).
    pub task_exe: Option<String>,
}
impl Default for GuardFile {
    fn default() -> Self {
        GuardFile { mode: Mode::Off, lead_min: 5, wake: true, owner: None, series: BTreeMap::new(), seen: BTreeMap::new(), norebook: Vec::new(), events: Vec::new(), task_at: None, task_exe: None }
    }
}

const DAY_MS: i64 = 86_400_000;
const MAX_EVENTS: usize = 30;
/// Zo lang onthoudt de app wanneer ze een reservatie voor het eerst zag. Wordt een id daarna opnieuw gezien,
/// dan telt dat latere moment: het berekende venster sluit dan later, nooit vroeger dan het echte.
const SEEN_KEEP_MS: i64 = 30 * DAY_MS;

/// Eén lezer of schrijver tegelijk (venster, aansturing van buitenaf, de wacht zelf).
static FILE: Mutex<()> = Mutex::new(());
/// De laatste stand van het bestand, zodat het venster het niet bij elk beeld van schijf leest.
static CACHE: Mutex<Option<GuardFile>> = Mutex::new(None);
/// Leest het bestand. Geen bestand: de standaard (uit). Er is een bestand, maar het is nu niet te lezen (even bezet,
/// geen rechten): fout, en dan bewaart niemand iets (de standaard zou je instellingen, "Niet vrijgeven" en de
/// geblokkeerde blokken overschrijven). Kapot (ook na even wachten geen geldige inhoud): het wordt
/// `incheckwacht.json.bad`, met een gebeurtenis, en de wacht begint opnieuw, uit.
fn load() -> Result<GuardFile, String> {
    let p = Files::guard();
    let mut tries = 0;
    let mut f: GuardFile = loop {
        // Bytes, geen tekst: een bestand dat geen geldige UTF-8 is, is kapot (niet "even niet te lezen").
        let bytes = match std::fs::read(&p) {
            Ok(b) => b,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => break GuardFile::default(),
            Err(e) => return Err(e.to_string()),
        };
        match serde_json::from_slice(&bytes) {
            Ok(f) => break f,
            // Misschien net half geschreven (door iets anders dan deze app): even later opnieuw.
            Err(_) if tries < 2 => { tries += 1; sleep_ms(150); }
            Err(e) => {
                let mut bad = p.clone().into_os_string();
                bad.push(".bad");
                if let Err(x) = std::fs::rename(&p, std::path::PathBuf::from(bad)) { return Err(format!("onleesbaar ({e}), en opzijzetten lukte niet ({x})")); }
                error(format!("incheckwacht: bestand onleesbaar ({e}) — bewaard als incheckwacht.json.bad, de wacht begint opnieuw (uit)"));
                let mut f = GuardFile::default();
                // Er kan nog een Windows-taak van het oude bestand staan: zo haalt de draad ze weg (`keep_task`).
                f.task_at = Some(0);
                push_event(&mut f, "error", "Het bestand van de Incheckwacht was onleesbaar en staat nu apart (incheckwacht.json.bad). De Incheckwacht staat uit: zet ze opnieuw aan.");
                let _ = save(&f);
                break f;
            }
        }
    };
    if ![3, 5, 10].contains(&f.lead_min) { f.lead_min = 5; }
    *lock(&CACHE) = Some(f.clone());
    Ok(f)
}
/// De laatste stand die gelezen of bewaard werd (of de standaard): als het bestand even niet te lezen is.
fn last_known() -> GuardFile { lock(&CACHE).clone().unwrap_or_default() }
/// Bewaart het bestand. Lukt dat niet, dan blijft ook de kopie voor het venster de oude: het venster toont nooit
/// iets dat de draad (die van schijf leest) niet ziet.
fn save(f: &GuardFile) -> Result<(), String> {
    let res = serde_json::to_string_pretty(f).map_err(std::io::Error::other).and_then(|s| write_atomic(&Files::guard(), &s));
    if let Err(e) = res { warn(format!("incheckwacht: bewaren mislukt ({e})")); return Err(e.to_string()); }
    *lock(&CACHE) = Some(f.clone());
    Ok(())
}
/// Weg wat niet meer nodig is: reeksen en blokken een dag na hun einde, oude "eerst gezien", te veel gebeurtenissen.
fn prune(f: &mut GuardFile, now: i64) {
    f.series.retain(|_, m| m.until + DAY_MS > now);
    f.norebook.retain(|n| n.until + DAY_MS > now);
    f.seen.retain(|_, at| *at + SEEN_KEEP_MS > now);
    let n = f.events.len();
    if n > MAX_EVENTS { f.events.drain(..n - MAX_EVENTS); }
}
/// Lezen, aanpassen en (alleen als er iets veranderde) in één keer veilig bewaren. Een fout bij het bewaren staat
/// in het logboek; wie ze moet melden, gebruikt `try_edit`.
fn edit<R>(f: impl FnOnce(&mut GuardFile) -> R) -> R {
    let (r, _) = edit_saved(f);
    r
}
/// Zoals `edit`, maar een fout bij het bewaren is een fout (in het Nederlands, om te tonen).
fn try_edit<R>(f: impl FnOnce(&mut GuardFile) -> R) -> Result<R, String> {
    match edit_saved(f) { (r, Ok(())) => Ok(r), (_, Err(e)) => Err(format!("Bewaren lukte niet ({e}). Probeer opnieuw.")) }
}
fn edit_saved<R>(f: impl FnOnce(&mut GuardFile) -> R) -> (R, Result<(), String>) {
    let _g = lock(&FILE);
    let before = match load() {
        Ok(b) => b,
        Err(e) => {
            // Niet te lezen: niets bewaren. Wie een antwoord nodig heeft (bv. `first_seen`), rekent op een kopie.
            warn(format!("incheckwacht: bestand niet te lezen ({e}) — niets bewaard"));
            let mut cur = last_known();
            return (f(&mut cur), Err(format!("niet te lezen ({e})")));
        }
    };
    let mut cur = before.clone();
    prune(&mut cur, now_ms());
    let r = f(&mut cur);
    let saved = if cur != before { save(&cur) } else { Ok(()) };
    (r, saved)
}
/// Het bestand; even niet te lezen: de laatste gekende stand.
fn read() -> GuardFile { try_read().unwrap_or_else(|_| last_known()) }
fn try_read() -> Result<GuardFile, String> {
    let _g = lock(&FILE);
    load()
}
fn push_event(f: &mut GuardFile, kind: &str, text: impl Into<String>) {
    f.events.push(GuardEvent { at: now_ms(), kind: kind.to_string(), text: text.into() });
    let n = f.events.len();
    if n > MAX_EVENTS { f.events.drain(..n - MAX_EVENTS); }
}
fn event(kind: &str, text: impl Into<String>) { let t = text.into(); edit(|f| push_event(f, kind, t)); }
/// Past het geheugen van één reeks aan (en maakt het zo nodig aan), na `adopt`.
fn mem_edit<R>(s: &Series, g: impl FnOnce(&mut SeriesMem) -> R) -> R { mem_save(s, g).0 }
/// Zoals `mem_edit`; true = bewaard (of niets te bewaren).
fn mem_save<R>(s: &Series, g: impl FnOnce(&mut SeriesMem) -> R) -> (R, bool) {
    let ids = ids_of(s);
    let (r, saved) = edit_saved(|f| {
        let held = held(f, &s.key, &ids);
        let m = f.series.entry(s.key.clone()).or_default();
        adopt(m, &ids, end_of(s));
        if held { m.hold = true; }
        g(m)
    });
    (r, saved.is_ok())
}
fn ids_of(s: &Series) -> Vec<String> { s.blocks.iter().map(|b| b.id.clone()).collect() }
/// Maakt een geheugen het geheugen van deze blokken. VEILIGHEID: hoort het bij een andere reservatie (een ander
/// eerste blok), dan begint alles opnieuw; alleen "Niet vrijgeven" blijft (dat kwijtraken is de onveilige kant).
/// Zonder ids (ouder bestand) blijft wat de wacht deed, maar een aankondiging telt niet meer. Heeft de reeks een
/// blok dat het geheugen niet kende, dan telt de aankondiging ook niet: die noemde dat blok niet.
pub fn adopt(m: &mut SeriesMem, ids: &[String], until: i64) {
    if m.ids.first() != ids.first() {
        *m = if m.ids.is_empty() { SeriesMem { announced: None, release_at: None, ..m.clone() } } else { SeriesMem { hold: m.hold, until: m.until, ..Default::default() } };
        m.ids = ids.to_vec();
    } else if ids.iter().any(|i| !m.ids.contains(i)) {
        m.announced = None;
        m.release_at = None;
        m.ids = ids.to_vec();
    }
    m.until = m.until.max(until);
}
/// "Niet vrijgeven" geldt voor deze reeks: onder haar sleutel, of op een geheugen (ook onder een andere sleutel)
/// dat een van haar blokken kent. Zo blijft het staan als de reeks van vorm verandert.
fn held(f: &GuardFile, key: &str, ids: &[String]) -> bool {
    f.series.get(key).is_some_and(|m| m.hold) || f.series.values().any(|m| m.hold && m.ids.iter().any(|i| ids.contains(i)))
}
/// Wat de wacht nu over deze reeks weet (zie `adopt` en `held`). Zuiver.
pub fn mem_of(s: &Series, f: &GuardFile) -> SeriesMem {
    let ids = ids_of(s);
    let mut m = f.series.get(&s.key).cloned().unwrap_or_default();
    adopt(&mut m, &ids, end_of(s));
    if held(f, &s.key, &ids) { m.hold = true; }
    m
}

// ───────────────────────── voor de rest van de app ─────────────────────────
/// Na een annulering of een vrijgave: "Vrije plaatsen" mag dit blok niet zelf opnieuw boeken, tot `until_ms`.
pub fn block_rebook(day: &str, slot_id: i64, until_ms: i64) {
    edit(|f| match f.norebook.iter_mut().find(|n| n.day == day && n.slot == slot_id) {
        Some(n) => n.until = n.until.max(until_ms),
        None => f.norebook.push(NoRebook { day: day.to_string(), slot: slot_id, until: until_ms }),
    });
}
/// Gaf je dit blok zelf vrij (en is het nog niet voorbij)?
pub fn blocked(day: &str, slot_id: i64) -> bool {
    let now = now_ms();
    read().norebook.iter().any(|n| n.day == day && n.slot == slot_id && n.until > now)
}
/// Je kiest deze blokken zelf opnieuw om te volgen: de markering valt weg.
pub fn unblock(blocks: &[(String, i64)]) {
    edit(|f| f.norebook.retain(|n| !blocks.iter().any(|(d, s)| *d == n.day && *s == n.slot)));
}
/// Laat de wacht binnenkort opnieuw lezen (na een annulering, een login, een geboekt blok, een andere instelling, …).
/// Kost niets: de wacht leest pas 2 s na de eerste vraag, en helemaal niet als ze uit staat.
pub fn poke() {
    let _ = POKE_AT.compare_exchange(0, now_ms() + POKE_MS, Ordering::SeqCst, Ordering::SeqCst);
}
/// Bij uitloggen gaat de wacht uit: ze werkt alleen met een geldige login, voor wie ze aanzette.
/// De Windows-taak haalt de wacht zelf weg (in haar eigen draad).
pub fn on_logout() {
    let was = edit(|f| {
        let was = std::mem::replace(&mut f.mode, Mode::Off);
        if was != Mode::Off { push_event(f, "info", "Incheckwacht uitgezet: je logde uit."); }
        was
    });
    if was != Mode::Off { log("incheckwacht: uitgezet (uitgelogd)"); }
    poke();
}
/// Wanneer de app elk van deze reservaties voor het eerst zag. Nieuwe ids krijgen `now`.
pub fn first_seen(ids: &[String], now: i64) -> HashMap<String, i64> {
    edit(|f| ids.iter().map(|id| (id.clone(), *f.seen.entry(id.clone()).or_insert(now))).collect())
}

/// Zet de wacht aan of uit. Wie ze aanzet, wordt de eigenaar: voor een ander account werkt ze niet.
/// Blokkeert niet (alleen het bestand); de draad doet de rest (lezen, Windows-taak).
/// Fout (in het Nederlands, om te tonen) zonder login of met een onbekende tijd.
pub fn set(mode: Mode, lead_min: i64, wake: bool) -> Result<(), String> {
    if ![3, 5, 10].contains(&lead_min) { return Err("Kies 3, 5 of 10 minuten.".into()); }
    let owner = match mode {
        Mode::Off => None,
        _ => Some(api::me().ok_or_else(|| "Log eerst in om de Incheckwacht aan te zetten.".to_string())?.id),
    };
    let changed = try_edit(|f| {
        let changed = f.mode != mode || (mode == Mode::Release && f.lead_min != lead_min);
        // Een andere stand: een eerdere aankondiging geldt niet meer (eerst opnieuw waarschuwen). Een andere tijd
        // die vroeger vrijgeeft dan aangekondigd, vangt `decide` op.
        if f.mode != mode { for m in f.series.values_mut() { m.announced = None; m.release_at = None; } }
        f.mode = mode;
        f.lead_min = lead_min;
        f.wake = wake;
        if owner.is_some() { f.owner = owner; }
        if changed {
            push_event(f, "info", match mode {
                Mode::Off => "Incheckwacht uitgezet.".to_string(),
                Mode::Warn => "Incheckwacht: alleen waarschuwen.".to_string(),
                Mode::Release => format!("Incheckwacht: waarschuwen en vrijgeven, {lead_min} min voor het einde van de check-in."),
            });
        }
        changed
    })?;
    if changed { log(format!("incheckwacht: {}{}", match mode { Mode::Off => "uit", Mode::Warn => "waarschuwen", Mode::Release => "waarschuwen en vrijgeven" }, if mode == Mode::Release { format!(" ({lead_min} min)") } else { String::new() })); }
    poke();
    Ok(())
}
/// "Niet vrijgeven" (true) of "Toch vrijgeven" (false) voor één reeks. Na "Toch vrijgeven" waarschuwt de wacht
/// eerst opnieuw, en geeft ze pas een tijd later vrij (nooit onaangekondigd). Fout (om te tonen) als het niet
/// bewaard kon worden: dan geldt het ook niet.
pub fn set_hold(key: &str, hold: bool) -> Result<(), String> {
    let (what, ids) = {
        let l = lock(&LIVE);
        (l.series.iter().find(|g| g.key == key).map(|g| format!("{} {}", g.loc_name, g.label)).unwrap_or_else(|| "deze reservatie".into()),
         l.ids.iter().find(|(k, _)| k == key).map(|(_, i)| i.clone()).unwrap_or_default())
    };
    let changed = try_edit(|f| {
        let (changed, warned) = apply_hold(f, key, &ids, hold);
        if changed { push_event(f, "info", if !hold { format!("Toch vrijgeven: {what}.") } else if warned { format!("Niet vrijgeven: {what}.") } else { format!("Niet vrijgeven: {what}. De waarschuwing krijg je wel nog.") }); }
        changed
    })?;
    if changed { log(format!("incheckwacht: {} — {what}", if hold { "niet vrijgeven" } else { "toch vrijgeven" })); }
    poke();
    Ok(())
}
/// "Niet vrijgeven" (true) of "Toch vrijgeven" (false) in het bestand. "Toch vrijgeven" geldt ook voor wat "Niet
/// vrijgeven" van een vroegere vorm van deze reeks erfde. VEILIGHEID: elke wijziging wist de aankondiging (ook van
/// wat geërfd was): na "Toch vrijgeven" komt eerst een nieuwe waarschuwing met een nieuw tijdstip, nooit een
/// vrijgave op een oude. Geeft (veranderd, de waarschuwing kwam al).
fn apply_hold(f: &mut GuardFile, key: &str, ids: &[String], hold: bool) -> (bool, bool) {
    let (mut changed, warned) = {
        let m = f.series.entry(key.to_string()).or_insert_with(|| SeriesMem { until: now_ms() + DAY_MS, ..Default::default() });
        if !ids.is_empty() { adopt(m, ids, 0); }
        let changed = m.hold != hold;
        m.hold = hold;
        (changed, m.warned.is_some())
    };
    if !hold { for m in f.series.values_mut().filter(|m| m.hold && m.ids.iter().any(|i| ids.contains(i))) { m.hold = false; unannounce(m); changed = true; } }
    if changed { if let Some(m) = f.series.get_mut(key) { unannounce(m); } }
    (changed, warned)
}
fn unannounce(m: &mut SeriesMem) { m.announced = None; m.release_at = None; m.warn_failed = None; }

/// Wanneer de wacht haar laatste melding toonde (0 = geen, al opgepikt of vervangen door een andere melding).
/// Een klik op die melding opent "Mijn reservaties", maar alleen kort erna: een melding die niemand aanklikte,
/// verandert later het tabblad niet meer.
static SHOW_TAB: AtomicI64 = AtomicI64::new(0);
const SHOW_TAB_MS: i64 = 2 * 60_000;
/// Kwam de laatste melding van de Incheckwacht, en is ze nog vers en niet opgepikt? Het venster roept dit op als
/// het naar voren komt na een klik op een melding, en opent dan "Mijn reservaties". Leest én wist.
pub fn take_show_tab() -> bool {
    let t = SHOW_TAB.swap(0, Ordering::SeqCst);
    t != 0 && now_ms() - t <= SHOW_TAB_MS
}
/// Een andere melding (niet van de wacht), of het venster komt om een andere reden naar voren: niet naar
/// "Mijn reservaties".
pub(crate) fn clear_show_tab() { SHOW_TAB.store(0, Ordering::SeqCst); }
/// Toont een melding. true = getoond (zonder echte meldingen, in de tests, telt ze als getoond).
fn notify(title: &str, body: &str) -> bool {
    let shown = win::notify(title, body) || env("BLOKMAP_NO_TOAST").is_some();
    SHOW_TAB.store(now_ms(), Ordering::SeqCst);
    shown
}

// ───────────────────────── beslissen (zuiver) ─────────────────────────
/// Alles wat `decide` nodig heeft buiten de reeks zelf. Tijden in ms.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    pub mode: Mode,
    /// Het ingelogde profiel is wie de wacht aanzette.
    pub owner_ok: bool,
    /// Zo lang voor het einde van de check-in waarschuwen (standaard 15 min).
    pub warn_ms: i64,
    /// Zo lang voor het einde van de check-in vrijgeven (3, 5 of 10 min).
    pub lead_ms: i64,
    /// Minstens zo lang tussen de waarschuwing en het vrijgeven (2 min).
    pub notice_ms: i64,
    /// Zo dicht bij het einde van de check-in nooit nog vrijgeven (20 s).
    pub safety_ms: i64,
    /// Zo lang na het einde van de check-in kijken of ze gemist is (60 s).
    pub after_ms: i64,
    /// Rond de start van een reeks waarvan het einde van de check-in niet gekend is: zo vaak opnieuw lezen (3 min,
    /// nooit trager dan de gewone lezing).
    pub unknown_ms: i64,
    /// Zo onzeker is de klok van Blokmap: `now` is de laatst mogelijke tijd (voor het einde van de check-in), `now −
    /// span_ms` de vroegst mogelijke (voor "nooit vóór het aangekondigde tijdstip"). 0 zonder Date-header.
    pub span_ms: i64,
}
/// Een tijd uit de omgeving (alleen voor tests), anders de standaard.
fn ms_env(name: &str, def: i64) -> i64 { env(name).and_then(|s| s.parse::<i64>().ok()).filter(|n| *n > 0).unwrap_or(def) }
impl Settings {
    fn from(f: &GuardFile, owner_ok: bool) -> Settings {
        Settings {
            mode: f.mode, owner_ok,
            warn_ms: ms_env("BLOKMAP_GUARD_WARN_MS", 15 * 60_000),
            lead_ms: ms_env("BLOKMAP_GUARD_LEAD_MS", f.lead_min * 60_000),
            notice_ms: ms_env("BLOKMAP_GUARD_NOTICE_MS", 2 * 60_000),
            safety_ms: ms_env("BLOKMAP_GUARD_SAFETY_MS", 20_000),
            after_ms: ms_env("BLOKMAP_GUARD_AFTER_MS", 60_000),
            unknown_ms: poll_ms().min(3 * 60_000),
            span_ms: 0,
        }
    }
    /// Met de onzekerheid van de klok van deze lezing (zie `span_ms`).
    fn read_by(f: &GuardFile, mine: &Mine) -> Settings {
        Settings { span_ms: mine.clock_skew.map_or(0, |_| mine.clock_lag.max(0) + CLOCK_MARGIN_MS), ..Settings::from(f, f.owner.as_deref() == Some(mine.me_id.as_str())) }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    Nothing,
    /// Waarschuwen (een melding): nog niet ingecheckt.
    Warn,
    /// Deze reservaties nu vrijgeven (annuleren). Precies de Created-blokken van de reeks die nog niet voorbij zijn.
    Release(Vec<String>),
    /// Vrijgeven kan niet meer (te laat, of drie keer mislukt): melden, niets versturen.
    TooLate,
    /// De check-in is gemist (Blokmap zette de reeks op Absent): één keer melden.
    NoteMissed,
    /// Het einde van de check-in is niet gekend en het blok begon: één keer melden (nooit vrijgeven).
    NoteUnknown,
}
/// Hoe vaak de wacht hoogstens probeert vrij te geven.
pub const MAX_ATTEMPTS: u32 = 3;
/// Een aankondiging die niet getoond kon worden: zo lang wachten voor een nieuwe poging.
const WARN_RETRY_MS: i64 = 30_000;
/// De gewone check-in van Blokmap (30 min): zo lang rond de start van een reeks zonder gekende regel opletten.
const SCAN_DEFAULT_MS: i64 = 30 * 60_000;

/// (waarschuwen, vrijgeven, einde check-in) voor een reeks met een plaats en een check-in-venster; anders None.
/// waarschuwen = max(vroegste einde − WARN, vroegste anker); vrijgeven = max(einde − LEAD, anker + de helft van
/// het venster). Het vroegste einde (`earliest_closes`) is het einde als het anker zeker is.
pub fn times(s: &Series, set: &Settings) -> Option<(i64, i64, i64)> {
    let CheckIn::Window { closes, .. } = s.checkin else { return None };
    if s.kind != Kind::Placed { return None; }
    let a = s.anchor.min(closes);
    let e = s.earliest_closes.unwrap_or(closes).min(closes);
    let ea = (a - (closes - e)).min(e);
    Some(((e - set.warn_ms).max(ea), (closes - set.lead_ms).max(a + (closes - a) / 2), closes))
}
/// Geldt de aankondiging nog voor deze reeks? Dan: wanneer vrijgeven mag, nooit vroeger dan aangekondigd en
/// minstens NOTICE na de melding. Niet als ze niet getoond werd, andere blokken noemde, of als een andere
/// instelling nu vroeger zou vrijgeven: dan eerst opnieuw waarschuwen.
fn planned(s: &Series, mem: &SeriesMem, release_at: i64, set: &Settings) -> Option<i64> {
    let (w, at) = (mem.announced?, mem.release_at?);
    if mem.ids.first() != s.blocks.first().map(|b| &b.id) || s.blocks.iter().any(|b| !mem.ids.contains(&b.id)) { return None; }
    let p = release_at.max(w + set.notice_ms);
    (p >= at).then_some(p)
}
/// Zou de wacht deze reeks ooit vrijgeven? (De regels die niet van de klok afhangen.)
fn intends(s: &Series, mem: &SeriesMem, set: &Settings) -> bool {
    set.mode == Mode::Release && set.owner_ok
        && s.kind == Kind::Placed && s.guardable && s.blocks.iter().all(|b| b.state == "Created")
        && !mem.hold && s.anchor_sure && !mem.released
}
/// Zou een waarschuwing nu een vrijgave kunnen aankondigen? Zo ja: het tijdstip van die vrijgave.
pub fn announce(now: i64, s: &Series, mem: &SeriesMem, set: &Settings) -> Option<i64> {
    let (_, release_at, closes) = times(s, set)?;
    if !intends(s, mem, set) || mem.late || mem.attempts >= MAX_ATTEMPTS { return None; }
    let at = release_at.max(now + set.notice_ms);
    // Vrijgeven gebeurt pas als ook de vroegst mogelijke klok `at` zegt (`span_ms`): dat moet nog voor de uiterste tijd.
    (at + set.span_ms.max(0) < closes - set.safety_ms).then_some(at)
}
/// De regel om vrij te geven. ELKE voorwaarde moet kloppen, op een lezing van net ervoor:
/// 1. stand "vrijgeven", voor wie de wacht aanzette;
/// 2. de reeks is vrij te geven: alle blokken Created (geen Present), elke zone gekend en met check-in, locatie gekend,
///    geen buddies, een check-in-venster, en niets dat een blok ervoor kan verbergen (`Series::guardable`);
/// 3. geen "Niet vrijgeven" (ook niet geërfd van een geheugen met een van haar blokken: `mem_of`);
/// 4. een getoonde waarschuwing kondigde de vrijgave van precies deze blokken minstens NOTICE geleden aan, en het
///    aangekondigde tijdstip is er (`planned`), ook volgens de vroegst mogelijke klok van Blokmap (`span_ms`);
/// 5. de vrijgavetijd is er (vroegst mogelijke klok) en het einde van de check-in is meer dan SAFETY weg (laatst
///    mogelijke klok; vlak voor het versturen opnieuw nagekeken);
/// 6. het anker is zeker (createdAt, of gezien vóór de start);
/// 7. minder dan drie pogingen.
pub fn may_release(now: i64, s: &Series, mem: &SeriesMem, set: &Settings) -> bool {
    let Some((_, release_at, closes)) = times(s, set) else { return false };
    let lo = now - set.span_ms.max(0);
    set.mode == Mode::Release && set.owner_ok                                                         // 1
        && s.kind == Kind::Placed && s.guardable && s.blocks.iter().all(|b| b.state == "Created")      // 2
        && !mem.hold                                                                                   // 3
        && planned(s, mem, release_at, set).is_some_and(|p| lo >= p)                                  // 4
        && lo >= release_at && now < closes - set.safety_ms                                           // 5
        && s.anchor_sure                                                                               // 6
        && mem.attempts < MAX_ATTEMPTS                                                                 // 7
        && !mem.released && !mem.late && !mem.missed
}
/// Wat er vrijgegeven wordt: alleen het eerstvolgende blok van de reeks (het eerste Created-blok dat nog niet voorbij
/// is). De blokken erna blijven staan: zonder dat blok vormen ze een nieuwe reeks, met een check-in rond haar eigen
/// start en een eigen waarschuwing. Niets anders, ooit.
pub fn release_ids(now: i64, s: &Series) -> Vec<String> {
    s.blocks.iter().find(|b| b.state == "Created" && b.ends_at > now).map(|b| vec![b.id.clone()]).unwrap_or_default()
}
/// Het blok dat de wacht om `at` vrijgeeft ("08:30–10:00"), als er nog blokken van de reeks op volgen; anders None
/// (dan is het je plaats voor de rest van de reeks).
fn first_only(at: i64, s: &Series) -> Option<String> {
    let id = release_ids(at, s).into_iter().next()?;
    let b = s.blocks.iter().find(|b| b.id == id)?;
    s.blocks.iter().any(|x| x.starts_at >= b.ends_at).then(|| format!("{}–{}", b.start_time, b.end_time))
}
/// Wat er nu met deze reeks moet gebeuren, en wanneer de wacht er opnieuw naar moet kijken (na een verse lezing).
/// `now` = de klok van Blokmap. Zuiver: geen klok, geen netwerk, geen bestanden.
pub fn decide(now: i64, s: &Series, mem: &SeriesMem, set: &Settings) -> (Step, Option<i64>) {
    if set.mode == Mode::Off || !set.owner_ok || mem.released { return (Step::Nothing, None); }
    if s.kind == Kind::Missed {
        // Alleen voor een reeks waarvoor de wacht waarschuwde: dan heeft ze ze gevolgd.
        return (if mem.warned.is_some() && !mem.missed { Step::NoteMissed } else { Step::Nothing }, None);
    }
    if s.kind == Kind::Placed && s.checkin == CheckIn::Unknown { return unknown(now, s, mem, set); }
    let Some((warn_at, release_at, closes)) = times(s, set) else { return (Step::Nothing, None) };
    let after = closes + set.after_ms;
    let ann = planned(s, mem, release_at, set);
    // 1. Waarschuwen: één keer; opnieuw alleen als er geen geldige aankondiging is en die nu wel kan (bv. van
    //    "waarschuwen" naar "vrijgeven" gezet, "Toch vrijgeven", een vroegere vrijgavetijd gekozen, een blok erbij,
    //    of de melding kon niet getoond worden). Niet meer als de check-in voorbij is.
    let rewarn = mem.warned.is_some() && ann.is_none() && announce(now, s, mem, set).is_some();
    if now < closes && (mem.warned.is_none() || rewarn) {
        // Kon de vorige aankondiging niet getoond worden: pas na WARN_RETRY opnieuw (niet bij elke beurt).
        if let Some(t) = mem.warn_failed.filter(|_| rewarn).map(|t| t + WARN_RETRY_MS).filter(|t| now < *t) {
            return (Step::Nothing, Some(t.min(closes - set.safety_ms)));
        }
        return if now >= warn_at { (Step::Warn, None) } else { (Step::Nothing, Some(warn_at)) };
    }
    if mem.warned.is_none() { return (Step::Nothing, None); }
    // 2. Vrijgeven, of melden dat het niet (meer) lukt.
    if intends(s, mem, set) && !mem.late {
        let deadline = closes - set.safety_ms;
        if mem.attempts >= MAX_ATTEMPTS || now >= deadline {
            if mem.attempts > 0 || now < after { return (Step::TooLate, None); }
        } else if may_release(now, s, mem, set) {
            let ids = release_ids(now, s);
            if !ids.is_empty() { return (Step::Release(ids), None); }
        } else {
            // Wachten op de vrijgavetijd (en NOTICE na de aankondiging). Zonder aankondiging lukt het niet meer: dan
            // komt bij de uiterste tijd de melding "te laat". (Pas als ook de vroegst mogelijke klok er is.)
            return (Step::Nothing, Some(ann.map_or(deadline, |p| p + set.span_ms.max(0)).min(deadline)));
        }
    }
    // 3. Na het einde van de check-in één keer kijken of ze gemist is.
    if now < after { return (Step::Nothing, Some(after)); }
    (Step::Nothing, None)
}
/// Een reeks met een plaats waarvan het einde van de check-in niet gekend is (zones niet te lezen, geen regel, een
/// later blok met check-in, …): nooit vrijgeven. Altijd een moment (zo is er ook een Windows-taak als de app dicht
/// is): eerst het begin van de tijd rond de start waarin de wacht vaker leest (`reread_at`), dan de start; blijft het
/// onbekend tot het blok begint, dan één melding.
fn unknown(now: i64, s: &Series, mem: &SeriesMem, set: &Settings) -> (Step, Option<i64>) {
    let start = s.blocks[0].starts_at;
    if now >= start + SCAN_DEFAULT_MS { return (Step::Nothing, None); }
    if now >= start { return (if mem.noted { Step::Nothing } else { Step::NoteUnknown }, None); }
    let pre = start - set.warn_ms - SCAN_DEFAULT_MS;
    (Step::Nothing, Some(if now < pre { pre } else { start }))
}
/// Wanneer de wacht opnieuw moet lezen voor een reeks waarvan het einde van de check-in niet gekend is: rond de
/// start om de paar minuten, zodat een tijdelijke fout (zones niet te lezen) de waarschuwing niet kost. None: de
/// gewone lezing volstaat.
pub fn reread_at(now: i64, s: &Series, set: &Settings) -> Option<i64> {
    if set.mode == Mode::Off || !set.owner_ok || s.kind != Kind::Placed || s.checkin != CheckIn::Unknown { return None; }
    let start = s.blocks[0].starts_at;
    (now >= start - set.warn_ms - SCAN_DEFAULT_MS && now < start + SCAN_DEFAULT_MS).then_some(now + set.unknown_ms)
}
/// Tot wanneer de wacht voor deze reeks nog iets kan doen, voor een moment `n`: het einde van de check-in plus de
/// nalezing, of (einde van de check-in niet gekend) tot een halfuur na de start. Nooit vóór het moment zelf.
/// Alleen om te weten wanneer de app een moment mag laten vallen als Blokmap niet antwoordt; geen regel om vrij
/// te geven.
pub fn work_until(s: &Series, set: &Settings, n: i64) -> i64 {
    let end = match times(s, set) {
        Some((_, _, closes)) => closes + set.after_ms,
        None if s.kind == Kind::Placed && s.checkin == CheckIn::Unknown => s.blocks[0].starts_at + SCAN_DEFAULT_MS,
        None => n,
    };
    end.max(n)
}

/// Waarom de wacht deze reeks niet vrijgeeft (voor de melding en het venster), los van de klok.
pub fn why_not(s: &Series, mem: &SeriesMem, set: &Settings) -> Option<String> {
    Some(if set.mode != Mode::Release { "je koos alleen waarschuwen".into() }
    else if !set.owner_ok { "de Incheckwacht staat aan voor een ander account".into() }
    else if !s.buddies.is_empty() { format!("je reserveerde samen met {}", join_nl(&s.buddies)) }
    else if s.loc_id.is_none() { "de locatie is niet gekend".into() }
    else if !s.blocks.iter().all(|b| b.state == "Created") { "niet elk blok is bevestigd".into() }
    else if s.doubtful { "de app ziet niet zeker alle blokken van deze reeks".into() }
    else if !s.guardable { "niet elke zone van deze reeks heeft een gekende check-in".into() }
    else if !s.anchor_sure { "de app weet niet zeker wanneer je check-in sluit".into() }
    else if mem.hold { HOLD.into() }
    else if mem.released { "al vrijgegeven".into() }
    else if mem.attempts >= MAX_ATTEMPTS { "vrijgeven lukte niet".into() }
    else if mem.late { TOO_LATE.into() }
    else { return None })
}
const HOLD: &str = "je koos ‘Niet vrijgeven’";
const TOO_LATE: &str = "te laat om nog vrij te geven";
/// Reden als de tijd tekortschiet: de vrijgave moet minstens NOTICE na de waarschuwing komen.
const TOO_SHORT: &str = "te weinig tijd om je eerst te verwittigen";

// ───────────────────────── toestand voor het venster ─────────────────────────
/// Eén reeks met een check-in die de wacht volgt.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GuardSeries {
    pub key: String,
    pub loc_name: String,
    pub day: String,
    /// "08:30–13:00"
    pub label: String,
    /// Wanneer de wacht waarschuwt.
    pub warn_at: i64,
    /// Wanneer de wacht vrijgeeft (als `will_release`).
    pub release_at: i64,
    /// Einde van de check-in.
    pub closes: i64,
    pub hold: bool,
    /// De waarschuwing is al getoond.
    pub warned: bool,
    /// De wacht geeft (het eerstvolgende blok van) deze reeks vrij als je niet incheckt.
    pub will_release: bool,
    /// Het blok dat ze dan vrijgeeft ("08:30–10:00"), als er blokken op volgen die blijven staan.
    pub release_block: Option<String>,
    /// Waarom niet (kleine letters, past achter "De app geeft deze reservatie niet zelf vrij (…)").
    pub why_not: Option<String>,
}
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GuardState {
    pub mode: Mode,
    pub lead_min: i64,
    pub wake: bool,
    /// De wacht werkt (aan, ingelogd als de eigenaar, sessie geldig).
    pub active: bool,
    /// Waarom ze niet werkt terwijl ze aan staat (uitgelogd, ander account, sessie verlopen). None als ze uit staat.
    pub why_inactive: Option<String>,
    /// Reeksen met een check-in-venster uit de laatste lezing.
    pub series: Vec<GuardSeries>,
    /// Oudste eerst.
    pub events: Vec<GuardEvent>,
    /// Wanneer de Windows-taak de app start (None = geen taak).
    pub task_at: Option<i64>,
    /// De taak plannen lukte niet (dan werkt de wacht alleen met de app open).
    pub task_error: Option<String>,
    pub last_read: Option<i64>,
    /// Het volgende moment waarop de wacht iets doet (klok van de pc).
    pub next_at: Option<i64>,
    /// De laatste voorbijgaande fout (geen verbinding); de wacht probeert vanzelf opnieuw.
    pub error: Option<String>,
}
/// Wat alleen de draad weet (niet bewaard).
/// `ids`: sleutel → de blokken van elke reeks uit de laatste lezing (voor "Niet vrijgeven").
struct Live { ready: bool, active: bool, why_inactive: Option<String>, series: Vec<GuardSeries>, ids: Vec<(String, Vec<String>)>, last_read: Option<i64>, next_at: Option<i64>, retry_at: Option<i64>, error: Option<String>, task_error: Option<String> }
static LIVE: Mutex<Live> = Mutex::new(Live { ready: false, active: false, why_inactive: None, series: Vec::new(), ids: Vec::new(), last_read: None, next_at: None, retry_at: None, error: None, task_error: None });

/// Momentopname voor het venster en de tests. Blokkeert niet (geen netwerk; het bestand alleen de eerste keer).
pub fn snapshot() -> GuardState {
    let cached = lock(&CACHE).clone();
    let f = cached.unwrap_or_else(read);
    let l = lock(&LIVE);
    let on = f.mode != Mode::Off;
    // "Niet vrijgeven" meteen tonen, ook voor de draad opnieuw gekeken heeft.
    let series = if on { l.series.iter().cloned().map(|mut g| {
        let ids = l.ids.iter().find(|(k, _)| *k == g.key).map(|(_, i)| i.as_slice()).unwrap_or(&[]);
        if held(&f, &g.key, ids) { g.hold = true; g.will_release = false; g.why_not = Some(HOLD.into()); }
        g
    }).collect() } else { Vec::new() };
    GuardState {
        mode: f.mode, lead_min: f.lead_min, wake: f.wake,
        active: on && l.active, why_inactive: if on { l.why_inactive.clone() } else { None },
        series, events: f.events.clone(), task_at: f.task_at, task_error: if on { l.task_error.clone() } else { None },
        last_read: l.last_read, next_at: if on { l.next_at } else { None }, error: if on { l.error.clone() } else { None },
    }
}

// ───────────────────────── de draad ─────────────────────────
const POKE_MS: i64 = 2_000;
/// Vrijgeven moet op een lezing van hoogstens zoveel geleden steunen; anders eerst opnieuw lezen.
const FRESH_MS: i64 = 10_000;
/// Verloopt het toegangsbewijs binnen zoveel, dan eerst verversen (en opnieuw lezen) voor een vrijgave.
const SESSION_MIN_MS: i64 = 60_000;
/// De Date-header is afgekapt op de seconde: de klok van Blokmap kan tot 1 s later zijn dan gemeten.
/// De wacht rekent met die latere klok, zodat de marge voor het einde van de check-in nooit kleiner wordt.
const CLOCK_MARGIN_MS: i64 = 1_000;
/// Na een fout (geen verbinding, Blokmap stuk) opnieuw proberen: eerst snel, dan trager, hoogstens om de minuut.
const ERR_BACKOFF_MS: [i64; 6] = [3_000, 5_000, 10_000, 20_000, 30_000, 60_000];
/// Is er geen moment dichtbij, dan nooit sneller dan dit.
const ERR_IDLE_MS: i64 = 30_000;
/// De motor is bezig: zo lang wachten en opnieuw kijken.
const BUSY_RETRY_MS: i64 = 3_000;
/// Van zo lang voor een moment tot het afgehandeld is: de pc wakker houden.
const AWAKE_BEFORE_MS: i64 = 3 * 60_000;
/// Antwoordt Blokmap niet, dan de pc hoogstens zo lang na het gemiste moment wakker houden (of tot de check-in van
/// die reeks voorbij is, als dat eerder is).
const OVERDUE_AWAKE_MS: i64 = 10 * 60_000;
/// De Windows-taak start de app zo lang voor het moment.
const TASK_LEAD_MS: i64 = 90_000;
/// Pas opnieuw plannen als het moment meer dan zoveel verschuift.
const TASK_SLACK_MS: i64 = 30_000;
fn poll_ms() -> i64 { ms_env("BLOKMAP_GUARD_POLL_MS", 30 * 60_000) }
/// Wachttijd tussen twee pogingen om vrij te geven (5 s; korter in tests).
fn retry_ms() -> i64 { ms_env("BLOKMAP_GUARD_RETRY_MS", 5_000) }

static STARTED: AtomicBool = AtomicBool::new(false);
/// 0 = niets gevraagd, anders: lees opnieuw vanaf dit moment.
static POKE_AT: AtomicI64 = AtomicI64::new(0);
/// Eén beurt tegelijk. Wie de app laat stoppen, houdt dit vast (nooit midden in een vrijgave stoppen).
static TICK: Mutex<()> = Mutex::new(());
/// Sessie verlopen: de vingerafdruk van de login op dat moment. Tot er een andere login is, leest de wacht niets meer.
static DEAD: Mutex<Option<u64>> = Mutex::new(None);
fn cookie_fp() -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    api::load_cookie().hash(&mut h);
    h.finish()
}
fn engine_busy() -> bool { matches!(crate::engine::snapshot().phase, "preparing" | "armed" | "firing") }
/// Korte vorm van een reservatie-id voor het logboek.
fn short(id: &str) -> &str { id.get(..8).unwrap_or(id) }
/// "Boekentoren 08:30–13:00"
fn label(s: &Series) -> String { format!("{} {}", s.loc_name, hours(s)) }
fn hours(s: &Series) -> String { format!("{}–{}", s.blocks.first().map(|b| b.start_time.as_str()).unwrap_or(""), s.blocks.last().map(|b| b.end_time.as_str()).unwrap_or("")) }
fn end_of(s: &Series) -> i64 { s.blocks.iter().map(|b| b.ends_at).max().unwrap_or(0) }
/// De klok van Blokmap volgens deze lezing (zie CLOCK_MARGIN_MS); zonder Date-header de klok van de pc.
fn srv_now(m: &Mine) -> i64 { now_ms() + m.clock_skew.map_or(0, |s| s + CLOCK_MARGIN_MS) }
fn srv_skew(m: &Mine) -> i64 { m.clock_skew.map_or(0, |s| s + CLOCK_MARGIN_MS) }

/// Start de wacht (één keer, vanuit `main.rs` zodra de pipe luistert). Staat ze uit, dan doet ze niets: geen
/// enkele oproep, geen taak.
pub fn start() {
    if STARTED.swap(true, Ordering::SeqCst) { return; }
    let _ = std::thread::Builder::new().name("incheckwacht".into()).spawn(|| loop {
        let mut g = Guard::default();
        if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| g.run())).is_err() {
            drop(g);
            error("incheckwacht: interne fout — de wacht begint over 30 s opnieuw");
            lock(&LIVE).error = Some("Interne fout; de Incheckwacht begint zo opnieuw.".into());
            sleep_ms(30_000);
        }
    });
}
fn try_tick() -> Option<MutexGuard<'static, ()>> {
    match TICK.try_lock() { Ok(g) => Some(g), Err(TryLockError::Poisoned(p)) => Some(p.into_inner()), Err(TryLockError::WouldBlock) => None }
}
/// Voor een start door de Windows-taak (`--guard`): mag de app weer stoppen? Ja als de wacht minstens één keer
/// keek, nu niets doet en binnen `within_ms` niets te doen heeft. Zo ja, dan begint de wacht niets nieuws meer
/// (de app stopt meteen daarna).
/// Antwoordt Blokmap niet, dan houdt het opnieuw proberen de app niet open, een moment wel (tot het wegvalt omdat
/// er niets meer kan, zie `drop_overdue`). Lukte nog geen enkele lezing, dan weet de app niets en blijft ze (zonder
/// de pc wakker te houden): zodra Blokmap weer antwoordt, haalt ze in wat nog kan.
pub fn quiet_for(within_ms: i64) -> bool {
    let Some(_g) = try_tick() else { return false };
    let l = lock(&LIVE);
    let soon = now_ms() + within_ms;
    let failing = l.error.is_some();
    if !l.ready || POKE_AT.load(Ordering::SeqCst) != 0 || l.next_at.is_some_and(|n| n < soon)
        || (!failing && l.retry_at.is_some_and(|r| r < soon)) || (failing && l.last_read.is_none()) { return false; }
    STOPPING.store(true, Ordering::SeqCst);
    true
}
/// De app stopt (na `hold_still`; niet bij een herstart na een update: de nieuwe versie neemt het over).
/// - Staat de wacht uit, of zonder "ook als de app gesloten is", dan een taak die er nog staat weghalen (uitzetten
///   en meteen sluiten: de draad kwam daar niet meer aan toe).
/// - Anders: hoort er voor het volgende moment geen geldige taak (de taak ervoor startte al deze app, of het moment
///   komt binnen 90 s), dan nu een taak op max(moment − 90 s, nu + 45 s). Een taak die al afging, telt niet.
/// Blokkeert (PowerShell); nooit in het venster.
pub fn leave_task() {
    let f = read();
    let now = now_ms();
    if f.mode == Mode::Off || !f.wake {
        if f.task_at.is_some() {
            win::unschedule_guard();
            edit(|f| { f.task_at = None; f.task_exe = None; });
            log("incheckwacht: taak weggehaald bij het stoppen");
        }
        return;
    }
    let Some(n) = ({ let l = lock(&LIVE); l.next_at.filter(|_| l.active) }) else { return };
    let want = (n - TASK_LEAD_MS).max(now + 45_000);
    let exe = exe_path();
    if f.task_at.is_some_and(|c| c > now && (c - want).abs() <= TASK_SLACK_MS) && f.task_exe.as_deref() == Some(exe.as_str()) { return; }
    match win::schedule_guard(want) {
        Ok(_) => { edit(|f| { f.task_at = Some(want); f.task_exe = Some(exe); }); log("incheckwacht: de app stopt voor het volgende moment — taak gepland"); }
        Err(e) => warn(format!("incheckwacht: {} (bij het stoppen)", e.msg())),
    }
}
fn exe_path() -> String { win::self_exe().to_string_lossy().to_string() }
/// De app stopt: de wacht begint niets nieuws, en een beurt die bezig is (bv. een vrijgave die nog nakijkt) mag
/// eerst afwerken, hoogstens `max_ms`.
pub fn hold_still(max_ms: i64) {
    STOPPING.store(true, Ordering::SeqCst);
    let until = now_ms() + max_ms;
    while try_tick().is_none() {
        if now_ms() > until { warn("incheckwacht: nog bezig terwijl de app stopt"); return; }
        sleep_ms(100);
    }
}
/// De app stopt: geen nieuwe beurten meer.
static STOPPING: AtomicBool = AtomicBool::new(false);

#[derive(Default)]
struct Guard {
    /// Het volgende moment (klok van de pc), volgens `decide`.
    next: Option<i64>,
    /// De volgende gewone lezing (None: geen, bv. uit of uitgelogd).
    poll_at: Option<i64>,
    /// Opnieuw proberen na een fout, of omdat de motor bezig was.
    retry_at: Option<i64>,
    awake: Option<win::KeepAwake>,
    /// Zoveel lezingen na elkaar mislukt (0 = Blokmap antwoordt).
    fails: u32,
    /// Per reeks uit de laatste gelukte lezing: (moment, tot wanneer er voor die reeks nog iets kan), klok van de pc.
    moments: Vec<(i64, i64)>,
    /// Wanneer `release` de sessie het laatst zelf ververste.
    refreshed_at: Option<i64>,
    /// Stappen die de wacht deed maar niet kon bewaren (bestand niet te schrijven): niet nog eens, tot de app stopt.
    told: Told,
}
/// (sleutel, eerste blok, soort stap): zie `Guard::told` en `unless_told`.
type Told = std::collections::HashSet<(String, String, u8)>;
fn tag(s: &Series, step: &Step) -> (String, String, u8) {
    let kind = match step { Step::Nothing => 0, Step::Warn => 1, Step::Release(_) => 2, Step::TooLate => 3, Step::NoteMissed => 4, Step::NoteUnknown => 5 };
    (s.key.clone(), s.blocks.first().map(|b| b.id.clone()).unwrap_or_default(), kind)
}
/// Wat de wacht nog doet met een stap van `decide`. VEILIGHEID: kon ze na een stap niet bewaren wat ze deed (bv. een
/// poging om vrij te geven), dan die stap voor deze reeks niet nog eens: geen tweede DELETE op een poging die niet
/// geteld werd, geen melding om de paar seconden. Zuiver.
fn unless_told(told: &Told, s: &Series, step: Step) -> Step {
    if step != Step::Nothing && told.contains(&tag(s, &step)) { Step::Nothing } else { step }
}
/// Hoe een beurt verder gaat na een vrijgave.
enum Flow { Done, Again(Mine), Fail(Fail) }

impl Guard {
    fn run(&mut self) {
        // Gestart door de Windows-taak: haar moment geldt tot de eerste gelukte lezing, zodat de pc wakker blijft ook
        // als die eerste lezing mislukt (net gewekt, wifi nog niet terug). Daarna beslist `settle`.
        if crate::backend::GUARD_START.load(Ordering::SeqCst) {
            let now = now_ms();
            if let Some(n) = read().task_at.map(|t| t + TASK_LEAD_MS).filter(|n| *n > now - OVERDUE_AWAKE_MS && *n < now + AWAKE_BEFORE_MS) {
                self.next = Some(n);
                self.moments = vec![(n, n + OVERDUE_AWAKE_MS)];
                self.awake = Some(win::KeepAwake::start());
            }
        }
        self.tick();
        loop {
            sleep_ms(250);
            let now = now_ms();
            // Antwoordt Blokmap niet en kan er voor het gemiste moment niets meer: dat moment valt weg.
            if self.fails > 0 && self.next.is_some_and(|n| now >= n) { self.drop_overdue(now); }
            // De pc wakker houden van 3 min voor een moment tot het afgehandeld is (een pc die de taak wekte, mag
            // er niet tussendoor weer in slaap vallen). Kort slapen en de klok vergelijken: ook na slaapstand juist.
            // Antwoordt Blokmap niet, dan niet langer dan OVERDUE_AWAKE na het gemiste moment.
            let soon = self.next.is_some_and(|n| n - now <= AWAKE_BEFORE_MS) && !self.awake_over(now);
            if soon && self.awake.is_none() { self.awake = Some(win::KeepAwake::start()); } else if !soon && self.awake.is_some() { self.awake = None; }
            let p = POKE_AT.load(Ordering::SeqCst);
            let poked = p != 0 && now >= p;
            if poked { POKE_AT.store(0, Ordering::SeqCst); }
            // Na een fout of met de motor bezig: vóór `retry_at` geen nieuwe beurt (een moment dat voorbij is, blijft
            // voorbij; zonder deze rem las de wacht elke 250 ms). Alleen porren gaat voor.
            let wait = self.retry_at.is_some_and(|r| now < r);
            if poked || (!wait && (self.retry_at.is_some() || self.next.is_some_and(|n| now >= n))) { self.tick(); }
            else if !wait && self.poll_at.is_some_and(|t| now >= t) { self.tick(); }
        }
    }
    /// Is het gemiste moment (Blokmap antwoordt niet) lang genoeg voorbij om de pc niet meer wakker te houden?
    fn awake_over(&self, now: i64) -> bool {
        let Some(n) = self.next.filter(|_| self.fails > 0) else { return false };
        let until = self.moments.iter().filter(|m| m.0 == n).map(|m| m.1).max().unwrap_or(i64::MAX);
        now >= (n + OVERDUE_AWAKE_MS).min(until)
    }
    /// Blokmap antwoordt niet: momenten van reeksen waarvoor niets meer kan (check-in voorbij, plus de nalezing),
    /// laten vallen. Het volgende gekende moment wordt het nieuwe, met zijn eigen taak; zo kan een start door de taak
    /// stoppen en wekt een later moment de pc toch. Opnieuw proberen te lezen gaat gewoon door (hoogstens om de
    /// minuut); lukt dat, dan beslist `decide` alles opnieuw. Verandert niets aan wat de wacht mag vrijgeven.
    fn drop_overdue(&mut self, now: i64) {
        let before = self.next;
        let left: Vec<(i64, i64)> = self.moments.iter().copied().filter(|m| m.1 > now).collect();
        let next = left.iter().map(|m| m.0).min();
        if next == before { return; }
        let Some(_t) = try_tick() else { return };
        if STOPPING.load(Ordering::SeqCst) { return; }
        self.moments = left;
        self.next = next;
        log(format!("incheckwacht: Blokmap antwoordt niet en voor het gemiste moment kan niets meer — {}", next.map(|n| format!("volgend moment {}", fmt_time(n))).unwrap_or_else(|| "geen volgend moment".into())));
        lock(&LIVE).next_at = next;
        let f = read();
        self.keep_task(&f, next);
    }

    /// Eén beurt: instellingen lezen, bij Blokmap lezen, doen wat `decide` zegt, het volgende moment plannen.
    fn tick(&mut self) {
        let _t = lock(&TICK);
        if STOPPING.load(Ordering::SeqCst) { return; }
        self.retry_at = None;
        // Het bestand even niet te lezen: niets beslissen op een standaard (die staat uit), straks opnieuw.
        let f = match try_read() { Ok(f) => f, Err(e) => { warn(format!("incheckwacht: bestand niet te lezen ({e}) — straks opnieuw")); return self.later(5_000); } };
        if f.mode == Mode::Off { return self.inactive(&f, None); }
        if api::load_cookie().is_empty() { return self.inactive(&f, Some("Je bent niet ingelogd bij Blokmap.")); }
        {
            let mut dead = lock(&DEAD);
            if let Some(fp) = *dead {
                if fp == cookie_fp() { drop(dead); return self.inactive(&f, Some(LOGGED_OUT)); }
                *dead = None; // opnieuw ingelogd
            }
        }
        // De reservatie-motor gaat voor terwijl hij oproepen doet (klaarmaken, vuren): dan geen enkele oproep. Wacht
        // hij nog op de opening, dan leest de wacht gewoon (zoals "Vrije plaatsen"): anders bleef een reservatie die
        // intussen bijkwam uren onbewaakt.
        if engine_busy() { return self.later(BUSY_RETRY_MS); }
        let me = match api::me() { Some(m) => m, None => match api::get_me() { Ok(m) => m, Err(e) => return self.failed(&f, e) } };
        if f.owner.as_deref() != Some(me.id.as_str()) { return self.inactive(&f, Some(OTHER_USER)); }
        let mut mine = match backend::read_reservations() { Ok(m) => m, Err(e) => return self.failed(&f, e) };
        // Hoogstens een paar vrijgaven per beurt, elk met een verse lezing ervoor en erna.
        for _ in 0..6 {
            match self.act(&mine) {
                Flow::Done => break,
                Flow::Again(m) => mine = m,
                Flow::Fail(e) => return self.failed(&read(), e),
            }
            if self.retry_at.is_some() { break; }
        }
        self.settle(&mine);
    }

    /// Doet wat `decide` zegt voor elke reeks in deze lezing. Hoogstens één vrijgave (daarna een nieuwe lezing).
    fn act(&mut self, mine: &Mine) -> Flow {
        let mut release: Option<(&Series, Vec<String>)> = None;
        for s in &mine.series {
            let f = read();
            // Alleen reeksen met een plaats en een venster (of een onbekend einde van de check-in), en gemiste reeksen
            // die de wacht al volgde.
            let tracked = f.series.contains_key(&s.key);
            let unknown = s.kind == Kind::Placed && s.checkin == CheckIn::Unknown;
            if times(s, &Settings::from(&f, true)).is_none() && !unknown && !(s.kind == Kind::Missed && tracked) { continue; }
            if !tracked { mem_edit(s, |_| ()); }
            let set = Settings::read_by(&f, mine);
            let mem = mem_of(s, &read());
            let now = srv_now(mine);
            match unless_told(&self.told, s, decide(now, s, &mem, &set).0) {
                Step::Nothing => {}
                Step::Warn => self.warn(s, &mem, &set, now),
                Step::TooLate => self.too_late(s, &mem),
                Step::NoteMissed => self.missed(s),
                Step::NoteUnknown => self.unknown(s),
                Step::Release(ids) => { if release.is_none() { release = Some((s, ids)); } }
            }
        }
        match release {
            Some((s, ids)) => self.release(mine, s, ids),
            None => Flow::Done,
        }
    }

    /// Geeft één reeks vrij. VEILIGHEID: alles opnieuw nagaan vlak voor de DELETE, op dezelfde (verse) lezing;
    /// daarna opnieuw lezen en alleen "vrijgegeven" zeggen voor wat echt weg is.
    fn release(&mut self, mine: &Mine, s: &Series, ids: Vec<String>) -> Flow {
        let reread = || match backend::read_reservations() { Ok(m) => Flow::Again(m), Err(e) => Flow::Fail(e) };
        if engine_busy() { self.later(BUSY_RETRY_MS); return Flow::Done; }
        // Eerst de sessie: verloopt het toegangsbewijs binnenkort, dan nu verversen en daarna opnieuw lezen, zodat de
        // DELETE zelf nooit op een verversing hoeft te wachten.
        // Hoogstens één keer per paar minuten (een nieuw bewijs dat toch snel verloopt, geeft geen lus).
        if api::token_exp("blokmap_access_token").is_some_and(|e| e < now_ms() + SESSION_MIN_MS)
            && self.refreshed_at.is_none_or(|t| now_ms() - t > 3 * 60_000) {
            self.refreshed_at = Some(now_ms());
            if let Err(e) = api::refresh_session() { return Flow::Fail(e); }
            return reread();
        }
        if now_ms() - mine.fetched_at > FRESH_MS { return reread(); }
        // Het bestand even niet te lezen: niet vrijgeven (dan ook niet te bewaren dat het gebeurde).
        let Ok(f) = try_read() else { return Flow::Done };
        let set = Settings::read_by(&f, mine);
        let mem = mem_of(s, &f);
        let now = srv_now(mine);
        if !may_release(now, s, &mem, &set) || release_ids(now, s) != ids { return Flow::Done; }
        let Some((_, _, closes)) = times(s, &set) else { return Flow::Done };
        let what = label(s);
        log(format!("incheckwacht: vrijgeven — {what} ({})", ids.iter().map(|i| short(i)).collect::<Vec<_>>().join(", ")));
        // Eén DELETE, nooit herhaald en nooit na einde − SAFETY (vlak voor het versturen opnieuw nagekeken). Moet ze
        // op een verversing wachten, dan gaat ze niet weg: opnieuw lezen en alles opnieuw nagaan.
        let deadline = closes - set.safety_ms;
        let sent = api::cancel_reservations_once(&ids, || srv_now(mine) < deadline);
        if matches!(sent, Ok(false)) {
            log("incheckwacht: vrijgeven niet verstuurd (sessie werd ververst, of te dicht bij het einde) — opnieuw lezen");
            return reread();
        }
        if let Err(e) = &sent { warn(format!("incheckwacht: vrijgeven — {} (de app kijkt na wat er nog staat)", e.msg())); }
        // Opnieuw lezen: wat is echt weg? Lukt dat niet, dan niets beweren en niet opnieuw proberen.
        let mut after = None;
        for i in 0..3 {
            match backend::read_reservations() {
                Ok(m) => { after = Some(m); break; }
                Err(e) if e.is_expired() => { let (_, ok) = mem_save(s, |m| { m.attempts += 1; m.late = true; }); self.keep(s, Step::Release(Vec::new()), ok); return Flow::Fail(e); }
                Err(_) if i < 2 => sleep_ms(2_000),
                Err(_) => {}
            }
        }
        let Some(after) = after else {
            let (_, ok) = mem_save(s, |m| { m.attempts += 1; m.late = true; });
            self.keep(s, Step::Release(Vec::new()), ok);
            if sent.is_ok() { for b in s.blocks.iter().filter(|b| ids.contains(&b.id)) { if let Some(sl) = b.slot_id { block_rebook(&b.day, sl, b.ends_at); } } }
            error(format!("incheckwacht: vrijgeven {what} — niet na te kijken of het lukte"));
            event("error", format!("Vrijgeven van {what} verstuurd, maar de app kon niet nakijken of het lukte. Kijk in Mijn reservaties."));
            notify("Vrijgeven is niet gelukt", &format!("{what}: annuleer zelf in de app of op blokmap.com, of check nog in."));
            return Flow::Done;
        };
        // Weg = helemaal weg, of nog alleen als afgewezen. Afwezig is geen vrijgave: dan is de check-in gemist.
        let state = |id: &str| after.series.iter().flat_map(|x| x.blocks.iter()).find(|b| b.id == id).map(|b| b.state.clone());
        let gone: Vec<&Resv> = s.blocks.iter().filter(|b| ids.contains(&b.id) && matches!(state(&b.id).as_deref(), None | Some("Rejected"))).collect();
        let absent = ids.iter().any(|id| state(id).as_deref() == Some("Absent"));
        for b in &gone { if let Some(sl) = b.slot_id { block_rebook(&b.day, sl, b.ends_at); } }
        if absent {
            let (_, ok) = mem_save(s, |m| { m.missed = true; m.late = true; });
            self.keep(s, Step::Release(Vec::new()), ok);
            warn(format!("incheckwacht: vrijgeven {what} kwam te laat — Blokmap zette de reeks op afwezig"));
            event("missed", format!("Check-in gemist: {what}. Blokmap gaf je plaats vrij voor de app dat kon doen."));
            notify("Check-in gemist", &format!("{what}: Blokmap heeft je plaats vrijgegeven."));
            return Flow::Again(after);
        }
        if gone.len() == ids.len() {
            let (_, ok) = mem_save(s, |m| m.released = true);
            self.keep(s, Step::Release(Vec::new()), ok);
            // Wat weg is (het eerstvolgende blok), en of er blokken van de reeks blijven staan.
            let freed = gone.first().map_or_else(|| what.clone(), |b| format!("{} {}–{}", s.loc_name, b.start_time, b.end_time));
            let rest = gone.iter().map(|b| b.ends_at).max().is_some_and(|e| s.blocks.iter().any(|b| b.starts_at >= e));
            let more = if rest { " Je blokken erna staan nog op je naam: check daarvoor op tijd in." } else { "" };
            log(format!("incheckwacht: vrijgegeven — {freed}"));
            event("release", format!("Plaats vrijgegeven: {freed}. Je was niet ingecheckt.{more}"));
            notify("Plaats vrijgegeven", &format!("{freed}: je was niet ingecheckt. Dat blok is weer vrij voor iemand anders.{more}"));
            return Flow::Again(after);
        }
        // Deels weg: meteen zeggen (wat overblijft, kan een andere reeks worden met een eigen waarschuwing).
        if !gone.is_empty() {
            let left = ids.len() - gone.len();
            event("error", format!("Deels vrijgegeven: {what}. {left} blok(ken) staan nog op je naam."));
            notify("Deels vrijgegeven", &format!("{what}: {left} van de {} blok(ken) staan nog op je naam. Kijk in Mijn reservaties.", ids.len()));
        }
        // (Deels) nog daar: poging tellen, even wachten en opnieuw vanaf een verse lezing (na drie keer: melden).
        let (n, ok) = mem_save(s, |m| { m.attempts += 1; m.attempts });
        warn(format!("incheckwacht: vrijgeven {what} niet gelukt (poging {n}/{MAX_ATTEMPTS}, {} van de {} blok(ken) nog op je naam)", ids.len() - gone.len(), ids.len()));
        // Niet bewaard: deze poging telt niet mee in het bestand, dus voor deze reeks geen nieuwe poging meer.
        self.keep(s, Step::Release(Vec::new()), ok);
        if n >= MAX_ATTEMPTS || !ok { return Flow::Again(after); }
        sleep_ms(retry_ms());
        reread()
    }

    /// Kon niet bewaard worden wat de wacht net deed: die stap voor deze reeks niet nog eens (zie `unless_told`).
    fn keep(&mut self, s: &Series, step: Step, saved: bool) {
        if saved { return; }
        warn(format!("incheckwacht: {} — niet bewaard, de wacht doet deze stap niet nog eens", label(s)));
        self.told.insert(tag(s, &step));
    }
    fn warn(&mut self, s: &Series, mem: &SeriesMem, set: &Settings, now: i64) {
        let Some((_, _, closes)) = times(s, set) else { return };
        let what = label(s);
        let rel = announce(now, s, mem, set);
        // Het vroegst mogelijke einde (zie `Series::earliest_closes`); is dat al voorbij, dan geen uur dat kan kloppen.
        let e = s.earliest_closes.unwrap_or(closes);
        let by = if now < e { format!("vóór {}", fmt_hm(e)) } else { "zo snel mogelijk".to_string() };
        let body = match (set.mode, rel) {
            (Mode::Release, Some(at)) => match first_only(at, s) {
                Some(h) => format!("{what}: check in {by}. Om {} geeft de app je blok van {h} vrij; de blokken erna blijven staan. Kom je nog? Open de app en kies ‘Niet vrijgeven’.", fmt_hm(at)),
                None => format!("{what}: check in {by}. Om {} geeft de app je plaats vrij. Kom je nog? Open de app en kies ‘Niet vrijgeven’.", fmt_hm(at)),
            },
            (Mode::Release, None) => format!("{what}: scan je QR-code {by}, of annuleer in de app. De app geeft deze reservatie niet zelf vrij ({}).", why_not(s, mem, set).unwrap_or_else(|| TOO_SHORT.into())),
            _ => format!("{what}: scan je QR-code {by}, of annuleer in de app."),
        };
        let first = mem.warned.is_none();
        let shown = notify("Nog niet ingecheckt", &body);
        // Gewaarschuwd telt altijd; aangekondigd alleen als de melding echt getoond werd (anders straks opnieuw).
        let ids = ids_of(s);
        let (_, ok) = mem_save(s, |m| {
            if m.warned.is_none() { m.warned = Some(now); }
            match (rel, shown) {
                (Some(at), true) => { m.announced = Some(now); m.release_at = Some(at); m.ids = ids; m.warn_failed = None; }
                (Some(_), false) => m.warn_failed = Some(now),
                _ => {}
            }
        });
        self.keep(s, Step::Warn, ok);
        let rel = rel.filter(|_| shown);
        log(format!("incheckwacht: waarschuwing — {what}, check-in tot {}{}{}", fmt_time(closes), rel.map(|a| format!(", vrijgeven om {}", fmt_time(a))).unwrap_or_default(), if shown { "" } else { " (melding niet getoond)" }));
        if first || shown { event("warn", format!("Nog niet ingecheckt: {what}. Check in {by}.{}", rel.map(|a| format!(" Vrijgeven om {}.", fmt_hm(a))).unwrap_or_default())); }
    }
    fn too_late(&mut self, s: &Series, mem: &SeriesMem) {
        let what = label(s);
        let (_, ok) = mem_save(s, |m| m.late = true);
        self.keep(s, Step::TooLate, ok);
        if mem.attempts > 0 {
            error(format!("incheckwacht: vrijgeven {what} niet gelukt na {} poging(en)", mem.attempts));
            event("error", format!("Vrijgeven is niet gelukt: {what}."));
        } else {
            warn(format!("incheckwacht: te laat om {what} nog vrij te geven"));
            event("error", format!("Te laat om nog vrij te geven: {what}."));
        }
        // Wie hoorde dat de app zou vrijgeven, moet weten dat het niet gebeurde.
        if mem.attempts > 0 || mem.announced.is_some() {
            notify("Vrijgeven is niet gelukt", &format!("{what}: annuleer zelf in de app of op blokmap.com, of check nog in."));
        }
    }
    fn missed(&mut self, s: &Series) {
        let what = label(s);
        let (_, ok) = mem_save(s, |m| m.missed = true);
        self.keep(s, Step::NoteMissed, ok);
        log(format!("incheckwacht: check-in gemist — {what}"));
        event("missed", format!("Check-in gemist: {what}. Blokmap gaf je plaats vrij."));
        notify("Check-in gemist", &format!("{what}: Blokmap heeft je plaats vrijgegeven."));
    }
    fn unknown(&mut self, s: &Series) {
        let what = label(s);
        let (_, ok) = mem_save(s, |m| m.noted = true);
        self.keep(s, Step::NoteUnknown, ok);
        log(format!("incheckwacht: einde check-in niet gekend — {what}"));
        event("warn", format!("Einde check-in niet gekend: {what}. De app geeft deze reservatie niet zelf vrij."));
        notify("Einde check-in niet gekend", &format!("{what}: de app weet niet tot wanneer je kan inchecken. Check op tijd in; de app geeft deze reservatie niet zelf vrij."));
    }

    /// Na een gelukte lezing: het volgende moment, de toestand voor het venster en de Windows-taak.
    fn settle(&mut self, mine: &Mine) {
        let f = read();
        let set = Settings::read_by(&f, mine);
        let now = srv_now(mine);
        let mut moments: Vec<(i64, i64)> = Vec::new();
        let mut list: Vec<GuardSeries> = Vec::new();
        let mut reread = false;
        let skew = srv_skew(mine);
        for s in &mine.series {
            let mem = mem_of(s, &f);
            let (step, n) = decide(now, s, &mem, &set);
            // Bleef er iets liggen (te veel in één beurt, motor bezig): zo meteen opnieuw. Een stap die niet bewaard
            // kon worden (`unless_told`) gebeurt niet meer: geen moment ervoor, de gewone lezing volstaat (anders
            // bleef de pc er de hele dag wakker voor).
            let n = match unless_told(&self.told, s, step.clone()) {
                Step::Nothing if step != Step::Nothing => None,
                Step::Nothing => n,
                _ => Some(now + BUSY_RETRY_MS),
            };
            if let Some(n) = n { moments.push((n - skew, work_until(s, &set, n) - skew)); }
            reread |= reread_at(now, s, &set).is_some();
            if let Some(g) = view(now, s, &mem, &set) { list.push(g); }
        }
        let next_local = moments.iter().map(|m| m.0).min();
        if self.fails > 0 { log("incheckwacht: Blokmap antwoordt weer"); }
        self.fails = 0;
        self.moments = moments;
        self.next = next_local;
        // Rond de start van een reeks zonder gekend einde van de check-in: vaker lezen (zie `reread_at`).
        self.poll_at = Some(now_ms() + if reread { set.unknown_ms } else { poll_ms() });
        {
            let mut l = lock(&LIVE);
            l.ready = true;
            l.active = true;
            l.why_inactive = None;
            l.series = list;
            l.ids = mine.series.iter().map(|s| (s.key.clone(), ids_of(s))).collect();
            l.last_read = Some(mine.fetched_at);
            l.next_at = next_local;
            l.retry_at = self.retry_at;
            l.error = None;
        }
        self.keep_task(&f, next_local);
    }
    /// Uit, uitgelogd of een ander account: niets lezen, geen taak.
    fn inactive(&mut self, f: &GuardFile, why: Option<&str>) {
        self.next = None;
        self.poll_at = None;
        self.retry_at = None;
        self.awake = None;
        self.fails = 0;
        self.moments.clear();
        {
            let mut l = lock(&LIVE);
            l.ready = true;
            l.active = false;
            l.why_inactive = why.map(|w| w.to_string());
            l.series.clear();
            l.ids.clear();
            l.next_at = None;
            l.retry_at = None;
            l.error = None;
        }
        self.keep_task(f, None);
    }
    /// Lezen lukte niet. Sessie verlopen: één melding, dan stil tot er opnieuw ingelogd is. Anders straks opnieuw.
    fn failed(&mut self, f: &GuardFile, e: Fail) {
        if e.is_expired() {
            api::clear_me();
            *lock(&DEAD) = Some(cookie_fp());
            warn("incheckwacht: sessie verlopen — de wacht wacht op een nieuwe login");
            event("error", "Incheckwacht kan niet werken: je bent uitgelogd bij Blokmap. Log opnieuw in.");
            notify("Incheckwacht kan niet werken", "Je bent uitgelogd bij Blokmap. Open de app en log opnieuw in.");
            return self.inactive(f, Some(LOGGED_OUT));
        }
        if self.fails == 0 { warn(format!("incheckwacht: {} — de wacht probeert het straks opnieuw", e.msg())); }
        self.fails = self.fails.saturating_add(1);
        let m = e.msg();
        // Eerst snel opnieuw (een moment is er, of de app las nog nooit: bv. net gewekt, wifi nog niet terug), dan
        // trager; zonder moment dichtbij nooit sneller dan om de 30 s. Hoogstens om de minuut.
        let now = now_ms();
        let quick = self.poll_at.is_none() || self.next.is_some_and(|n| n - now <= AWAKE_BEFORE_MS);
        let step = ERR_BACKOFF_MS[(self.fails as usize - 1).min(ERR_BACKOFF_MS.len() - 1)];
        self.later(if quick { step } else { step.max(ERR_IDLE_MS) });
        let mut l = lock(&LIVE);
        l.ready = true;
        l.error = Some(m);
    }
    fn later(&mut self, ms: i64) {
        let at = now_ms() + ms;
        self.retry_at = Some(at);
        let mut l = lock(&LIVE);
        l.ready = true;
        l.retry_at = Some(at);
    }

    /// Houdt precies één Windows-taak bij voor het volgende moment (90 s ervoor), alleen als de wacht aan staat en
    /// "ook als de app gesloten is" gekozen is. Geen moment: geen taak. Alleen opnieuw plannen als het moment meer
    /// dan 30 s verschuift. Gebeurt in deze draad, nooit in het venster (PowerShell duurt even).
    fn keep_task(&mut self, f: &GuardFile, next_local: Option<i64>) {
        let want = if f.wake && f.mode != Mode::Off { next_local.map(|n| n - TASK_LEAD_MS) } else { None };
        let now = now_ms();
        let by_task = crate::backend::GUARD_START.load(Ordering::SeqCst);
        match want {
            None => {
                // Ook de (eenmalige, al gebruikte) taak die deze app startte, weghalen.
                if f.task_at.is_some() || (by_task && !TASK_CLEANED.swap(true, Ordering::SeqCst)) {
                    win::unschedule_guard();
                    edit(|f| { f.task_at = None; f.task_exe = None; });
                    lock(&LIVE).task_error = None;
                    log("incheckwacht: geen Windows-taak (meer) nodig");
                }
            }
            Some(w) => {
                // Het moment komt zo: deze app is er dan zelf. Een taak die er al staat, blijft. (Sluit je de app
                // toch nog voor het moment, dan plant `leave_task` er een.)
                if w < now + 45_000 { return; }
                // Dezelfde tijd en dezelfde exe: niets te doen. Werd de app verplaatst, dan opnieuw plannen.
                let exe = exe_path();
                if f.task_at.is_some_and(|c| (c - w).abs() <= TASK_SLACK_MS) && f.task_exe.as_deref() == Some(exe.as_str()) { return; }
                match win::schedule_guard(w) {
                    Ok(_) => { edit(|f| { f.task_at = Some(w); f.task_exe = Some(exe); }); lock(&LIVE).task_error = None; }
                    Err(e) => {
                        warn(format!("incheckwacht: {}", e.msg()));
                        lock(&LIVE).task_error = Some(format!("{} De Incheckwacht werkt dan alleen terwijl de app open is.", e.msg()));
                    }
                }
            }
        }
    }
}
static TASK_CLEANED: AtomicBool = AtomicBool::new(false);
const LOGGED_OUT: &str = "Je bent uitgelogd bij Blokmap. Log opnieuw in.";
const OTHER_USER: &str = "De Incheckwacht staat aan voor een ander Blokmap-account. Zet ze opnieuw aan.";

/// Eén reeks voor het venster (None: geen check-in-venster, niets te bewaken).
fn view(now: i64, s: &Series, mem: &SeriesMem, set: &Settings) -> Option<GuardSeries> {
    let (warn_at, release_at, closes) = times(s, set)?;
    let deadline = closes - set.safety_ms;
    let planned = planned(s, mem, release_at, set).unwrap_or_else(|| release_at.max(warn_at.max(now) + set.notice_ms));
    let will = intends(s, mem, set) && !mem.late && mem.attempts < MAX_ATTEMPTS && now < deadline && planned + set.span_ms.max(0) < deadline;
    let why = if will { None } else { why_not(s, mem, set).or_else(|| Some(if now >= deadline { TOO_LATE } else { TOO_SHORT }.into())) };
    Some(GuardSeries {
        key: s.key.clone(), loc_name: s.loc_name.clone(), day: s.day.clone(), label: hours(s), warn_at, release_at: planned, closes,
        hold: mem.hold, warned: mem.warned.is_some(), will_release: will, release_block: first_only(planned, s), why_not: why,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checkin::{self, ZoneRule};
    #[test]
    fn file_defaults_and_bad_values() {
        let f: GuardFile = serde_json::from_str("{}").unwrap();
        assert_eq!(f, GuardFile::default());
        assert_eq!((f.mode, f.lead_min, f.wake), (Mode::Off, 5, true));
        let f: GuardFile = serde_json::from_str(r#"{ "mode": "release", "leadMin": 10, "owner": "p1", "series": { "k": { "warned": 5, "until": 9 } } }"#).unwrap();
        assert_eq!((f.mode, f.lead_min, f.owner.as_deref(), f.series["k"].warned, f.series["k"].hold), (Mode::Release, 10, Some("p1"), Some(5), false));
        let f: GuardFile = serde_json::from_str(r#"{ "mode": "aan" }"#).unwrap();
        assert_eq!(f.mode, Mode::Off);
        let f: GuardFile = serde_json::from_str(r#"{ "mode": 3 }"#).unwrap();
        assert_eq!(f.mode, Mode::Off);
        let v = serde_json::to_value(GuardFile { mode: Mode::Warn, ..Default::default() }).unwrap();
        assert_eq!((v["mode"].as_str(), v["leadMin"].as_i64(), v["taskAt"].is_null()), (Some("warn"), Some(5), true));
    }
    #[test]
    fn prune_old_entries() {
        let now = 100 * DAY_MS;
        let mut f = GuardFile::default();
        f.series.insert("oud".into(), SeriesMem { until: now - 2 * DAY_MS, ..Default::default() });
        f.series.insert("nu".into(), SeriesMem { until: now - DAY_MS / 2, ..Default::default() });
        f.norebook = vec![NoRebook { day: "a".into(), slot: 1, until: now - 2 * DAY_MS }, NoRebook { day: "b".into(), slot: 2, until: now + DAY_MS }];
        f.seen.insert("x".into(), now - 31 * DAY_MS);
        f.seen.insert("y".into(), now - DAY_MS);
        f.events = (0..40).map(|i| GuardEvent { at: i, kind: "info".into(), text: String::new() }).collect();
        prune(&mut f, now);
        assert_eq!(f.series.keys().collect::<Vec<_>>(), ["nu"]);
        assert_eq!(f.norebook.iter().map(|n| n.slot).collect::<Vec<_>>(), [2]);
        assert_eq!(f.seen.keys().collect::<Vec<_>>(), ["y"]);
        assert_eq!((f.events.len(), f.events[0].at), (30, 10));
    }

    // ── decide ──
    // Eén blok 08:30–10:00 (T0 = 08:30) in zone 1: check-in van 30 min voor tot 30 min na de start.
    // Standaard: waarschuwen om 08:45 (einde − 15 min), vrijgeven om 08:55 (einde − 5 min), uiterlijk 08:59:40.
    const MIN: i64 = 60_000;
    const T0: i64 = 1_765_783_800_000; // 2025-12-15 08:30 in Brussel
    const D: &str = "2025-12-15";
    fn hm(min: i64) -> String { format!("{:02}:{:02}", min / 60, min % 60) }
    /// Blok van `a` tot `b` minuten na 08:30.
    fn blk(id: &str, state: &str, a: i64, b: i64, zone: i64) -> Resv {
        Resv { id: id.into(), state: state.into(), day: D.into(), start_time: hm(510 + a), end_time: hm(510 + b), starts_at: T0 + a * MIN, ends_at: T0 + b * MIN,
            slot_id: Some(800 + a), zone_id: Some(zone), zone_name: "Tafel C".into(), seat: Some("12".into()), loc_id: Some(70), loc_name: "Boekentoren".into(),
            created_at: Some(T0 - 86_400_000), buddies: vec![] }
    }
    fn rules() -> HashMap<i64, ZoneRule> {
        HashMap::from([
            (1, ZoneRule { scannable: true, scan_start_sec: 1800, scan_end_sec: 1800 }),
            (2, ZoneRule { scannable: false, scan_start_sec: 0, scan_end_sec: 0 }),
            (3, ZoneRule { scannable: true, scan_start_sec: 0, scan_end_sec: 240 }),
            (4, ZoneRule { scannable: true, scan_start_sec: 0, scan_end_sec: 120 }),
        ])
    }
    fn one(blocks: Vec<Resv>) -> Series { let mut v = checkin::series(blocks, &rules(), &HashMap::new()); assert_eq!(v.len(), 1); v.remove(0) }
    fn base() -> Series { one(vec![blk("a", "Created", 0, 90, 1)]) }
    fn set(mode: Mode) -> Settings { Settings { mode, owner_ok: true, warn_ms: 15 * MIN, lead_ms: 5 * MIN, notice_ms: 2 * MIN, safety_ms: 20_000, after_ms: MIN, unknown_ms: 3 * MIN, span_ms: 0 } }
    fn rel() -> Settings { set(Mode::Release) }
    /// Gewaarschuwd (met getoonde aankondiging: vrijgeven om 08:55) om 08:45, voor de blokken a en b.
    fn warned() -> SeriesMem { SeriesMem { ids: ids(&["a", "b"]), warned: Some(T0 + 15 * MIN), announced: Some(T0 + 15 * MIN), release_at: Some(RELEASE), until: T0 + 90 * MIN, ..Default::default() } }
    fn ids(v: &[&str]) -> Vec<String> { v.iter().map(|s| s.to_string()).collect() }
    const CLOSES: i64 = T0 + 30 * MIN;
    const RELEASE: i64 = T0 + 25 * MIN;
    const DEADLINE: i64 = CLOSES - 20_000;
    fn rel_at(now: i64, s: &Series, m: &SeriesMem, st: &Settings) -> bool { matches!(decide(now, s, m, st).0, Step::Release(_)) }

    #[test]
    fn times_and_window() {
        assert_eq!(times(&base(), &rel()), Some((T0 + 15 * MIN, RELEASE, CLOSES)));
        // laat aangemaakt: het anker verschuift, en vrijgeven nooit voor de helft van het venster
        let mut b = blk("a", "Created", 0, 90, 1);
        b.created_at = Some(T0 + 20 * MIN);
        let s = one(vec![b]);
        assert_eq!(times(&s, &rel()), Some((T0 + 35 * MIN, T0 + 45 * MIN, T0 + 50 * MIN)));
        // geen venster: niets
        assert_eq!(times(&one(vec![blk("a", "Created", 0, 90, 2)]), &rel()), None);
        assert_eq!(times(&one(vec![blk("a", "Created", 0, 90, 9)]), &rel()), None);
    }
    #[test]
    fn warns_once_at_warn_time() {
        let s = base();
        let m = SeriesMem::default();
        assert_eq!(decide(T0, &s, &m, &rel()), (Step::Nothing, Some(T0 + 15 * MIN)));
        assert_eq!(decide(T0 + 15 * MIN - 1, &s, &m, &rel()), (Step::Nothing, Some(T0 + 15 * MIN)));
        assert_eq!(decide(T0 + 15 * MIN, &s, &m, &rel()).0, Step::Warn);
        assert_eq!(decide(T0 + 15 * MIN, &s, &m, &set(Mode::Warn)).0, Step::Warn);
        // gewaarschuwd: niet nog eens
        assert_eq!(decide(T0 + 16 * MIN, &s, &warned(), &rel()), (Step::Nothing, Some(RELEASE)));
        // de check-in is voorbij zonder waarschuwing: niet meer waarschuwen, ook niets anders
        assert_eq!(decide(CLOSES, &s, &m, &rel()), (Step::Nothing, None));
        // aankondiging: vrijgeven om max(vrijgavetijd, nu + NOTICE)
        assert_eq!(announce(T0 + 15 * MIN, &s, &m, &rel()), Some(RELEASE));
        assert_eq!(announce(T0 + 24 * MIN, &s, &m, &rel()), Some(T0 + 26 * MIN));
        assert_eq!(announce(DEADLINE - 2 * MIN, &s, &m, &rel()), None, "moet strikt voor de uiterste tijd vallen");
        assert_eq!(announce(T0 + 15 * MIN, &s, &m, &set(Mode::Warn)), None);
    }
    #[test]
    fn releases_when_every_rule_holds() {
        let s = base();
        assert_eq!(decide(RELEASE, &s, &warned(), &rel()), (Step::Release(vec!["a".into()]), None));
        assert!(may_release(RELEASE, &s, &warned(), &rel()));
        // twee aansluitende blokken: alleen het eerste; het tweede blijft staan
        let two = one(vec![blk("a", "Created", 0, 90, 1), blk("b", "Created", 90, 180, 1)]);
        assert_eq!(decide(RELEASE, &two, &warned(), &rel()).0, Step::Release(vec!["a".into()]));
        assert_eq!(first_only(RELEASE, &two).as_deref(), Some("08:30–10:00"));
        assert_eq!(first_only(RELEASE, &s), None);
        // een blok dat al voorbij is, gaat niet mee
        let ended = one(vec![blk("a", "Created", 0, 10, 1), blk("b", "Created", 10, 90, 1)]);
        assert_eq!(decide(RELEASE, &ended, &warned(), &rel()).0, Step::Release(vec!["b".into()]));
    }
    #[test]
    fn rule5_time_boundaries() {
        let s = base();
        let m = warned();
        assert_eq!(decide(RELEASE - 1, &s, &m, &rel()), (Step::Nothing, Some(RELEASE)), "1 ms te vroeg");
        assert!(rel_at(RELEASE, &s, &m, &rel()), "precies op de vrijgavetijd");
        assert!(rel_at(DEADLINE - 1, &s, &m, &rel()), "1 ms voor einde − SAFETY");
        assert_eq!(decide(DEADLINE, &s, &m, &rel()).0, Step::TooLate, "precies op einde − SAFETY: niet meer");
        assert!(!may_release(DEADLINE, &s, &m, &rel()));
        assert_eq!(decide(CLOSES + 1, &s, &m, &rel()).0, Step::TooLate, "na het einde: melden, nooit vrijgeven");
        assert!(!may_release(CLOSES + 1, &s, &m, &rel()));
        // al gemeld: daarna alleen nog kijken of ze gemist is
        let late = SeriesMem { late: true, ..warned() };
        assert_eq!(decide(DEADLINE, &s, &late, &rel()), (Step::Nothing, Some(CLOSES + MIN)));
        assert_eq!(decide(CLOSES + MIN, &s, &late, &rel()), (Step::Nothing, None));
        // te laat zonder ooit te proberen, lang na het einde: niets meer
        assert_eq!(decide(CLOSES + MIN, &s, &m, &rel()), (Step::Nothing, None));
    }
    #[test]
    fn rule4_notice_after_announcement() {
        let s = base();
        // aangekondigd om 08:54: vrijgeven pas om 08:56
        let m = SeriesMem { ids: ids(&["a"]), announced: Some(T0 + 24 * MIN), release_at: Some(T0 + 26 * MIN), warned: Some(T0 + 24 * MIN), ..Default::default() };
        assert_eq!(decide(RELEASE, &s, &m, &rel()), (Step::Nothing, Some(T0 + 26 * MIN)));
        assert!(!rel_at(T0 + 26 * MIN - 1, &s, &m, &rel()));
        assert!(rel_at(T0 + 26 * MIN, &s, &m, &rel()));
        // gewaarschuwd zonder aankondiging (in de stand "waarschuwen"): nu "vrijgeven" → eerst opnieuw waarschuwen
        let plain = SeriesMem { warned: Some(T0 + 15 * MIN), ..Default::default() };
        assert!(!may_release(RELEASE, &s, &plain, &rel()));
        assert_eq!(decide(RELEASE, &s, &plain, &rel()).0, Step::Warn);
        // NOTICE past niet meer voor de uiterste tijd: geen aankondiging, geen vrijgave, op de uiterste tijd "te laat"
        let tight = SeriesMem { warned: Some(T0 + 15 * MIN), ..Default::default() };
        assert_eq!(decide(DEADLINE - MIN, &s, &tight, &rel()), (Step::Nothing, Some(DEADLINE)));
        assert_eq!(decide(DEADLINE, &s, &tight, &rel()).0, Step::TooLate);
    }
    #[test]
    fn rule1_mode_and_owner() {
        let s = base();
        let m = warned();
        // waarschuwen: nooit vrijgeven, nooit "te laat", wel kijken of ze gemist is
        assert_eq!(decide(RELEASE, &s, &m, &set(Mode::Warn)), (Step::Nothing, Some(CLOSES + MIN)));
        assert_eq!(decide(DEADLINE, &s, &m, &set(Mode::Warn)), (Step::Nothing, Some(CLOSES + MIN)));
        assert!(!may_release(RELEASE, &s, &m, &set(Mode::Warn)));
        // uit, of een ander account: helemaal niets, ook geen volgend moment
        for st in [set(Mode::Off), Settings { owner_ok: false, ..rel() }] {
            for now in [T0, T0 + 15 * MIN, RELEASE, DEADLINE, CLOSES + MIN] {
                assert_eq!(decide(now, &s, &m, &st), (Step::Nothing, None));
                assert_eq!(decide(now, &s, &SeriesMem::default(), &st), (Step::Nothing, None));
            }
            assert!(!may_release(RELEASE, &s, &m, &st));
        }
    }
    #[test]
    fn rule2_guardable_series_only() {
        let m = warned();
        // buddies: wel waarschuwen, nooit vrijgeven
        let mut b = blk("a", "Created", 0, 90, 1);
        b.buddies = vec!["Jan".into()];
        let s = one(vec![b]);
        assert_eq!(decide(T0 + 15 * MIN, &s, &SeriesMem::default(), &rel()).0, Step::Warn);
        assert_eq!(announce(T0 + 15 * MIN, &s, &SeriesMem::default(), &rel()), None);
        assert!(!rel_at(RELEASE, &s, &m, &rel()) && !may_release(RELEASE, &s, &m, &rel()));
        assert_eq!(decide(DEADLINE, &s, &m, &rel()).0, Step::Nothing, "niet vrij te geven: ook geen 'te laat'");
        assert_eq!(why_not(&s, &m, &rel()).as_deref(), Some("je reserveerde samen met Jan"));
        // tweede blok in een onbekende zone of een zone zonder check-in: venster van het eerste, maar niet vrijgeven
        for z in [9, 2] {
            let s = one(vec![blk("a", "Created", 0, 90, 1), blk("b", "Created", 90, 180, z)]);
            assert_eq!(decide(T0 + 15 * MIN, &s, &SeriesMem::default(), &rel()).0, Step::Warn);
            assert!(!may_release(RELEASE, &s, &m, &rel()));
            assert_eq!(decide(RELEASE, &s, &m, &rel()), (Step::Nothing, Some(CLOSES + MIN)));
        }
        // eerste blok zonder check-in: geen venster, dus helemaal niets
        let s = one(vec![blk("a", "Created", 0, 90, 2)]);
        for now in [T0 + 15 * MIN, RELEASE, CLOSES + MIN] { assert_eq!(decide(now, &s, &m, &rel()), (Step::Nothing, None)); }
        // eerste blok in een onbekende zone: nooit vrijgeven, één melding zodra het blok begon (zie unknown_end_of_check_in)
        let s = one(vec![blk("a", "Created", 0, 90, 9)]);
        for now in [T0 + 15 * MIN, RELEASE] { assert_eq!(decide(now, &s, &m, &rel()), (Step::NoteUnknown, None)); }
        assert_eq!(decide(CLOSES + MIN, &s, &m, &rel()), (Step::Nothing, None));
        assert!(!may_release(RELEASE, &s, &m, &rel()));
        // ingecheckt (Present), ergens in de reeks: niets
        let s = one(vec![blk("a", "Created", 0, 90, 1), blk("b", "Present", 90, 180, 1)]);
        assert_eq!(s.checkin, CheckIn::Done);
        for now in [T0 + 15 * MIN, RELEASE, CLOSES + MIN] { assert_eq!(decide(now, &s, &m, &rel()), (Step::Nothing, None)); }
        // locatie onbekend
        let mut b = blk("a", "Created", 0, 90, 1);
        b.loc_id = None;
        let s = one(vec![b]);
        assert!(!may_release(RELEASE, &s, &m, &rel()));
        assert_eq!(why_not(&s, &m, &rel()).as_deref(), Some("de locatie is niet gekend"));
        // ook als een reeks er "vrij te geven" uitziet: een blok dat niet Created is, gaat nooit mee
        let mut s = base();
        s.blocks[0].state = "Present".into();
        assert!(!may_release(RELEASE, &s, &m, &rel()));
        let mut s = base();
        s.guardable = false;
        assert!(!may_release(RELEASE, &s, &m, &rel()));
        // nog in de wachtrij: niets
        let s = one(vec![blk("a", "Queued", 0, 90, 1)]);
        assert_eq!(decide(RELEASE, &s, &m, &rel()), (Step::Nothing, None));
    }
    #[test]
    fn rule3_hold() {
        let s = base();
        let m = SeriesMem { hold: true, ..warned() };
        assert!(!may_release(RELEASE, &s, &m, &rel()));
        assert_eq!(decide(RELEASE, &s, &m, &rel()), (Step::Nothing, Some(CLOSES + MIN)));
        assert_eq!(decide(DEADLINE, &s, &m, &rel()).0, Step::Nothing, "vastgehouden: ook geen 'te laat'");
        // vastgehouden voor de waarschuwing: wel waarschuwen, zonder aankondiging
        let h = SeriesMem { hold: true, ..Default::default() };
        assert_eq!(decide(T0 + 15 * MIN, &s, &h, &rel()).0, Step::Warn);
        assert_eq!(announce(T0 + 15 * MIN, &s, &h, &rel()), None);
        // "Toch vrijgeven" na een waarschuwing zonder aankondiging: eerst opnieuw waarschuwen
        let back = SeriesMem { hold: false, warned: Some(T0 + 15 * MIN), ..Default::default() };
        assert_eq!(decide(T0 + 20 * MIN, &s, &back, &rel()).0, Step::Warn);
    }
    #[test]
    fn rule6_anchor_must_be_sure() {
        let mut b = blk("a", "Created", 0, 90, 1);
        b.created_at = None;
        let s = one(vec![b]);
        assert!(!s.anchor_sure && s.guardable);
        assert_eq!(decide(T0 + 15 * MIN, &s, &SeriesMem::default(), &rel()).0, Step::Warn);
        assert_eq!(announce(T0 + 15 * MIN, &s, &SeriesMem::default(), &rel()), None);
        assert!(!may_release(RELEASE, &s, &warned(), &rel()));
        assert!(!rel_at(RELEASE, &s, &warned(), &rel()));
        assert_eq!(why_not(&s, &warned(), &rel()).as_deref(), Some("de app weet niet zeker wanneer je check-in sluit"));
    }
    #[test]
    fn rule7_attempts() {
        let s = base();
        let two = SeriesMem { attempts: 2, ..warned() };
        assert!(rel_at(RELEASE, &s, &two, &rel()));
        let three = SeriesMem { attempts: 3, ..warned() };
        assert!(!may_release(RELEASE, &s, &three, &rel()));
        assert_eq!(decide(RELEASE, &s, &three, &rel()).0, Step::TooLate, "drie keer mislukt: melden");
        // na een mislukte poging blijft "mislukt" ook na het einde gemeld worden (tot het gebeurd is)
        assert_eq!(decide(CLOSES + 2 * MIN, &s, &SeriesMem { attempts: 1, ..warned() }, &rel()).0, Step::TooLate);
        assert_eq!(decide(CLOSES + 2 * MIN, &s, &SeriesMem { attempts: 1, late: true, ..warned() }, &rel()), (Step::Nothing, None));
    }
    #[test]
    fn short_windows() {
        // venster van 4 min (WARN en LEAD langer dan het venster): waarschuwen bij het anker, vrijgeven na de helft
        let s = one(vec![blk("a", "Created", 0, 90, 3)]);
        assert_eq!(times(&s, &rel()), Some((T0, T0 + 2 * MIN, T0 + 4 * MIN)));
        assert_eq!(decide(T0, &s, &SeriesMem::default(), &rel()).0, Step::Warn);
        assert_eq!(announce(T0, &s, &SeriesMem::default(), &rel()), Some(T0 + 2 * MIN));
        let m = SeriesMem { ids: ids(&["a"]), warned: Some(T0), announced: Some(T0), release_at: Some(T0 + 2 * MIN), ..Default::default() };
        assert!(!rel_at(T0 + 2 * MIN - 1, &s, &m, &rel()));
        assert!(rel_at(T0 + 2 * MIN, &s, &m, &rel()));
        assert!(!rel_at(T0 + 4 * MIN - 20_000, &s, &m, &rel()));
        // venster van 2 min: NOTICE (2 min) past er niet in → nooit aankondigen, nooit vrijgeven, wel waarschuwen
        let s = one(vec![blk("a", "Created", 0, 90, 4)]);
        assert_eq!(decide(T0, &s, &SeriesMem::default(), &rel()).0, Step::Warn);
        assert_eq!(announce(T0, &s, &SeriesMem::default(), &rel()), None);
        let m = SeriesMem { warned: Some(T0), ..Default::default() };
        for now in [T0 + MIN, T0 + 90_000, T0 + 2 * MIN - 20_001] { assert!(!rel_at(now, &s, &m, &rel())); }
        assert_eq!(decide(T0 + 2 * MIN - 20_000, &s, &m, &rel()).0, Step::TooLate);
        let v = view(T0, &s, &SeriesMem::default(), &rel()).unwrap();
        assert_eq!((v.will_release, v.why_not.as_deref()), (false, Some(TOO_SHORT)));
    }
    #[test]
    fn missed_and_released() {
        let mut gone = base();
        gone.kind = Kind::Missed;
        gone.checkin = CheckIn::Unknown;
        assert_eq!(decide(CLOSES + MIN, &gone, &warned(), &rel()), (Step::NoteMissed, None));
        assert_eq!(decide(CLOSES + MIN, &gone, &warned(), &set(Mode::Warn)), (Step::NoteMissed, None));
        assert_eq!(decide(CLOSES + MIN, &gone, &SeriesMem::default(), &rel()), (Step::Nothing, None), "niet gevolgd: niet melden");
        assert_eq!(decide(CLOSES + MIN, &gone, &SeriesMem { missed: true, ..warned() }, &rel()), (Step::Nothing, None));
        assert_eq!(decide(CLOSES + MIN, &gone, &warned(), &set(Mode::Off)), (Step::Nothing, None));
        // na het einde van de check-in: één keer kijken (AFTER later), daarna niets meer
        assert_eq!(decide(CLOSES, &base(), &SeriesMem { late: true, ..warned() }, &rel()), (Step::Nothing, Some(CLOSES + MIN)));
        // al vrijgegeven: niets meer
        let done = SeriesMem { released: true, ..warned() };
        for now in [RELEASE, DEADLINE, CLOSES + MIN] { assert_eq!(decide(now, &base(), &done, &rel()), (Step::Nothing, None)); }
    }
    #[test]
    fn view_for_the_window() {
        let s = base();
        let v = view(T0, &s, &SeriesMem::default(), &rel()).unwrap();
        assert_eq!((v.warn_at, v.release_at, v.closes, v.will_release, v.label.as_str()), (T0 + 15 * MIN, RELEASE, CLOSES, true, "08:30–10:00"));
        let v = view(T0, &s, &SeriesMem::default(), &set(Mode::Warn)).unwrap();
        assert_eq!((v.will_release, v.why_not.as_deref()), (false, Some("je koos alleen waarschuwen")));
        let v = view(T0, &s, &SeriesMem { hold: true, ..Default::default() }, &rel()).unwrap();
        assert_eq!((v.will_release, v.why_not.as_deref()), (false, Some(HOLD)));
        assert!(view(T0, &one(vec![blk("a", "Created", 0, 90, 2)]), &SeriesMem::default(), &rel()).is_none());
    }

    #[test]
    fn memory_belongs_to_the_blocks() {
        // een ander eerste blok (geannuleerd en opnieuw geboekt): alles begint opnieuw, alleen "Niet vrijgeven" blijft
        let mut m = SeriesMem { ids: ids(&["x"]), hold: true, attempts: 2, late: true, missed: true, released: true, noted: true, warn_failed: Some(1), ..warned() };
        adopt(&mut m, &ids(&["a"]), T0 + 90 * MIN);
        assert_eq!(m, SeriesMem { ids: ids(&["a"]), hold: true, until: T0 + 90 * MIN, ..Default::default() });
        // ouder bestand zonder ids: wat de wacht deed blijft, een aankondiging telt niet
        let mut m = SeriesMem { ids: vec![], attempts: 1, ..warned() };
        adopt(&mut m, &ids(&["a"]), 0);
        assert_eq!((m.announced, m.release_at, m.warned, m.attempts, m.ids.clone()), (None, None, Some(T0 + 15 * MIN), 1, ids(&["a"])));
        // een blok erbij: de aankondiging noemde het niet
        let mut m = SeriesMem { ids: ids(&["a"]), ..warned() };
        adopt(&mut m, &ids(&["a", "b"]), 0);
        assert_eq!((m.announced, m.release_at, m.warned.is_some(), m.ids.clone()), (None, None, true, ids(&["a", "b"])));
        // een blok minder: de aankondiging blijft
        let mut m = warned();
        adopt(&mut m, &ids(&["a"]), 0);
        assert_eq!((m.announced, m.release_at), (Some(T0 + 15 * MIN), Some(RELEASE)));
    }
    #[test]
    fn rebooked_series_is_warned_again() {
        let s = base();
        let mut f = GuardFile::default();
        f.series.insert(s.key.clone(), SeriesMem { ids: ids(&["x"]), ..warned() });
        let m = mem_of(&s, &f);
        assert_eq!((m.warned, m.announced, m.ids.clone()), (None, None, ids(&["a"])));
        assert_eq!(decide(T0 + 16 * MIN, &s, &m, &rel()).0, Step::Warn);
        assert!(!may_release(RELEASE, &s, &m, &rel()));
        // ook zonder `adopt`: een aankondiging voor andere blokken geldt niet
        let other = SeriesMem { ids: ids(&["x"]), ..warned() };
        assert!(!may_release(RELEASE, &s, &other, &rel()));
        assert_eq!(decide(RELEASE, &s, &other, &rel()).0, Step::Warn);
        let more = one(vec![blk("a", "Created", 0, 90, 1), blk("c", "Created", 90, 180, 1)]);
        assert!(!may_release(RELEASE, &more, &warned(), &rel()), "blok c werd niet aangekondigd");
    }
    #[test]
    fn hold_follows_the_blocks() {
        let s = one(vec![blk("a", "Created", 0, 90, 1), blk("b", "Created", 90, 180, 1)]);
        let mut f = GuardFile::default();
        f.series.insert("oud".into(), SeriesMem { ids: ids(&["b"]), hold: true, ..Default::default() });
        let m = mem_of(&s, &f);
        assert!(m.hold);
        assert!(!may_release(RELEASE, &s, &SeriesMem { hold: m.hold, ..warned() }, &rel()));
        f.series.get_mut("oud").unwrap().ids = ids(&["z"]);
        assert!(!mem_of(&s, &f).hold);
        assert!(held(&f, "oud", &[]));
    }
    #[test]
    fn failed_announcement_is_retried() {
        let s = base();
        let m = SeriesMem { warned: Some(T0 + 15 * MIN), warn_failed: Some(T0 + 15 * MIN), until: T0 + 90 * MIN, ..Default::default() };
        assert_eq!(decide(T0 + 15 * MIN + 10_000, &s, &m, &rel()), (Step::Nothing, Some(T0 + 15 * MIN + 30_000)));
        assert_eq!(decide(T0 + 15 * MIN + 30_000, &s, &m, &rel()).0, Step::Warn);
        assert!(!may_release(RELEASE, &s, &m, &rel()), "niet getoond = niet aangekondigd");
        assert_eq!(decide(RELEASE, &s, &m, &rel()).0, Step::Warn);
    }
    #[test]
    fn never_before_the_announced_time() {
        let s = base();
        let m = warned();
        // later vrijgeven (3 min): op de latere tijd
        let l3 = Settings { lead_ms: 3 * MIN, ..rel() };
        assert!(!may_release(RELEASE, &s, &m, &l3));
        assert_eq!(decide(RELEASE, &s, &m, &l3), (Step::Nothing, Some(T0 + 27 * MIN)));
        assert!(rel_at(T0 + 27 * MIN, &s, &m, &l3));
        // vroeger (10 min): eerst opnieuw waarschuwen, nooit voor het aangekondigde tijdstip
        let l10 = Settings { lead_ms: 10 * MIN, ..rel() };
        assert!(!may_release(T0 + 20 * MIN, &s, &m, &l10));
        assert_eq!(decide(T0 + 20 * MIN, &s, &m, &l10).0, Step::Warn);
        // het venster toont het aangekondigde tijdstip
        assert_eq!(view(T0 + 16 * MIN, &s, &m, &l3).unwrap().release_at, T0 + 27 * MIN);
    }
    #[test]
    fn unknown_end_of_check_in() {
        let s = one(vec![blk("a", "Created", 0, 90, 9)]);
        assert_eq!((s.kind, &s.checkin), (Kind::Placed, &CheckIn::Unknown));
        let m = SeriesMem::default();
        // altijd een moment (ook voor de Windows-taak): eerst het begin van het vaker lezen, dan de start
        assert_eq!(decide(T0 - 24 * 60 * MIN, &s, &m, &rel()), (Step::Nothing, Some(T0 - 45 * MIN)));
        assert_eq!(decide(T0 - 60 * MIN, &s, &m, &rel()), (Step::Nothing, Some(T0 - 45 * MIN)));
        assert_eq!(decide(T0 - 45 * MIN, &s, &m, &rel()), (Step::Nothing, Some(T0)));
        assert_eq!(decide(T0 - 30 * MIN, &s, &m, &rel()), (Step::Nothing, Some(T0)));
        assert_eq!(decide(T0, &s, &m, &rel()).0, Step::NoteUnknown);
        assert_eq!(decide(T0, &s, &m, &set(Mode::Warn)).0, Step::NoteUnknown);
        assert_eq!(decide(T0, &s, &m, &set(Mode::Off)), (Step::Nothing, None));
        assert_eq!(decide(T0 + MIN, &s, &SeriesMem { noted: true, ..Default::default() }, &rel()), (Step::Nothing, None));
        assert_eq!(decide(T0 + 30 * MIN, &s, &m, &rel()), (Step::Nothing, None));
        assert!(!may_release(T0 + 10 * MIN, &s, &warned(), &rel()));
        assert_eq!(reread_at(T0 - 30 * MIN, &s, &rel()), Some(T0 - 27 * MIN));
        assert_eq!(reread_at(T0 - 60 * MIN, &s, &rel()), None);
        assert_eq!(reread_at(T0 + 30 * MIN, &s, &rel()), None);
        assert_eq!(reread_at(T0, &s, &set(Mode::Off)), None);
        assert_eq!(reread_at(T0, &base(), &rel()), None);
        // eerste blok zonder check-in, een later wel: ook onbekend
        let s = one(vec![blk("a", "Created", 0, 90, 2), blk("b", "Created", 90, 180, 1)]);
        assert_eq!(s.checkin, CheckIn::Unknown);
        assert_eq!(decide(T0, &s, &m, &rel()).0, Step::NoteUnknown);
    }
    #[test]
    fn hidden_block_before_the_series() {
        // een afwezig blok dat eindigt waar de reeks begint: de wacht ziet niet zeker de hele reeks
        let v = checkin::series(vec![blk("p", "Absent", -90, 0, 1), blk("a", "Created", 0, 90, 1)], &rules(), &HashMap::new());
        let s = v.into_iter().find(|s| s.kind == Kind::Placed).unwrap();
        assert!(s.doubtful && !s.guardable);
        assert!(!may_release(RELEASE, &s, &warned(), &rel()));
        assert_eq!(announce(T0 + 15 * MIN, &s, &SeriesMem::default(), &rel()), None);
        assert_eq!(why_not(&s, &warned(), &rel()).as_deref(), Some("de app ziet niet zeker alle blokken van deze reeks"));
    }
    #[test]
    fn checked_in_series_that_started_earlier() {
        // ingecheckt in het eerste blok (al voorbij), de rest staat nog: niets te doen, nooit vrijgeven
        let s = one(vec![blk("a", "Present", 0, 90, 1), blk("b", "Created", 90, 210, 1)]);
        assert_eq!(s.checkin, CheckIn::Done);
        for now in [T0 + 15 * MIN, T0 + 110 * MIN] {
            assert_eq!(decide(now, &s, &SeriesMem::default(), &rel()), (Step::Nothing, None));
            assert!(!may_release(now, &s, &warned(), &rel()));
        }
        assert!(view(T0 + 110 * MIN, &s, &SeriesMem::default(), &rel()).is_none());
    }
    #[test]
    fn warns_at_the_earliest_possible_end() {
        // zonder createdAt, pas na de start gezien: het venster kan al om 09:00 sluiten
        let mut b = blk("a", "Created", 0, 90, 1);
        b.created_at = None;
        let s = checkin::series(vec![b], &rules(), &HashMap::from([("a".to_string(), T0 + 20 * MIN)])).remove(0);
        assert_eq!((s.anchor_sure, s.earliest_closes), (false, Some(CLOSES)));
        assert_eq!(times(&s, &rel()).unwrap().0, T0 + 15 * MIN);
    }
    #[test]
    fn work_until_end_of_check_in() {
        // met venster: einde check-in + nalezing; onbekend einde: een halfuur na de start; nooit voor het moment
        assert_eq!(work_until(&base(), &rel(), T0 + 15 * MIN), CLOSES + MIN);
        assert_eq!(work_until(&base(), &rel(), CLOSES + 5 * MIN), CLOSES + 5 * MIN);
        let u = one(vec![blk("a", "Created", 0, 90, 9)]);
        assert_eq!(u.checkin, CheckIn::Unknown);
        assert_eq!(work_until(&u, &rel(), T0), T0 + 30 * MIN);
        let none = one(vec![blk("a", "Created", 0, 90, 2)]);
        assert_eq!(work_until(&none, &rel(), T0 + 7), T0 + 7);
    }
    #[test]
    fn toch_vrijgeven_warns_again() {
        // gewaarschuwd met aankondiging (08:55), "Niet vrijgeven", dan na 08:55 "Toch vrijgeven": eerst een nieuwe
        // waarschuwing, nooit meteen vrijgeven op de oude aankondiging
        let s = base();
        let mut f = GuardFile::default();
        f.series.insert(s.key.clone(), warned());
        assert_eq!(apply_hold(&mut f, &s.key, &ids(&["a"]), true), (true, true));
        assert!(!may_release(RELEASE + MIN, &s, &mem_of(&s, &f), &rel()));
        assert_eq!(apply_hold(&mut f, &s.key, &ids(&["a"]), false), (true, true));
        let m = mem_of(&s, &f);
        assert_eq!((m.hold, m.announced, m.release_at, m.warned.is_some()), (false, None, None, true));
        assert!(!may_release(RELEASE + MIN, &s, &m, &rel()));
        assert_eq!(decide(RELEASE + MIN, &s, &m, &rel()).0, Step::Warn);
        // ook wat geërfd was (een vroegere vorm van de reeks): vrij, en zonder aankondiging
        let mut f = GuardFile::default();
        f.series.insert("oud".into(), SeriesMem { ids: ids(&["a"]), hold: true, ..warned() });
        apply_hold(&mut f, &s.key, &ids(&["a"]), false);
        assert_eq!((f.series["oud"].hold, f.series["oud"].announced), (false, None));
        // niets veranderd: niets gewist
        let mut f = GuardFile::default();
        f.series.insert(s.key.clone(), warned());
        assert_eq!(apply_hold(&mut f, &s.key, &ids(&["a"]), false), (false, true));
        assert_eq!(f.series[&s.key].announced, warned().announced);
    }
    #[test]
    fn never_before_the_announced_time_by_blokmaps_clock() {
        // de klok van Blokmap is tot 5 s onzeker: pas vrijgeven als ook de vroegst mogelijke klok 08:55 zegt
        let s = base();
        let st = Settings { span_ms: 5_000, ..rel() };
        assert!(!may_release(RELEASE + 4_999, &s, &warned(), &st));
        assert_eq!(decide(RELEASE + 2_000, &s, &warned(), &st), (Step::Nothing, Some(RELEASE + 5_000)));
        assert!(rel_at(RELEASE + 5_000, &s, &warned(), &st));
        // het einde van de check-in blijft op de laatst mogelijke klok
        assert!(!may_release(DEADLINE, &s, &warned(), &st));
        // geen aankondiging die pas na de uiterste tijd uitgevoerd kan worden
        let m = SeriesMem::default();
        assert_eq!(announce(DEADLINE - 2 * MIN - 1, &s, &m, &rel()), Some(DEADLINE - 1));
        assert_eq!(announce(DEADLINE - 2 * MIN - 1, &s, &m, &st), None);
    }
    #[test]
    fn unsaved_step_is_not_repeated() {
        // een poging die niet bewaard kon worden: voor die reeks geen nieuwe DELETE (en geen melding om de paar s)
        let s = base();
        let mut told = Told::new();
        assert_eq!(unless_told(&told, &s, Step::Release(ids(&["a"]))), Step::Release(ids(&["a"])));
        told.insert(tag(&s, &Step::Release(Vec::new())));
        assert_eq!(unless_told(&told, &s, Step::Release(ids(&["a"]))), Step::Nothing);
        assert_eq!(unless_told(&told, &s, Step::Warn), Step::Warn);
        told.insert(tag(&s, &Step::Warn));
        assert_eq!(unless_told(&told, &s, Step::Warn), Step::Nothing);
        // een andere reservatie onder dezelfde sleutel (ander eerste blok): gewoon
        let mut other = base();
        other.blocks[0].id = "x".into();
        assert_eq!(unless_told(&told, &other, Step::Release(ids(&["x"]))), Step::Release(ids(&["x"])));
    }
    #[test]
    fn show_tab_expires() {
        clear_show_tab();
        assert!(!take_show_tab());
        SHOW_TAB.store(now_ms(), Ordering::SeqCst);
        assert!(take_show_tab());
        assert!(!take_show_tab(), "opgepikt: weg");
        SHOW_TAB.store(now_ms() - SHOW_TAB_MS - 1, Ordering::SeqCst);
        assert!(!take_show_tab(), "te oud");
    }
}
