// Test "één app tegelijk": een tweede start (ook --auto, zoals de Windows-taak doet) moet zijn opdracht
// doorgeven aan de app die al draait en zelf stoppen. Er mogen nooit twee motoren met dezelfde login lopen.
// Gebruik: node test/lock-test.cjs   of   APP_EXE="...exe" node test/lock-test.cjs
'use strict';
const { spawn } = require('node:child_process');
const path = require('node:path'); const fs = require('node:fs'); const os = require('node:os');
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const MP = 48300 + Math.floor(Math.random() * 90);
const data = fs.mkdtempSync(path.join(os.tmpdir(), 'bmlock-'));
const LEAD = 30;
const mock = spawn(process.execPath, [path.join(__dirname, 'mock.cjs')], { env: { ...process.env, MOCK_PORT: MP, MOCK_SCEN: 'simple', MOCK_LEAD: String(LEAD), MOCK_WR: '8' }, stdio: 'ignore' });
const env = { ...process.env, BLOKMAP_API: `http://127.0.0.1:${MP}/api`, BLOKMAP_AUTH: `http://127.0.0.1:${MP}/auth/api`, BLOKMAP_DATA: data, BLOKMAP_TASK: 'BlokmapReserverenTEST', BLOKMAP_NO_WINDOW: '1' };
const start = (args) => spawn(process.env.APP_EXE || process.execPath, process.env.APP_EXE ? args : [path.join(__dirname, '..', 'main.cjs'), ...args], { env, stdio: 'ignore' });
const procs = [];
function done(code, msg) { console.log(msg); if (code) { try { console.log(fs.readFileSync(path.join(data, 'log.txt'), 'utf8')); } catch {} } for (const p of procs) { try { p.kill(); } catch {} } try { mock.kill(); } catch {} process.exit(code); }
setTimeout(() => done(1, '❌ timeout'), 120_000);
const exited = (p, ms) => new Promise((res) => { if (p.exitCode !== null) return res(true); const t = setTimeout(() => res(false), ms); p.on('exit', () => { clearTimeout(t); res(true); }); });
(async () => {
  await sleep(700);
  const today = new Date().toLocaleDateString('en-CA', { timeZone: 'Europe/Brussels' });
  const d = new Date(today + 'T12:00:00Z'); d.setUTCDate(d.getUTCDate() + 2);
  fs.writeFileSync(path.join(data, 'cookies.txt'), 'blokmap_access_token=A1; blokmap_refresh_token=R1\n');
  fs.writeFileSync(path.join(data, 'config.json'), JSON.stringify({ loc: 70, locName: 'Mock', day: d.toISOString().slice(0, 10), slotIds: [101, 102], slotLabels: ['09:00–10:30', '11:00–12:30'], friendIds: [], reservableFrom: new Date(Date.now() + (LEAD - 0.7) * 1000).toISOString(), waitingRoomSec: 8, profileId: 'me-1', savedAt: 1 }));
  // A: gewone app (zoals wanneer je het venster open liet)
  const A = start([]); procs.push(A);
  let inst = null;
  for (let i = 0; i < 60 && !inst; i++) { await sleep(250); try { const x = JSON.parse(fs.readFileSync(path.join(data, 'instance.json'), 'utf8')); if (x.pid === A.pid) inst = x; } catch {} }
  if (!inst) done(1, '❌ app A startte niet');
  const state = async () => (await fetch(`http://127.0.0.1:${inst.port}/api/state`, { headers: { 'x-token': inst.token } })).json();
  if ((await state()).engine.running) done(1, '❌ motor liep al zonder opdracht');
  // B en C tegelijk: twee starts van de taak op hetzelfde moment (hoofdstart + reservestart)
  const B = start(['--auto']); const C = start(['--auto']); procs.push(B, C);
  if (!(await exited(B, 25_000)) || !(await exited(C, 25_000))) done(1, '❌ tweede/derde start bleef zelf draaien (twee apps tegelijk!)');
  console.log('✔ tweede en derde start (--auto) stopten zelf');
  const st = await state();
  if (!st.engine.running) done(1, '❌ de open app nam de automatische start niet over');
  const starts = st.log.filter((l) => /^Start:/.test(l.msg)).length;
  if (starts !== 1) done(1, `❌ motor ${starts}x gestart i.p.v. 1x`);
  console.log('✔ de open app nam de start over en de motor loopt precies 1x');
  if (JSON.parse(fs.readFileSync(path.join(data, 'instance.json'), 'utf8')).pid !== A.pid) done(1, '❌ instance.json overschreven door een tweede app');
  // wachten tot klaar
  for (let i = 0; i < 160; i++) { await sleep(500); const s = await state(); if (!s.engine.running && s.engine.phase === 'done') break; }
  const end = await state();
  if (end.engine.phase !== 'done' || !end.engine.results.every((r) => r.state === 'Created')) done(1, '❌ reservatie niet afgewerkt: ' + JSON.stringify(end.engine.results));
  const ms = await (await fetch(`http://127.0.0.1:${MP}/stats`)).json();
  if (ms.reused) done(1, '❌ refresh-token hergebruikt');
  if (ms.posts !== 1) done(1, `❌ ${ms.posts} aanvragen i.p.v. 1`);
  // D: een late reservestart nadat alles klaar is → mag niets opnieuw doen
  const D = start(['--auto']); procs.push(D);
  if (!(await exited(D, 25_000))) done(1, '❌ late reservestart bleef draaien');
  await sleep(800);
  const after = await state();
  if (after.engine.running) done(1, '❌ late reservestart begon de afgewerkte reservatie opnieuw');
  const ms2 = await (await fetch(`http://127.0.0.1:${MP}/stats`)).json();
  if (ms2.posts !== 1) done(1, '❌ late reservestart stuurde een extra aanvraag');
  console.log('✔ late reservestart deed niets meer (reservatie was al afgewerkt)');
  // E: app A weg → een nieuwe --auto start moet nu WEL zelf de app worden (slot kwam vrij), maar niets opnieuw doen
  A.kill(); await exited(A, 5000); await sleep(500);
  const E = start(['--auto']); procs.push(E);
  if (!(await exited(E, 25_000))) done(1, '❌ start na afsluiten bleef hangen');
  const log = fs.readFileSync(path.join(data, 'log.txt'), 'utf8');
  if (!/al afgewerkt/.test(log)) done(1, '❌ nieuwe start herkende de afgewerkte reservatie niet');
  console.log('✔ na afsluiten kan een nieuwe start het slot nemen en herkent hij dat alles al klaar is');
  done(0, '✅ slot-test geslaagd');
})().catch((e) => done(1, '❌ ' + e.stack));
