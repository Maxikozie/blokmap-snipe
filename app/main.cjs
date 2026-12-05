/* Blokmap Reserveren — desktop-app (Node SEA + Edge-appvenster). */
'use strict';
const fs = require('node:fs');
const path = require('node:path');
const http = require('node:http');
const crypto = require('node:crypto');
const { spawn, spawnSync } = require('node:child_process');

// ───────────────────────── basis ─────────────────────────
let sea = null;
try { sea = require('node:sea'); if (!sea.isSea()) sea = null; } catch { sea = null; }
const IS_SEA = !!sea;
const AUTO = process.argv.includes('--auto');
const NO_WINDOW = process.argv.includes('--no-window') || !!process.env.BLOKMAP_NO_WINDOW;
const API = process.env.BLOKMAP_API || 'https://blokmap.com/api';
const AUTH = process.env.BLOKMAP_AUTH || 'https://auth.blokmap.com/api';
const LOGIN_URL = process.env.BLOKMAP_LOGIN_URL || 'https://blokmap.com/auth/login';
const DATA = process.env.BLOKMAP_DATA || path.join(process.env.LOCALAPPDATA || path.join(require('node:os').homedir(), 'AppData', 'Local'), 'BlokmapReserveren');
const F = {
  cookies: path.join(DATA, 'cookies.txt'),
  config: path.join(DATA, 'config.json'),
  result: path.join(DATA, 'laatste-resultaat.json'),
  log: path.join(DATA, 'log.txt'),
  instance: path.join(DATA, 'instance.json'),
  awake: path.join(DATA, 'wakker.json'),
  edge: path.join(DATA, 'browser'),
  login: path.join(DATA, 'login-browser'),
};
fs.mkdirSync(DATA, { recursive: true });
const TASK = process.env.BLOKMAP_TASK || 'BlokmapReserveren';
const UA = 'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36 Edg/131.0.0.0';
const ACTIVE = new Set(['Pending', 'Queued', 'Created', 'Present']);
const WAITING = new Set(['Pending', 'Queued']);
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const fmtTime = (ms) => new Date(ms).toLocaleTimeString('nl-BE', { timeZone: 'Europe/Brussels', hour: '2-digit', minute: '2-digit', second: '2-digit' });
const todayBxl = () => new Date().toLocaleDateString('en-CA', { timeZone: 'Europe/Brussels' });
const addDays = (iso, n) => { const d = new Date(iso + 'T12:00:00Z'); d.setUTCDate(d.getUTCDate() + n); return d.toISOString().slice(0, 10); };
const readJson = (p, d = null) => { try { return JSON.parse(fs.readFileSync(p, 'utf8')); } catch { return d; } };
const writeAtomic = (p, s) => { const t = p + '.tmp'; fs.writeFileSync(t, s); fs.renameSync(t, p); };
const VERSION = '1.2';
// De test-knop stuurt alleen een proefaanvraag als de opening nog minstens zo ver weg is (3 min; korter enkel in tests).
const PROBE_MARGIN = Math.max(5000, Number(process.env.BLOKMAP_PROBE_MARGIN_MS) || 180_000);

// Zelftest: bewijst dat de Windows-taak de exe echt start. Werkt alleen met een vers aanvraagbestand
// (hooguit 5 minuten geldig), dus een vergeten bestand kan een echte start nooit tegenhouden.
{
  const req = path.join(DATA, 'zelftest.json');
  const st = readJson(req);
  if (st && Number(st.until) > Date.now() && Number(st.until) < Date.now() + 5 * 60_000) {
    try { fs.unlinkSync(req); } catch {}
    try { fs.writeFileSync(path.join(DATA, 'zelftest-uitslag.json'), JSON.stringify({ at: Date.now(), version: VERSION, argv: process.argv.slice(1), execPath: process.execPath, sea: IS_SEA, auto: AUTO, data: DATA, session: process.env.SESSIONNAME || null })); } catch {}
    process.exit(0);
  }
}

const LOG = [];
function log(msg, level = 'info') {
  const e = { t: Date.now(), level, msg };
  LOG.push(e); if (LOG.length > 400) LOG.shift();
  try { fs.appendFileSync(F.log, `[${new Date(e.t).toISOString()}] ${level.toUpperCase()} ${msg}\n`); } catch {}
  if (!IS_SEA) console.log(`[${fmtTime(e.t)}] ${msg}`);
}
process.on('uncaughtException', (e) => log(`onverwachte fout: ${e.stack || e.message}`, 'error'));
process.on('unhandledRejection', (e) => log(`onverwachte fout: ${e?.stack || e}`, 'error'));

class Cancelled extends Error { constructor() { super('geannuleerd'); } }
class SessionExpired extends Error { constructor(m = 'Je sessie is verlopen. Log opnieuw in.') { super(m); } }
class Stop extends Error {} // bewust stoppen: opnieuw proberen heeft geen zin

// ───────────────────────── sessie & API ─────────────────────────
const loadCookie = () => { try { return fs.readFileSync(F.cookies, 'utf8').trim(); } catch { return ''; } };
const saveCookie = (c) => writeAtomic(F.cookies, c.trim() + '\n');
function cookieJar(str) {
  const jar = {};
  for (const p of String(str).split(';')) { const i = p.indexOf('='); if (i > 0) jar[p.slice(0, i).trim()] = p.slice(i + 1).trim(); }
  return jar;
}
const jarToStr = (jar) => Object.entries(jar).map(([k, v]) => `${k}=${v}`).join('; ');
const HDR = { 'User-Agent': UA, Accept: 'application/json', 'Content-Type': 'application/json', Origin: 'https://blokmap.com', Referer: 'https://blokmap.com/' };

function mergeSetCookies(cookie, res) {
  const sc = res.headers.getSetCookie?.() ?? [];
  if (!res.ok || !sc.some((s) => s.startsWith('blokmap_access_token='))) return null;
  const jar = cookieJar(cookie);
  for (const s of sc) { const f = s.split(';')[0]; const i = f.indexOf('='); if (i > 0) jar[f.slice(0, i).trim()] = f.slice(i + 1); }
  return jarToStr(jar);
}
// Controleert cookies die (nog) niet opgeslagen zijn; ververst ze als het toegangsbewijs al verlopen is.
async function validateCookie(cookie) {
  const meOk = async (c) => (await fetch(API + '/auth/me', { headers: { ...HDR, Cookie: c }, signal: AbortSignal.timeout(10000) })).status === 200;
  if (cookieJar(cookie).blokmap_access_token && await meOk(cookie)) return cookie;
  const res = await fetch(AUTH + '/token/refresh', { method: 'POST', redirect: 'manual', headers: { ...HDR, Cookie: cookie }, signal: AbortSignal.timeout(15000) });
  const merged = mergeSetCookies(cookie, res);
  return merged && await meOk(merged) ? merged : null;
}

// Vervaltijd (ms) uit een Blokmap-token (JWT); null als het niet te lezen is.
const jwtExp = (t) => { try { const e = JSON.parse(Buffer.from(String(t).split('.')[1], 'base64url').toString()).exp; return Number.isFinite(e) ? e * 1000 : null; } catch { return null; } };
const tokenExp = (name) => jwtExp(cookieJar(loadCookie())[name] || '');

let refreshing = null; // single-flight: de refresh-token is eenmalig bruikbaar
function refreshSession() {
  if (refreshing) return refreshing;
  refreshing = (async () => {
    const cookie = loadCookie();
    if (!cookieJar(cookie).blokmap_refresh_token) throw new SessionExpired('Je bent niet ingelogd.');
    // Ruime wachttijd: afbreken terwijl Blokmap het token al omwisselde, zou de login kosten.
    const res = await fetch(AUTH + '/token/refresh', { method: 'POST', redirect: 'manual', headers: { ...HDR, Cookie: cookie }, signal: AbortSignal.timeout(45000) });
    const merged = mergeSetCookies(cookie, res);
    if (!merged) {
      // Serverfout of te druk: de login zelf is dan niet ongeldig, dus gewoon later opnieuw proberen.
      if (res.status >= 500 || res.status === 429 || res.status === 408) throw new Error(`Blokmap-login antwoordt niet goed (HTTP ${res.status})`);
      throw new SessionExpired();
    }
    saveCookie(merged);
    log('sessie ververst');
  })().finally(() => { refreshing = null; });
  return refreshing;
}
// Ververst alleen als het toegangsbewijs niet lang genoeg meer geldig is (elke verversing wisselt het token om).
async function ensureFreshSession(validUntil) {
  const exp = tokenExp('blokmap_access_token');
  if (exp && exp > validUntil) return false;
  await refreshSession();
  return true;
}

async function bm(p, opts = {}) {
  const doFetch = async (cookie) => {
    const res = await fetch(API + p, {
      method: opts.method || 'GET',
      headers: { ...HDR, ...(opts.auth === false ? {} : { Cookie: cookie }) },
      body: opts.body === undefined ? undefined : JSON.stringify(opts.body),
      signal: AbortSignal.timeout(opts.timeout || 15000),
    });
    const text = await res.text();
    let data = null; try { data = JSON.parse(text); } catch {}
    return { status: res.status, data, text, headers: res.headers };
  };
  if (refreshing && opts.auth !== false) await refreshing.catch(() => {});
  let used = loadCookie();
  let r = await doFetch(used);
  if (r.status === 401 && opts.auth !== false) {
    if (loadCookie() === used) await refreshSession(); // anders heeft iemand anders net ververst
    used = loadCookie();
    r = await doFetch(used);
    if (r.status === 401) throw new SessionExpired();
  }
  return r;
}
const code = (r) => r?.data?.blokmapCode || '';

