// Test van de grenzen die Blokmap oplegt: hoogstens 5 vrienden (study buddies) en 6 voorkeurzones,
// en het grondplan dat de app ophaalt (verdiepingen, vlakken, tekening).
// Gebruik: node test/limits-test.cjs   of   APP_EXE="...exe" node test/limits-test.cjs
'use strict';
const { spawn } = require('node:child_process');
const path = require('node:path'); const fs = require('node:fs'); const os = require('node:os');
const { EXE, makeCall, waitReady } = require('./client.cjs');
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const MP = 48400 + Math.floor(Math.random() * 90);
const data = fs.mkdtempSync(path.join(os.tmpdir(), 'bmlim-'));
const mock = spawn(process.execPath, [path.join(__dirname, 'mock.cjs')], { env: { ...process.env, MOCK_PORT: MP, MOCK_SCEN: 'simple', MOCK_LEAD: '3600', MOCK_FRIENDS: '7' }, stdio: 'ignore' });
const env = { ...process.env, BLOKMAP_API: `http://127.0.0.1:${MP}/api`, BLOKMAP_AUTH: `http://127.0.0.1:${MP}/auth/api`, BLOKMAP_DATA: data, BLOKMAP_TASK: 'BlokmapReserverenTEST', BLOKMAP_NO_WINDOW: '1' };
let app;
function done(code, msg) { console.log(msg); try { app?.kill(); } catch {} try { mock.kill(); } catch {} try { fs.rmSync(data, { recursive: true, force: true }); } catch {} process.exit(code); }
setTimeout(() => done(1, '❌ timeout'), 60_000);
const ok = (c, m) => { if (!c) done(1, '❌ ' + m); console.log('✔ ' + m); };
(async () => {
  await sleep(600);
  fs.writeFileSync(path.join(data, 'cookies.txt'), 'blokmap_access_token=A1; blokmap_refresh_token=R1\n');
  app = spawn(EXE, [], { env, stdio: 'ignore' });
  await waitReady(data);
  const call = makeCall(data);
  const days = (await call('/api/days?loc=70')).days;
  const friends = (await call('/api/friends')).friends;
  ok(friends.length === 7, `7 vrienden opgehaald`);
  const base = { loc: 70, days: [days[0].day], slotIds: days[0].slots.slice(0, 2).map((s) => s.id) };
  const six = await call('/api/config', { ...base, friendIds: friends.slice(0, 6).map((f) => f.id) });
  ok(!six.ok && /hoogstens 5/.test(six.error || ''), `6 vrienden geweigerd: ${six.error}`);
  const five = await call('/api/config', { ...base, friendIds: friends.slice(0, 5).map((f) => f.id) });
  ok(five.ok && five.cfg.friendIds.length === 5, '5 vrienden aanvaard');
  const r = await fetch(`http://127.0.0.1:${MP}/api/locations/70/ground-plans`).then((x) => x.json());
  ok(r.length === 2 && r[1].areas.some((a) => a.points.length === 6), 'mock-grondplan: 2 verdiepingen, met een holle zone');
  done(0, '✅ grenzen-test geslaagd');
})().catch((e) => done(1, '❌ ' + e.message));
