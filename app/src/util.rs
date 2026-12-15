//! Basis: tijd (Europe/Brussels), bestanden, logboek en de gedeelde fouttypes.
use chrono::{DateTime, Datelike, Duration as CDuration, Local, NaiveDate, NaiveDateTime, TimeZone, Timelike, Utc, Weekday};
use serde::Serialize;
use serde_json::Value;
use std::collections::VecDeque;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Uit Cargo.toml, zodat de exe, het logboek en de release altijd hetzelfde nummer dragen.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

// ───────────────────────── fouten ─────────────────────────
#[derive(Debug, Clone)]
pub enum Fail {
    /// De gebruiker annuleerde.
    Cancelled,
    /// Opnieuw inloggen is nodig.
    SessionExpired(String),
    /// Bewust stoppen: opnieuw proberen heeft geen zin.
    Stop(String),
    /// Al de rest (netwerk, onverwacht antwoord, …).
    Other(String),
}
impl Fail {
    pub fn expired() -> Fail {
        Fail::SessionExpired("Je sessie is verlopen. Log opnieuw in.".into())
    }
    pub fn msg(&self) -> String {
        match self {
            Fail::Cancelled => "geannuleerd".into(),
            Fail::SessionExpired(m) | Fail::Stop(m) | Fail::Other(m) => m.clone(),
        }
    }
    pub fn is_expired(&self) -> bool {
        matches!(self, Fail::SessionExpired(_))
    }
}
impl std::fmt::Display for Fail {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.msg())
    }
}
pub type Res<T> = Result<T, Fail>;
pub fn other<T>(m: impl Into<String>) -> Res<T> {
    Err(Fail::Other(m.into()))
}

// ───────────────────────── omgeving & paden ─────────────────────────
pub fn env(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|s| !s.is_empty())
}
pub fn api_base() -> &'static str {
    static V: OnceLock<String> = OnceLock::new();
    V.get_or_init(|| env("BLOKMAP_API").unwrap_or_else(|| "https://blokmap.com/api".into()))
}
pub fn auth_base() -> &'static str {
    static V: OnceLock<String> = OnceLock::new();
    V.get_or_init(|| env("BLOKMAP_AUTH").unwrap_or_else(|| "https://auth.blokmap.com/api".into()))
}
pub fn login_url() -> &'static str {
    static V: OnceLock<String> = OnceLock::new();
    V.get_or_init(|| env("BLOKMAP_LOGIN_URL").unwrap_or_else(|| "https://blokmap.com/auth/login".into()))
}
pub fn cookie_domain() -> &'static str {
    static V: OnceLock<String> = OnceLock::new();
    V.get_or_init(|| env("BLOKMAP_COOKIE_DOMAIN").unwrap_or_else(|| "blokmap.com".into()))
}
pub fn task_name() -> &'static str {
    static V: OnceLock<String> = OnceLock::new();
    V.get_or_init(|| env("BLOKMAP_TASK").unwrap_or_else(|| "BlokmapReserveren".into()))
}
/// De test-knop stuurt alleen een proefaanvraag als de opening nog minstens zo ver weg is (3 min; korter enkel in tests).
pub fn probe_margin_ms() -> i64 {
    env("BLOKMAP_PROBE_MARGIN_MS").and_then(|s| s.parse::<i64>().ok()).filter(|n| *n > 0).unwrap_or(180_000).max(5000)
}
pub fn data_dir() -> &'static PathBuf {
    static V: OnceLock<PathBuf> = OnceLock::new();
    V.get_or_init(|| {
        let d = env("BLOKMAP_DATA").map(PathBuf::from).unwrap_or_else(|| {
            let base = env("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(|| {
                PathBuf::from(env("USERPROFILE").unwrap_or_else(|| ".".into())).join("AppData").join("Local")
            });
            base.join("BlokmapReserveren")
        });
        let _ = std::fs::create_dir_all(&d);
        d
    })
}
pub struct Files;
impl Files {
    pub fn cookies() -> PathBuf { data_dir().join("cookies.txt") }
    pub fn config() -> PathBuf { data_dir().join("config.json") }
    pub fn result() -> PathBuf { data_dir().join("laatste-resultaat.json") }
    pub fn log() -> PathBuf { data_dir().join("log.txt") }
    pub fn instance() -> PathBuf { data_dir().join("instance.json") }
    pub fn awake() -> PathBuf { data_dir().join("wakker.json") }
    pub fn awake_pid() -> PathBuf { data_dir().join("wakker.json.pid") }
    /// Profiel van het ingebouwde inlogvenster (WebView2).
    pub fn webview() -> PathBuf { data_dir().join("login-webview") }
    /// Profiel van het losse Edge-venster (reserve-manier om in te loggen).
    pub fn login_browser() -> PathBuf { data_dir().join("login-browser") }
    pub fn ui_marker() -> PathBuf { data_dir().join("venster-start.tmp") }
    /// Keuze van "Vrije plaatsen" (de watcher).
    pub fn watch() -> PathBuf { data_dir().join("vrije-plaatsen.json") }
    /// Kleine voorkeuren van het venster (bv. licht of donker).
    pub fn settings() -> PathBuf { data_dir().join("instellingen.json") }
    /// Instellingen en geheugen van de Incheckwacht.
    pub fn guard() -> PathBuf { data_dir().join("incheckwacht.json") }
}

