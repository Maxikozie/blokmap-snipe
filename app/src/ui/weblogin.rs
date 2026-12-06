//! Inloggen in de app zelf: de echte Blokmap-site in een ingebouwd venster (WebView2, zit standaard in Windows).
//! Zodra je daar ingelogd bent, neemt de app het inlogbewijs over en verdwijnt het uit dat venster.
//! Het refresh-token is maar één keer bruikbaar, dus de pagina moet eerst weg voor de app de cookies leest.
use super::Job;
use crate::api::Me;
use crate::login;
use crate::util::*;
use egui::{Context, Rect};
use raw_window_handle::HasWindowHandle;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use webview2_com::Microsoft::Web::WebView2::Win32::{ICoreWebView2Cookie, ICoreWebView2CookieManager, ICoreWebView2_2};
use webview2_com::{take_pwstr, GetCookiesCompletedHandler};
use windows::core::{Interface, HSTRING, PCWSTR, PWSTR};
use wry::dpi::{PhysicalPosition, PhysicalSize};
use wry::{PageLoadEvent, WebContext, WebView, WebViewBuilder, WebViewExtWindows};

/// Staat het ingebouwde inlogvenster open? (Dan mag zijn map niet gewist worden.)
static OPEN: AtomicBool = AtomicBool::new(false);

#[derive(Clone)]
struct Ck { name: String, value: String, domain: String, path: String }
#[derive(Default)]
struct Shared { cookies: Option<Vec<Ck>>, pending: bool, loading: bool }

enum Stage {
    /// De gebruiker is aan het inloggen; de app kijkt af en toe of er al een login is.
    Watching,
    /// Login gezien: heel even wachten tot de site klaar is met haar cookies.
    Settling(Instant),
    /// De pagina is weggestuurd, zodat ze de sessie niet meer gebruikt.
    Leaving(Instant),
    Reading(Instant),
    Adopting(Job<Res<Option<Me>>>),
}
pub enum Outcome { Pending, Done(Me), Failed(String) }

pub struct WebLogin {
    view: WebView,
    _context: WebContext,
    mgr: ICoreWebView2CookieManager,
    shared: Arc<Mutex<Shared>>,
    stage: Stage,
    last_poll: Instant,
    shown: Option<[i32; 4]>,
}

fn px(ctx: &Context, r: Rect) -> [i32; 4] {
    let s = ctx.pixels_per_point();
    [(r.left() * s).round() as i32, (r.top() * s).round() as i32, (r.width() * s).round().max(1.0) as i32, (r.height() * s).round().max(1.0) as i32]
}
fn bounds(b: [i32; 4]) -> wry::Rect {
    wry::Rect { position: PhysicalPosition::new(b[0], b[1]).into(), size: PhysicalSize::new(b[2] as u32, b[3] as u32).into() }
}
unsafe fn read_cookie(c: &ICoreWebView2Cookie) -> Option<Ck> {
    let get = |f: &dyn Fn(&mut PWSTR) -> windows::core::Result<()>| -> Option<String> {
        let mut p = PWSTR::null();
        f(&mut p).ok()?;
        Some(take_pwstr(p))
    };
    Some(Ck {
        name: get(&|p| unsafe { c.Name(p) })?,
        value: get(&|p| unsafe { c.Value(p) })?,
        domain: get(&|p| unsafe { c.Domain(p) })?,
        path: get(&|p| unsafe { c.Path(p) })?,
    })
}

