// Test "Mijn reservaties" (lezen en annuleren) tegen de nagebootste Blokmap, via de pipe van de app (zonder venster).
//  1. de lijst: reeksen (twee aansluitende blokken + één na een pauze) met het juiste check-in-venster
//  2. annuleren wordt geweigerd zonder DELETE: lege lijst, onbekende id, één onbekende id tussen goede
//  3. één blok annuleren: precies één DELETE, body = JSON-lijst van id-teksten; blok niet opnieuw te boeken
//  4. "Ik vertrek vroeger": ingecheckt in het eerste blok, alleen het latere blok weg
//  5. een hele reeks annuleren; ook na een 401 (sessie verversen en opnieuw sturen)
//  6. delfail / delkeep geven een duidelijke fout, del200 werkt
//  7. gemiste check-in: de hele reeks Absent, en die kan je nog annuleren
//  8. terugvallen: zonder location (via de openingsuren van een bekende locatie), zonder uren en createdAt
//  9. ingecheckt in een blok dat al voorbij is: één reeks met alle blokken; een afwezig blok ervoor: niet vrij te geven
// 10. uitloggen zet de Incheckwacht uit; uitgelogd geeft geen lijst
// Gebruik: node test/mine-test.cjs   of   APP_EXE="...exe" node test/mine-test.cjs
'use strict';
const { spawn } = require('node:child_process');
const path = require('node:path'); const fs = require('node:fs'); const os = require('node:os');
const { EXE, makeCall, waitReady } = require('./client.cjs');
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const MP = 48600 + Math.floor(Math.random() * 90);
const data = fs.mkdtempSync(path.join(os.tmpdir(), 'bmmine-'));
const TASK = 'BlokmapReserverenTESTM'; // er wordt geen taak gepland; de naam houdt de echte taak buiten schot
const mock = spawn(process.execPath, [path.join(__dirname, 'mock.cjs')], { env: { ...process.env, MOCK_PORT: MP, MOCK_SCEN: 'simple', MOCK_LEAD: '3600' }, stdio: 'ignore' });
const env = { ...process.env, BLOKMAP_API: `http://127.0.0.1:${MP}/api`, BLOKMAP_AUTH: `http://127.0.0.1:${MP}/auth/api`, BLOKMAP_DATA: data, BLOKMAP_TASK: TASK, BLOKMAP_NO_WINDOW: '1', BLOKMAP_NO_TOAST: '1' };
let app;
function done(code, msg) {
  console.log(msg);
  if (code) { try { console.log(fs.readFileSync(path.join(data, 'log.txt'), 'utf8')); } catch {} }
  try { app?.kill(); } catch {} try { mock.kill(); } catch {}
  try { fs.rmSync(data, { recursive: true, force: true }); } catch {}
  process.exit(code);
}
setTimeout(() => done(1, '❌ timeout'), 150_000);
const ok = (c, m) => { if (!c) done(1, '❌ ' + m); console.log('✔ ' + m); };
const mockGet = async (p) => (await fetch(`http://127.0.0.1:${MP}${p}`)).json();
const guardFile = () => JSON.parse(fs.readFileSync(path.join(data, 'incheckwacht.json'), 'utf8'));
(async () => {
  await sleep(600);
  fs.writeFileSync(path.join(data, 'cookies.txt'), 'blokmap_access_token=A1; blokmap_refresh_token=R1\n');
  let seed = await mockGet('/seedmine');
  if (!seed.rows) done(1, '❌ te dicht bij middernacht: de test zet blokken van vandaag klaar. Probeer na 00:25 opnieuw.');
  app = spawn(EXE, [], { env, stdio: 'ignore' });
  await waitReady(data);
  const call = makeCall(data);
  const stats = () => mockGet('/stats');
  const list = async (what = 'lijst') => { const r = await call('/api/reservations'); if (!r.ok) done(1, `❌ ${what}: ${r.error}`); return r; };
  const cancel = (ids) => call('/api/reservations/cancel', { ids });
  const ids = (s) => s.blocks.map((b) => b.id).join();
  let [B1, B2, B3] = seed.rows.map((r) => r.id);
  const startOf = (i) => Date.parse(seed.slots[i].startsAt);
  const day = seed.slots[0].day;
  console.log(`blokken van vandaag: ${seed.slots.map((s) => `${s.startTime.slice(0, 5)}–${s.endTime.slice(0, 5)}`).join(', ')}${seed.short ? ' (korte versie: laat op de avond)' : ''}`);

  // Een bekende locatie (voor de terugval via de openingsuren): een planning bewaren, zonder iets te plannen.
  const days = await call('/api/days?loc=70');
  const cfg = await call('/api/config', { loc: 70, day: days.days[0].day, slotIds: [days.days[0].slots[0].id] });
  ok(cfg.ok && cfg.cfg.locName === 'Mock Bibliotheek', 'planning bewaard (de app kent locatie 70)');

  // 1. De lijst
  const r0 = (await stats()).resReads;
  let L = await list();
  ok((await stats()).resReads - r0 === 2, 'één lezing = twee oproepen (deze en volgende week)');
  ok(L.series.length === 2 && ids(L.series[0]) === [B1, B2].join() && ids(L.series[1]) === B3, 'twee reeksen: 801+802 (sluiten aan) en 803 (na een pauze)');
  let [s1, s2] = L.series;
  ok(s1.kind === 'placed' && s1.key === `${day}|70|${seed.slots[0].startTime.slice(0, 5)}`, `sleutel ${s1.key}`);
  ok(s1.checkin.kind === 'window' && s1.checkin.opens === startOf(0) - 1800e3 && s1.checkin.closes === startOf(0) + 1800e3, 'reeks 1 (Tafel C): inchecken van 30 min voor tot 30 min na de start van het eerste blok');
  ok(s2.checkin.kind === 'window' && s2.checkin.opens === startOf(2) - 1800e3 && s2.checkin.closes === startOf(2) + 1200e3, 'reeks 2 (Tafel A): sluit 20 min na de start');
  ok(s1.guardable && s1.anchorSure && s1.locId === 70 && s1.locName === 'Mock Bibliotheek' && s1.buddies.length === 0, 'reeks 1: locatie gekend, geen buddies, vrij te geven');
  const b = s1.blocks[0];
  ok(b.zoneName === 'Tafel C' && b.seat === '10' && b.slotId === 801 && b.startTime === seed.slots[0].startTime.slice(0, 5) && b.startsAt === startOf(0), 'blok: zone, plaats, openingsblok en uren kloppen (ook met seconden in de uren)');
  ok(s2.blocks[0].endsAt === Date.parse(seed.slots[2].endsAt), 'blok zonder seconden in de uren: einde klopt');
  ok(typeof L.serverNow === 'number' && Math.abs(L.serverNow - Date.now()) < 5000, 'de klok van Blokmap (Date-header) komt mee');

  // 2. Weigeren zonder DELETE
  const d0 = (await stats()).deletes.length;
  let c = await cancel(['00000000-0000-4000-8000-000000000000']);
  ok(!c.ok && c.error === 'Die reservatie bestaat niet meer.', `onbekende id geweigerd: "${c.error}"`);
  c = await cancel([]);
  ok(!c.ok && /minstens één/.test(c.error), `lege lijst geweigerd: "${c.error}"`);
  c = await cancel([B3, 'nep']);
  ok(!c.ok && c.error === 'Die reservatie bestaat niet meer.', 'één onbekende id tussen goede: alles geweigerd');
  let st = await stats();
  ok(st.deletes.length === d0 && st.delUnauth === 0, 'geen enkele DELETE verstuurd');

  // 3. Eén blok annuleren
  c = await cancel([B3]);
  ok(c.ok && c.gone === 1 && c.left.length === 0, 'blok 803 geannuleerd');
  st = await stats();
  ok(st.deletes.length === 1 && JSON.stringify(st.deletes[0]) === JSON.stringify([B3]), 'precies één DELETE, met precies die id');
  ok(st.delBodies[0] === JSON.stringify([B3]) && /application\/json/.test(st.delTypes[0]), `body is een JSON-lijst van id-teksten (${st.delBodies[0].slice(0, 14)}…, ${st.delTypes[0]})`);
  L = await list();
  ok(L.series.length === 1 && ids(L.series[0]) === [B1, B2].join(), 'de lijst toont alleen nog reeks 1');
  let g = guardFile();
  ok(g.norebook.some((n) => n.day === day && n.slot === 803 && n.until === Date.parse(seed.slots[2].endsAt)), 'blok 803 mag "Vrije plaatsen" niet opnieuw boeken (tot het einde van het blok)');
  ok(g.mode === 'off' && g.seen[B1] > 0, 'incheckwacht.json: uit, en "eerst gezien" bijgehouden');

  // 4. Ik vertrek vroeger
  await mockGet(`/setstate?id=${B1}&state=Present`);
  L = await list();
  ok(L.series[0].checkin.kind === 'done' && !L.series[0].guardable, 'ingecheckt in het eerste blok: check-in "done", niets vrij te geven');
  c = await cancel([B2]);
  ok(c.ok && c.gone === 1, 'vroeger vertrekken: het latere blok geannuleerd');
  L = await list();
  ok(L.series.length === 1 && ids(L.series[0]) === B1 && L.series[0].blocks[0].state === 'Present', 'het lopende blok blijft staan (Present)');
  ok(JSON.stringify((await stats()).deletes.at(-1)) === JSON.stringify([B2]), 'DELETE alleen met het latere blok');

  // 5. Een hele reeks, ook na een 401
  seed = await mockGet('/seedmine');
  [B1, B2, B3] = seed.rows.map((r) => r.id);
  await list();
  const before = await stats();
  await mockGet('/setflag?f=del401');
  c = await cancel([B1, B2]);
  ok(c.ok && c.gone === 2, 'hele reeks geannuleerd');
  st = await stats();
  ok(st.delUnauth === before.delUnauth + 1 && st.refreshes === before.refreshes + 1 && st.deletes.length === before.deletes.length + 1, 'na een 401: sessie ververst en de DELETE één keer opnieuw verstuurd');
  ok(JSON.stringify(st.deletes.at(-1)) === JSON.stringify([B1, B2]), 'DELETE met beide ids van de reeks');
  L = await list();
  ok(L.series.length === 1 && ids(L.series[0]) === B3, 'alleen reeks 2 blijft over');

  // 6. Fouten van Blokmap
  const marks = JSON.stringify(guardFile().norebook);
  await mockGet('/setflag?f=delfail');
  let n = (await stats()).deletes.length;
  c = await cancel([B3]);
  ok(!c.ok && /Annuleren mislukt/.test(c.error) && /HTTP 500/.test(c.error), `serverfout: "${c.error}"`);
  ok((await stats()).deletes.length === n + 1, 'één DELETE, niet herhaald');
  ok(ids((await list()).series[0]) === B3, 'het blok staat er nog');
  await mockGet('/setflag?f=delfail&on=0');
  await mockGet('/setflag?f=delkeep');
  c = await cancel([B3]);
  ok(!c.ok && /niet \(helemaal\) gelukt/.test(c.error), `2xx maar niets weg: "${c.error}"`);
  ok(JSON.stringify(guardFile().norebook) === marks, 'wat niet weg is, wordt niet als vrijgegeven gemarkeerd');
  await mockGet('/setflag?f=delkeep&on=0');
  await mockGet('/setflag?f=del200');
  c = await cancel([B3]);
  ok(c.ok && c.gone === 1, '200 met JSON in plaats van 204: ook gelukt');
  await mockGet('/setflag?f=del200&on=0');
  L = await list();
  ok(L.series.length === 0, 'geen reservaties meer');

  // 7. Gemiste check-in
  seed = await mockGet('/seedmine');
  [B1, B2, B3] = seed.rows.map((r) => r.id);
  await mockGet('/setzone?id=152&scanEnd=60'); // de server laat reeks 1 nu vervallen (start + 60 s is voorbij)
  L = await list();
  ok(L.series.length === 2 && L.series[0].kind === 'missed' && ids(L.series[0]) === [B1, B2].join() && L.series[0].blocks.every((x) => x.state === 'Absent'), 'gemiste check-in: de hele reeks is Absent');
  ok(L.series[1].kind === 'placed' && L.series[0].checkin.kind === 'unknown' && !L.series[0].guardable, 'een gemiste reeks heeft geen venster en is niet vrij te geven; reeks 2 blijft');
  c = await cancel([B2]);
  ok(c.ok && c.gone === 1, 'een Absent blok dat nog niet voorbij is, kan je annuleren');
  await mockGet('/setzone?id=152&scanEnd=1800');

  // 8. Terugvallen
  await mockGet('/setflag?f=noloc');
  seed = await mockGet('/seedmine');
  [B1, B2, B3] = seed.rows.map((r) => r.id);
  ok(!seed.rows[0].location && !seed.rows[0].zone.locationId, 'mock: rijen zonder location en zone.locationId');
  L = await list();
  [s1, s2] = L.series;
  ok(L.series.length === 2 && s1.locId === 70 && s2.locId === 70 && s1.locName === 'Mock Bibliotheek', 'zonder location: locatie 70 gevonden via de openingsuren, naam uit de planning');
  ok(s1.checkin.closes === startOf(0) + 1800e3 && s1.guardable && s1.key === `${day}|70|${seed.slots[0].startTime.slice(0, 5)}`, 'zelfde venster en sleutel als met location');
  await mockGet('/setflag?f=noloc&on=0');
  await mockGet('/setflag?f=notimes');
  seed = await mockGet('/seedmine');
  [B1, B2, B3] = seed.rows.map((r) => r.id);
  ok(!('startTime' in seed.rows[0]) && !('createdAt' in seed.rows[0]), 'mock: rijen zonder startTime/endTime/createdAt');
  const t1 = Date.now();
  L = await list();
  const t2 = Date.now();
  [s1, s2] = L.series;
  ok(L.series.length === 2 && ids(s1) === [B1, B2].join() && s1.blocks[0].startsAt === startOf(0) && s1.blocks[1].endsAt === Date.parse(seed.slots[1].endsAt), 'zonder uren: uren uit de openingsuren, reeksen kloppen nog');
  ok(s1.anchor >= t1 - 1500 && s1.anchor <= t2 + 1500 && !s1.anchorSure && s1.checkin.closes === s1.anchor + 1800e3, 'zonder createdAt, pas gezien na de start: venster vanaf "eerst gezien" (nooit vroeger), anker niet zeker');
  ok(s2.anchor === startOf(2) && s2.anchorSure && s2.checkin.closes === startOf(2) + 1200e3, 'zonder createdAt, gezien vóór de start: venster vanaf de start, anker zeker');
  await sleep(1100);
  const again = await list();
  ok(again.series[0].anchor === s1.anchor, '"eerst gezien" blijft bij een volgende lezing hetzelfde');
  await mockGet('/setflag?f=noloc');
  L = await list();
  ok(L.series.length === 2 && L.series.every((s) => s.locId === 70) && ids(L.series[0]) === [B1, B2].join(), 'zonder location én zonder uren: nog altijd een juiste lijst');
  await mockGet('/setflag?f=noloc&on=0');
  await mockGet('/setflag?f=notimes&on=0');

  // 9. Een reeks die al begon: het eerste blok (Present) is al meer dan 15 min voorbij, de twee volgende sluiten aan
  seed = await mockGet('/seedmine?ended=1');
  if (!seed.rows) console.log('⏭ 9 overgeslagen: te vroeg op de dag voor een blok dat al voorbij is (vóór 00:30)');
  else {
    [B1, B2, B3] = seed.rows.map((r) => r.id);
    L = await list();
    ok(L.series.length === 1 && ids(L.series[0]) === [B1, B2, B3].join() && L.series[0].checkin.kind === 'done' && !L.series[0].guardable, 'ingecheckt in een blok dat al voorbij is: één reeks met alle blokken, check-in "done"');
    await mockGet(`/setstate?id=${B1}&state=Absent`);
    L = await list();
    const p = L.series.find((x) => x.kind === 'placed');
    ok(p && ids(p) === [B2, B3].join() && p.doubtful && !p.guardable, 'een afwezig blok dat eindigt waar de reeks begint: de rest is niet vrij te geven');
    await mockGet(`/setstate?id=${B1}&state=Rejected`);
    L = await list();
    const r = L.series.find((x) => x.kind === 'placed');
    ok(L.series.length === 1 && r && ids(r) === [B2, B3].join() && r.doubtful && !r.guardable, 'ook een afgewezen blok ervoor (dat de lijst niet toont): niet vrij te geven');
  }

  // 10. Uitloggen
  g = guardFile();
  fs.writeFileSync(path.join(data, 'incheckwacht.json'), JSON.stringify({ ...g, mode: 'release', owner: 'me-1' }));
  ok((await call('/api/logout', {})).ok, 'uitgelogd');
  g = guardFile();
  ok(g.mode === 'off' && g.owner === 'me-1', 'uitloggen zet de Incheckwacht uit');
  const out = await call('/api/reservations');
  ok(!out.ok && /niet ingelogd/.test(out.error), `uitgelogd: geen lijst ("${out.error}")`);
  ok((await stats()).deletes.every((d) => Array.isArray(d) && d.length > 0 && d.every((x) => typeof x === 'string')), 'elke DELETE was een niet-lege lijst van id-teksten');
  done(0, '✅ mijn-reservaties-test geslaagd');
})().catch((e) => done(1, '❌ ' + e.stack));
