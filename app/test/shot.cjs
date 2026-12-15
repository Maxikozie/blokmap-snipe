// Maakt een schermafdruk van één scherm van de app, tegen de nagebootste Blokmap (mock).
// Gebruik: node test/shot.cjs <uit.png> [--login] [--ui vlag,vlag] [--theme dark|light] [--ms 4000]
//          [--lead sec] [--days n] [--scen naam] [--go wait|check] [--size 1080x800] [--keep]
//          [--seed "buddy=1&day=tomorrow"]   (zet eerst reservaties klaar in de mock: /seedmine?...)
// Schakelaars en naam van de mock gaan via de omgeving: MOCK_FLAGS=resfail, MOCK_NAME="Voornaam Achternaam".
'use strict';
const { spawn } = require('node:child_process');
const path = require('node:path');
const fs = require('node:fs');
const os = require('node:os');
const { EXE, makeCall, waitReady } = require('./client.cjs');
const args = process.argv.slice(2);
const out = path.resolve(args[0] || 'shot.png');
const opt = (k, d) => { const i = args.indexOf('--' + k); return i < 0 ? d : args[i + 1]; };
const has = (k) => args.includes('--' + k);
const MP = 48000 + Math.floor(Math.random() * 900);
const data = fs.mkdtempSync(path.join(os.tmpdir(), 'bmshot-'));
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const mock = spawn(process.execPath, [path.join(__dirname, 'mock.cjs')], { env: { ...process.env, MOCK_PORT: MP, MOCK_SCEN: opt('scen', 'simple'), MOCK_LEAD: opt('lead', '72000'), MOCK_WR: opt('wr', '900'), MOCK_DAYS: opt('days', '3') }, stdio: ['ignore', 'ignore', 'inherit'] });
if (has('login')) fs.writeFileSync(path.join(data, 'cookies.txt'), 'blokmap_access_token=A1; blokmap_refresh_token=R1');
const env = {
  ...process.env, BLOKMAP_API: `http://127.0.0.1:${MP}/api`, BLOKMAP_AUTH: `http://127.0.0.1:${MP}/auth/api`, BLOKMAP_DATA: data, BLOKMAP_TASK: 'BlokmapReserverenTEST',
  BLOKMAP_LOGIN_URL: `http://127.0.0.1:${MP}/autologin`, BLOKMAP_COOKIE_DOMAIN: '127.0.0.1', BLOKMAP_PROBE_MARGIN_MS: '5000',
  BLOKMAP_UI: opt('ui', ''), BLOKMAP_SHOT_MS: opt('ms', '4000'),
};
if (!has('keep')) env.BLOKMAP_SHOT = out;
if (opt('theme')) env.BLOKMAP_THEME = opt('theme');
if (opt('size')) env.BLOKMAP_SIZE = opt('size');
(async () => {
  await sleep(500);
  if (opt('seed') !== undefined) { // reservaties voor "Mijn reservaties"
    const r = await fetch(`http://127.0.0.1:${MP}/seedmine?${opt('seed')}`);
    if (!r.ok) console.log('seedmine:', r.status, await r.text());
  }
  const app = spawn(EXE, [], { env, stdio: 'ignore' });
  const done = new Promise((r) => app.on('exit', r));
  const call = makeCall(data);
  const go = opt('go');
  if (go) {
    await waitReady(data);
    const days = (await call('/api/days?loc=70')).days;
    const n = Number(opt('pick', '1'));
    const cfg = await call('/api/config', { loc: 70, days: days.slice(0, n).map((d) => d.day), slotIds: days[0].slots.slice(0, 3).map((s) => s.id), friendIds: [] });
    if (!cfg.ok) console.log('config:', cfg.error);
    if (go === 'wait') console.log('wait:', JSON.stringify(await call('/api/wait', {})));
    if (go === 'schedule') console.log('schedule:', JSON.stringify(await call('/api/schedule', {})));
  }
  const t = setTimeout(() => { console.log('timeout'); app.kill(); }, Number(opt('timeout', '60000')));
  await done; clearTimeout(t);
  mock.kill();
  if (go === 'schedule') { // testtaak en wakker-hou-helper weer opruimen
    const { spawnSync } = require('node:child_process');
    spawnSync('schtasks.exe', ['/Delete', '/TN', 'BlokmapReserverenTEST', '/F'], { stdio: 'ignore' });
    try { const pid = fs.readFileSync(path.join(data, 'wakker.json.pid'), 'utf8').trim(); if (/^\d+$/.test(pid)) spawnSync('taskkill.exe', ['/F', '/PID', pid], { stdio: 'ignore' }); } catch {}
  }
  console.log(fs.existsSync(out) ? 'ok ' + out : 'geen schermafdruk');
  if (!has('keep')) fs.rmSync(data, { recursive: true, force: true });
  process.exit(0);
})();
