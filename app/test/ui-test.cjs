// Test het echte venster van begin tot eind tegen de nagebootste Blokmap:
// inloggen in de app (ingebouwd venster) → 2 dagen kiezen → "In dit venster wachten" → reservatie afgewerkt.
// Daarnaast: een tweede start van de exe moet zelf stoppen en het open venster tonen.
// Tot slot: het tabblad "Mijn reservaties" gaat open (zoals na een klik op een melding) en toont de echte reeksen.
// Gebruik: node test/ui-test.cjs [map-voor-schermafdrukken]   of   APP_EXE="...exe" node test/ui-test.cjs
'use strict';
const { spawn, spawnSync } = require('node:child_process');
const path = require('node:path'); const fs = require('node:fs'); const os = require('node:os');
const { EXE, makeCall, waitReady } = require('./client.cjs');
const OUT = process.argv[2] ? path.resolve(process.argv[2]) : null;
const MP = 47900 + Math.floor(Math.random() * 90);
const data = fs.mkdtempSync(path.join(os.tmpdir(), 'bmui-'));
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const mock = spawn(process.execPath, [path.join(__dirname, 'mock.cjs')], { env: { ...process.env, MOCK_PORT: MP, MOCK_SCEN: 'simple', MOCK_LEAD: '45', MOCK_WR: '8', MOCK_DAYS: '3' }, stdio: 'ignore' });
const env = {
  ...process.env, BLOKMAP_API: `http://127.0.0.1:${MP}/api`, BLOKMAP_AUTH: `http://127.0.0.1:${MP}/auth/api`, BLOKMAP_DATA: data, BLOKMAP_TASK: 'BlokmapReserverenTEST',
  BLOKMAP_LOGIN_URL: `http://127.0.0.1:${MP}/autologin`, BLOKMAP_COOKIE_DOMAIN: '127.0.0.1', BLOKMAP_UI: 'weblogin,pick2,zones,submit,log',
};
let app;
const shot = (name) => { if (OUT) { fs.mkdirSync(OUT, { recursive: true }); spawnSync('powershell.exe', ['-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', path.join(__dirname, 'screen.ps1'), String(app.pid), path.join(OUT, name)], { stdio: 'ignore' }); } };
function done(code, msg) { console.log(msg); if (code) { try { console.log(fs.readFileSync(path.join(data, 'log.txt'), 'utf8')); } catch {} } try { app.kill(); } catch {} try { mock.kill(); } catch {} setTimeout(() => process.exit(code), 500); }
setTimeout(() => done(1, '❌ timeout'), 150_000);
const exited = (p, ms) => new Promise((res) => { if (p.exitCode !== null) return res(true); const t = setTimeout(() => res(false), ms); p.on('exit', () => { clearTimeout(t); res(true); }); });
(async () => {
  await sleep(600);
  app = spawn(EXE, [], { env, stdio: 'ignore' });
  let appExited = false; app.on('exit', () => (appExited = true));
  const call = makeCall(data);
  await waitReady(data);
  let st;
  for (let i = 0; i < 100; i++) { st = await call('/api/state'); if (st.me) break; await sleep(300); }
  if (!st.me) return done(1, '❌ niet ingelogd via het ingebouwde venster');
  console.log(`✔ ingelogd in de app als ${st.me.name}`);
  for (let i = 0; i < 100; i++) { st = await call('/api/state'); if (st.engine.running) break; await sleep(300); }
  if (!st.engine.running) return done(1, '❌ het venster heeft de reservatie niet gestart');
  if (st.engine.cfg.days.length !== 2) return done(1, '❌ verkeerde dagen: ' + JSON.stringify(st.engine.cfg));
  console.log(`✔ het venster koos ${st.engine.cfg.days.join(' + ')} en startte "In dit venster wachten"`);
  await sleep(1500); shot('1-wachten.png');
  // tweede start van de exe: moet zelf stoppen (en het open venster tonen)
  const B = spawn(EXE, [], { env, stdio: 'ignore' });
  if (!(await exited(B, 25_000))) return done(1, '❌ tweede start bleef zelf draaien');
  if (appExited) return done(1, '❌ de eerste app stopte door de tweede start');
  console.log('✔ tweede start stopte zelf; de open app draait door');
  for (let i = 0; i < 240; i++) { await sleep(500); st = await call('/api/state'); if (!st.engine.running && st.engine.phase === 'done') break; }
  if (st.engine.phase !== 'done') return done(1, '❌ reservatie niet afgewerkt: ' + st.engine.phase);
  const stats = await (await fetch(`http://127.0.0.1:${MP}/stats`)).json();
  if (st.engine.results.length !== 10 || !st.engine.results.every((r) => r.state === 'Created')) return done(1, '❌ niet alle 10 blokken gelukt: ' + JSON.stringify(st.engine.results));
  if (stats.reused || stats.mixed || stats.posts !== 2) return done(1, '❌ mock: ' + JSON.stringify(stats));
  // het venster koos de zones "Tafel B, dan Tafel A" (in die volgorde) en stuurde ze met elke aanvraag mee
  if (stats.noZoneField || stats.zoneReqs.join('|') !== '151,150|151,150' || !st.engine.results.every((r) => r.zone === 'Tafel B')) return done(1, '❌ zonevoorkeur van het venster klopt niet: ' + JSON.stringify([stats.zoneReqs, st.engine.results.map((r) => r.zone)]));
  console.log('✔ zonevoorkeur uit het venster (Tafel B → Tafel A) ging met elke aanvraag mee');
  console.log('✔ 10/10 blokken gereserveerd (2 dagen, 1 aanvraag per dag, refresh-token nooit hergebruikt)');
  await sleep(1200); shot('2-klaar.png');
  if (appExited) return done(1, '❌ het venster sloot vanzelf na de reservatie');
  console.log('✔ het venster blijft open met het resultaat');
  // "Mijn reservaties": het tabblad openen (zoals een klik op een melding van de Incheckwacht) en de echte reeksen zien
  const reads0 = stats.resReads;
  await call('/api/show', { tab: 'mine' });
  for (let i = 0; i < 60; i++) { st = await call('/api/state'); if (st.ui && st.ui.view === 'mine' && st.ui.mine.loaded) break; await sleep(300); }
  if (!st.ui || st.ui.view !== 'mine') return done(1, '❌ tabblad Mijn reservaties ging niet open: ' + JSON.stringify(st.ui));
  if (!st.ui.mine.loaded || st.ui.mine.error) return done(1, '❌ Mijn reservaties niet geladen: ' + JSON.stringify(st.ui.mine));
  if (st.ui.mine.blocks !== 10 || st.ui.mine.series < 2) return done(1, '❌ Mijn reservaties toont niet de 10 blokken: ' + JSON.stringify(st.ui.mine));
  const reads1 = (await (await fetch(`http://127.0.0.1:${MP}/stats`)).json()).resReads;
  if (!(reads1 > reads0)) return done(1, `❌ het tabblad las de lijst niet bij Blokmap (${reads0} → ${reads1})`);
  console.log(`✔ Mijn reservaties toont ${st.ui.mine.blocks} blokken in ${st.ui.mine.series} reeksen, gelezen bij Blokmap`);
  await sleep(800); shot('3-mijn-reservaties.png');
  done(0, '✅ venster-test geslaagd');
})().catch((e) => done(1, '❌ ' + e.stack));
