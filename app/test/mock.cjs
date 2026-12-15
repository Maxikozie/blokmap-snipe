// Nagemaakte Blokmap-API om de motor te testen. Niets hiervan praat met de echte Blokmap.
// Scenario's (MOCK_SCEN, of onderweg wisselen met /setscen?s=...):
//   full      serverfout bij de eerste echte poging, "te lang" (opsplitsen), vriend al bezet, één blok verliest de loting
//   allfull   alles volzet
//   skew      klok van de server loopt 3 s voor
//   netdown   netwerk weg van T-32 s tot T-3 s
//   expired   refresh-token ongeldig
//   simple    alles loopt gewoon goed
//   degraded  openingsuren, locatie, profiel en reservatielijst geven serverfouten (alleen versturen werkt)
//   auth5xx   de login-server geeft eerst twee keer een serverfout
//   asyncvis  een aanvaarde aanvraag wordt pas na 8 s zichtbaar in de lijst
//   shift     Blokmap opent 12 s later dan aangekondigd
//   norequeue "opnieuw indienen" wordt geweigerd (terugval op een nieuwe aanvraag)
//   onefull   één blok is volzet, de rest niet (na de loting)
//   multifull de tweede dag is helemaal volzet, de andere dagen niet (gebruik met MOCK_DAYS=3)
//   zonebad   een aanvraag met zonevoorkeur wordt geweigerd met een onbekende code (zonder voorkeur lukt ze)
//   zonetext  idem, maar het antwoord is platte tekst in plaats van JSON
//   zonegone  de zone "Tafel B" bestaat niet meer (een aanvraag die ze nog noemt, wordt geweigerd)
// Zones: Tafel A–E (150–154) en een afgeschafte zone (36). zonePreferences wordt streng nagekeken.
// MOCK_PLAN_LOC=<id> haalt de zones en grondplannen van die echte locatie op blokmap.com (om elk plan te kunnen bekijken).
// MOCK_FRIENDS=n geeft n vrienden (standaard 1).
// MOCK_DAYS=n geeft n kiesbare dagen die op hetzelfde moment openen (blokken 101–105, 201–205, 301–305, …).
// Vrije plaatsen: morgen heeft drie blokken waarvan de reservatie al open is (901 en 902 volzet, 903 met 3 vrije
// plaatsen). De openingsuren geven `stats` mee als erom gevraagd wordt (openingTimeStatsIncludes[]=stats).
//   /setfree?id=901&n=1         er komt (komen) n plaats(en) vrij (n=0: weer volzet)
//   /setfree?id=901&n=1&race=1  idem, maar iemand anders is sneller: de volgende aanvraag krijgt "Full"
//   /seedres?id=902             je hebt zelf al een reservatie voor dat blok
// Mijn reservaties: /seedmine zet reservaties van VANDAAG klaar, met de start ten opzichte van nu: twee aansluitende
// blokken (801 en 802, Tafel C) en na een pauze nog één (803, Tafel A). Elke rij heeft een echte UUID, createdAt
// (gisteren; ?created=now = nu), startTime/endTime, zoneId, openingTimeId, seatNumber, group, zone en location.
// Opnieuw /seedmine vervangt ze (nieuwe ids, dezelfde blokken; ?fresh=1: ook de blokken opnieuw ten opzichte van nu).
// ?buddy=1: met een study buddy in de eerste reeks.
// Voor de Incheckwacht: ?created=now|<ms ten opzichte van nu> (bv. -26000), ?zones=152,151,150 (zone per blok),
// ?day=tomorrow (vaste blokken morgen 10:00–12:00, 12:00–14:00, 15:00–16:00), ?none=1 (alleen de blokken, geen reservaties),
// ?ended=1 (drie aansluitende blokken: het eerste begon 110 min geleden, is 20 min voorbij en staat op Present; de twee
// andere lopen nog of komen nog, Created. Voor 01:55: 25 min geleden begonnen, 16 min voorbij. Voor 00:30: niets).
// De lijst van je reservaties volgt inWeekOf zoals een weekfilter voor deze rijen (en die van Vrije plaatsen voor
// 801–803): alleen rijen uit de week (ma–zo) van die datum.
// De blokken 801–803 zijn ook te volgen bij "Vrije plaatsen" (standaard 10 vrije plaatsen; /setfree werkt). Een aanvraag
// daarvoor geeft een rij met een echte UUID, zoneId, zone, uren, createdAt, location en group (zoals /seedmine).
// Schakelaars (/setflag?f=...&on=1|0, of MOCK_FLAGS=a,b, of als scenario):
//   noloc     zonder location en zone.locationId (de app vindt de locatie via de openingsuren)
//   notimes   zonder startTime/endTime/createdAt (de app neemt de uren van de openingsuren)
//   del200    DELETE /reservations antwoordt 200 met JSON (in plaats van 204)
//   delfail   DELETE /reservations geeft een serverfout (500)
//   delkeep   DELETE /reservations antwoordt 204 maar wist niets
//   zonefail  de zones geven een serverfout
//   resfail   de lijst met je reservaties geeft een serverfout (500)
//   del401    (eenmalig) de volgende DELETE krijgt 401 en het toegangsbewijs vervalt (de app moet verversen en opnieuw sturen)
//   /setzone?id=152&scannable=1|0|none&scanEnd=60&scanStart=600   (none = veld weg)
//   /setstate?id=<uuid>&state=Present                              (bv. inchecken nabootsen)
// Zoals de server: een reeks Created-reservaties in een zone met check-in wordt Absent zodra
// max(start, createdAt) + scanEnd van het eerste blok voorbij is (bij de volgende lezing).
// /stats geeft ook deletes ([[ids], …], alleen aanvaarde), delAt (tijdstip van elke aanvaarde DELETE), delBodies,
// delTypes, delUnauth, resReads, reqs (alle oproepen naar /api en /auth) en authReqs (oproepen met een login-cookie).
// MOCK_NAME="Voornaam Achternaam" geeft /auth/me een andere naam (schermafdruk met een lange naam).
'use strict';
const http = require('node:http');
const crypto = require('node:crypto');
const LEAD = Number(process.env.MOCK_LEAD || 45); // seconden tot reservableFrom
const WR = Number(process.env.MOCK_WR || 20);      // wachtzaal (s)
let SCEN = process.env.MOCK_SCEN || 'full';
const T0 = Date.now() + LEAD * 1000;               // aangekondigd openingsuur
const T0REAL = () => T0 + (SCEN === 'shift' ? 12_000 : 0);
const DRAW = () => T0REAL() + WR * 1000;
const today = new Date().toLocaleDateString('en-CA', { timeZone: 'Europe/Brussels' });
const NDAYS = Math.max(1, Number(process.env.MOCK_DAYS || 1));
const dayAt = (k) => { const d = new Date(today + 'T12:00:00Z'); d.setUTCDate(d.getUTCDate() + 2 + k); return d.toISOString().slice(0, 10); };
const DAY = dayAt(0);
const SLOTS = Array.from({ length: NDAYS }, (_, k) => [1, 2, 3, 4, 5].map((i) => ({ id: 100 * (k + 1) + i, day: dayAt(k), startTime: `${String(7 + i * 2).padStart(2, '0')}:00:00`, endTime: `${String(8 + i * 2).padStart(2, '0')}:30:00`, startsAt: `${dayAt(k)}T0${i}:00:00Z`, reservableFrom: new Date(T0).toISOString() }))).flat();
// een al open dag (moet NIET getoond worden)
const OPEN = { id: 99, day: today, startTime: '08:00:00', endTime: '10:00:00', startsAt: `${today}T07:00:00Z`, reservableFrom: new Date(Date.now() - 3600e3).toISOString() };
// Vrije plaatsen: blokken van morgen, al open (morgen is nooit voorbij, hoe laat de test ook loopt).
const TOMORROW = dayAt(-1);
const bxlIso = (day, hm) => { const g = new Date(`${day}T${hm}:00Z`); const off = new Date(g.toLocaleString('en-US', { timeZone: 'Europe/Brussels' })) - new Date(g.toLocaleString('en-US', { timeZone: 'UTC' })); return new Date(g - off).toISOString(); };
const WSLOTS = [[901, '09:00', '12:00'], [902, '12:30', '16:00'], [903, '16:30', '20:00']].map(([id, a, b]) => ({ id, day: TOMORROW, startTime: a + ':00', endTime: b + ':00', startsAt: bxlIso(TOMORROW, a), endsAt: bxlIso(TOMORROW, b), reservableFrom: new Date(Date.now() - 86400e3).toISOString() }));
const OCC = { 901: [10, 10], 902: [10, 10], 903: [10, 7] }; // [plaatsen, bezet]
const RACE = new Set();
const monday = (d) => { const x = new Date(d + 'T12:00:00Z'); x.setUTCDate(x.getUTCDate() - ((x.getUTCDay() + 6) % 7)); return x.toISOString().slice(0, 10); };
const withStats = (o) => { const [seats, occ] = OCC[o.id] || [10, 0]; return { ...o, stats: { nonReservableSeatCount: 2, sharedSeatCount: seats, sharedOccupancy: occ, exclusiveSeatCount: 0, exclusiveOccupancy: 0 } }; };
const zone = (id, nm, extra = {}) => ({ id, locationId: 70, name: { id: id + 1000, nl: nm, en: null, fr: null, de: null }, seatCount: 10, activeFrom: '2020-01-01', activeUntil: null, reservableFrom: '2020-01-01', reservableUntil: null, hasReservationSeatAssignment: true, isReservationScannable: true, reservationScanPeriodStart: [1800, 0], reservationScanPeriodEnd: [1800, 0], ...extra });
const ALLZONES = [zone(36, 'Oude leeszaal', { seatCount: 206, activeUntil: today, reservableFrom: null }), ...['C', 'A', 'E', 'B', 'D'].map((l) => zone(150 + 'ABCDE'.indexOf(l), 'Tafel ' + l, l === 'A' ? { reservationScanPeriodEnd: [1200, 0] } : {}))];
const zonesNow = () => ALLZONES.filter((z) => !(SCEN === 'zonegone' && z.id === 151));
// Mijn reservaties (zie boven)
const FLAGS = new Set((process.env.MOCK_FLAGS || '').split(',').filter(Boolean));
const flag = (f) => FLAGS.has(f) || SCEN === f;
let MINE = []; let MSLOTS = []; let MLAY = '';
const hmOf = (min) => `${String(Math.floor(min / 60)).padStart(2, '0')}:${String(min % 60).padStart(2, '0')}`;
const bxlNow = () => { const p = Object.fromEntries(new Intl.DateTimeFormat('en-GB', { timeZone: 'Europe/Brussels', year: 'numeric', month: '2-digit', day: '2-digit', hour: '2-digit', minute: '2-digit', hourCycle: 'h23' }).formatToParts(new Date()).map((x) => [x.type, x.value])); return { day: `${p.year}-${p.month}-${p.day}`, min: Number(p.hour) * 60 + Number(p.minute) }; };
function seedMine(o) {
  // De blokken zelf liggen vast (zoals echte openingsuren); alleen de reservaties zijn telkens nieuw (?fresh=1: ook nieuwe blokken).
  if (o.ended) {
    const { day, min } = bxlNow();
    // Vroeg op de dag korter: 25 min geleden begonnen, 16 min voorbij (nog altijd langer dan 15 min geleden).
    const lay = min >= 115 ? [[-110, -20], [-20, 40], [40, 100]] : [[-25, -16], [-16, 40], [40, 100]];
    if (min + lay[0][0] < 5 || min + 105 >= 1440) return null;
    MSLOTS = lay.map(([a, b], i) => ({ id: 801 + i, day, startTime: hmOf(min + a) + ':00', endTime: hmOf(min + b) + ':00', startsAt: bxlIso(day, hmOf(min + a)), endsAt: bxlIso(day, hmOf(min + b)), reservableFrom: null }));
    MLAY = 'ended';
  } else if (o.day === 'tomorrow') {
    MLAY = '';
    if (MSLOTS[0]?.day !== TOMORROW) MSLOTS = [['10:00', '12:00'], ['12:00', '14:00'], ['15:00', '16:00']].map(([a, b], i) => ({ id: 801 + i, day: TOMORROW, startTime: a + ':00', endTime: b + ':00', startsAt: bxlIso(TOMORROW, a), endsAt: bxlIso(TOMORROW, b), reservableFrom: null }));
  } else if (!MSLOTS.length || o.fresh || MSLOTS[0].day === TOMORROW || MLAY) {
    MLAY = '';
    const { day, min } = bxlNow();
    // Ruim: 20 min geleden begonnen, blokken van een uur; laat op de avond korter. Te dicht bij middernacht: niets.
    const lay = min + 195 < 1440 ? [[-20, 40], [40, 100], [130, 190]] : [[-20, 10], [10, 20], [30, 40]];
    if (min < 25 || min + lay[2][1] + 5 >= 1440) return null;
    MSLOTS = lay.map(([a, b], i) => ({ id: 801 + i, day, startTime: hmOf(min + a) + ':00', endTime: hmOf(min + b) + ':00', startsAt: bxlIso(day, hmOf(min + a)), endsAt: bxlIso(day, hmOf(min + b)), reservableFrom: null }));
  }
  for (const s of MSLOTS) OCC[s.id] ||= [10, 0];
  const day = MSLOTS[0].day;
  const created = o.created === 'now' ? Date.now() : o.created && Number.isFinite(Number(o.created)) ? Date.now() + Number(o.created) : Date.now() - 86400e3;
  const zones = o.zones ? o.zones.split(',').map(Number) : [152, 152, 150];
  MINE = o.none ? [] : MSLOTS.map((s, i) => ({
    id: crypto.randomUUID(), state: o.ended && i === 0 ? 'Present' : 'Created', day,
    startTime: i === 2 ? s.startTime.slice(0, 5) : s.startTime, endTime: i === 2 ? s.endTime.slice(0, 5) : s.endTime, // met en zonder seconden
    zoneId: zones[i], openingTimeId: s.id, seatNumber: 10 + i, createdAt: new Date(created).toISOString(), updatedAt: null,
    group: [{ profileId: ME, name: 'Test Persoon', isRequester: true, state: 'Created' }, ...(o.buddy && i < 2 ? [{ profileId: 'f1', name: 'Test Vriend', isRequester: false, state: 'Created' }] : [])],
    _start: Date.parse(s.startsAt), _end: Date.parse(s.endsAt), _created: created,
  }));
  return { rows: MINE.map(mineOut), slots: MSLOTS, short: Date.parse(MSLOTS[0].endsAt) - Date.parse(MSLOTS[0].startsAt) < 3600e3 };
}
// Een rij voor een blok 801–803 dat via een aanvraag (Vrije plaatsen) gereserveerd werd: zoals /seedmine.
function resOut(r) {
  const s = MSLOTS.find((x) => x.id === r.openingTimeId);
  const z = ALLZONES.find((x) => x.id === r.zoneId);
  return { id: r.id, state: r.state, day: r.day, openingTimeId: r.openingTimeId, startTime: s.startTime, endTime: s.endTime, zoneId: r.zoneId, zone: z ? { ...z } : undefined,
    seatNumber: r.state === 'Created' ? 20 + (r.openingTimeId % 10) : null, createdAt: new Date(r.made).toISOString(), updatedAt: null,
    location: { id: 70, name: 'Mock Bibliotheek', city: 'Gent' }, group: [{ profileId: ME, name: 'Test Persoon', isRequester: true, state: r.state }] };
}
function mineOut(r) {
  const z = ALLZONES.find((x) => x.id === r.zoneId);
  const o = { ...r, zone: z ? { ...z } : undefined, location: { id: 70, name: 'Mock Bibliotheek', city: 'Gent' } };
  for (const k of Object.keys(o)) if (k.startsWith('_')) delete o[k];
  if (flag('noloc')) { delete o.location; if (o.zone) delete o.zone.locationId; }
  if (flag('notimes')) { delete o.startTime; delete o.endTime; delete o.createdAt; }
  return o;
}
// Gemiste check-in: per reeks aaneensluitende Created/Present-blokken, volgens de zone van het eerste blok.
function flipAbsent() {
  const placed = MINE.filter((r) => r.state === 'Created' || r.state === 'Present').sort((a, b) => a._start - b._start);
  const chains = [];
  for (const r of placed) { const c = chains[chains.length - 1]; const p = c && c[c.length - 1]; if (p && p.day === r.day && p._end === r._start) c.push(r); else chains.push([r]); }
  for (const c of chains) {
    if (c.some((r) => r.state === 'Present')) continue;
    const z = ALLZONES.find((x) => x.id === c[0].zoneId);
    if (!z || !z.isReservationScannable || !z.reservationScanPeriodEnd) continue;
    if (Date.now() >= Math.max(c[0]._start, c[0]._created) + z.reservationScanPeriodEnd[0] * 1000) for (const r of c) r.state = 'Absent';
  }
}
// Grondplan: twee verdiepingen. Tafel E is een L-vorm (hol), de afgeschafte zone 36 ligt er ook op.
const rect = (x, y, w, h) => [[x, y], [x + w, y], [x + w, y + h], [x, y + h]];
const PLANS = [
  { id: 5, locationId: 70, name: 'Gelijkvloers', width: 400, height: 220, areas: [
    { zoneId: 150, points: rect(30, 40, 90, 50) }, { zoneId: 151, points: rect(140, 40, 90, 50) }, { zoneId: 152, points: rect(250, 40, 120, 50) },
    { zoneId: 36, points: rect(30, 120, 200, 70) },
  ] },
  { id: 6, locationId: 70, name: '1e verdieping', width: 300, height: 300, areas: [
    { zoneId: 153, points: rect(30, 30, 110, 60) }, { zoneId: 154, points: [[160, 30], [270, 30], [270, 270], [200, 270], [200, 100], [160, 100]] },
  ] },
];
const planSvg = (pl) => `<svg xmlns="http://www.w3.org/2000/svg" width="${pl.width}mm" height="${pl.height}mm" viewBox="0 0 ${pl.width} ${pl.height}">`
  + `<g fill="none" stroke="#000" stroke-width="2"><path d="M 10,10 H ${pl.width - 10} V ${pl.height - 10} H ${pl.width / 2 + 20} M ${pl.width / 2 - 20},${pl.height - 10} H 10 Z"/></g>`
  + `<text x="${pl.width / 2}" y="${pl.height - 16}" font-size="10" text-anchor="middle">Ingang</text></svg>`;