impl WebLogin {
    /// Opent het ingebouwde inlogvenster binnen het hoofdvenster, op de plaats `rect`.
    pub fn open(window: &impl HasWindowHandle, ctx: &Context, rect: Rect) -> Result<WebLogin, String> {
        let dir = Files::webview();
        let _ = std::fs::create_dir_all(&dir);
        let mut context = WebContext::new(Some(dir));
        let shared = Arc::new(Mutex::new(Shared::default()));
        let (sh, rc) = (shared.clone(), ctx.clone());
        let b = px(ctx, rect);
        let mut builder = WebViewBuilder::new_with_web_context(&mut context)
            .with_url(login_url())
            .with_bounds(bounds(b))
            .with_devtools(false)
            .with_on_page_load_handler(move |ev, _url| {
                lock(&sh).loading = matches!(ev, PageLoadEvent::Started);
                rc.request_repaint();
            });
        // Standaard meldt het venster zich als een gewone Edge. Voor noodgevallen kan dat overschreven worden.
        if let Some(ua) = env("BLOKMAP_LOGIN_UA") { builder = builder.with_user_agent(ua); }
        let view = builder.build_as_child(window).map_err(|e| format!("Het inlogvenster kon niet openen ({e})."))?;
        let mgr = unsafe { view.webview().cast::<ICoreWebView2_2>().and_then(|w| w.CookieManager()) }.map_err(|e| format!("Het inlogvenster kon niet openen ({e})."))?;
        OPEN.store(true, Ordering::SeqCst);
        log("inlogvenster geopend (in de app)");
        Ok(WebLogin { view, _context: context, mgr, shared, stage: Stage::Watching, last_poll: Instant::now(), shown: Some(b) })
    }
    /// Zet het inlogvenster op zijn plaats; `None` verbergt het (bv. als er een venstertje boven ligt).
    pub fn place(&mut self, ctx: &Context, rect: Option<Rect>) {
        let want = rect.filter(|_| matches!(self.stage, Stage::Watching | Stage::Settling(_))).map(|r| px(ctx, r));
        if want == self.shown { return; }
        match want {
            Some(b) => {
                let _ = self.view.set_bounds(bounds(b));
                if self.shown.is_none() { let _ = self.view.set_visible(true); }
            }
            None => { let _ = self.view.set_visible(false); }
        }
        self.shown = want;
    }
    /// Het adres dat nu getoond wordt (zo zie je dat je echt op Blokmap of bij Google/Microsoft zit).
    pub fn url(&self) -> String { self.view.url().unwrap_or_default() }
    pub fn loading(&self) -> bool { lock(&self.shared).loading }
    /// De login wordt overgenomen (het venster zelf is dan al weg).
    pub fn busy(&self) -> bool { !matches!(self.stage, Stage::Watching | Stage::Settling(_)) }
    pub fn restart(&self) { let _ = self.view.load_url(login_url()); }
    pub fn focus(&self) { let _ = self.view.focus(); }

    fn request(&self) {
        {
            let mut s = lock(&self.shared);
            if s.pending { return; }
            s.pending = true;
        }
        let sh = self.shared.clone();
        let handler = GetCookiesCompletedHandler::create(Box::new(move |err, list| {
            let mut out = Vec::new();
            if err.is_ok() {
                if let Some(list) = list {
                    unsafe {
                        let mut n = 0u32;
                        let _ = list.Count(&mut n);
                        for i in 0..n {
                            if let Some(c) = list.GetValueAtIndex(i).ok().and_then(|c| read_cookie(&c)) {
                                if login::in_domain(&c.domain) { out.push(c); }
                            }
                        }
                    }
                }
            }
            let mut s = lock(&sh);
            s.pending = false;
            s.cookies = Some(out);
            Ok(())
        }));
        if unsafe { self.mgr.GetCookies(PCWSTR::null(), &handler) }.is_err() { lock(&self.shared).pending = false; }
    }
    fn has_login(c: &[Ck]) -> bool { c.iter().any(|x| x.name == "blokmap_refresh_token" && !x.value.is_empty()) }

