//! Blokmap Reserveren — desktop-app (Rust, eigen venster).
#![windows_subsystem = "windows"]

mod api;
mod backend;
mod checkin;
mod engine;
mod guard;
mod ipc;
mod login;
mod ui;
mod update;
mod util;
mod watch;
mod win;

use backend::{AUTO, NO_WINDOW};
use serde_json::json;
use std::sync::atomic::Ordering;
use std::time::Duration;
use util::*;

/// Toont het venster van de draaiende app (een tweede start van de exe, een automatische start die het doorgeeft,
/// een klik op het pictogram). Dat is geen klik op een melding van de Incheckwacht: het tabblad blijft.
pub fn show_window() {
    guard::clear_show_tab();
    win::show_main_window();
    ui::wake();
}
/// Een klik op een melding: zoals `show_window`, maar kwam die melding net van de Incheckwacht, dan opent
/// "Mijn reservaties".
pub fn show_from_notice() {
    win::show_main_window();
    ui::wake();
}
fn remove_instance_file() {
    if let Some(i) = read_json(&Files::instance()) {
        if i.get("pid").and_then(|p| p.as_u64()) == Some(std::process::id() as u64) { let _ = std::fs::remove_file(Files::instance()); }
    }
}
pub fn quit() -> ! {
    backend::QUITTING.store(true, Ordering::SeqCst);
    // Nooit midden in een beurt van de Incheckwacht (bv. een vrijgave) stoppen.
    guard::hold_still(15_000);
    // Uitgezet en meteen gesloten, of gesloten vlak voor een moment: de Windows-taak in orde brengen.
    guard::leave_task();
    exit_now();
}
/// Herstart na een update: de nieuwe versie start al en neemt de Incheckwacht over (geen PowerShell meer, zodat
/// deze app snel loslaat).
pub fn quit_for_update() -> ! {
    backend::QUITTING.store(true, Ordering::SeqCst);
    guard::hold_still(15_000);
    exit_now();
}
fn exit_now() -> ! {
    win::notify_shutdown();
    remove_instance_file();
    std::process::exit(0);
}
/// Na een getoonde melding zo lang niet vanzelf stoppen: met het pictogram in het systeemvak verdwijnt ook de
/// melding (en haar plaats in het meldingencentrum).
const NOTICE_KEEP_MS: i64 = 10 * 60_000;
/// De gebruiker sluit de app zelf: kijken naar vrije plaatsen stopt mee, zodat het bij een volgende start niet
/// ongevraagd verder gaat. Een geplande latere start (Windows-taak) blijft staan. Een herstart na een update
/// gebruikt `quit()`: dan gaat het kijken gewoon verder.
pub fn quit_by_user() -> ! {
    if watch::needs_window() { watch::stop(); }
    quit();
}
/// De motor is gestopt: een melding met de uitslag, de Incheckwacht kijkt opnieuw, en is er geen venster (meer)
/// te zien, dan stopt de app.
fn on_engine_done() {
    done_notice();
    guard::poke();
    std::thread::spawn(|| {
        sleep_ms(1500);
        // Eerst de melding laten staan (zie NOTICE_KEEP_MS); intussen kan iemand de app weer gebruiken.
        loop {
            if NO_WINDOW.load(Ordering::SeqCst) || engine::running() || login::active() || ui::visible() { return; }
            if !win::shown_within(NOTICE_KEEP_MS) { break; }
            sleep_ms(5000);
        }
        log("venster gesloten — app stopt");
        quit();
    });
}
/// Melding als een reservatie van de motor klaar is (of mislukt). Zelf geannuleerd: geen melding.
fn done_notice() {
    let e = engine::snapshot();
    let place = e.cfg.as_ref().map(|c| format!("{} · {}", c.loc_name, c.day_list().iter().map(|d| fmt_day_short(d)).collect::<Vec<_>>().join(", "))).unwrap_or_default();
    match e.phase {
        "done" => {
            let n = e.results.len();
            let st = |r: &engine::SlotResult| r.state.clone().unwrap_or_default();
            let wait = e.results.iter().filter(|r| api::is_waiting(&st(r))).count();
            let ok = e.results.iter().filter(|r| api::is_active(&st(r)) && !api::is_waiting(&st(r))).count();
            let bad = n - ok - wait;
            let blokken = |k: usize| format!("{k} blok{}", if k == 1 { "" } else { "ken" });
            if ok == 0 && wait == 0 {
                win::notify("Reservatie mislukt", &format!("{place}: geen enkel blok gelukt."));
            } else if ok == 0 {
                // Nog niets bevestigd: niet "klaar", en (nog) niet inchecken.
                let bad = if bad > 0 { format!(", {} niet gelukt", blokken(bad)) } else { String::new() };
                win::notify("Reservatie in behandeling", &format!("{place} — {} nog in behandeling{bad}. Kijk later in Mijn reservaties.", blokken(wait)));
            } else {
                let mut body = place;
                if bad > 0 { body += &format!(" — {} niet gelukt", blokken(bad)); }
                if wait > 0 { body += &format!(" — {wait} nog in behandeling"); }
                win::notify(&format!("Reservatie klaar: {ok}/{n} blokken"), &format!("{body}. Vergeet niet in te checken."));
            }
        }
        "error" => {
            let why = e.error.clone().filter(|x| !x.is_empty()).unwrap_or_else(|| e.message.clone());
            win::notify("Reservatie mislukt", &if place.is_empty() { why } else { format!("{place}: {why}") });
        }
        _ => {}
    }
}
/// Gestart door de taak van de Incheckwacht: stopt vanzelf zodra er binnen 30 min niets te doen is. Nooit als
/// iemand de app gebruikt (venster al eens open, reservatie, vrije plaatsen die het venster nodig hebben, login
/// bezig), en niet in de 10 min na een getoonde melding.
fn guard_self_quit() {
    std::thread::spawn(|| loop {
        sleep_ms(3000);
        if ui::restored() { return; }
        // Een kijkvenster dat op zijn eigen geplande start wacht, heeft deze app niet nodig: die taak start ze zelf.
        if engine::running() || watch::needs_window() || login::active() { continue; }
        if win::shown_within(NOTICE_KEEP_MS) { continue; }
        if guard::quiet_for(30 * 60_000) {
            log("incheckwacht: niets te doen binnen 30 min — app stopt");
            quit();
        }
    });
}
/// Zelftest: bewijst dat de Windows-taak de exe echt start. Werkt alleen met een vers aanvraagbestand
/// (hooguit 5 minuten geldig), dus een vergeten bestand kan een echte start nooit tegenhouden.
fn self_test(args: &[String], auto: bool) {
    let req = data_dir().join("zelftest.json");
    let Some(until) = read_json(&req).and_then(|v| v.get("until").and_then(|u| u.as_f64())) else { return };
    let now = now_ms() as f64;
    if !(until > now && until < now + 5.0 * 60_000.0) { return; }
    let _ = std::fs::remove_file(&req);
    let out = json!({ "at": now_ms(), "version": VERSION, "argv": &args[1..], "execPath": win::self_exe().to_string_lossy(), "sea": true, "auto": auto, "data": data_dir().to_string_lossy(), "session": env("SESSIONNAME") });
    let _ = std::fs::write(data_dir().join("zelftest-uitslag.json"), out.to_string());
    std::process::exit(0);
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let has = |f: &str| args.iter().any(|a| a == f);
    let auto = has("--auto");
    // Gestart door de Windows-taak van "Vrije plaatsen": het kijkvenster begint.
    let watch_start = has("--watch");
    // Gestart door de Windows-taak van de Incheckwacht: kijken, doen wat nodig is, en weer stoppen.
    let guard_start = has("--guard");
    AUTO.store(auto, Ordering::SeqCst);
    backend::WATCH_START.store(watch_start, Ordering::SeqCst);
    backend::GUARD_START.store(guard_start, Ordering::SeqCst);
    NO_WINDOW.store(has("--no-window") || env("BLOKMAP_NO_WINDOW").is_some(), Ordering::SeqCst);
    self_test(&args, auto);

    if let Some(i) = args.iter().position(|a| a == "--keep-awake") {
        let until = args.get(i + 1).and_then(|s| s.parse::<i64>().ok()).unwrap_or_else(|| now_ms() + 3_600_000);
        win::run_awake_helper(until);
    }

    let mut acquired = ipc::acquire();
    if acquired.is_none() && has("--after-update") {
        // De oude versie sluit nog af: even wachten tot ze het slot loslaat (ze wacht zelf hoogstens 15 s op een
        // beurt van de Incheckwacht, zie `quit_for_update`).
        for _ in 0..100 {
            sleep_ms(250);
            acquired = ipc::acquire();
            if acquired.is_some() { break; }
        }
    }
    // De open app stopt net (venster al weg, de Incheckwacht werkt nog af of brengt haar taak in orde): niets
    // doorgeven aan een app die verdwijnt, maar wachten tot ze loslaat en zelf starten.
    if acquired.is_none() && ipc::call("GET", "/api/ping", Duration::from_millis(2500)).is_some_and(|(_, r)| r.get("quitting").and_then(|q| q.as_bool()) == Some(true)) {
        for _ in 0..200 {
            sleep_ms(250);
            acquired = ipc::acquire();
            if acquired.is_some() { break; }
        }
    }
    let Some(server) = acquired else {
        // Er draait al een app: geef de opdracht door (geduldig, ze kan even bezig zijn) en stop zelf.
        let mut alive = false;
        for _ in 0..15 {
            if ipc::call("GET", "/api/ping", Duration::from_millis(2500)).is_some() { alive = true; break; }
            sleep_ms(1000);
        }
        if alive {
            if auto {
                match ipc::call("POST", "/api/auto", Duration::from_secs(30)) {
                    Some((_, r)) => log(format!("automatische start doorgegeven aan de open app{}", if r.get("started").and_then(|s| s.as_bool()) == Some(true) { "" } else { " (die was al bezig of klaar)" })),
                    None => error("automatische start doorgeven aan de open app is mislukt"),
                }
            }
            if watch_start {
                // De open app neemt het over; haar venster hoeft daarvoor niet naar voren te komen.
                if ipc::call("POST", "/api/watch/resume", Duration::from_secs(30)).is_none() { error("start van het kijkvenster doorgeven aan de open app is mislukt"); }
            }
            if guard_start {
                // Idem: de open app kijkt meteen opnieuw, zonder haar venster naar voren te halen.
                if ipc::call("POST", "/api/guard/wake", Duration::from_secs(30)).is_none() { error("start van de Incheckwacht doorgeven aan de open app is mislukt"); }
            }
            if (watch_start || guard_start) && !auto { return; }
            ipc::call("POST", "/api/show", Duration::from_secs(30));
        } else {
            error("er draait al een Blokmap Reserveren die niet antwoordt — deze start doet niets");
            if !auto && !watch_start && !guard_start && !NO_WINDOW.load(Ordering::SeqCst) {
                win::message_box("Er draait al een (oudere) Blokmap Reserveren op deze pc.\n\nSluit dat venster eerst en open de app dan opnieuw.", true);
            }
        }
        return;
    };
    server.serve(backend::dispatch);
    // De vorige exe na een update opruimen (de oude app is net gestopt; Windows laat het bestand soms pas even later los).
    std::thread::spawn(|| for _ in 0..20 { if update::cleanup() { break; } sleep_ms(500); });
    let _ = write_atomic(&Files::instance(), &json!({ "pipe": ipc::pipe_name(), "pid": std::process::id() }).to_string());
    log(format!("app gestart{} — v{VERSION}", if auto { " (automatisch)" } else if watch_start { " (kijkvenster vrije plaatsen)" } else if guard_start { " (Incheckwacht)" } else if has("--after-update") { " (na update)" } else { "" }));
    if has("--after-update") { update::JUST_UPDATED.store(true, Ordering::SeqCst); }
    engine::set_on_done(on_engine_done);
    // De Incheckwacht: staat ze uit, dan doet ze niets (geen oproepen, geen taak).
    guard::start();
    if guard_start && !watch_start && !auto { guard_self_quit(); }

    // Vrije plaatsen: een kijkvenster dat nog loopt (of nu begint) gaat verder, in de achtergrond.
    let watching = std::thread::spawn(watch::resume);
    if auto {
        // eerst de motor, het venster is bijzaak
        if !backend::auto_start() && !watch::running() && !watching.join().unwrap_or(false) {
            sleep_ms(2000);
            quit();
        }
    } else if watch_start && !watching.join().unwrap_or(false) {
        // De taak startte de app, maar er valt niets (meer) te volgen.
        log("kijkvenster vrije plaatsen: niets te volgen — app stopt");
        sleep_ms(1000);
        quit();
    }
    if NO_WINDOW.load(Ordering::SeqCst) {
        loop { std::thread::park(); }
    }
    if !auto {
        std::thread::spawn(|| { sleep_ms(1500); backend::ensure_awake_helper(); });
    }
    ui::run();
    // Venster weg (gesloten of niet kunnen openen): een lopende reservatie werkt eerst af.
    while engine::running() || login::active() { sleep_ms(500); }
    quit_by_user();
}