const REAL = process.env.MOCK_PLAN_LOC;
const proxy = async (resp, path) => {
  const r = await fetch('https://blokmap.com/api' + path, { headers: { 'User-Agent': 'Mozilla/5.0' } });
  resp.writeHead(r.status, { 'Content-Type': r.headers.get('content-type') || 'application/json' });
  resp.end(Buffer.from(await r.arrayBuffer()));
};
const zoneReqs = []; // zonePreferences van elke aanvraag na het openingsuur
let noZoneField = 0;
const ME = 'me-1';
let access = { tok: 'A1', exp: Date.now() + (SCEN === 'expired' ? 8_000 : 20_000) }; // verloopt snel → test refresh
let refresh = 'R1';
const issued = new Set(['R1']);
let n = 1;
const res = []; // reservaties
let posts = 0, refreshes = 0, reused = 0, requeues = 0, authFails = 0, mixed = 0, loginMode = 'ok';
const postIds = []; // de blokken van elke aanvraag ("901+902")
const deletes = [], delAt = [], delBodies = [], delTypes = []; let delUnauth = 0, resReads = 0, reqs = 0, authReqs = 0; // DELETE /reservations en lezingen van de lijst
const stats = () => ({ posts, postIds, refreshes, reused, requeues, mixed, zoneReqs, noZoneField, res: res.map((r) => `${r.openingTimeId}:${r.state}`), deletes, delAt, delBodies, delTypes, delUnauth, resReads, reqs, authReqs, flags: [...FLAGS], mine: MINE.map((r) => `${r.openingTimeId}:${r.state}`) });