let ME = null;
async function getMe() {
  const r = await bm('/auth/me');
  if (r.status === 401 || r.status === 403) throw new SessionExpired();
  if (r.status !== 200 || !r.data?.id) throw new Error(`profiel ophalen mislukt (HTTP ${r.status})`); // serverfout is geen verlopen sessie
  ME = { id: r.data.id, username: r.data.username, name: [r.data.firstName, r.data.lastName].filter(Boolean).join(' ') || r.data.username };
  return ME;
}
async function getSlots(loc, day) {
  const r = await bm(`/locations/${loc}/opening-times?inWeekOf=${day}`, { auth: false });
  if (!Array.isArray(r.data)) throw new Error(`openingsuren ophalen mislukt (HTTP ${r.status})`);
  return r.data.filter((o) => o.day === day).sort((a, b) => a.startsAt.localeCompare(b.startsAt));
}
async function getUpcomingDays(loc) {
  const t = todayBxl();
  const byId = new Map();
  for (const wk of [t, addDays(t, 7), addDays(t, 14)]) {
    const r = await bm(`/locations/${loc}/opening-times?inWeekOf=${wk}`, { auth: false });
    if (Array.isArray(r.data)) for (const o of r.data) byId.set(o.id, o);
  }
  const byDay = new Map();
  for (const o of byId.values()) { if (!byDay.has(o.day)) byDay.set(o.day, []); byDay.get(o.day).push(o); }
  const now = Date.now();
  // VEILIGHEID: enkel dagen na vandaag waarvan de reservatie nog NIET open is.
  return [...byDay.entries()]
    .map(([day, slots]) => ({ day, slots: slots.sort((a, b) => a.startsAt.localeCompare(b.startsAt)) }))
    .filter((d) => d.day > t && d.slots.every((s) => s.reservableFrom && Date.parse(s.reservableFrom) > now))
    .map((d) => ({ day: d.day, reservableFrom: d.slots[0].reservableFrom, slots: d.slots.map((s) => ({ id: s.id, start: s.startTime.slice(0, 5), end: s.endTime.slice(0, 5), reservableFrom: s.reservableFrom })) }))
    .sort((a, b) => a.day.localeCompare(b.day));
}
async function getLocations() {
  const out = new Map();
  try {
    const r = await bm('/locations/70', { auth: false });
    if (r.data?.id) out.set(70, { id: 70, name: r.data.name, city: r.data.city });
  } catch {}
  try {
    const r = await bm('/locations/search?language=nl&page=1&perPage=64&isReservable=true', { auth: false });
    for (const l of r.data?.data || []) if (!out.has(l.id)) out.set(l.id, { id: l.id, name: l.name?.trim(), city: l.city });
  } catch {}
  return [...out.values()];
}
async function getLocation(loc) {
  const r = await bm(`/locations/${loc}`, { auth: false });
  if (!r.data?.id) throw new Error('Locatie niet gevonden.');
  return { id: r.data.id, name: r.data.name, city: r.data.city, waitingRoomPeriod: r.data.waitingRoomPeriod };
}
async function getFriends() {
  if (!ME) await getMe();
  const r = await bm(`/profiles/${ME.id}/friends`);
  return (Array.isArray(r.data) ? r.data : []).filter((f) => f.acceptedAt).map((f) => ({ id: f.id, name: [f.firstName, f.lastName].filter(Boolean).join(' ') }));
}
async function myReservations(meId, day) {
  const r = await bm(`/profiles/${meId}/reservations?inWeekOf=${day}`);
  if (!Array.isArray(r.data)) throw new Error(`reservaties ophalen mislukt (HTTP ${r.status})`);
  if (r.data.some((x) => x.day === day)) return r.data;
  const all = await bm(`/profiles/${meId}/reservations`); // vangnet als de weekfilter anders werkt
  return Array.isArray(all.data) ? all.data.filter((x) => x.day === day) : r.data;
}
// Reservaties voor meerdere dagen: één oproep per week, met hetzelfde vangnet als hierboven.
async function myReservationsDays(meId, days) {
  if (days.length === 1) return myReservations(meId, days[0]);
  const monday = (iso) => addDays(iso, -((new Date(iso + 'T12:00:00Z').getUTCDay() + 6) % 7));
  const out = new Map();
  let n = 0;
  const put = (x) => out.set(x.id ?? `zonder-id-${n++}`, x);
  const missing = [];
  for (const wk of new Set(days.map(monday))) {
    const inWk = days.filter((d) => monday(d) === wk);
    const r = await bm(`/profiles/${meId}/reservations?inWeekOf=${inWk[0]}`);
    if (!Array.isArray(r.data)) throw new Error(`reservaties ophalen mislukt (HTTP ${r.status})`);
    for (const x of r.data) put(x);
    for (const d of inWk) if (!r.data.some((x) => x.day === d)) missing.push(d);
  }
  if (missing.length) {
    const all = await bm(`/profiles/${meId}/reservations`);
    if (Array.isArray(all.data)) for (const x of all.data) if (missing.includes(x.day)) put(x);
  }
  return [...out.values()];
}
const RANK = { Created: 5, Present: 5, Queued: 4, Pending: 3, Rejected: 1, Absent: 1 };
function bestPerSlot(list, ids) {
  const m = new Map();
  for (const x of list) {
    if (!ids.has(x.openingTimeId)) continue;
    const cur = m.get(x.openingTimeId);
    if (!cur || (RANK[x.state] || 0) > (RANK[cur.state] || 0)) m.set(x.openingTimeId, x);
  }
  return m;
}
// Klokverschil met Blokmap (server min pc, in ms). De Date-header is afgekapt op de seconde, dus elke
// meting geeft een marge van 1 s; door metingen op verschillende momenten te combineren wordt die smal.
// lo/hi = zekere onder- en bovengrens, offset = het midden, n = aantal gelukte metingen.
async function serverOffset() {
  let m = await measureOffset();
  // Spreken de metingen elkaar tegen, dan is de klok van de pc net verzet (Windows zet ze af en toe gelijk): opnieuw meten.
  if (m.inconsistent) {
    await sleep(700);
    const again = await measureOffset();
    if (again.n) m = again;
  }
  return m;
}
async function measureOffset() {
  let lo = -Infinity, hi = Infinity;
  const mids = [];
  for (let i = 0; i < 9; i++) {
    try {
      const t0 = Date.now();
      const r = await fetch(`${API}/locations/70`, { headers: { 'User-Agent': UA, Accept: 'application/json' }, signal: AbortSignal.timeout(8000) });
      const t1 = Date.now();
      r.arrayBuffer().catch(() => {});
      const st = Date.parse(r.headers.get('date') || '');
      if (Number.isFinite(st) && t1 - t0 < 3000) {
        lo = Math.max(lo, st - t1);
        hi = Math.min(hi, st + 1000 - t0);
        mids.push(st + 500 - (t0 + t1) / 2);
      }
    } catch {}
    await sleep(130);
  }
  if (!mids.length) return { offset: 0, lo: -400, hi: 400, n: 0 };
  if (lo > hi) { // metingen spreken elkaar tegen (klok versprong tijdens het meten): val terug op de mediaan
    mids.sort((a, b) => a - b);
    const m = mids[Math.floor(mids.length / 2)];
    return { offset: m, lo: m - 500, hi: m + 500, n: mids.length, inconsistent: true };
  }
  return { offset: (lo + hi) / 2, lo, hi, n: mids.length };
}

// ───────────────────────── reservatie-motor ─────────────────────────
const ENGINE = { phase: 'idle', running: false, cfg: null, rf: null, drawAt: null, fireAt: null, results: [], error: null, message: '', startedAt: null };
let cancelTok = null;
function setPhase(phase, message = '') { ENGINE.phase = phase; ENGINE.message = message; if (message) log(message); }
async function sleepUntil(t, tok) {
  for (;;) {
    if (tok.cancelled) throw new Cancelled();
    const left = t - Date.now();
    if (left <= 25) break;
    await sleep(Math.min(left - 20, 1000));
  }
  while (Date.now() < t) { /* laatste ms */ }
}
async function retryNet(fn, tok, untilMs, what) {
  let n = 0;
  for (;;) {
    if (tok.cancelled) throw new Cancelled();
    try { return await fn(); }
    catch (e) {
      if (e instanceof SessionExpired || e instanceof Cancelled) throw e;
      n++;
      if (Date.now() >= untilMs) throw new Error(`${what}: ${e.message}`);
      if (n === 1 || n % 10 === 0) log(`${what} mislukt (${e.message}) — opnieuw proberen…`, 'warn');
      await sleep(Math.max(100, Math.min(5000, 500 * n, untilMs - Date.now()))); // nooit voorbij de uiterste tijd slapen
    }
  }
}
function slotLabel(s) { return `${s.startTime.slice(0, 5)}–${s.endTime.slice(0, 5)}`; }
// De gekozen blokken uit de opgeslagen keuze, voor als Blokmap de openingsuren even niet wil geven.
function slotsFromCfg(d, reservableFrom) {
  return d.slotIds.map((id, i) => {
    const [a, b] = String(d.slotLabels?.[i] || '').split('–');
    return { id, day: d.day, startTime: `${a || '00:00'}:00`, endTime: `${b || '00:00'}:00`, reservableFrom };
  });
}
// De gekozen dagen van een keuze, elk met hun blokken. Een keuze met één dag (ook van een oudere versie) geeft één dag.
function cfgDays(cfg) {
  if (Array.isArray(cfg?.days) && cfg.days.length) return cfg.days.filter((d) => d && d.day && Array.isArray(d.slotIds) && d.slotIds.length);
  return cfg?.day && Array.isArray(cfg.slotIds) && cfg.slotIds.length ? [{ day: cfg.day, slotIds: cfg.slotIds, slotLabels: cfg.slotLabels || [] }] : [];
}
const shortDay = (iso) => new Date(iso + 'T12:00:00Z').toLocaleDateString('nl-BE', { timeZone: 'Europe/Brussels', weekday: 'short', day: 'numeric', month: 'short' });
// Zoekt de gekozen blokken in de actuele openingsuren: op nummer, en anders op uur (als Blokmap ze opnieuw aanmaakte).
function matchSlots(cfg, all) {
  const out = [];
  cfg.slotIds.forEach((id, i) => {
    let s = all.find((x) => x.id === id);
    const label = cfg.slotLabels?.[i];
    if (!s && label) {
      s = all.find((x) => slotLabel(x) === label);
      if (s) log(`blok ${label} heeft bij Blokmap een nieuw nummer (${id} → ${s.id})`, 'warn');
    }
    if (s && !out.includes(s)) out.push(s);
  });
  return out;
}

