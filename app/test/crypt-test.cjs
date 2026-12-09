// Test het versleuteld bewaren van de login (Windows DPAPI):
//  1. een leesbaar cookies.txt (zoals v2.4 het schreef) → na de start versleuteld, en je blijft ingelogd
//  2. een verversing van de sessie wordt ook versleuteld bewaard
//  3. een nieuwe start leest het versleutelde bestand gewoon
//  4. een beschadigd bestand → uitgelogd, de app blijft werken
// Gebruik: node test/crypt-test.cjs   of   APP_EXE="...exe" node test/crypt-test.cjs
'use strict';
const { spawn } = require('node:child_process');
const path = require('node:path'); const fs = require('node:fs'); const os = require('node:os'); const crypto = require('node:crypto');
const { EXE, makeCall, waitReady } = require('./client.cjs');
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const MP = 48600 + Math.floor(Math.random() * 90);
const data = fs.mkdtempSync(path.join(os.tmpdir(), 'bmcrypt-'));
const mock = spawn(process.execPath, [path.join(__dirname, 'mock.cjs')], { env: { ...process.env, MOCK_PORT: MP, MOCK_SCEN: 'simple', MOCK_LEAD: '3600' }, stdio: 'ignore' });
const mockStart = Date.now();
const env = { ...process.env, BLOKMAP_API: `http://127.0.0.1:${MP}/api`, BLOKMAP_AUTH: `http://127.0.0.1:${MP}/auth/api`, BLOKMAP_DATA: data, BLOKMAP_TASK: 'BlokmapReserverenTESTA', BLOKMAP_NO_WINDOW: '1' };
const CK = path.join(data, 'cookies.txt');
let app;
function done(code, msg) { console.log(msg); if (code) { try { console.log(fs.readFileSync(path.join(data, 'log.txt'), 'utf8')); } catch {} } try { app?.kill(); } catch {} try { mock.kill(); } catch {} setTimeout(() => { try { fs.rmSync(data, { recursive: true, force: true }); } catch {} process.exit(code); }, 500); }
setTimeout(() => done(1, '❌ timeout'), 90_000);
const ok = (c, m) => { if (!c) done(1, '❌ ' + m); console.log('✔ ' + m); };
const exited = (p, ms) => new Promise((res) => { if (p.exitCode !== null) return res(true); const t = setTimeout(() => res(false), ms); p.on('exit', () => { clearTimeout(t); res(true); }); });
const sealed = (s) => s.startsWith('blokmap-dpapi-v1:') && !/blokmap_|refresh|access_token/.test(s);
const start = async () => { app = spawn(EXE, [], { env, stdio: 'ignore' }); await waitReady(data); return makeCall(data); };
const stop = async () => { app.kill(); await exited(app, 5000); await sleep(300); };
(async () => {
  await sleep(600);
  // 1. leesbaar bestand van een oudere versie
  fs.writeFileSync(CK, 'blokmap_access_token=A1; blokmap_refresh_token=R1\n');
  let call = await start();
  let se = await call('/api/session');
  ok(se.loggedIn && se.me?.username === 'tester', 'leesbaar cookies.txt: nog altijd ingelogd na de update');
  const first = fs.readFileSync(CK, 'utf8');
  ok(sealed(first), 'cookies.txt is nu versleuteld (geen token meer leesbaar)');
  ok(!fs.existsSync(CK + '.tmp'), 'geen tijdelijk bestand achtergebleven');

  // 2. verversen (het toegangsbewijs van de mock verloopt na 20 s)
  await sleep(Math.max(0, mockStart + 21_000 - Date.now()));
  se = await call('/api/session');
  const st = await (await fetch(`http://127.0.0.1:${MP}/stats`)).json();
  ok(se.loggedIn && st.refreshes >= 1 && !st.reused, `sessie ververst (${st.refreshes}x), refresh-token niet hergebruikt`);
  const second = fs.readFileSync(CK, 'utf8');
  ok(sealed(second) && second !== first, 'de nieuwe tokens zijn ook versleuteld bewaard');
  await stop();

  // 3. nieuwe start leest het versleutelde bestand
  call = await start();
  se = await call('/api/session');
  ok(se.loggedIn, 'nieuwe start: ingelogd met het versleutelde bestand');
  await stop();

  // 4. beschadigd bestand
  fs.writeFileSync(CK, 'blokmap-dpapi-v1:' + crypto.randomBytes(180).toString('base64') + '\n');
  call = await start();
  se = await call('/api/session');
  ok(!se.loggedIn && !se.error, 'beschadigd bestand: gewoon uitgelogd (loginscherm)');
  ok((await call('/api/ping')).ok, 'de app werkt verder');
  const state = await call('/api/state');
  ok(state.me === null, 'geen profiel in /api/state');
  await stop();

  const log = fs.readFileSync(path.join(data, 'log.txt'), 'utf8');
  ok(/versleuteld/.test(log) && /kon niet gelezen worden/.test(log), 'logboek meldt het versleutelen en het onleesbare bestand');
  ok(!/blokmap_(access|refresh)_token=|R1;|A1;/.test(log), 'geen token in het logboek');
  done(0, '✅ versleutel-test geslaagd');
})().catch((e) => done(1, '❌ ' + e.stack));
