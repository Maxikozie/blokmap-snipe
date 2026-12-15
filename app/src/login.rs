//! Inloggen: cookies overnemen (uit het ingebouwde venster of geplakt) en de reserve-manier via een los Edge-venster.
use crate::api::{self, Me};
use crate::util::*;
use crate::win::{self, ps, ps_quote, CREATE_NO_WINDOW};
use serde::Serialize;
use serde_json::{json, Value};
use std::net::TcpStream;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::Duration;
use tungstenite::stream::MaybeTlsStream;
use tungstenite::{Message, WebSocket};

/// Neemt een inlogbewijs over: controleren (en zo nodig verversen), bewaren en het profiel ophalen.
/// `Ok(None)` = er zat geen geldige Blokmap-login in.
pub fn adopt_cookies(jar: &[(String, String)], how: &str) -> Res<Option<Me>> {
    if api::jar_get(jar, "blokmap_refresh_token").is_none() { return Ok(None); }
    let Some(cookie) = api::validate_cookie(&api::keep_session_cookies(jar))? else { return Ok(None) };
    api::save_cookie(&cookie);
    let me = api::get_me()?;
    log(format!("ingelogd als {} ({how})", me.username));
    crate::guard::poke(); // de Incheckwacht kan weer werken
    Ok(Some(me))
}
/// Handmatig geplakte cookies. Bij een fout blijft de vorige login staan.
pub fn manual_login(text: &str) -> Result<Me, String> {
    let jar = api::cookie_jar(&api::parse_cookie_input(text));
    if api::jar_get(&jar, "blokmap_refresh_token").is_none() {
        return Err("Ik vind geen \"blokmap_refresh_token\" in wat je plakte. Kopieer je de cookies van blokmap.com?".into());
    }
    let prev = api::load_cookie();
    api::save_cookie(&api::keep_session_cookies(&jar));
    match api::get_me() {
        Ok(me) => { log(format!("ingelogd als {} (handmatig)", me.username)); crate::guard::poke(); Ok(me) }
        Err(e) => {
            if prev.is_empty() { api::delete_cookie(); } else { api::save_cookie(&prev); }
            Err(if e.is_expired() { "Deze cookies zijn verlopen of ongeldig. Log opnieuw in op blokmap.com en exporteer opnieuw.".into() } else { format!("Geen verbinding met Blokmap ({})", e.msg()) })
        }
    }
}