async function runEngine(cfg) {
  if (ENGINE.running) throw new Error('Er loopt al een reservatie.');
  const tok = { cancelled: false };
  cancelTok = tok;
  Object.assign(ENGINE, { running: true, cfg, results: [], error: null, startedAt: Date.now(), rf: Date.parse(cfg.reservableFrom), drawAt: null, fireAt: null });
  keepAwake(true);
  try {
    for (let attempt = 1; ; attempt++) {
      try { await engineOnce(cfg, tok); break; }
      catch (e) {
        if (e instanceof Cancelled || e instanceof SessionExpired || e instanceof Stop) throw e;
        // Onverwachte fout: zolang het nog zin heeft opnieuw beginnen. Wat al aangevraagd is, wordt herkend.
        if (attempt >= 4 || Date.now() > ENGINE.rf + 20 * 60_000) throw e;
        log(`onverwachte fout (${e.stack || e.message}) — de app begint opnieuw (poging ${attempt + 1})`, 'error');
        await sleep(3000);
        if (tok.cancelled) throw new Cancelled();
      }
    }
    saveResult(cfg);
  } catch (e) {
    if (e instanceof Cancelled) { setPhase('idle', 'Geannuleerd.'); }
    else {
      ENGINE.error = e.message; setPhase('error', `Fout: ${e.message}`);
      if (!(e instanceof Stop || e instanceof SessionExpired)) log(e.stack || e.message, 'error');
      saveResult(cfg);
    }
  } finally {
    ENGINE.running = false;
    cancelTok = null;
    keepAwake(false);
    setTimeout(maybeExit, 1500);
  }
}
function saveResult(cfg) {
  try { writeAtomic(F.result, JSON.stringify({ at: Date.now(), cfg, phase: ENGINE.phase, error: ENGINE.error, message: ENGINE.message, results: ENGINE.results }, null, 2)); } catch {}
}

