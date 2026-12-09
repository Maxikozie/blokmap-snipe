// Test het inloggen in de app zelf (ingebouwd venster) tegen de nagebootste Blokmap.
// Gebruik: node test/weblogin-test.cjs [--page login]   (--page login: blijft op de inlogpagina staan, voor een schermafdruk)
'use strict';
const { spawn, spawnSync } = require('node:child_process');
const path = require('node:path');
const fs = require('node:fs');
const os = require('node:os');
const { EXE, makeCall, waitReady } = require('./client.cjs');
const args = process.argv.slice(2);
const opt = (k, d) => { const i = args.indexOf('--' + k); return i < 0 ? d : args[i + 1]; };
const MP = 49000 + Math.floor(Math.random() * 900);
const data = fs.mkdtempSync(path.join(os.tmpdir(), 'bmweb-'));
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const page = args.includes('--real') ? 'real' : opt('page', 'autologin');
const mock = spawn(process.execPath, [path.join(__dirname, 'mock.cjs')], { env: { ...process.env, MOCK_PORT: MP, MOCK_SCEN: 'simple', MOCK_LEAD: '72000', MOCK_WR: '900', MOCK_DAYS: '3' }, stdio: ['ignore', 'ignore', 'inherit'] });
const env = {
  ...process.env, BLOKMAP_API: `http://127.0.0.1:${MP}/api`, BLOKMAP_AUTH: `http://127.0.0.1:${MP}/auth/api`, BLOKMAP_DATA: data, BLOKMAP_TASK: 'BlokmapReserverenTEST',
  BLOKMAP_LOGIN_URL: `http://127.0.0.1:${MP}/${page}`, BLOKMAP_COOKIE_DOMAIN: '127.0.0.1', BLOKMAP_UI: 'weblogin',
};
// --real: de echte inlogpagina van Blokmap tonen (alleen kijken; er wordt niet ingelogd en niets verstuurd)
if (args.includes('--real')) { delete env.BLOKMAP_LOGIN_URL; delete env.BLOKMAP_COOKIE_DOMAIN; }
let app;
const end = (code, msg) => { console.log(msg); try { app.kill(); } catch {} mock.kill(); setTimeout(() => { try { fs.rmSync(data, { recursive: true, force: true }); } catch {} process.exit(code); }, 1500); };
(async () => {
  await sleep(500);
  app = spawn(EXE, [], { env, stdio: 'ignore' });
  const call = makeCall(data);
  await waitReady(data);
  if (page !== 'autologin') {
    await sleep(Number(opt('wait', '6000')));
    if (opt('shot')) spawnSync('powershell.exe', ['-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', path.join(__dirname, 'screen.ps1'), String(app.pid), path.resolve(opt('shot'))], { stdio: 'inherit' });
    const st = await call('/api/state');
    return end(st.me ? 1 : 0, st.me ? '❌ ingelogd zonder login?' : '✔ inlogvenster open, nog niet ingelogd (zoals verwacht)');
  }
  const until = Date.now() + 40000;
  let st;
  while (Date.now() < until) { st = await call('/api/state'); if (st.me) break; await sleep(400); }
  if (!st.me) return end(1, '❌ niet ingelogd via het ingebouwde venster. Log: ' + st.log.slice(-6).map((l) => l.msg).join(' | '));
  console.log(`✔ ingelogd via het ingebouwde venster als ${st.me.name}`);
  const se = await call('/api/session');
  if (!se.loggedIn) return end(1, '❌ sessie werkt niet na het overnemen: ' + JSON.stringify(se));
  const stats = await (await fetch(`http://127.0.0.1:${MP}/stats`)).json();
  if (stats.reused) return end(1, '❌ refresh-token twee keer gebruikt: ' + JSON.stringify(stats));
  console.log('✔ sessie geldig, refresh-token niet hergebruikt (' + JSON.stringify({ refreshes: stats.refreshes, reused: stats.reused }) + ')');
  const ck = fs.readFileSync(path.join(data, 'cookies.txt'), 'utf8');
  // Versleuteld bewaard (Windows DPAPI): geen token leesbaar in het bestand.
  if (!ck.startsWith('blokmap-dpapi-v1:') || /blokmap_|refresh/.test(ck)) return end(1, '❌ cookies niet (versleuteld) bewaard');
  end(0, '✔ cookies versleuteld bewaard in de datamap');
})();