// ───────────────────────── reserve: los Edge-venster ─────────────────────────
// Een gewoon Edge-venster (eigen profiel, zonder remote debugging). Pas als dat venster dicht is, start de app
// hetzelfde profiel onzichtbaar (headless) om de cookies over te nemen.
#[derive(Clone, Serialize, Debug)]
pub struct LoginState { pub active: bool, pub status: &'static str, pub error: Option<String>, pub finish: bool }
static LOGIN: Mutex<LoginState> = Mutex::new(LoginState { active: false, status: "idle", error: None, finish: false });
pub fn state() -> LoginState { lock(&LOGIN).clone() }
pub fn active() -> bool { lock(&LOGIN).active }
pub fn done() { lock(&LOGIN).finish = true; }
pub fn cancel() { lock(&LOGIN).active = false; }
fn set_status(s: &'static str) { lock(&LOGIN).status = s; }

fn lockfile() -> std::path::PathBuf { Files::login_browser().join("lockfile") } // Chromium wist dit bestand bij afsluiten
fn browser_running() -> bool { lockfile().exists() }
const LOGIN_FLAGS: [&str; 7] = ["--no-first-run", "--no-default-browser-check", "--disable-sync", "--disable-background-mode", "--hide-crash-restore-bubble", "--lang=nl",
    "--disable-features=msEdgeSidebarV2,msHubApps,msImplicitSignin,msEdgeOnRampFRE,msEdgeShopping,EdgeCollections,msUndersideButton"];
fn user_data_arg() -> String { format!("--user-data-dir={}", Files::login_browser().display()) }
fn open_browser(exe: &Path) {
    let _ = Command::new(exe).arg(user_data_arg()).arg("--window-size=1000,860").args(LOGIN_FLAGS).arg("--new-window").arg(login_url())
        .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
}
fn browser_pids() -> Vec<u32> {
    let like = ps_quote(&format!("*{}*", Files::login_browser().display()));
    let out = ps(&format!("Get-CimInstance Win32_Process -Filter \"name='msedge.exe' or name='chrome.exe'\" | Where-Object {{ $_.CommandLine -like {like} -and $_.CommandLine -notlike '*--type=*' }} | ForEach-Object {{ $_.ProcessId }}"), Duration::from_secs(20));
    out.split_whitespace().filter_map(|s| s.parse().ok()).collect()
}
fn taskkill(args: &[&str]) {
    let _ = Command::new("taskkill.exe").args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).creation_flags(CREATE_NO_WINDOW).status();
}
fn close_browser() {
    if !browser_running() { return; }
    let pids = browser_pids();
    for pid in &pids { taskkill(&["/PID", &pid.to_string()]); } // netjes sluiten (cookies worden weggeschreven)
    for _ in 0..48 { if !browser_running() { break; } sleep_ms(250); }
    if browser_running() {
        warn("loginvenster sloot niet netjes, wordt geforceerd");
        for pid in &pids { taskkill(&["/F", "/T", "/PID", &pid.to_string()]); }
        for _ in 0..40 { if !browser_running() { break; } sleep_ms(250); }
    }
    sleep_ms(1200); // laat ook de hulpprocessen (netwerk/cookies) afsluiten
}

struct Cdp { ws: WebSocket<MaybeTlsStream<TcpStream>>, n: u64 }
impl Cdp {
    fn connect(url: &str) -> Option<Cdp> {
        let (ws, _) = tungstenite::connect(url).ok()?;
        if let MaybeTlsStream::Plain(s) = ws.get_ref() { let _ = s.set_read_timeout(Some(Duration::from_secs(15))); }
        Some(Cdp { ws, n: 0 })
    }
    fn send(&mut self, method: &str, params: Value) -> Res<Value> {
        self.n += 1;
        let id = self.n;
        self.ws.send(Message::text(json!({ "id": id, "method": method, "params": params }).to_string())).map_err(|e| Fail::Other(format!("CDP: {e}")))?;
        loop {
            let m = self.ws.read().map_err(|e| Fail::Other(format!("CDP: {e}")))?;
            let Message::Text(t) = m else { continue };
            let Ok(v) = serde_json::from_str::<Value>(t.as_str()) else { continue };
            if v.get("id").and_then(|x| x.as_u64()) != Some(id) { continue; }
            if let Some(e) = v.get("error") { return other(e.get("message").and_then(|m| m.as_str()).unwrap_or("CDP-fout").to_string()); }
            return Ok(v.get("result").cloned().unwrap_or(Value::Null));
        }
    }
}
pub fn in_domain(domain: &str) -> bool {
    let dom = cookie_domain();
    let d = domain.trim_start_matches('.');
    d == dom || d.ends_with(&format!(".{dom}"))
}
fn blokmap_cookies(cdp: &mut Cdp) -> Res<Vec<Value>> {
    let r = cdp.send("Storage.getCookies", json!({}))?;
    Ok(r.get("cookies").and_then(|c| c.as_array()).map(|a| a.iter().filter(|c| in_domain(c.get("domain").and_then(|d| d.as_str()).unwrap_or(""))).cloned().collect()).unwrap_or_default())
}
struct Harvest { me: Option<Me>, found: usize }
/// Leest de Blokmap-cookies uit het loginprofiel (browser moet dicht zijn) en wist ze daar meteen.
fn harvest(exe: &Path) -> Res<Harvest> {
    let port_file = Files::login_browser().join("DevToolsActivePort");
    let _ = std::fs::remove_file(&port_file);
    let mut child = Command::new(exe).arg("--headless").arg(user_data_arg()).arg("--remote-debugging-port=0").arg("--disable-gpu").args(LOGIN_FLAGS).arg("about:blank")
        .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).creation_flags(CREATE_NO_WINDOW).spawn()
        .map_err(|e| Fail::Other(format!("Edge starten mislukt ({e})")))?;
    let mut cdp: Option<Cdp> = None;
    for _ in 0..100 {
        sleep_ms(150);
        if let Ok(s) = std::fs::read_to_string(&port_file) {
            let mut l = s.lines();
            if let (Some(port), Some(path)) = (l.next(), l.next()) {
                cdp = Cdp::connect(&format!("ws://127.0.0.1:{}{}", port.trim(), path.trim()));
                if cdp.is_some() { break; }
            }
        }
    }
    let res = (|| -> Res<Harvest> {
        let Some(c) = cdp.as_mut() else { return other("Kon je login niet overnemen uit het Edge-venster. Probeer opnieuw of gebruik \"Handmatig inloggen\"."); };
        let bc = blokmap_cookies(c)?;
        let jar: Vec<(String, String)> = bc.iter().filter_map(|x| Some((x.get("name")?.as_str()?.to_string(), x.get("value")?.as_str()?.to_string()))).collect();
        let me = adopt_cookies(&jar, "via Edge-venster")?;
        // die browser mag deze sessie nooit meer gebruiken (refresh-token is eenmalig)
        if !bc.is_empty() {
            let wipe: Vec<Value> = bc.iter().map(|x| json!({ "name": x["name"], "value": "", "domain": x["domain"], "path": x["path"], "secure": x["secure"], "httpOnly": x["httpOnly"], "expires": 1 })).collect();
            let _ = c.send("Storage.setCookies", json!({ "cookies": wipe }));
        }
        Ok(Harvest { me, found: bc.len() })
    })();
    if let Some(c) = cdp.as_mut() { let _ = c.send("Browser.close", json!({})); }
    for _ in 0..20 { if matches!(child.try_wait(), Ok(Some(_))) { break; } sleep_ms(150); }
    if !matches!(child.try_wait(), Ok(Some(_))) { let _ = child.kill(); let _ = child.wait(); }
    res
}
/// Start (of toont opnieuw) het losse Edge-venster om in te loggen.
pub fn start_window_login() -> Res<()> {
    let Some(exe) = win::find_browser() else { return other("Geen Edge of Chrome gevonden op deze pc. Gebruik \"Handmatig inloggen\"."); };
    {
        let mut l = lock(&LOGIN);
        if l.active {
            if l.status == "waiting" { open_browser(&exe); } // knop nog eens: venster opnieuw tonen
            return Ok(());
        }
        *l = LoginState { active: true, status: "starting", error: None, finish: false };
    }
    std::thread::spawn(move || {
        let res = (|| -> Res<()> {
            if browser_running() { close_browser(); } // oud loginvenster van een vorige poging
            open_browser(&exe);
            for _ in 0..60 { if browser_running() { break; } sleep_ms(250); }
            if !browser_running() { return other("Het Edge-venster om in te loggen ging niet open. Probeer opnieuw of gebruik \"Handmatig inloggen\"."); }
            set_status("waiting");
            let until = now_ms() + 30 * 60_000;
            loop {
                let l = state();
                if !l.active || l.finish || !browser_running() || now_ms() >= until { break; }
                sleep_ms(500);
            }
            if !active() { close_browser(); set_status("cancelled"); return Ok(()); }
            set_status("reading");
            close_browser();
            let mut r = harvest(&exe)?;
            if r.me.is_none() && r.found == 0 { sleep_ms(2500); r = harvest(&exe)?; } // cookies-bestand kan een tel nog vastzitten
            if r.me.is_none() { set_status("nocookies"); warn("inloggen: geen geldige Blokmap-login gevonden in het venster"); return Ok(()); }
            set_status("ok");
            Ok(())
        })();
        let mut l = lock(&LOGIN);
        if let Err(e) = res { l.status = "error"; l.error = Some(e.msg()); drop(l); error(format!("inloggen mislukt: {}", e.msg())); lock(&LOGIN).active = false; return; }
        l.active = false;
    });
    Ok(())
}