// Eén volledige doorloop. Alleen de sessie en het versturen zelf zijn onmisbaar; al de rest
// (openingsuren, locatie, profiel, bestaande reservaties) mag mislukken zonder dat het versturen stopt.
async function engineOnce(cfg, tok) {
  const days = cfgDays(cfg);
  if (!days.length) throw new Stop('Geen geldige keuze. Kies opnieuw.');
  for (const d of days) if (d.day <= todayBxl()) throw new Stop(`VEILIGHEID: ${d.day} is vandaag of voorbij — er wordt niets gereserveerd.`);
  const dayList = days.map((d) => d.day);
  const daySet = new Set(dayList);
  const multi = dayList.length > 1;
  const nWant = days.reduce((n, d) => n + d.slotIds.length, 0);
  setPhase('starting', `Start: ${cfg.locName} · ${dayList.join(', ')} · ${nWant} blok(ken)`);
  const cfgRf = Date.parse(cfg.reservableFrom);

  // 1. De blokken (per gekozen dag)
  let slots;
  try {
    const perDay = await retryNet(async () => { const o = []; for (const d of days) o.push(await getSlots(cfg.loc, d.day)); return o; }, tok, Math.max(cfgRf - 120_000, Date.now() + 20_000), 'Openingsuren ophalen');
    slots = days.flatMap((d, i) => matchSlots(d, perDay[i]));
    if (!slots.length) throw new Stop('De gekozen blokken bestaan niet meer. Kies opnieuw.');
    if (slots.length < nWant) log(`${nWant - slots.length} gekozen blok(ken) bestaan niet meer — de andere worden wel aangevraagd`, 'warn');
  } catch (e) {
    if (e instanceof Stop || e instanceof Cancelled) throw e;
    log(`openingsuren niet beschikbaar (${e.message}) — verder met je opgeslagen keuze`, 'warn');
    slots = days.flatMap((d) => slotsFromCfg(d, cfg.reservableFrom));
  }
  for (const s of slots) if (!daySet.has(s.day)) throw new Stop('VEILIGHEID: blok op een andere dag — gestopt.');
  const byId = new Map(slots.map((s) => [s.id, s]));
  const ids = new Set(byId.keys());
  const rfs = slots.map((s) => Date.parse(s.reservableFrom)).filter(Number.isFinite);
  let rf = rfs.length ? Math.max(...rfs) : cfgRf;
  if (!Number.isFinite(rf)) throw new Stop('Het openingsuur van de reservaties is onbekend. Kies opnieuw.');
  ENGINE.rf = rf;

  // 2. Wachtzaal (voor het uur van de loting)
  let wr = Number(cfg.waitingRoomSec) || 0;
  try {
    const loc = await retryNet(() => getLocation(cfg.loc), tok, Date.now() + 20_000, 'Locatie ophalen');
    if (Array.isArray(loc.waitingRoomPeriod) && Number.isFinite(Number(loc.waitingRoomPeriod[0]))) wr = Number(loc.waitingRoomPeriod[0]);
  } catch (e) { if (e instanceof Cancelled) throw e; }
  ENGINE.drawAt = rf + wr * 1000;
  if (Date.now() > rf + 25 * 60_000) throw new Stop(`Het venster opende al om ${fmtTime(rf)} — te laat, gestopt.`);
  const showResults = (map) => {
    ENGINE.results = slots.map((s) => {
      const x = map.get(s.id);
      return { id: s.id, day: s.day, label: slotLabel(s), state: x?.state || null, zone: x?.zone?.name?.nl || (typeof x?.zone?.name === 'string' ? x.zone.name : null), seat: x?.seatNumber ?? null };
    });
  };
  showResults(new Map());

  // 3. Wachten tot 90 s voor de opening, dan verse sessie + klok
  if (rf - 90_000 > Date.now()) {
    setPhase('waiting', `Wachten tot ${fmtTime(rf - 90_000)}…`);
    await sleepUntil(rf - 90_000, tok);
  }
  setPhase('preparing', 'Sessie verversen en klok gelijkzetten…');
  await retryNet(() => ensureFreshSession(Math.max(rf, Date.now()) + 5 * 60_000), tok, rf + 20 * 60_000, 'Sessie verversen');
  let meId = cfg.profileId || null;
  try {
    await retryNet(() => getMe(), tok, meId ? Math.max(rf - 15_000, Date.now() + 6000) : rf + 20 * 60_000, 'Profiel ophalen');
    meId = ME.id;
    log(`ingelogd als ${ME.username}`);
  } catch (e) {
    if (e instanceof Cancelled || e instanceof SessionExpired || !meId) throw e;
    log(`profiel ophalen lukte niet (${e.message}) — verder met het opgeslagen profiel`, 'warn');
  }
  const off = await serverOffset();
  // Versturen zodra de klok van Blokmap zeker op het openingsuur staat (ondergrens van het klokverschil + kleine marge).
  let fireAt = rf - off.lo + 60;
  ENGINE.fireAt = fireAt;
  log(off.n ? `klokverschil met Blokmap: ${Math.round(off.offset)} ms (± ${Math.round((off.hi - off.lo) / 2)} ms) — versturen om ${fmtTime(rf)}` : `klokverschil met Blokmap niet kunnen meten — versturen om ${fmtTime(rf)} volgens de klok van je pc`, off.n ? 'info' : 'warn');

  // 4. Wat heb ik al? (mag het versturen nooit tegenhouden)
  let pre = new Map();
  try { pre = bestPerSlot(await retryNet(() => myReservationsDays(meId, dayList), tok, Math.max(fireAt - 3000, Date.now() + 2500), 'Reservaties ophalen'), ids); }
  catch (e) {
    if (e instanceof Cancelled || e instanceof SessionExpired) throw e;
    log(`bestaande reservaties niet kunnen nakijken (${e.message}) — er wordt toch verstuurd`, 'warn');
  }
  showResults(pre);
  setPhase('armed', `Klaar. Versturen om ${fmtTime(rf)}.`);
  if (fireAt - Date.now() > 2500) {
    await sleepUntil(fireAt - 1500, tok);
    fetch(`${API}/locations/${cfg.loc}`, { headers: { 'User-Agent': UA, Accept: 'application/json' }, signal: AbortSignal.timeout(1200) }).then((r) => r.arrayBuffer()).catch(() => {}); // verbinding klaarzetten
  }
  await sleepUntil(fireAt, tok);

  // 5. Versturen
  setPhase('firing', 'Reservatie versturen…');
  const submit = async (want, friendIds, deadline) => {
    let posts = 0, unknown = 0, netErr = 0, busy = 0, dupBlind = 0, early = 0;
    let friends = [...friendIds];
    let pending = [...want];
    while (pending.length && posts < 400 && Date.now() < deadline) {
      if (tok.cancelled) throw new Cancelled();
      // Eén aanvraag gaat altijd over één dag, en alleen over een dag die gekozen is.
      const reqDay = byId.get(pending[0])?.day;
      for (const id of pending) if (!daySet.has(byId.get(id)?.day) || byId.get(id).day !== reqDay) throw new Stop('VEILIGHEID: blok op een andere dag — gestopt.');
      let r;
      const t0 = Date.now();
      try {
        r = await bm(`/locations/${cfg.loc}/reservations/${meId}`, { method: 'POST', timeout: 30000, body: { reservations: pending.map((openingTimeId) => ({ openingTimeId })), friendIds: friends } });
      } catch (e) {
        if (e instanceof SessionExpired) throw e;
        netErr++;
        if (netErr <= 3 || netErr % 10 === 0) log(`netwerkfout bij versturen (${e.message}) — opnieuw`, 'warn');
        // Kwam de aanvraag toch aan, dan antwoordt Blokmap de volgende keer "Duplicate" en dat wordt herkend.
        await sleep(netErr === 1 ? 60 : Math.min(3000, 400 * netErr));
        continue;
      }
      posts++;
      const c = code(r);
      log(`POST ${multi ? `${reqDay} · ` : ''}${pending.length} blok(ken)${friends.length ? ` + ${friends.length} vriend(en)` : ''}: HTTP ${r.status}${c ? ` ${c}` : ''} (${Date.now() - t0} ms)`);
      if (r.status >= 200 && r.status < 300) {
        if (Array.isArray(r.data)) log(`Blokmap aanvaardt de aanvraag: ${r.data.map((x) => x?.state).filter(Boolean).join(', ') || 'ok'}`);
        return { ok: true, sent: [...pending] };
      }
      if (r.status === 429) {
        const ra = Number(r.headers.get('retry-after'));
        await sleep(Number.isFinite(ra) && ra > 0 ? Math.min(10_000, ra * 1000) : 2000);
        continue;
      }
      if (r.status >= 500 || r.status === 408) { busy++; await sleep(Math.min(5000, 600 + 200 * busy)); continue; }
      if (/NotReservableYet/i.test(c)) {
        const at = Date.parse(r.data?.info?.reservableFrom || '');
        if (Number.isFinite(at) && at - off.offset - Date.now() > 15_000) {
          // Blokmap heeft het openingsuur verlegd: gewoon meeschuiven.
          if (at - off.offset - Date.now() > 6 * 3600e3) return { ok: false, refused: true, sent: [], reason: `Blokmap opent de reservatie pas om ${new Date(at).toLocaleString('nl-BE', { timeZone: 'Europe/Brussels' })}` };
          log(`Blokmap opent de reservatie pas om ${fmtTime(at)} — de app wacht daarop`, 'warn');
          rf = at; ENGINE.rf = rf; ENGINE.drawAt = rf + wr * 1000;
          fireAt = rf - off.lo + 60; ENGINE.fireAt = fireAt;
          deadline = Math.max(deadline, rf + 20 * 60_000);
          setPhase('armed', `Klaar. Versturen om ${fmtTime(rf)}.`);
          await sleepUntil(fireAt, tok);
          setPhase('firing', 'Reservatie versturen…');
          continue;
        }
        // Net te vroeg: kort wachten en opnieuw. Blijft dat duren (klok van Blokmap wijkt af van wat gemeten is), dan trager.
        early++;
        // Blokmap zegt in zijn antwoord zelf hoe laat het daar is (op de seconde): minstens zo lang nog wachten.
        const srv = Date.parse(r.headers.get('date') || '');
        const bySrv = Number.isFinite(at) && Number.isFinite(srv) ? at - srv - 1000 : 0;
        await sleep(Number.isFinite(at) ? Math.max(early > 12 ? 1000 : 200, Math.min(5000, Math.max(bySrv, at - off.lo + 60 - Date.now()))) : 300);
        continue;
      }
      if (/Duplicate/i.test(c) && !/Friend/i.test(c)) {
        let have = null;
        try { have = bestPerSlot(await retryNet(() => myReservations(meId, reqDay), tok, Date.now() + 15_000, 'Reservaties ophalen'), ids); }
        catch (e) { if (e instanceof Cancelled || e instanceof SessionExpired) throw e; }
        if (!have) { // niet kunnen nakijken: nog even proberen, daarna aannemen dat het klopt
          if (++dupBlind >= 3) { log('Blokmap zegt dat je deze blokken al hebt'); return { ok: true, sent: [...pending] }; }
          await sleep(1500);
          continue;
        }
        const before = pending.length;
        pending = pending.filter((id) => !ACTIVE.has(have.get(id)?.state));
        if (!pending.length) { log('Blokmap zegt dat je deze blokken al hebt'); return { ok: true, sent: [] }; }
        if (pending.length < before) { log(`sommige blokken had je al — nog ${pending.length} te versturen`); continue; }
        // Geen van deze blokken staat bij mij: dan botst er één met een andere reservatie op hetzelfde uur.
        const st = String(r.data?.info?.startTime || '').slice(0, 5);
        const clash = st ? pending.filter((id) => byId.get(id).startTime.slice(0, 5) === st) : [];
        if (clash.length && clash.length < pending.length) {
          pending = pending.filter((id) => !clash.includes(id));
          log(`om ${st} heb je al een andere reservatie — verder met de andere ${pending.length} blok(ken)`, 'warn');
          continue;
        }
        log(`Blokmap zegt dat je op dit moment al een reservatie hebt (${c})`, 'warn');
        return { ok: false, reason: c, refused: true, sent: [] };
      }
      if (/Friend|GroupTooLarge/i.test(c) && friends.length) {
        log(`probleem met vrienden (${c}) — opnieuw zonder vrienden`, 'warn');
        friends = [];
        continue;
      }
      if (/TooLong/i.test(c) && pending.length > 1) {
        const half = Math.ceil(pending.length / 2);
        log(`te lang in één keer — opgesplitst in ${half} + ${pending.length - half} blokken`, 'warn');
        const a = await submit(pending.slice(0, half), friends, deadline);
        const b = await submit(pending.slice(half), friends, deadline);
        return { ok: a.ok || b.ok, reason: a.reason || b.reason, refused: !!(a.refused && b.refused), sent: [...a.sent, ...b.sent] };
      }
      if (/Full/i.test(c) && pending.length > 1) {
        // Eén vol blok mag de rest niet tegenhouden: elk blok apart aanvragen.
        log('minstens één blok is volzet — elk blok wordt apart aangevraagd', 'warn');
        let reason = c, refused = true;
        const sent = [];
        for (const id of pending) { const x = await submit([id], friends, deadline); sent.push(...x.sent); if (!x.ok) reason = x.reason || reason; if (!x.refused) refused = false; }
        return { ok: sent.length > 0, reason, refused: refused && !sent.length, sent };
      }
      if (/Full|NotReservableAnymore|Overlap|TooShort|TooLong|Blacklist|Acl|Forbidden|Disabled|OutOfBounds/i.test(c) || r.status === 403) {
        log(`Blokmap weigert: ${c || r.status} ${r.data?.message ? `— ${r.data.message}` : ''}`, 'error');
        return { ok: false, reason: c || String(r.status), refused: true, sent: [] };
      }
      unknown++;
      log(`onbekend antwoord: ${r.text.slice(0, 200)}`, 'warn');
      if (unknown === 2 && friends.length) { log('nog eens proberen zonder vrienden', 'warn'); friends = []; continue; }
      if (unknown >= 8) return { ok: false, reason: c || String(r.status), sent: [] };
      await sleep(Math.min(10_000, 1000 * unknown));
    }
    return { ok: false, reason: pending.length ? 'te veel pogingen / te laat' : 'niets meer te doen', sent: [] };
  };

  // Per dag één aanvraag, zoals de site zelf doet, in volgorde van de dagen. Een weigering voor de ene dag
  // houdt de andere dagen niet tegen.
  const wantAll = slots.map((s) => s.id).filter((id) => !ACTIVE.has(pre.get(id)?.state));
  let sentOk = false;
  const sent = [];
  const refusedIds = new Set();
  if (!wantAll.length) log('Je had alle blokken al.');
  for (const day of dayList) {
    const want = wantAll.filter((id) => byId.get(id).day === day);
    if (!want.length) continue;
    let res;
    try { res = await submit(want, cfg.friendIds || [], rf + 20 * 60_000); }
    catch (e) {
      if (e instanceof SessionExpired && sentOk) throw new Stop('Een deel van je aanvragen is verstuurd, maar daarna verliep je sessie. Kijk op blokmap.com wat je hebt.');
      throw e;
    }
    if (res.ok) sentOk = true;
    sent.push(...(res.sent || []));
    if (res.refused) for (const id of want) refusedIds.add(id);
    if (!res.ok) log(`Versturen mislukt${multi ? ` voor ${day}` : ''}: ${res.reason}`, 'error');
  }

  // 6. Volgen: Queued (wachtrij/loting) en Pending (verwerking) tot er een uitslag is
  const track = async (until, expect) => {
    let map = new Map();
    let got = false;
    const grace = Date.now() + 45_000; // een pas aanvaarde aanvraag is soms niet meteen zichtbaar
    for (;;) {
      if (tok.cancelled) throw new Cancelled();
      try { map = bestPerSlot(await myReservationsDays(meId, dayList), ids); got = true; showResults(map); }
      catch (e) { if (e instanceof SessionExpired) throw e; }
      const states = [...map.values()].map((x) => x.state);
      const anyWaiting = states.some((s) => WAITING.has(s));
      if (states.includes('Queued')) setPhase('queued', '');
      else if (anyWaiting) setPhase('processing', '');
      const missing = expect.some((id) => !map.get(id));
      if (got && !anyWaiting && !(missing && Date.now() < grace)) return map;
      if (Date.now() > until) return map;
      await sleep(Math.abs(ENGINE.drawAt - Date.now()) < 30_000 ? 2000 : 4000);
    }
  };
  let final;
  try {
    setPhase(ENGINE.drawAt > Date.now() ? 'queued' : 'processing', ENGINE.drawAt > Date.now() ? `In de wachtrij. Loting om ${fmtTime(ENGINE.drawAt)}.` : 'Wordt verwerkt…');
    final = await track(Math.max(ENGINE.drawAt, Date.now()) + 15 * 60_000, sent);
    const lost = slots.map((s) => s.id).filter((id) => { const st = final.get(id)?.state; return st === 'Rejected' || (!st && !refusedIds.has(id)); });
    if (lost.length && Date.now() < rf + 45 * 60_000) {
      log(`${lost.length} blok(ken) niet gelukt — nog één poging voor plaatsen die vrijkwamen`);
      setPhase('firing', 'Tweede poging voor de afgewezen blokken…');
      for (const day of dayList) {
        const lostDay = lost.filter((id) => byId.get(id).day === day);
        if (!lostDay.length) continue;
        // Eerst zoals de site het zelf doet ("Opnieuw proberen"): de afgewezen aanvraag opnieuw indienen.
        const rej = lostDay.map((id) => final.get(id)).filter((x) => x?.state === 'Rejected' && x.id);
        let requeued = new Set();
        if (rej.length) {
          try {
            const r = await bm('/reservations/requeue', { method: 'POST', timeout: 30000, body: rej.map((x) => x.id) });
            log(`afgewezen blok(ken)${multi ? ` van ${day}` : ''} opnieuw ingediend: HTTP ${r.status}${code(r) ? ` ${code(r)}` : ''}`);
            if (r.status >= 200 && r.status < 300) requeued = new Set(rej.map((x) => x.openingTimeId));
          } catch (e) {
            if (e instanceof SessionExpired) throw e;
            log(`opnieuw indienen mislukt (${e.message})`, 'warn');
          }
        }
        const rest = lostDay.filter((id) => !requeued.has(id));
        if (rest.length) await submit(rest, [], Date.now() + 3 * 60_000);
      }
      setPhase('processing', '');
      final = await track(Date.now() + 10 * 60_000, []);
    }
  } catch (e) {
    if (e instanceof SessionExpired && sentOk) throw new Stop('Je aanvraag is verstuurd, maar daarna verliep je sessie. Kijk op blokmap.com of je een plaats hebt.');
    throw e;
  }
  showResults(final);
  const st = slots.map((s) => final.get(s.id)?.state);
  const okN = st.filter((x) => x === 'Created' || x === 'Present').length;
  const waitN = st.filter((x) => WAITING.has(x)).length;
  setPhase('done', `${okN}/${slots.length} blokken gereserveerd${waitN ? `, ${waitN} nog in behandeling` : ''}.`);
}

