// Opent de echte app (dev of exe) met venster tegen de mock, klikt door alle schermen en maakt screenshots.
// Test ook het inloggen via een gewoon Edge-venster (zonder remote debugging) in 3 varianten.
'use strict';
const { spawn, execFileSync } = require('node:child_process');
const path = require('node:path');
const fs = require('node:fs');
const os = require('node:os');
const OUT = process.argv[2] || path.join(os.tmpdir(), 'bm-shots');
fs.mkdirSync(OUT, { recursive: true });
const MP = 47900 + Math.floor(Math.random() * 90);
const data = fs.mkdtempSync(path.join(os.tmpdir(), 'bmui-'));
const LDIR = path.join(data, 'login-browser');
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const mock = spawn(process.execPath, [path.join(__dirname, 'mock.cjs')], { env: { ...process.env, MOCK_PORT: MP, MOCK_SCEN: 'full', MOCK_LEAD: '5400', MOCK_WR: '900', MOCK_DAYS: '3' }, stdio: 'ignore' });
const app = spawn(process.env.APP_EXE || process.execPath, process.env.APP_EXE ? [] : [path.join(__dirname, '..', 'main.cjs')], {
  env: { ...process.env, BLOKMAP_API: `http://127.0.0.1:${MP}/api`, BLOKMAP_AUTH: `http://127.0.0.1:${MP}/auth/api`, BLOKMAP_DATA: data, BLOKMAP_TASK: 'BlokmapReserverenTEST', BLOKMAP_LOGIN_URL: `http://127.0.0.1:${MP}/autologin`, BLOKMAP_COOKIE_DOMAIN: '127.0.0.1' },
  stdio: ['ignore', 'pipe', 'pipe'],
});
let appExited = false; app.on('exit', () => { appExited = true; });
app.stderr.on('data', (d) => process.stderr.write('[app] ' + d));
function done(code, msg) { console.log(msg); try { app.kill(); } catch {} try { mock.kill(); } catch {} process.exit(code); }
setTimeout(() => done(1, '❌ timeout'), 180000);

class CDP {
  constructor(url) { this.n = 0; this.p = new Map(); this.ws = new WebSocket(url); this.ready = new Promise((r, j) => { this.ws.onopen = r; this.ws.onerror = j; }); this.ws.onmessage = (e) => { const m = JSON.parse(e.data); if (m.id && this.p.has(m.id)) { const { r, j } = this.p.get(m.id); this.p.delete(m.id); m.error ? j(new Error(m.error.message)) : r(m.result); } }; }
  send(method, params = {}, sessionId) { const id = ++this.n; this.ws.send(JSON.stringify({ id, method, params, sessionId })); return new Promise((r, j) => this.p.set(id, { r, j })); }
}
const loginRunning = () => fs.existsSync(path.join(LDIR, 'lockfile'));
function closeLoginWindowLikeUser() {
  const ps = `Get-CimInstance Win32_Process -Filter "name='msedge.exe'" | Where-Object { $_.CommandLine -like '*${LDIR}*' -and $_.CommandLine -notlike '*--type=*' } | ForEach-Object { $_.ProcessId }`;
  const out = execFileSync('powershell.exe', ['-NoProfile', '-Command', ps], { encoding: 'utf8' });
  for (const pid of out.split(/\s+/).filter(Boolean)) execFileSync('taskkill.exe', ['/PID', pid], { stdio: 'ignore' });
}

