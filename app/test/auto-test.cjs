// Test de automatische start (zoals de Windows-taak doet): exe --auto, zonder venster, met een klaarstaande keuze.
// Gebruik: node test/auto-test.cjs   of   APP_EXE="...exe" node test/auto-test.cjs
'use strict';
const { spawn } = require('node:child_process');
const path = require('node:path'); const fs = require('node:fs'); const os = require('node:os');
const { EXE } = require('./client.cjs');
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const MP = 48100 + Math.floor(Math.random() * 90);
const data = fs.mkdtempSync(path.join(os.tmpdir(), 'bmauto-'));
const LEAD = 35;
const mock = spawn(process.execPath, [path.join(__dirname, 'mock.cjs')], { env: { ...process.env, MOCK_PORT: MP, MOCK_SCEN: 'simple', MOCK_LEAD: String(LEAD), MOCK_WR: '12' }, stdio: 'ignore' });
(async () => {
  await sleep(700);
  const today = new Date().toLocaleDateString('en-CA', { timeZone: 'Europe/Brussels' });
  const d = new Date(today + 'T12:00:00Z'); d.setUTCDate(d.getUTCDate() + 2);
  const T0 = new Date(Date.now() + (LEAD - 0.7) * 1000);
  fs.writeFileSync(path.join(data, 'cookies.txt'), 'blokmap_access_token=A1; blokmap_refresh_token=R1\n');
  // bewust een keuze in de vorm van een oudere versie (zonder dagenlijst, labels of profiel)
  fs.writeFileSync(path.join(data, 'config.json'), JSON.stringify({ loc: 70, locName: 'Mock', day: d.toISOString().slice(0, 10), slotIds: [101, 102, 103], friendIds: [], reservableFrom: T0.toISOString(), waitingRoomSec: 12 }));
  const app = spawn(EXE, ['--auto'], { env: { ...process.env, BLOKMAP_API: `http://127.0.0.1:${MP}/api`, BLOKMAP_AUTH: `http://127.0.0.1:${MP}/auth/api`, BLOKMAP_DATA: data, BLOKMAP_TASK: 'BlokmapReserverenTEST', BLOKMAP_NO_WINDOW: '1' }, stdio: 'ignore' });
  const until = Date.now() + 120000;
  while (Date.now() < until) {
    await sleep(1000);
    const res = fs.existsSync(path.join(data, 'laatste-resultaat.json')) ? JSON.parse(fs.readFileSync(path.join(data, 'laatste-resultaat.json'), 'utf8')) : null;
    if (res) {
      const log = fs.readFileSync(path.join(data, 'log.txt'), 'utf8');
      if (!process.env.QUIET) console.log(log.split('\n').filter(Boolean).map((l) => '   ' + l.slice(12, 200)).join('\n'));
      const stats = await (await fetch(`http://127.0.0.1:${MP}/stats`)).json();
      console.log('mock:', JSON.stringify(stats));
      const ok = res.results.length === 3 && res.results.every((r) => r.state === 'Created') && !stats.reused;
      console.log(ok ? '✅ exe --auto geslaagd' : '❌ exe --auto: niet alles gelukt');
      app.kill(); mock.kill(); process.exit(ok ? 0 : 1);
    }
  }
  console.log('❌ timeout'); console.log(fs.readFileSync(path.join(data, 'log.txt'), 'utf8')); app.kill(); mock.kill(); process.exit(1);
})();