// ───────────────────────── Windows: taak & wakker houden ─────────────────────────
function ps(script) {
  const r = spawnSync('powershell.exe', ['-NoProfile', '-NonInteractive', '-ExecutionPolicy', 'Bypass', '-Command', script], { encoding: 'utf8', windowsHide: true, timeout: 30000 });
  return { ok: r.status === 0, out: (r.stdout || '').trim(), err: (r.stderr || '').trim() };
}
const q = (s) => `'${String(s).replace(/'/g, "''")}'`;
function selfCommand() {
  return IS_SEA ? { exe: process.execPath, args: '--auto' } : { exe: process.execPath, args: `"${__filename}" --auto` };
}
// Plant de automatische start. Naast de hoofdstart (10 min vooraf) komen er reservestarts: mist Windows de
// eerste of loopt de app vast, dan haalt een latere de wachtzaal nog. Draait de app al, dan doet zo'n start niets.
const START_OFFSETS_MIN = [-10, -5, -2, 3, 8];
function scheduleTask(rfMs) {
  const p2 = (n) => String(n).padStart(2, '0');
  const fmt = (ms) => { const at = new Date(ms); return `${at.getFullYear()}-${p2(at.getMonth() + 1)}-${p2(at.getDate())} ${p2(at.getHours())}:${p2(at.getMinutes())}:${p2(at.getSeconds())}`; };
  const times = START_OFFSETS_MIN.map((m) => rfMs + m * 60_000).filter((t) => t > Date.now() + 45_000);
  if (!times.length) throw new Error('Plannen mislukt: het openingsuur is al te dichtbij.');
  const { exe, args } = selfCommand();
  const r = ps(`
$ErrorActionPreference='Stop'
$a = New-ScheduledTaskAction -Execute ${q(exe)} -Argument ${q(args)} -WorkingDirectory ${q(path.dirname(exe))}
$t = @(${times.map((t) => `(New-ScheduledTaskTrigger -Once -At ([datetime]${q(fmt(t))}))`).join(', ')})
$s = New-ScheduledTaskSettingsSet -WakeToRun -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -StartWhenAvailable -MultipleInstances IgnoreNew -Priority 4 -ExecutionTimeLimit (New-TimeSpan -Hours 3)
Register-ScheduledTask -TaskName ${q(TASK)} -Action $a -Trigger $t -Settings $s -Description 'Blokmap Reserveren (eenmalig)' -Force | Out-Null
foreach ($n in @('BlokmapReserve','BlokmapReserveMaandag')) { Unregister-ScheduledTask -TaskName $n -Confirm:$false -ErrorAction SilentlyContinue }
'ok'`);
  if (!r.out.includes('ok')) throw new Error(`Plannen mislukt: ${r.err.split('\n')[0]}`);
  // Nakijken dat Windows de taak echt heeft, met de juiste eerste start.
  const d = sysInfo().task;
  if (!d || !Number.isFinite(d.next) || Math.abs(d.next - times[0]) > 90_000) { unscheduleTask(); throw new Error('Plannen mislukt: Windows heeft de taak niet goed bewaard. Probeer opnieuw.'); }
  const local = fmt(times[0]);
  log(`taak gepland voor ${local}${times.length > 1 ? ` (+ ${times.length - 1} reservestarts tot ${fmt(times[times.length - 1]).slice(11, 16)})` : ''}`);
  return local;
}
function unscheduleTask() {
  ps(`Unregister-ScheduledTask -TaskName ${q(TASK)} -Confirm:$false -ErrorAction SilentlyContinue; 'ok'`);
}
// Eén PowerShell-oproep: de taak (volgende start, welk programma), de stroomtoestand (batterij of lader)
// en wat Windows doet als de klep dichtgaat (lid = [op lader, op batterij]; 0 = niets doen, dus blijft aan).
function sysInfo() {
  const r = ps(`
$o = @{ task = $null; battery = $null; lid = $null }
try { $m = [regex]::Matches([string]::Join(' ', (powercfg /qh SCHEME_CURRENT SUB_BUTTONS LIDACTION)), '0x[0-9a-fA-F]{8}'); if ($m.Count -ge 2) { $o.lid = @([Convert]::ToInt32($m[$m.Count - 2].Value, 16), [Convert]::ToInt32($m[$m.Count - 1].Value, 16)) } } catch {}
$t = Get-ScheduledTask -TaskName ${q(TASK)} -ErrorAction SilentlyContinue
if ($t) {
  $n = ($t | Get-ScheduledTaskInfo).NextRunTime
  $o.task = @{ next = $(if ($n) { $n.ToString('o') } else { '' }); exe = [string]$t.Actions[0].Execute; args = [string]$t.Actions[0].Arguments; state = [string]$t.State; triggers = @($t.Triggers).Count; wake = [bool]$t.Settings.WakeToRun }
}
try { $b = @(Get-CimInstance Win32_Battery -ErrorAction Stop); if ($b.Count) { $o.battery = [int]$b[0].BatteryStatus } } catch {}
$o | ConvertTo-Json -Compress -Depth 4`);
  let o = null; try { o = JSON.parse(r.out); } catch {}
  if (!o) return { task: null, battery: null, failed: true };
  if (o.task) { const t = Date.parse(o.task.next); o.task.next = Number.isFinite(t) ? t : null; }
  return o;
}
// De geplande start, of null als er geen (meer) is.
function taskInfo() {
  const t = sysInfo().task;
  return t && t.next && t.state !== 'Disabled' ? t : null;
}
// Houdt de pc wakker (geen slaapstand) zolang het nodig is, ook als de app dicht is.
const AWAKE_PS = "Add-Type -Name P -Namespace W -MemberDefinition '[DllImport(\"kernel32.dll\")] public static extern uint SetThreadExecutionState(uint f);'; [W.P]::SetThreadExecutionState([uint32]2147483649) | Out-Null; ";
function psHidden(script) {
  // Niet 'detached': PowerShell zonder console start niet. Een gewoon kindproces overleeft de app wel.
  const enc = Buffer.from(script, 'utf16le').toString('base64');
  return spawn('powershell.exe', ['-NoProfile', '-NonInteractive', '-WindowStyle', 'Hidden', '-EncodedCommand', enc], { stdio: 'ignore', windowsHide: true });
}
function startAwakeHelper(untilMs) {
  stopAwakeHelper();
  // De exe zelf als onzichtbaar hulpproces (geen console, dus geen terminalvenster).
  const args = IS_SEA ? ['--keep-awake', String(untilMs)] : [__filename, '--keep-awake', String(untilMs)];
  spawn(process.execPath, args, { detached: true, stdio: 'ignore', windowsHide: true, env: process.env }).unref();
  writeAtomic(F.awake, JSON.stringify({ until: untilMs }));
}
// Zelfherstel: staat er een planning maar draait de wakker-hou-helper niet (bv. na herstart), start hem opnieuw.
function ensureAwakeHelper() {
  const cfg = loadConfig();
  if (!configValid(cfg)) return;
  const until = Date.parse(cfg.reservableFrom) + 45 * 60_000;
  if (awakeAlive() || !taskInfo()) return;
  startAwakeHelper(until);
  log('wakker-houden hersteld tot ' + fmtTime(until));
}
function awakeHelperPid() {
  try { return Number(fs.readFileSync(F.awake + '.pid', 'utf8').trim()) || null; } catch { return null; }
}
function awakeAlive() {
  const pid = awakeHelperPid();
  if (!pid) return false;
  try { process.kill(pid, 0); return true; } catch { return false; }
}
function stopAwakeHelper() {
  const pid = awakeHelperPid();
  if (pid) { try { process.kill(pid); } catch {} }
  try { fs.unlinkSync(F.awake); } catch {}
  try { fs.unlinkSync(F.awake + '.pid'); } catch {}
}
let awakeChild = null;
function keepAwake(on) {
  if (on && !awakeChild) {
    awakeChild = psHidden(`${AWAKE_PS}while (Get-Process -Id ${process.pid} -ErrorAction SilentlyContinue) { Start-Sleep -Seconds 20 }`);
    awakeChild.unref();
    awakeChild.on('exit', () => { awakeChild = null; });
  } else if (!on && awakeChild) { try { awakeChild.kill(); } catch {} awakeChild = null; }
}