(async () => {
  let port, wsPath;
  for (let i = 0; i < 100 && !port; i++) { await sleep(200); try { [port, wsPath] = fs.readFileSync(path.join(data, 'browser', 'DevToolsActivePort'), 'utf8').split('\n').map((s) => s.trim()); } catch {} }
  if (!port) done(1, '❌ venster niet geopend');
  const cdp = new CDP(`ws://127.0.0.1:${port}${wsPath}`); await cdp.ready;
  const page = async (pred) => { for (let i = 0; i < 50; i++) { const { targetInfos } = await cdp.send('Target.getTargets'); const t = targetInfos.find((x) => x.type === 'page' && pred(x.url)); if (t) { const { sessionId } = await cdp.send('Target.attachToTarget', { targetId: t.targetId, flatten: true }); return { sessionId, targetId: t.targetId }; } await sleep(200); } throw new Error('pagina niet gevonden'); };
  const appP = await page((u) => u.includes('/?t='));
  const ev = async (expr, s = appP.sessionId) => (await cdp.send('Runtime.evaluate', { expression: expr, awaitPromise: true, returnByValue: true }, s)).result.value;
  const waitFor = async (expr, what, tries = 80) => { for (let i = 0; i < tries; i++) { if (await ev(expr)) return; await sleep(250); } throw new Error('wacht op ' + what); };
  const shot = async (name) => { await sleep(350); const { data: b64 } = await cdp.send('Page.captureScreenshot', { format: 'png', captureBeyondViewport: true }, appP.sessionId); fs.writeFileSync(path.join(OUT, name + '.png'), Buffer.from(b64, 'base64')); console.log('📸 ' + name); };

  async function loginRound(kind) {
    await ev(`document.querySelector('#winlogin').click()`);
    await waitFor(`!!document.querySelector('#logindone')`, `wachtscherm login (${kind})`);
    if (!loginRunning()) done(1, '❌ loginvenster draait niet');
    if (kind === 'knop') await shot('1c-login-wachten');
    await sleep(1500);
    if (kind === 'knop') await ev(`document.querySelector('#logindone').click()`); else closeLoginWindowLikeUser();
    if (kind === 'niet-ingelogd') {
      await waitFor(`!!document.querySelector('#winlogin') && /nog niet ingelogd/.test(document.body.innerText)`, 'melding niet ingelogd');
      await shot('1d-login-niet-ingelogd');
      console.log('✔ venster dicht zonder login: nette melding');
    } else {
      await waitFor(`!!document.querySelector('.day')`, `dagkeuze na inloggen (${kind})`);
      console.log(`✔ inloggen (${kind}): cookies overgenomen`);
    }
    if (loginRunning()) done(1, '❌ loginvenster nog open na login');
  }

  await cdp.send('Emulation.setDeviceMetricsOverride', { width: 1000, height: 820, deviceScaleFactor: 1, mobile: false }, appP.sessionId);
  await waitFor(`!!document.querySelector('#winlogin')`, 'login-scherm');
  await shot('1-login');
  await ev(`document.querySelector('#manual').open = true`); await shot('1b-login-handmatig'); await ev(`document.querySelector('#manual').open = false`);
  await loginRound('knop');
  await shot('2-dag');
  await ev(`document.querySelector('#faqbtn').click()`); await shot('2b-faq'); await ev(`document.querySelector('#faqclose').click()`);
  // meerdere dagen kiezen die samen openen: alle drie aan, de middelste weer uit en opnieuw aan
  await ev(`document.querySelectorAll('.day').forEach((b) => b.click())`);
  await ev(`document.querySelectorAll('.day')[1].click()`);
  if ((await ev(`document.querySelectorAll('.day.sel').length`)) !== 2) done(1, '❌ dag uitvinken werkt niet');
  await ev(`document.querySelectorAll('.day')[1].click()`);
  if ((await ev(`document.querySelector('#daycount').textContent`)) !== '3 dagen gekozen') done(1, '❌ teller van gekozen dagen klopt niet');
  await shot('2c-meerdere-dagen');
  console.log('✔ meerdere dagen kiezen werkt');
  await ev(`document.querySelector('#next2').click()`);
  await waitFor(`!!document.querySelector('.slot')`, 'blokken');
  await waitFor(`!!document.querySelector('.friend')`, 'vrienden');
  await ev(`document.querySelector('#friendbox details').open = true`);
  await ev(`document.querySelector('[data-q="am"]').click()`);
  await shot('3-blokken');
  await ev(`document.querySelector('[data-q="all"]').click()`);
  await ev(`document.querySelector('#next3').click()`);
  await waitFor(`!!document.querySelector('.modes')`, 'bevestigen');
  await shot('4-bevestigen');
  await ev(`document.querySelector('[data-m="wait"]').click()`); // NIET 'auto': dat zou een echte Windows-taak maken
  await ev(`document.querySelector('#go').click()`);
  await waitFor(`!!document.querySelector('.count')`, 'status');
  await ev(`document.querySelector('#logtoggle').click()`);
  await waitFor(`document.querySelectorAll('.resday').length === 3`, 'uitslag per dag (3 dagen)');
  if ((await ev(`document.querySelectorAll('.res').length`)) !== 15) done(1, '❌ verwacht 15 blokken (3 dagen x 5) op het statusscherm');
  console.log('✔ status toont de blokken per dag');
  await shot('5-status');
  await ev(`document.querySelector('#check').click()`);
  await waitFor(`!document.querySelector('#check')?.disabled && (document.querySelector('#checkres')?.innerText || '').trim().length > 20`, 'uitslag van de test-knop', 160);
  await shot('5b-test-knop');
  const ckTxt = (await ev(`document.querySelector('#checkres').innerText`)).split('\n').filter(Boolean).join(' | ');
  if (!/wacht in dit venster/.test(ckTxt) || !/Klep/.test(ckTxt) || !/blokken gevonden/.test(ckTxt)) done(1, '❌ test-knop toont niet wat verwacht is: ' + ckTxt);
  console.log('✔ test-knop toont de uitslag: ' + ckTxt);
  await ev(`window.confirm = () => true; document.querySelector('#cancel').click()`);
  await waitFor(`!!document.querySelector('.day')`, 'terug naar dagkeuze');
  console.log('✔ annuleren werkt');

  await ev(`window.confirm = () => true; document.querySelector('#logout').click()`);
  await waitFor(`!!document.querySelector('#winlogin')`, 'login na uitloggen');
  await loginRound('zelf-sluiten');
  await ev(`window.confirm = () => true; document.querySelector('#logout').click()`);
  await waitFor(`!!document.querySelector('#winlogin')`, 'login na uitloggen (2)');
  await fetch(`http://127.0.0.1:${MP}/setlogin?mode=none`);
  await loginRound('niet-ingelogd');

  await cdp.send('Browser.close').catch(() => {});
  for (let i = 0; i < 75 && !appExited; i++) await sleep(200);
  if (!appExited) done(1, '❌ app stopte niet na sluiten venster');

  // achteraf: het loginprofiel mag geen blokmap-cookies meer bevatten
  const exe = ['C:\\Program Files (x86)\\Microsoft\\Edge\\Application\\msedge.exe', 'C:\\Program Files\\Microsoft\\Edge\\Application\\msedge.exe'].find((p) => fs.existsSync(p));
  try { fs.unlinkSync(path.join(LDIR, 'DevToolsActivePort')); } catch {}
  const hp = spawn(exe, ['--headless', `--user-data-dir=${LDIR}`, '--remote-debugging-port=0', '--no-first-run', 'about:blank'], { stdio: 'ignore' });
  let hc; for (let i = 0; i < 60 && !hc; i++) { await sleep(200); try { const [pp, ww] = fs.readFileSync(path.join(LDIR, 'DevToolsActivePort'), 'utf8').split('\n'); const c = new CDP(`ws://127.0.0.1:${pp.trim()}${ww.trim()}`); await c.ready; hc = c; } catch {} }
  if (!hc) done(1, '❌ kon loginprofiel niet controleren');
  const left = (await hc.send('Storage.getCookies')).cookies.filter((c) => c.name.startsWith('blokmap_'));
  await hc.send('Browser.close').catch(() => {}); setTimeout(() => { try { hp.kill(); } catch {} }, 2000);
  if (left.length) done(1, '❌ blokmap-cookies bleven achter in het loginprofiel: ' + left.map((c) => c.name));
  console.log('✔ loginprofiel bevat geen blokmap-cookies meer');
  const ms = await (await fetch(`http://127.0.0.1:${MP}/stats`)).json();
  if (ms.reused) done(1, '❌ refresh-token hergebruikt');
  await sleep(500);
  done(0, '✅ UI-test geslaagd (3 loginrondes, app stopt netjes als het venster sluit)');
})().catch((e) => done(1, '❌ ' + e.stack));
