// Test de reserve-manier van inloggen: een los Edge-venster (eigen profiel), waarna de app de login overneemt.
// Er opent heel even een echt Edge-venster met de nagebootste Blokmap.
// Gebruik: node test/edge-login-test.cjs   of   APP_EXE="...exe" node test/edge-login-test.cjs
'use strict';
const { spawn } = require('node:child_process');
const path = require('node:path'); const fs = require('node:fs'); const os = require('node:os');
const { EXE, makeCall, waitReady } = require('./client.cjs');
const MP = 47700 + Math.floor(Math.random() * 90);
const data = fs.mkdtempSync(path.join(os.tmpdir(), 'bmedge-'));
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const mock = spawn(process.execPath, [path.join(__dirname, 'mock.cjs')], { env: { ...process.env, MOCK_PORT: MP, MOCK_SCEN: 'simple', MOCK_LEAD: '72000', MOCK_WR: '900' }, stdio: 'ignore' });
const env = {
  ...process.env, BLOKMAP_API: `http://127.0.0.1:${MP}/api`, BLOKMAP_AUTH: `http://127.0.0.1:${MP}/auth/api`, BLOKMAP_DATA: data, BLOKMAP_TASK: 'BlokmapReserverenTEST', BLOKMAP_NO_WINDOW: '1',
  BLOKMAP_LOGIN_URL: `http://127.0.0.1:${MP}/autologin`, BLOKMAP_COOKIE_DOMAIN: '127.0.0.1',
};
let app;
function done(code, msg) { console.log(msg); if (code) { try { console.log(fs.readFileSync(path.join(data, 'log.txt'), 'utf8')); } catch {} } try { app.kill(); } catch {} try { mock.kill(); } catch {} setTimeout(() => process.exit(code), 500); }
setTimeout(() => done(1, '❌ timeout'), 120_000);
(async () => {
  await sleep(600);
  app = spawn(EXE, [], { env, stdio: 'ignore' });
  const call = makeCall(data);
  await waitReady(data);
  const r = await call('/api/login/window', {});
  if (!r.ok) return done(1, '❌ Edge-venster starten: ' + JSON.stringify(r));
  let st;
  for (let i = 0; i < 80; i++) { await sleep(400); st = await call('/api/state'); if (st.login.status === 'waiting') break; }
  if (st.login.status !== 'waiting') return done(1, '❌ Edge-venster ging niet open: ' + JSON.stringify(st.login));
  console.log('✔ Edge-venster open');
  await sleep(3500); // de pagina logt zichzelf in
  await call('/api/login/done', {});
  for (let i = 0; i < 120; i++) { await sleep(400); st = await call('/api/state'); if (!st.login.active) break; }
  if (st.login.status !== 'ok' || !st.me) return done(1, '❌ login niet overgenomen: ' + JSON.stringify(st.login));
  console.log(`✔ login overgenomen uit het Edge-venster: ${st.me.name}`);
  const se = await call('/api/session');
  const stats = await (await fetch(`http://127.0.0.1:${MP}/stats`)).json();
  if (!se.loggedIn || stats.reused) return done(1, '❌ sessie niet bruikbaar: ' + JSON.stringify({ se, stats }));
  if (fs.existsSync(path.join(data, 'login-browser', 'lockfile'))) return done(1, '❌ het Edge-venster staat nog open');
  console.log('✔ sessie geldig, Edge-venster dicht, refresh-token niet hergebruikt');
  done(0, '✅ Edge-login-test geslaagd');
})().catch((e) => done(1, '❌ ' + e.stack));