// ───────────────────────── browser (Edge-appvenster + inloggen) ─────────────────────────
function findBrowser() {
  const L = process.env.LOCALAPPDATA || '';
  const c = [
    'C:\\Program Files (x86)\\Microsoft\\Edge\\Application\\msedge.exe',
    'C:\\Program Files\\Microsoft\\Edge\\Application\\msedge.exe',
    path.join(L, 'Microsoft\\Edge\\Application\\msedge.exe'),
    'C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe',
    'C:\\Program Files (x86)\\Google\\Chrome\\Application\\chrome.exe',
    path.join(L, 'Google\\Chrome\\Application\\chrome.exe'),
  ];
  return c.find((p) => { try { return fs.statSync(p).isFile(); } catch { return false; } }) || null;
}
class CDP {
  constructor(url) {
    this.n = 0; this.pending = new Map(); this.handlers = new Set();
    this.ws = new WebSocket(url);
    this.ready = new Promise((res, rej) => { this.ws.onopen = res; this.ws.onerror = rej; });
    this.closed = new Promise((res) => { this.ws.onclose = res; });
    this.ws.onmessage = (ev) => {
      const m = JSON.parse(ev.data);
      if (m.id && this.pending.has(m.id)) { const { res, rej } = this.pending.get(m.id); this.pending.delete(m.id); m.error ? rej(new Error(m.error.message)) : res(m.result); }
      else for (const h of this.handlers) h(m);
    };
  }
  send(method, params = {}, sessionId) {
    const id = ++this.n;
    this.ws.send(JSON.stringify({ id, method, params, ...(sessionId ? { sessionId } : {}) }));
    return new Promise((res, rej) => { this.pending.set(id, { res, rej }); setTimeout(() => { if (this.pending.delete(id)) rej(new Error('CDP timeout')); }, 15000); });
  }
}
const WIN = { proc: null, cdp: null, appUrl: null, opened: false, lastPing: 0, fallback: false };
async function openWindow() {
  if (NO_WINDOW) return;
  if (WIN.cdp) {
    try {
      const { targetInfos } = await WIN.cdp.send('Target.getTargets');
      const t = targetInfos.find((x) => x.type === 'page' && x.url.startsWith(WIN.appUrl.split('?')[0]));
      if (t) { await WIN.cdp.send('Target.activateTarget', { targetId: t.targetId }); return; }
    } catch {}
  }
  const exe = findBrowser();
  if (!exe) { WIN.fallback = true; spawn('cmd.exe', ['/c', 'start', '""', WIN.appUrl], { windowsHide: true, detached: true, stdio: 'ignore' }).unref(); WIN.opened = true; return; }
  try { fs.unlinkSync(path.join(F.edge, 'DevToolsActivePort')); } catch {}
  const args = [`--app=${WIN.appUrl}`, `--user-data-dir=${F.edge}`, '--remote-debugging-port=0', '--no-first-run', '--no-default-browser-check', '--disable-sync', '--disable-background-mode', '--window-size=1080,860', '--lang=nl',
    '--disable-features=msEdgeSidebarV2,msHubApps,msImplicitSignin,msEdgeOnRampFRE,msEdgeShopping,EdgeCollections,msUndersideButton'];
  WIN.proc = spawn(exe, args, { stdio: 'ignore', windowsHide: false });
  WIN.opened = true;
  WIN.proc.on('exit', () => { WIN.proc = null; setTimeout(onWindowGone, 1500); });
  for (let i = 0; i < 100; i++) {
    await sleep(100);
    try {
      const [port, p] = fs.readFileSync(path.join(F.edge, 'DevToolsActivePort'), 'utf8').split('\n');
      const cdp = new CDP(`ws://127.0.0.1:${port.trim()}${p.trim()}`);
      await cdp.ready;
      WIN.cdp = cdp;
      cdp.closed.then(() => { if (WIN.cdp === cdp) WIN.cdp = null; setTimeout(onWindowGone, 1500); });
      return;
    } catch {}
  }
  log('kon geen verbinding maken met het venster (inloggen via venster niet beschikbaar)', 'warn');
}
function windowAlive() {
  if (WIN.fallback) return Date.now() - WIN.lastPing < 180_000;
  return !!(WIN.proc || WIN.cdp) || Date.now() - WIN.lastPing < 5000;
}
function onWindowGone() { if (!windowAlive()) maybeExit(); }
function maybeExit() {
  if (NO_WINDOW || ENGINE.running || LOGIN.active) return;
  if (windowAlive()) return;
  log('venster gesloten — app stopt');
  try { const i = readJson(F.instance); if (i?.pid === process.pid) fs.unlinkSync(F.instance); } catch {}
  process.exit(0);
}

// Inloggen gebeurt in een GEWOON Edge-venster (eigen profiel, zonder remote debugging): Google en
// Microsoft/UGent weigeren in te loggen in een browser die op afstand bestuurbaar is. Pas als dat
// venster dicht is, start de app hetzelfde profiel onzichtbaar (headless) om de cookies over te nemen.
const LOGIN = { active: false, status: 'idle', error: null, finish: false };
const loginBrowserRunning = () => fs.existsSync(path.join(F.login, 'lockfile')); // Chromium wist dit bestand bij afsluiten
function psAsync(script, timeout = 20000) {
  return new Promise((resolve) => {
    const p = spawn('powershell.exe', ['-NoProfile', '-NonInteractive', '-ExecutionPolicy', 'Bypass', '-Command', script], { windowsHide: true, stdio: ['ignore', 'pipe', 'ignore'] });
    let out = ''; p.stdout.on('data', (d) => { out += d; });
    const t = setTimeout(() => { try { p.kill(); } catch {} }, timeout);
    p.on('close', () => { clearTimeout(t); resolve(out.trim()); });
    p.on('error', () => { clearTimeout(t); resolve(''); });
  });
}
async function loginBrowserPids() {
  const out = await psAsync(`Get-CimInstance Win32_Process -Filter "name='msedge.exe' or name='chrome.exe'" | Where-Object { $_.CommandLine -like ${q('*' + F.login + '*')} -and $_.CommandLine -notlike '*--type=*' } | ForEach-Object { $_.ProcessId }`);
  return out.split(/\s+/).map(Number).filter(Boolean);
}
async function closeLoginBrowser() {
  if (!loginBrowserRunning()) return;
  const pids = await loginBrowserPids();
  for (const pid of pids) spawn('taskkill.exe', ['/PID', String(pid)], { stdio: 'ignore', windowsHide: true }); // netjes sluiten (cookies worden weggeschreven)
  for (let i = 0; i < 48 && loginBrowserRunning(); i++) await sleep(250);
  if (loginBrowserRunning()) {
    log('loginvenster sloot niet netjes, wordt geforceerd', 'warn');
    for (const pid of pids) spawn('taskkill.exe', ['/F', '/T', '/PID', String(pid)], { stdio: 'ignore', windowsHide: true });
    for (let i = 0; i < 40 && loginBrowserRunning(); i++) await sleep(250);
  }
  await sleep(1200); // laat ook de hulpprocessen (netwerk/cookies) afsluiten
}
const LOGIN_FLAGS = ['--no-first-run', '--no-default-browser-check', '--disable-sync', '--disable-background-mode', '--hide-crash-restore-bubble', '--lang=nl',
  '--disable-features=msEdgeSidebarV2,msHubApps,msImplicitSignin,msEdgeOnRampFRE,msEdgeShopping,EdgeCollections,msUndersideButton'];
// Leest de Blokmap-cookies uit het loginprofiel (browser moet dicht zijn) en wist ze daar meteen.
async function harvestLoginCookies(exe) {
  try { fs.unlinkSync(path.join(F.login, 'DevToolsActivePort')); } catch {}
  const p = spawn(exe, ['--headless', `--user-data-dir=${F.login}`, '--remote-debugging-port=0', '--disable-gpu', ...LOGIN_FLAGS, 'about:blank'], { stdio: 'ignore', windowsHide: true });
  let cdp = null;
  try {
    for (let i = 0; i < 100 && !cdp; i++) {
      await sleep(150);
      try {
        const [port, wp] = fs.readFileSync(path.join(F.login, 'DevToolsActivePort'), 'utf8').split('\n');
        const c = new CDP(`ws://127.0.0.1:${port.trim()}${wp.trim()}`); await c.ready; cdp = c;
      } catch {}
    }
    if (!cdp) throw new Error('Kon je login niet overnemen uit het Edge-venster. Probeer opnieuw of gebruik "Handmatig inloggen".');
    const bc = await blokmapCookies(cdp);
    const get = (n) => bc.find((c) => c.name === n)?.value;
    if (!get('blokmap_refresh_token')) return { cookie: null, found: bc.length };
    const jar = {};
    for (const n of ['blokmap_access_token', 'blokmap_refresh_token', 'connect.sid']) if (get(n)) jar[n] = get(n);
    const cookie = await validateCookie(jarToStr(jar));
    await wipeBrowserBlokmapCookies(cdp); // die browser mag deze sessie nooit meer gebruiken (refresh-token is eenmalig)
    return { cookie, found: bc.length };
  } finally {
    if (cdp) await cdp.send('Browser.close').catch(() => {});
    for (let i = 0; i < 20 && p.exitCode === null; i++) await sleep(150);
    if (p.exitCode === null) { try { p.kill(); } catch {} }
  }
}
async function startLogin() {
  const exe = findBrowser();
  if (!exe) throw new Error('Geen Edge of Chrome gevonden op deze pc. Gebruik "Handmatig inloggen" hieronder.');
  const open = () => spawn(exe, [`--user-data-dir=${F.login}`, '--window-size=1000,860', ...LOGIN_FLAGS, '--new-window', LOGIN_URL], { stdio: 'ignore', windowsHide: false });
  if (LOGIN.active) { if (LOGIN.status === 'waiting') open(); return; } // knop nog eens: venster opnieuw tonen
  Object.assign(LOGIN, { active: true, status: 'starting', error: null, finish: false });
  (async () => {
    try {
      if (loginBrowserRunning()) await closeLoginBrowser(); // oud loginvenster van een vorige poging
      open();
      for (let i = 0; i < 60 && !loginBrowserRunning(); i++) await sleep(250);
      if (!loginBrowserRunning()) throw new Error('Het Edge-venster om in te loggen ging niet open. Probeer opnieuw of gebruik "Handmatig inloggen".');
      LOGIN.status = 'waiting';
      const until = Date.now() + 30 * 60_000;
      while (LOGIN.active && !LOGIN.finish && loginBrowserRunning() && Date.now() < until) await sleep(500);
      if (!LOGIN.active) { await closeLoginBrowser(); LOGIN.status = 'cancelled'; return; }
      LOGIN.status = 'reading';
      await closeLoginBrowser();
      let r = await harvestLoginCookies(exe);
      if (!r.cookie && r.found === 0) { await sleep(2500); r = await harvestLoginCookies(exe); } // cookies-bestand kan een tel nog vastzitten
      if (!r.cookie) { LOGIN.status = 'nocookies'; log('inloggen: geen geldige Blokmap-login gevonden in het venster', 'warn'); return; }
      saveCookie(r.cookie);
      await getMe();
      LOGIN.status = 'ok';
      log(`ingelogd als ${ME.username} (via Edge-venster)`);
    } catch (e) { LOGIN.status = 'error'; LOGIN.error = e.message; log(`inloggen mislukt: ${e.message}`, 'error'); }
    finally { LOGIN.active = false; }
  })();
}
async function blokmapCookies(cdp) {
  const { cookies } = await cdp.send('Storage.getCookies');
  const dom = process.env.BLOKMAP_COOKIE_DOMAIN || 'blokmap.com';
  return cookies.filter((c) => { const d = c.domain.replace(/^\./, ''); return d === dom || d.endsWith('.' + dom); });
}
async function wipeBrowserBlokmapCookies(cdp) {
  const bc = await blokmapCookies(cdp);
  if (bc.length) await cdp.send('Storage.setCookies', { cookies: bc.map((c) => ({ name: c.name, value: '', domain: c.domain, path: c.path, secure: c.secure, httpOnly: c.httpOnly, expires: 1 })) });
}
function parseCookieInput(txt) {
  txt = String(txt || '').trim();
  try {
    const v = JSON.parse(txt);
    const list = Array.isArray(v) ? v : (v.cookies || [v]);
    const pairs = list.filter((x) => x && x.name && x.value).map((x) => `${x.name}=${x.value}`);
    if (pairs.length) return pairs.join('; ');
  } catch {}
  return txt.replace(/^cookie:\s*/i, '').split(/;\s*|\n|\t/).map((s) => s.trim()).filter((s) => /^[\w.%-]+=/.test(s)).join('; ');
}