function cookies(req) { const o = {}; for (const p of (req.headers.cookie || '').split(';')) { const i = p.indexOf('='); if (i > 0) o[p.slice(0, i).trim()] = p.slice(i + 1).trim(); } return o; }
function authed(req) { const c = cookies(req); return c.blokmap_access_token === access.tok && Date.now() < access.exp; }
function j(resp, st, body, extra = {}) { resp.writeHead(st, { 'Content-Type': 'application/json', ...(SCEN === 'skew' ? { Date: new Date(Date.now() + 3000).toUTCString() } : {}), ...extra }); resp.end(body === undefined ? '' : JSON.stringify(body)); }
const err = (resp, st, code, info) => j(resp, st, { blokmapCode: code, message: code, statusCode: st, ...(info ? { info } : {}) });

setInterval(() => { // loting
  if (Date.now() >= DRAW()) for (const r of res) if (r.state === 'Queued') r.state = r.openingTimeId === 104 && SCEN !== 'simple' ? 'Rejected' : 'Created';
  for (const r of res) if (r.state === 'Pending' && Date.now() - r.t > 3000) r.state = 'Created';
}, 250);

http.createServer(async (req, resp) => {
  let body = ''; for await (const ch of req) body += ch;
  if (SCEN === 'netdown' && Date.now() > T0 - 32_000 && Date.now() < T0 - 3_000 && !req.url.startsWith('/stats')) return req.socket.destroy();
  if (SCEN === 'expired' && req.url.includes('token/refresh')) { resp.writeHead(302, { Location: '/x' }); return resp.end(); }
  const u = new URL(req.url, 'http://x');
  const p = u.pathname;
  if (p.startsWith('/api/') || p.startsWith('/auth/')) { reqs++; if (/blokmap_(access|refresh)_token=/.test(req.headers.cookie || '')) authReqs++; }
  if (p === '/stats') return j(resp, 200, stats());
  if (p === '/setscen') { SCEN = u.searchParams.get('s') || SCEN; return j(resp, 200, { SCEN }); }
  if (p === '/setfree') {
    const id = Number(u.searchParams.get('id')); const o = OCC[id]; if (!o) return j(resp, 404, {});
    o[1] = Math.max(0, o[0] - Number(u.searchParams.get('n') || 0));
    if (u.searchParams.get('race')) RACE.add(id); else RACE.delete(id);
    return j(resp, 200, { id, seats: o[0], occ: o[1] });
  }
  if (p === '/seedres') { const id = Number(u.searchParams.get('id')); res.push({ id: `seed-${id}`, openingTimeId: id, day: TOMORROW, state: 'Created', t: Date.now(), made: 0 }); return j(resp, 200, { ok: true }); }
  if (p === '/seedmine') { const sp = (k) => u.searchParams.get(k); const out = seedMine({ created: sp('created'), buddy: sp('buddy'), fresh: sp('fresh'), zones: sp('zones'), day: sp('day'), none: sp('none'), ended: sp('ended') }); return out ? j(resp, 200, out) : j(resp, 409, { error: 'te dicht bij middernacht' }); }
  if (p === '/setflag') { const f = u.searchParams.get('f'); if (u.searchParams.get('on') === '0') FLAGS.delete(f); else FLAGS.add(f); return j(resp, 200, { flags: [...FLAGS] }); }
  if (p === '/setstate') { const r = [...MINE, ...res].find((x) => x.id === u.searchParams.get('id')); if (!r) return j(resp, 404, {}); r.state = u.searchParams.get('state'); return j(resp, 200, { id: r.id, state: r.state }); }
  if (p === '/setzone') {
    const z = ALLZONES.find((x) => x.id === Number(u.searchParams.get('id'))); if (!z) return j(resp, 404, {});
    const sc = u.searchParams.get('scannable'); if (sc === 'none') delete z.isReservationScannable; else if (sc !== null) z.isReservationScannable = sc === '1' || sc === 'true';
    for (const [k, f] of [['scanEnd', 'reservationScanPeriodEnd'], ['scanStart', 'reservationScanPeriodStart']]) { const v = u.searchParams.get(k); if (v === 'none') delete z[f]; else if (v !== null) z[f] = [Number(v), 0]; }
    return j(resp, 200, z);
  }
  if (p === '/auth/api/token/refresh' && req.method === 'POST') {
    if (SCEN === 'auth5xx' && authFails < 2) { authFails++; return j(resp, 503, { message: 'druk' }); }
    const c = cookies(req);
    if (c.blokmap_refresh_token !== refresh) { if (issued.has(c.blokmap_refresh_token)) reused++; resp.writeHead(302, { Location: '/auth/sso?statusCode=401&blokmapCode=InvalidRefreshToken' }); return resp.end(); }
    n++; refreshes++;
    access = { tok: 'A' + n, exp: Date.now() + 20_000 }; refresh = 'R' + n; issued.add(refresh);
    return j(resp, 200, {}, { 'Set-Cookie': [`blokmap_access_token=${access.tok}; Path=/; HttpOnly`, `blokmap_refresh_token=${refresh}; Path=/; HttpOnly`] });
  }
  if (p === '/login') { resp.writeHead(200, { 'Content-Type': 'text/html' }); return resp.end('<h1>Nep-Blokmap login</h1><button id=b onclick="setTimeout(()=>location.href=&quot;/loggedin&quot;,300)">Inloggen</button>'); }
  if (p === '/loggedin') { resp.writeHead(200, { 'Content-Type': 'text/html', 'Set-Cookie': [`blokmap_access_token=${access.tok}; Path=/; HttpOnly; Max-Age=600`, `blokmap_refresh_token=${refresh}; Path=/; HttpOnly; Max-Age=604800`] }); return resp.end('<h1>Ingelogd</h1>'); }
  if (p === '/setlogin') { loginMode = u.searchParams.get('mode'); return j(resp, 200, { loginMode }); }
  if (p === '/autologin') { // echte login geeft altijd een nieuw paar tokens
    if (loginMode !== 'ok') { resp.writeHead(200, { 'Content-Type': 'text/html' }); return resp.end('<h1>Login-pagina (niet ingelogd)</h1>'); }
    n++; access = { tok: 'A' + n, exp: Date.now() + 20_000 }; refresh = 'R' + n; issued.add(refresh);
    resp.writeHead(200, { 'Content-Type': 'text/html', 'Set-Cookie': [`blokmap_access_token=${access.tok}; Path=/; HttpOnly; Max-Age=600`, `blokmap_refresh_token=${refresh}; Path=/; HttpOnly; Max-Age=604800`] }); return resp.end('<h1>Ingelogd (auto)</h1>');
  }
  if (p === '/nologin') { resp.writeHead(200, { 'Content-Type': 'text/html' }); return resp.end('<h1>Niet ingelogd</h1>'); }
  if (!p.startsWith('/api/')) return j(resp, 404, {});
  const q = p.slice(4);
  const degraded = SCEN === 'degraded';
  if (q === '/locations/70') return degraded ? j(resp, 500, { message: 'stuk' }) : j(resp, 200, { id: 70, name: 'Mock Bibliotheek', city: 'Gent', waitingRoomPeriod: [WR, 0] });
  if (q === '/locations/search') return j(resp, 200, { data: [{ id: 74, name: 'Andere Bib', city: 'Gent' }] });
  if (q === '/locations/70/opening-times') {
    if (degraded) return j(resp, 500, { message: 'stuk' });
    const wk = u.searchParams.get('inWeekOf');
    let list = wk === today ? [OPEN, ...SLOTS] : SLOTS;
    if (wk && monday(wk) === monday(TOMORROW)) list = [...WSLOTS, ...list];
    if (wk && MSLOTS.length && monday(wk) === monday(MSLOTS[0].day)) list = [...MSLOTS, ...list];
    // Zoals de echte site: de bezetting alleen met openingTimeStatsIncludes[]=stats (met de haakjes).
    return j(resp, 200, u.searchParams.getAll('openingTimeStatsIncludes[]').includes('stats') ? list.map(withStats) : list);
  }
  if (REAL && (q === '/locations/70/zones' || q.startsWith('/locations/70/ground-plans'))) return proxy(resp, q.replace('/locations/70', `/locations/${REAL}`));
  if (q === '/locations/70/zones') return degraded || flag('zonefail') ? j(resp, 500, { message: 'stuk' }) : j(resp, 200, zonesNow());
  if (q === '/locations/70/ground-plans') return j(resp, 200, PLANS);
  const gp = q.match(/^\/locations\/70\/ground-plans\/(\d+)\/svg$/);
  if (gp) { const pl = PLANS.find((x) => x.id === Number(gp[1])); if (!pl) return err(resp, 404, 'NotFound'); resp.writeHead(200, { 'Content-Type': 'image/svg+xml' }); return resp.end(planSvg(pl)); }
  if (q === '/reservations' && req.method === 'DELETE') { // annuleren, zoals de site: body = JSON-lijst van ids
    if (!cookies(req).blokmap_access_token) { delUnauth++; return err(resp, 401, 'MissingAccessToken'); }
    if (!authed(req) || FLAGS.delete('del401')) { access.exp = Math.min(access.exp, Date.now()); delUnauth++; return err(resp, 401, 'InvalidAccessToken'); }
    let ids; try { ids = JSON.parse(body); } catch { ids = undefined; }
    deletes.push(ids === undefined ? body : ids); delAt.push(Date.now()); delBodies.push(body); delTypes.push(req.headers['content-type'] || '');
    if (!Array.isArray(ids) || ids.some((x) => typeof x !== 'string')) return err(resp, 422, 'InvalidData');
    if (flag('delfail')) return j(resp, 500, { message: 'boom' });
    if (!flag('delkeep')) for (const arr of [MINE, res]) for (let i = arr.length - 1; i >= 0; i--) if (ids.includes(arr[i].id)) arr.splice(i, 1);
    if (flag('del200')) return j(resp, 200, { deleted: ids.length });
    resp.writeHead(204); return resp.end();
  }
  if (!authed(req)) return err(resp, 401, 'InvalidAccessToken');
  if (q === '/auth/me') return degraded ? j(resp, 500, { message: 'stuk' }) : j(resp, 200, { id: ME, username: 'tester', firstName: (process.env.MOCK_NAME || 'Test').split(' ')[0], lastName: process.env.MOCK_NAME ? process.env.MOCK_NAME.split(' ').slice(1).join(' ') : 'Persoon' });
  if (q === `/profiles/${ME}/friends`) {
    const names = ['Vriend', 'Janssens', 'Peeters', 'Maes', 'Jacobs', 'Mertens', 'Willems', 'Claes'];
    const n = Math.max(0, Number(process.env.MOCK_FRIENDS || 1));
    return j(resp, 200, Array.from({ length: n }, (_, i) => ({ id: 'f' + (i + 1), firstName: i ? ['Lotte', 'Arne', 'Noor', 'Wout', 'Ella', 'Milan', 'Fien'][(i - 1) % 7] : 'Test', lastName: names[i % names.length], acceptedAt: '2026-01-01' })));
  }
  if (q === `/profiles/${ME}/reservations`) {
    resReads++;
    if (FLAGS.has('resfail')) return j(resp, 500, { message: 'stuk' });
    if (degraded && Date.now() < T0 + 6000) return j(resp, 500, { message: 'stuk' });
    flipAbsent();
    const wk = u.searchParams.get('inWeekOf');
    const inWk = (r) => !wk || !r.day || monday(r.day) === monday(wk);
    const visible = res.filter((r) => (SCEN !== 'asyncvis' || Date.now() - r.made > 8000) && (!r.m || inWk(r))); // alleen de rijen zoals de echte site (de motor-tests blijven zoals ze waren)
    return j(resp, 200, [...visible.map((r) => r.m ? resOut(r) : ({ ...r, zone: { name: { nl: r.zoneName || 'Tafel ' + 'ABCDE'[r.openingTimeId % 5] } }, seatNumber: r.state === 'Created' ? r.openingTimeId % 10 : null })), ...MINE.filter(inWk).map(mineOut)]);
  }
  if (q === '/reservations/requeue' && req.method === 'POST') {
    requeues++;
    const ids = JSON.parse(body || '[]');
    const hit = res.filter((r) => ids.includes(r.id) && r.state === 'Rejected');
    if (!hit.length) return err(resp, 404, 'NotFound', 'Reservations not found');
    if (SCEN === 'norequeue') return err(resp, 422, 'ReservationNotRequeueable');
    for (const r of hit) { r.state = 'Pending'; r.t = Date.now(); }
    return j(resp, 200, hit);
  }
  if (q === `/locations/70/reservations/${ME}` && req.method === 'POST') {
    posts++;
    const b = JSON.parse(body || '{}');
    const ids = (b.reservations || []).map((x) => x.openingTimeId);
    postIds.push(ids.join('+'));
    const ALL = [...SLOTS, ...WSLOTS, ...MSLOTS];
    for (const id of ids) if (!ALL.some((s) => s.id === id)) return err(resp, 422, 'NotFound');
    const reqDays = new Set(ids.map((id) => ALL.find((s) => s.id === id).day));
    const isOpen = ids.every((id) => [...WSLOTS, ...MSLOTS].some((s) => s.id === id)); // al open (vrije plaatsen)
    if (reqDays.size !== 1) { mixed++; return err(resp, 422, 'MockMeerdereDagenInEenAanvraag'); } // de site stuurt één dag per aanvraag
    // Zoals de echte server: eerst de vorm van de aanvraag, dan pas het openingsuur.
    const zp = b.zonePreferences;
    if (zp === undefined) noZoneField++;
    else if (!Array.isArray(zp) || zp.some((x) => !Number.isInteger(x))) { resp.writeHead(422, { 'Content-Type': 'text/plain' }); return resp.end('Failed to deserialize the JSON body into the target type: zonePreferences: invalid type'); }
    if (!isOpen && Date.now() < T0REAL()) return err(resp, 422, 'OpeningTimeNotReservableYet', { reservableFrom: new Date(T0REAL()).toISOString() });
    zoneReqs.push((zp || []).join(','));
    if (zp?.length) {
      if (SCEN === 'zonebad') return err(resp, 422, 'ZonePreferenceInvalid');
      if (SCEN === 'zonetext') { resp.writeHead(422, { 'Content-Type': 'text/plain' }); return resp.end('zone preferences are not accepted'); }
      if (zp.length > 6 || new Set(zp).size !== zp.length) return err(resp, 422, 'ZonePreferenceInvalid');
      if (zp.some((id) => !zonesNow().some((z) => z.id === id && !z.activeUntil))) return err(resp, 422, 'ZoneNotFound');
    }
    if (isOpen) {
      const active = res.filter((r) => ['Pending', 'Queued', 'Created'].includes(r.state));
      if (ids.some((id) => active.some((r) => r.openingTimeId === id))) return err(resp, 422, 'ReservationDuplicate');
      for (const id of ids) if (RACE.has(id)) { RACE.delete(id); OCC[id][1] = OCC[id][0]; return err(resp, 422, 'OpeningTimeFull'); }
      if (ids.some((id) => OCC[id][1] >= OCC[id][0])) return err(resp, 422, 'OpeningTimeFull');
      for (const id of ids) OCC[id][1]++;
      const made = ids.map((id) => {
        const m = MSLOTS.find((s) => s.id === id); // blokken 801–803: een rij zoals de echte site (UUID, zone, uren)
        if (m) return { id: crypto.randomUUID(), openingTimeId: id, day: m.day, state: 'Pending', t: Date.now(), made: Date.now(), m: true, zoneId: zp?.length ? zp[0] : 152 };
        return { id: `r${res.length + 1}-${id}`, openingTimeId: id, day: TOMORROW, state: 'Pending', t: Date.now(), made: Date.now(), zoneName: zp?.length ? ALLZONES.find((z) => z.id === zp[0]).name.nl : undefined };
      });
      res.push(...made);
      return j(resp, 201, made);
    }
    if (SCEN === 'full' && posts === 2) return j(resp, 500, { message: 'boom' });          // eerste echte poging: serverfout
    if (SCEN === 'full' && ids.length > 3) return err(resp, 422, 'ReservationTooLong');      // test opsplitsen
    if (SCEN === 'allfull') return err(resp, 422, 'Full');
    if (SCEN === 'onefull' && ids.includes(103)) return err(resp, 422, 'Full');
    if (SCEN === 'multifull' && ids.some((id) => id > 200 && id < 300)) return err(resp, 422, 'Full');
    if (b.friendIds?.length) return err(resp, 422, 'FriendReservationDuplicate');
    const active = res.filter((r) => ['Pending', 'Queued', 'Created'].includes(r.state));
    if (ids.some((id) => active.some((r) => r.openingTimeId === id))) return err(resp, 422, 'ReservationDuplicate');
    const created = ids.map((id) => ({ id: `r${res.length + 1}-${id}`, openingTimeId: id, day: [...reqDays][0], state: Date.now() < DRAW() ? 'Queued' : 'Pending', t: Date.now(), made: Date.now(), zoneName: zp?.length ? ALLZONES.find((z) => z.id === zp[0]).name.nl : undefined }));
    res.push(...created);
    return j(resp, 201, created);
  }
  return err(resp, 404, 'NotFound');
}).listen(Number(process.env.MOCK_PORT || 47123), '127.0.0.1', () => console.log(`mock klaar op ${process.env.MOCK_PORT || 47123}, T0 over ${LEAD}s, dag ${DAY}`));