/// Eén voorkeur uit `instellingen.json` (None = niet ingesteld).
pub fn setting(key: &str) -> Option<Value> {
    read_json(&Files::settings())?.get(key).filter(|v| !v.is_null()).cloned()
}
/// Bewaart één voorkeur; `Value::Null` wist ze.
pub fn set_setting(key: &str, v: Value) {
    let mut all = read_json(&Files::settings()).filter(|x| x.is_object()).unwrap_or_else(|| Value::Object(Default::default()));
    if let Some(o) = all.as_object_mut() {
        if v.is_null() { o.remove(key); } else { o.insert(key.to_string(), v); }
    }
    let _ = write_atomic(&Files::settings(), &all.to_string());
}

pub fn read_json(p: &Path) -> Option<Value> {
    serde_json::from_str(&std::fs::read_to_string(p).ok()?).ok()
}
pub fn write_atomic(p: &Path, s: &str) -> std::io::Result<()> {
    let mut t = p.as_os_str().to_owned();
    t.push(".tmp");
    let t = PathBuf::from(t);
    {
        let mut f = std::fs::File::create(&t)?;
        f.write_all(s.as_bytes())?;
        let _ = f.sync_all();
    }
    // Windows: rename over een bestaand bestand kan heel even botsen met een lezer.
    let mut last = Ok(());
    for _ in 0..20 {
        last = std::fs::rename(&t, p);
        if last.is_ok() { return Ok(()); }
        std::thread::sleep(Duration::from_millis(15));
    }
    last
}