// ───────────────────────── config / status ─────────────────────────
const loadConfig = () => readJson(F.config);
function configValid(c) { return c && c.day > todayBxl() && Array.isArray(c.slotIds) && c.slotIds.length && Date.parse(c.reservableFrom) + 25 * 60_000 > Date.now(); }
function plan() {
  const cfg = loadConfig();
  const task = taskInfo();
  return { cfg: configValid(cfg) ? cfg : null, task, awake: readJson(F.awake), awakePid: awakeHelperPid() };
}

// ───────────────────────── lokale webserver ─────────────────────────
const TOKEN = crypto.randomBytes(18).toString('hex');
function asset(name) {
  if (IS_SEA) return sea.getAsset(name, name.endsWith('.html') ? 'utf8' : undefined);
  return fs.readFileSync(path.join(__dirname, name), name.endsWith('.html') ? 'utf8' : undefined);
}
function send(res, status, body, type = 'application/json; charset=utf-8') {
  res.writeHead(status, { 'Content-Type': type, 'Cache-Control': 'no-store', 'X-Content-Type-Options': 'nosniff' });
  res.end(typeof body === 'string' || Buffer.isBuffer(body) ? body : JSON.stringify(body));
}
async function readBody(req) {
  let s = ''; for await (const ch of req) { s += ch; if (s.length > 200_000) break; }
  try { return JSON.parse(s || '{}'); } catch { return {}; }
}
let sessionCache = { checkedAt: 0, ok: false };
const routes = {
  'GET /api/ping': () => ({ ok: true, pid: process.pid }),
  'POST /api/show': async () => { await openWindow(); return { ok: true }; },
  'POST /api/auto': async () => { const r = await autoStart(); return { ok: true, started: r }; },
  'GET /api/state': () => ({
    me: ME, engine: { ...ENGINE, cfg: ENGINE.cfg ? { locName: ENGINE.cfg.locName, day: ENGINE.cfg.day, days: cfgDays(ENGINE.cfg).map((d) => d.day) } : null }, login: { ...LOGIN },
    log: LOG.slice(-120), now: Date.now(), auto: AUTO, canWindowLogin: !!findBrowser(), last: readJson(F.result),
  }),
  'GET /api/session': async () => {
    if (!loadCookie()) return { loggedIn: false };
    try { await getMe(); return { loggedIn: true, me: ME }; }
    catch (e) { if (e instanceof SessionExpired) { ME = null; return { loggedIn: false, expired: true }; } return { loggedIn: false, error: `Geen verbinding met Blokmap (${e.message})` }; }
  },
  'POST /api/login/window': async () => { await startLogin(); return { ok: true }; },
  'POST /api/login/done': () => { LOGIN.finish = true; return { ok: true }; },
  'POST /api/login/cancel': () => { LOGIN.active = false; return { ok: true }; },
  'POST /api/login/manual': async (b) => {
    const cookie = parseCookieInput(b.text);
    const jar = cookieJar(cookie);
    if (!jar.blokmap_refresh_token) return { ok: false, error: 'Ik vind geen "blokmap_refresh_token" in wat je plakte. Kopieer je de cookies van blokmap.com?' };
    const keep = {}; for (const n of ['blokmap_access_token', 'blokmap_refresh_token', 'connect.sid']) if (jar[n]) keep[n] = jar[n];
    const prev = loadCookie();
    saveCookie(jarToStr(keep));
    try { await getMe(); log(`ingelogd als ${ME.username} (handmatig)`); return { ok: true, me: ME }; }
    catch (e) { if (prev) saveCookie(prev); else try { fs.unlinkSync(F.cookies); } catch {} return { ok: false, error: e instanceof SessionExpired ? 'Deze cookies zijn verlopen of ongeldig. Log opnieuw in op blokmap.com en exporteer opnieuw.' : `Geen verbinding met Blokmap (${e.message})` }; }
  },
  'POST /api/logout': async () => {
    if (ENGINE.running) return { ok: false, error: 'Er loopt een reservatie.' };
    try { fs.unlinkSync(F.cookies); } catch {}
    ME = null; return { ok: true };
  },
  'GET /api/locations': async () => ({ locations: await getLocations() }),
  'GET /api/days': async (b, u) => ({ days: await getUpcomingDays(Number(u.searchParams.get('loc'))) }),
  'GET /api/friends': async () => ({ friends: await getFriends() }),
  'GET /api/plan': () => plan(),
  'POST /api/config': async (b) => {
    const loc = Number(b.loc);
    const days = await getUpcomingDays(loc);
    // Eén dag (b.day) of meerdere (b.days). De blokken kies je op één dag; voor de andere dagen gelden dezelfde uren.
    const wanted = [...new Set((Array.isArray(b.days) && b.days.length ? b.days : [b.day]).map(String))].sort();
    const chosen = wanted.map((x) => days.find((d) => d.day === x));
    if (!chosen.length || chosen.some((d) => !d)) return { ok: false, error: wanted.length > 1 ? 'Een van deze dagen kan je niet (meer) kiezen.' : 'Deze dag kan je niet (meer) kiezen.' };
    const ids = (b.slotIds || []).map(Number);
    const lbl = (s) => `${s.start}–${s.end}`;
    const labels = new Set(chosen.flatMap((d) => d.slots).filter((s) => ids.includes(s.id)).map(lbl));
    const perDay = chosen.map((d) => {
      const sl = d.slots.filter((s) => ids.includes(s.id) || (chosen.length > 1 && labels.has(lbl(s))));
      return { day: d.day, slotIds: sl.map((s) => s.id), slotLabels: sl.map(lbl), rf: Math.max(...sl.map((s) => Date.parse(s.reservableFrom))) };
    }).filter((d) => d.slotIds.length);
    if (!perDay.length) return { ok: false, error: 'Kies minstens één blok.' };
    const rf = perDay[0].rf;
    if (perDay.some((d) => !Number.isFinite(d.rf) || Math.abs(d.rf - rf) > 1000)) return { ok: false, error: 'Deze dagen openen niet op hetzelfde moment. Plan ze apart.' };
    const L = await getLocation(loc);
    if (!ME) { try { await getMe(); } catch {} }
    const cfg = {
      loc, locName: L.name, day: perDay[0].day,
      days: perDay.map((d) => ({ day: d.day, slotIds: d.slotIds, slotLabels: d.slotLabels })),
      slotIds: perDay.flatMap((d) => d.slotIds), slotLabels: perDay.flatMap((d) => d.slotLabels),
      friendIds: (b.friendIds || []).map(String), friendNames: b.friendNames || [], reservableFrom: new Date(rf).toISOString(), waitingRoomSec: Array.isArray(L.waitingRoomPeriod) ? L.waitingRoomPeriod[0] : 0, profileId: ME?.id || null, savedAt: Date.now(),
    };
    writeAtomic(F.config, JSON.stringify(cfg, null, 2));
    return { ok: true, cfg };
  },
  'POST /api/check': async () => {
    const cfg = loadConfig();
    const checks = [];
    const add = (ok, text) => checks.push({ ok, text });
    const valid = configValid(cfg);
    const rf = valid ? Date.parse(cfg.reservableFrom) : null;
    let loggedIn = false;
    try { await getMe(); loggedIn = true; add(true, `Ingelogd als ${ME.name}`); } catch (e) { add(false, e.message); }
    if (loggedIn && valid) {
      const rexp = tokenExp('blokmap_refresh_token');
      if (rexp) {
        const fine = rexp > rf + 30 * 60_000;
        add(fine, fine ? `Je login blijft geldig tot ${new Date(rexp).toLocaleString('nl-BE', { weekday: 'long', day: 'numeric', month: 'long', hour: '2-digit', minute: '2-digit' })}` : 'Je login verloopt voor de reservatie opent. Log uit en log opnieuw in.');
      }
    }
    let slots = null;
    const days = valid ? cfgDays(cfg) : [];
    const multi = days.length > 1;
    if (valid) {
      try {
        slots = [];
        for (const d of days) slots.push(...matchSlots(d, await getSlots(cfg.loc, d.day)));
        const nWant = days.reduce((n, d) => n + d.slotIds.length, 0);
        add(slots.length === nWant, `${slots.length}/${nWant} gekozen blokken gevonden op ${multi ? `${days.length} dagen (${days.map((d) => shortDay(d.day)).join(', ')})` : cfg.day}`);
      } catch (e) { slots = null; add(false, e.message); }
    } else add(false, 'Geen geldige keuze opgeslagen.');
    // Proefaanvraag: exact de aanvragen van straks, één per dag. VEILIG: alleen voor een gekozen dag en alleen
    // zolang die nog niet reserveerbaar is, dus Blokmap kan ze enkel weigeren met "nog niet open".
    if (loggedIn && valid && slots?.length && !ENGINE.running) {
      let okDays = 0, at = NaN;
      for (const d of days) {
        const sl = slots.filter((s) => s.day === d.day);
        if (!sl.length || d.day <= todayBxl() || !sl.every((s) => Date.parse(s.reservableFrom) > Date.now() + PROBE_MARGIN)) continue;
        const forDay = multi ? ` voor ${shortDay(d.day)}` : '';
        try {
          const r = await bm(`/locations/${cfg.loc}/reservations/${ME.id}`, { method: 'POST', body: { reservations: sl.map((s) => ({ openingTimeId: s.id })), friendIds: cfg.friendIds || [] } });
          const c = code(r);
          const a = Date.parse(r.data?.info?.reservableFrom || '');
          if (/NotReservableYet/i.test(c)) { okDays++; if (Number.isFinite(a)) at = a; }
          else if (r.status >= 200 && r.status < 300) add(true, `Blokmap heeft je aanvraag${forDay} nu al aanvaard. Kijk op blokmap.com.`);
          else if (/Friend|GroupTooLarge/i.test(c)) add(false, `Blokmap weigert je vrienden${forDay} (${c}). De app zal dan alleen voor jou reserveren.`);
          else add(false, `Proefaanvraag${forDay}: onverwacht antwoord van Blokmap (${c || `HTTP ${r.status}`})`);
        } catch (e) { add(false, `Proefaanvraag${forDay} mislukt: ${e.message}`); }
      }
      if (okDays) add(true, `Proefaanvraag gelukt${multi ? ` voor ${okDays} van de ${days.length} dagen` : ''}: Blokmap herkent je aanvraag en opent ${Number.isFinite(at) ? `om ${fmtTime(at).slice(0, 5)}` : 'later'}`);
    }
    const off = await serverOffset();
    add(off.n > 0 && Math.abs(off.offset) < 120_000, off.n ? `Klok van je pc wijkt ${(off.offset / 1000).toFixed(1)} s af van Blokmap (wordt automatisch gecorrigeerd)` : 'Klokverschil met Blokmap niet kunnen meten (geen verbinding?)');
    const sys = sysInfo();
    const t = sys.task && sys.task.next && sys.task.state !== 'Disabled' ? sys.task : null;
    if (ENGINE.running) add(true, 'De app wacht in dit venster: laat het open tot de reservatie klaar is');
    else if (t) {
      add(true, `Automatische start gepland om ${new Date(t.next).toLocaleString('nl-BE')}${t.triggers > 1 ? ` (+ ${t.triggers - 1} reservestarts)` : ''}`);
      if (path.resolve(t.exe).toLowerCase() !== path.resolve(selfCommand().exe).toLowerCase()) add(false, 'De geplande start verwijst naar een andere map (app verplaatst?). Annuleer de planning en plan opnieuw.');
      if (valid) {
        const alive = awakeAlive();
        if (!alive) { startAwakeHelper(rf + 45 * 60_000); log('wakker-houden hersteld'); }
        add(true, alive ? 'Je pc wordt wakker gehouden tot na de reservatie' : 'Het wakker houden van je pc is opnieuw gestart');
      }
    } else if (valid) add(false, 'Er is geen automatische start gepland. Plan je reservatie opnieuw.');
    if (sys.battery != null) {
      const onBattery = [1, 4, 5].includes(sys.battery);
      add(!onBattery, onBattery ? 'Je laptop draait op batterij: steek de lader in en laat hem aan de stroom' : 'Je laptop hangt aan de stroom');
      if (Array.isArray(sys.lid)) {
        const staysOn = sys.lid[onBattery ? 1 : 0] === 0;
        add(staysOn, staysOn ? 'Klep dichtdoen mag: je pc blijft dan gewoon aan' : 'Laat de klep OPEN: met de klep dicht gaat je pc slapen. (Of zet in Windows bij "Het sluiten van het deksel" de keuze "Niets doen".)');
      }
    }
    return { checks };
  },
  'POST /api/schedule': async () => {
    const cfg = loadConfig();
    if (!configValid(cfg)) return { ok: false, error: 'Geen geldige keuze.' };
    if (ENGINE.running) return { ok: false, error: 'Er loopt al een reservatie in dit venster.' };
    const rf = Date.parse(cfg.reservableFrom);
    if (rf - 10 * 60_000 < Date.now() + 2 * 60_000) { runEngine(cfg); return { ok: true, mode: 'now' }; }
    const when = scheduleTask(rf);
    startAwakeHelper(rf + 45 * 60_000);
    return { ok: true, mode: 'task', when };
  },
  'POST /api/wait': async () => {
    const cfg = loadConfig();
    if (!configValid(cfg)) return { ok: false, error: 'Geen geldige keuze.' };
    unscheduleTask(); stopAwakeHelper();
    runEngine(cfg);
    return { ok: true };
  },
  'POST /api/cancel': async () => {
    unscheduleTask(); stopAwakeHelper();
    if (cancelTok) cancelTok.cancelled = true;
    log('planning geannuleerd');
    return { ok: true };
  },
  'POST /api/reset': async () => {
    if (!ENGINE.running) Object.assign(ENGINE, { phase: 'idle', results: [], error: null, message: '' });
    return { ok: true };
  },
  'POST /api/open': async (b) => {
    const u = new URL(String(b.url || ''));
    const okHost = ['blokmap.com', 'chromewebstore.google.com', 'microsoftedge.microsoft.com'];
    if (u.protocol !== 'https:' || !okHost.some((h) => u.hostname === h || u.hostname.endsWith('.' + h))) return { ok: false };
    spawn('rundll32.exe', ['url.dll,FileProtocolHandler', u.href], { detached: true, stdio: 'ignore', windowsHide: true }).unref();
    return { ok: true };
  },
};
async function handle(req, res) {
  const u = new URL(req.url, 'http://127.0.0.1');
  if (req.method === 'GET' && (u.pathname === '/' || u.pathname === '/index.html')) {
    if (u.searchParams.get('t') !== TOKEN) return send(res, 403, 'Open de app via Blokmap Reserveren.exe', 'text/plain; charset=utf-8');
    return send(res, 200, asset('ui.html').replace('__TOKEN__', TOKEN), 'text/html; charset=utf-8');
  }
  if (req.method === 'GET' && u.pathname === '/icon.png') return send(res, 200, asset('icon.png'), 'image/png');
  if (req.headers['x-token'] !== TOKEN) return send(res, 403, { error: 'forbidden' });
  WIN.lastPing = Date.now();
  const fn = routes[`${req.method} ${u.pathname}`];
  if (!fn) return send(res, 404, { error: 'not found' });
  try { send(res, 200, await fn(req.method === 'POST' ? await readBody(req) : {}, u)); }
  catch (e) {
    const expired = e instanceof SessionExpired;
    if (expired) ME = null;
    send(res, expired ? 401 : 500, { error: e.message, expired });
  }
}