    pub fn poll(&mut self, ctx: &Context) -> Outcome {
        ctx.request_repaint_after(Duration::from_millis(200));
        match &self.stage {
            Stage::Watching => {
                let got = lock(&self.shared).cookies.take();
                if got.map(|c| Self::has_login(&c)).unwrap_or(false) {
                    self.stage = Stage::Settling(Instant::now());
                } else if self.last_poll.elapsed() > Duration::from_millis(700) {
                    self.last_poll = Instant::now();
                    self.request();
                }
            }
            Stage::Settling(t) => {
                if t.elapsed() > Duration::from_millis(1200) {
                    let _ = self.view.load_url("about:blank");
                    let _ = self.view.set_visible(false);
                    self.shown = None;
                    self.stage = Stage::Leaving(Instant::now());
                }
            }
            Stage::Leaving(t) => {
                if t.elapsed() > Duration::from_millis(450) && !lock(&self.shared).pending {
                    lock(&self.shared).cookies = None;
                    self.request();
                    self.stage = Stage::Reading(Instant::now());
                }
            }
            Stage::Reading(t) => {
                let got = lock(&self.shared).cookies.take();
                if let Some(cookies) = got {
                    // dit venster mag de sessie nooit meer gebruiken
                    for c in &cookies {
                        unsafe { let _ = self.mgr.DeleteCookiesWithDomainAndPath(&HSTRING::from(c.name.as_str()), &HSTRING::from(c.domain.as_str()), &HSTRING::from(c.path.as_str())); }
                    }
                    if !Self::has_login(&cookies) { return Outcome::Failed("Je login was alweer weg toen de app ze wou overnemen. Probeer opnieuw.".into()); }
                    let jar: Vec<(String, String)> = cookies.into_iter().map(|c| (c.name, c.value)).collect();
                    self.stage = Stage::Adopting(Job::spawn(ctx, move || login::adopt_cookies(&jar, "in de app")));
                } else if t.elapsed() > Duration::from_secs(10) {
                    return Outcome::Failed("De app kon je login niet overnemen uit het inlogvenster. Probeer opnieuw.".into());
                }
            }
            Stage::Adopting(job) => match job.poll() {
                Some(Ok(Some(me))) => return Outcome::Done(me),
                Some(Ok(None)) => return Outcome::Failed("Blokmap aanvaardde deze login niet. Probeer opnieuw.".into()),
                Some(Err(e)) => return Outcome::Failed(if e.is_expired() { "Blokmap aanvaardde deze login niet. Probeer opnieuw.".into() } else { format!("Geen verbinding met Blokmap ({})", e.msg()) }),
                None => {}
            },
        }
        Outcome::Pending
    }
}

impl Drop for WebLogin {
    fn drop(&mut self) {
        let _ = self.view.focus_parent();
        OPEN.store(false, Ordering::SeqCst);
    }
}

/// Wist alles wat het inlogvenster bewaarde (bij uitloggen), ook je login bij Google of Microsoft.
/// De map wordt eerst opzijgezet en dan pas gewist, zodat een nieuw inlogvenster er nooit last van heeft.
pub fn forget_profile() {
    std::thread::spawn(|| {
        let dir = Files::webview();
        let old = dir.with_extension(format!("weg-{}", now_ms()));
        for _ in 0..30 {
            if !dir.exists() { return; }
            if OPEN.load(Ordering::SeqCst) { return; } // er wordt alweer ingelogd: volgende keer
            if std::fs::rename(&dir, &old).is_ok() { break; }
            sleep_ms(500); // het venster sluit nog af
        }
        for _ in 0..20 {
            if !old.exists() || std::fs::remove_dir_all(&old).is_ok() { break; }
            sleep_ms(500);
        }
    });
}
/// Ruimt op wat een vorige keer bleef liggen: half gewiste inlogmappen en de vensterdata van versie 1.x.
pub fn cleanup_leftovers() {
    std::thread::spawn(|| {
        let Ok(rd) = std::fs::read_dir(data_dir()) else { return };
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if name.starts_with("login-webview.weg-") || name == "browser" { let _ = std::fs::remove_dir_all(e.path()); }
        }
    });
}