// ───────────────────────── tijd ─────────────────────────
pub fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}
pub fn sleep_ms(ms: i64) {
    if ms > 0 { std::thread::sleep(Duration::from_millis(ms as u64)); }
}
fn last_sunday_utc(year: i32, month: u32) -> i64 {
    // laatste zondag van de maand, 01:00 UTC
    let first_next = if month == 12 { NaiveDate::from_ymd_opt(year + 1, 1, 1) } else { NaiveDate::from_ymd_opt(year, month + 1, 1) }.unwrap();
    let mut d = first_next - CDuration::days(1);
    while d.weekday() != Weekday::Sun { d -= CDuration::days(1); }
    d.and_hms_opt(1, 0, 0).unwrap().and_utc().timestamp_millis()
}
/// Verschil met UTC in Brussel (ms): wintertijd +1 u, zomertijd +2 u.
pub fn bxl_offset_ms(utc_ms: i64) -> i64 {
    let year = Utc.timestamp_millis_opt(utc_ms).single().map(|d| d.year()).unwrap_or(2026);
    if utc_ms >= last_sunday_utc(year, 3) && utc_ms < last_sunday_utc(year, 10) { 7_200_000 } else { 3_600_000 }
}
/// De klok in Brussel als "naïeve" datum-tijd.
pub fn bxl(utc_ms: i64) -> NaiveDateTime {
    Utc.timestamp_millis_opt(utc_ms + bxl_offset_ms(utc_ms)).single().map(|d| d.naive_utc()).unwrap_or_default()
}
pub fn today_bxl() -> String {
    bxl(now_ms()).format("%Y-%m-%d").to_string()
}
pub fn parse_day(iso: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(iso, "%Y-%m-%d").ok()
}
pub fn add_days(iso: &str, n: i64) -> String {
    parse_day(iso).map(|d| (d + CDuration::days(n)).format("%Y-%m-%d").to_string()).unwrap_or_else(|| iso.to_string())
}
/// Maandag van de week van deze dag.
pub fn monday_of(iso: &str) -> String {
    match parse_day(iso) {
        Some(d) => add_days(iso, -(d.weekday().num_days_from_monday() as i64)),
        None => iso.to_string(),
    }
}
/// ISO-tijdstip → ms. Zonder tijdzone geldt de klok van de pc (zoals in de browser).
pub fn parse_iso(s: &str) -> Option<i64> {
    let s = s.trim();
    if s.is_empty() { return None; }
    if let Ok(d) = DateTime::parse_from_rfc3339(s) { return Some(d.timestamp_millis()); }
    for f in ["%Y-%m-%dT%H:%M:%S%.f", "%Y-%m-%d %H:%M:%S%.f", "%Y-%m-%dT%H:%M"] {
        if let Ok(n) = NaiveDateTime::parse_from_str(s, f) {
            return Local.from_local_datetime(&n).earliest().map(|d| d.timestamp_millis());
        }
    }
    None
}
pub fn parse_iso_v(v: &Value) -> Option<i64> {
    v.as_str().and_then(parse_iso)
}
/// De Date-header van een antwoord → ms.
pub fn parse_http_date(s: &str) -> Option<i64> {
    DateTime::parse_from_rfc2822(s.trim()).ok().map(|d| d.timestamp_millis())
}
pub fn to_iso(ms: i64) -> String {
    Utc.timestamp_millis_opt(ms).single().map(|d| d.format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string()).unwrap_or_default()
}
/// "08:45:00" (Brussel)
pub fn fmt_time(ms: i64) -> String {
    bxl(ms).format("%H:%M:%S").to_string()
}
/// "08:45" (Brussel)
pub fn fmt_hm(ms: i64) -> String {
    bxl(ms).format("%H:%M").to_string()
}
const WD_LONG: [&str; 7] = ["maandag", "dinsdag", "woensdag", "donderdag", "vrijdag", "zaterdag", "zondag"];
const WD_SHORT: [&str; 7] = ["ma", "di", "wo", "do", "vr", "za", "zo"];
const MON_LONG: [&str; 12] = ["januari", "februari", "maart", "april", "mei", "juni", "juli", "augustus", "september", "oktober", "november", "december"];
const MON_SHORT: [&str; 12] = ["jan", "feb", "mrt", "apr", "mei", "jun", "jul", "aug", "sep", "okt", "nov", "dec"];
pub fn wd_long(d: NaiveDate) -> &'static str { WD_LONG[d.weekday().num_days_from_monday() as usize] }
pub fn wd_short(d: NaiveDate) -> &'static str { WD_SHORT[d.weekday().num_days_from_monday() as usize] }
pub fn mon_long(d: NaiveDate) -> &'static str { MON_LONG[d.month0() as usize] }
pub fn mon_short(d: NaiveDate) -> &'static str { MON_SHORT[d.month0() as usize] }
/// "maandag 7 december"
pub fn fmt_day_long(iso: &str) -> String {
    parse_day(iso).map(|d| format!("{} {} {}", wd_long(d), d.day(), mon_long(d))).unwrap_or_else(|| iso.to_string())
}
/// "ma 7 dec"
pub fn fmt_day_short(iso: &str) -> String {
    parse_day(iso).map(|d| format!("{} {} {}", wd_short(d), d.day(), mon_short(d))).unwrap_or_else(|| iso.to_string())
}
/// "zondag 6 december om 08:45" (Brussel)
pub fn fmt_when(ms: i64) -> String {
    let t = bxl(ms);
    format!("{} {} {} om {:02}:{:02}", wd_long(t.date()), t.day(), mon_long(t.date()), t.hour(), t.minute())
}
/// "zo 6 dec, 08:45" (Brussel)
pub fn fmt_when_short(ms: i64) -> String {
    let t = bxl(ms);
    format!("{} {} {}, {:02}:{:02}", wd_short(t.date()), t.day(), mon_short(t.date()), t.hour(), t.minute())
}
/// "6/12/2026 08:45:00" (Brussel)
pub fn fmt_full(ms: i64) -> String {
    let t = bxl(ms);
    format!("{}/{}/{} {:02}:{:02}:{:02}", t.day(), t.month(), t.year(), t.hour(), t.minute(), t.second())
}
/// Klok van de pc, voor de Windows-taak: "2026-12-06 08:35:00".
pub fn fmt_local(ms: i64) -> String {
    Local.timestamp_millis_opt(ms).single().map(|d| d.format("%Y-%m-%d %H:%M:%S").to_string()).unwrap_or_default()
}
pub fn join_nl(a: &[String]) -> String {
    match a.len() {
        0 => String::new(),
        1 => a[0].clone(),
        n => format!("{} en {}", a[..n - 1].join(", "), a[n - 1]),
    }
}

// ───────────────────────── logboek ─────────────────────────
#[derive(Clone, Serialize)]
pub struct LogEntry {
    pub t: i64,
    pub level: &'static str,
    pub msg: String,
}
static LOG: Mutex<VecDeque<LogEntry>> = Mutex::new(VecDeque::new());
pub fn log_level(level: &'static str, msg: impl Into<String>) {
    let e = LogEntry { t: now_ms(), level, msg: msg.into() };
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(Files::log()) {
        let _ = writeln!(f, "[{}] {} {}", to_iso(e.t), level.to_uppercase(), e.msg);
    }
    if env("BLOKMAP_STDOUT").is_some() {
        println!("[{}] {}", fmt_time(e.t), e.msg);
    }
    let mut l = LOG.lock().unwrap_or_else(|p| p.into_inner());
    l.push_back(e);
    while l.len() > 400 { l.pop_front(); }
}
pub fn log(msg: impl Into<String>) { log_level("info", msg) }
pub fn warn(msg: impl Into<String>) { log_level("warn", msg) }
pub fn error(msg: impl Into<String>) { log_level("error", msg) }
pub fn log_tail(n: usize) -> Vec<LogEntry> {
    let l = LOG.lock().unwrap_or_else(|p| p.into_inner());
    l.iter().skip(l.len().saturating_sub(n)).cloned().collect()
}

/// Een Mutex die niet "vergiftigd" kan raken: een paniek in één draad mag de app niet blokkeren.
pub fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}
/// Een id uit de Blokmap-API als tekst (kan een getal of een tekst zijn).
pub fn id_str(v: &Value) -> Option<String> {
    match v {
        Value::String(s) if !s.is_empty() => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}