// ───────────────────────── start ─────────────────────────
async function autoStart() {
  if (ENGINE.running) return false;
  const cfg = loadConfig();
  if (!configValid(cfg)) { log('automatische start: geen geldige planning gevonden', 'warn'); return false; }
  // Een reservestart van de taak mag een afgewerkte reservatie niet opnieuw beginnen.
  const last = readJson(F.result);
  if (last?.phase === 'done' && last.cfg?.day === cfg.day && last.cfg?.savedAt === cfg.savedAt) { log('automatische start: deze reservatie is al afgewerkt'); return false; }
  runEngine(cfg);
  return true;
}
async function otherInstance(timeout = 1500) {
  const i = readJson(F.instance);
  if (!i?.port) return null;
  try {
    const r = await fetch(`http://127.0.0.1:${i.port}/api/ping`, { headers: { 'x-token': i.token }, signal: AbortSignal.timeout(timeout) });
    if (r.ok) return i;
  } catch {}
  return null;
}
// Eén app tegelijk. Het slot is een named pipe: Windows geeft die vanzelf vrij als het proces stopt, dus er
// blijft nooit een verouderd slot achter. (Twee apps met dezelfde login zouden elkaars sessie ongeldig maken.)
function acquireLock() {
  return new Promise((resolve) => {
    const name = `\\\\.\\pipe\\BlokmapReserveren-${crypto.createHash('sha1').update(DATA.toLowerCase()).digest('hex').slice(0, 16)}`;
    const srv = require('node:net').createServer((s) => s.destroy());
    srv.once('error', (e) => resolve(e.code !== 'EADDRINUSE'));
    srv.listen(name, () => { srv.unref(); resolve(true); });
  });
}
if (process.argv.includes('--keep-awake')) {
  const until = Number(process.argv[process.argv.indexOf('--keep-awake') + 1]) || Date.now() + 3600e3;
  writeAtomic(F.awake + '.pid', String(process.pid));
  keepAwake(true); // PowerShell-kind met CREATE_NO_WINDOW, sterft mee met dit proces
  setInterval(() => { if (!awakeChild) keepAwake(true); }, 60_000);
  setTimeout(() => { try { fs.unlinkSync(F.awake + '.pid'); } catch {} process.exit(0); }, Math.max(1000, until - Date.now()));
} else (async () => {
  if (!(await acquireLock())) {
    // Er draait al een app: geef de opdracht door (geduldig, ze kan even bezig zijn) en stop zelf.
    let other = null;
    for (let i = 0; i < 15 && !other; i++) { other = await otherInstance(2500); if (!other) await sleep(1000); }
    if (other) {
      const call = async (p) => {
        try { const r = await fetch(`http://127.0.0.1:${other.port}${p}`, { method: 'POST', headers: { 'x-token': other.token }, signal: AbortSignal.timeout(30000) }); return r.ok ? await r.json() : null; }
        catch { return null; }
      };
      if (AUTO) {
        const r = await call('/api/auto');
        log(r ? `automatische start doorgegeven aan de open app${r.started ? '' : ' (die was al bezig of klaar)'}` : 'automatische start doorgeven aan de open app is mislukt', r ? 'info' : 'error');
      }
      await call('/api/show');
    } else log('er draait al een Blokmap Reserveren die niet antwoordt — deze start doet niets', 'error');
    process.exit(0);
  }
  const server = http.createServer((req, res) => { handle(req, res).catch(() => { try { send(res, 500, { error: 'intern' }); } catch {} }); });
  server.listen(Number(process.env.BLOKMAP_PORT || 0), '127.0.0.1', async () => {
    const port = server.address().port;
    WIN.appUrl = `http://127.0.0.1:${port}/?t=${TOKEN}`;
    writeAtomic(F.instance, JSON.stringify({ port, token: TOKEN, pid: process.pid }));
    log(`app gestart${AUTO ? ' (automatisch)' : ''} — v${VERSION}`);
    if (!IS_SEA) console.log(WIN.appUrl);
    if (AUTO) {
      // eerst de motor, het venster is bijzaak
      const started = await autoStart();
      if (!started) { setTimeout(() => process.exit(0), 2000); return; }
    }
    openWindow().catch((e) => log(`venster openen mislukt: ${e.message}`, 'warn'));
    if (!AUTO) setTimeout(() => { try { ensureAwakeHelper(); } catch {} }, 1500);
    setInterval(() => { if (WIN.opened && !windowAlive()) maybeExit(); }, 3000);
    if (!AUTO && !NO_WINDOW) setTimeout(() => { if (!WIN.opened) process.exit(0); }, 30000);
  });
})();
