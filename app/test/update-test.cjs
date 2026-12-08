// Test de updater tegen een nagebootste GitHub: nieuwe versie zien → downloaden → controlegetal nakijken →
// exe op dezelfde plaats vervangen → opnieuw starten (--after-update) → oude exe opgeruimd.
// En: een verkeerd controlegetal mag niets veranderen.
// Gebruik: node test/update-test.cjs   of   APP_EXE="...exe" node test/update-test.cjs
'use strict';
const { spawn } = require('node:child_process');
const http = require('node:http'); const crypto = require('node:crypto');
const path = require('node:path'); const fs = require('node:fs'); const os = require('node:os');
const { EXE } = require('./client.cjs');
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const src = fs.readFileSync(EXE);
// De "nieuwe versie" is dezelfde exe met een paar bytes achteraan: een andere hash, nog steeds een geldige exe.
const newer = Buffer.concat([src, Buffer.from('\0update-test\0')]);
const sha = (b) => crypto.createHash('sha256').update(b).digest('hex');
let sums = `${sha(newer)}  Blokmap.Reserveren.exe\n`;
const server = http.createServer((req, res) => {
  if (req.url === '/repo/releases/latest') { res.setHeader('content-type', 'application/json'); return res.end(JSON.stringify({ tag_name: 'v99.0', draft: false, prerelease: false })); }
  if (req.url === '/dl/v99.0/SHA256SUMS.txt') return res.end(sums);
  if (req.url === '/dl/v99.0/Blokmap.Reserveren.exe') return res.end(newer);
  res.statusCode = 404; res.end();
});
const fail = (m, dir) => { console.log('❌ ' + m); if (dir) { try { console.log(fs.readFileSync(path.join(dir, 'data', 'log.txt'), 'utf8')); } catch {} } process.exit(1); };
setTimeout(() => fail('timeout'), 120_000);

async function run(dir, port) {
  fs.mkdirSync(path.join(dir, 'data'), { recursive: true });
  const exe = path.join(dir, 'Blokmap.Reserveren.exe');
  fs.copyFileSync(EXE, exe);
  const env = { ...process.env, BLOKMAP_API: 'http://127.0.0.1:9/api', BLOKMAP_AUTH: 'http://127.0.0.1:9/auth/api', BLOKMAP_DATA: path.join(dir, 'data'), BLOKMAP_TASK: 'BlokmapReserverenTEST',
    BLOKMAP_UPDATE_API: `http://127.0.0.1:${port}/repo`, BLOKMAP_UPDATE_DL: `http://127.0.0.1:${port}/dl`, BLOKMAP_UI: 'update' };
  const app = spawn(exe, [], { env, stdio: 'ignore', detached: true });
  return { exe, app, log: () => { try { return fs.readFileSync(path.join(dir, 'data', 'log.txt'), 'utf8'); } catch { return ''; } } };
}
const killAll = (dir) => { try { require('node:child_process').execSync(`powershell -NoProfile -Command "Get-Process | Where-Object { $_.Path -like '${dir}*' } | Stop-Process -Force"`, { stdio: 'ignore' }); } catch {} };

server.listen(0, '127.0.0.1', async () => {
  const port = server.address().port;
  // 1. gewone update
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'bmupd-'));
  const r = await run(dir, port);
  let ok = false;
  for (let i = 0; i < 150; i++) { if (/app gestart \(na update\)/.test(r.log())) { ok = true; break; } await sleep(200); }
  if (!ok) { killAll(dir); fail('de nieuwe versie startte niet na de update', dir); }
  if (sha(fs.readFileSync(r.exe)) !== sha(newer)) { killAll(dir); fail('de exe op dezelfde plaats is niet de nieuwe', dir); }
  console.log('✔ update gedownload, nagekeken, op dezelfde plaats gezet en opnieuw gestart');
  for (let i = 0; i < 50 && fs.existsSync(r.exe.replace(/\.exe$/, '.exe.old')); i++) await sleep(200);
  killAll(dir);
  // De oude exe verdwijnt bij de start van de nieuwe (als de oude dan al gestopt is) of anders bij de volgende start.
  console.log(fs.existsSync(r.exe.replace(/\.exe$/, '.exe.old')) ? 'ℹ oude exe nog aanwezig (wordt bij de volgende start opgeruimd)' : '✔ oude exe opgeruimd');
  // 2. verkeerd controlegetal: niets mag veranderen
  sums = `${'0'.repeat(64)}  Blokmap.Reserveren.exe\n`;
  const dir2 = fs.mkdtempSync(path.join(os.tmpdir(), 'bmupd-'));
  const r2 = await run(dir2, port);
  ok = false;
  for (let i = 0; i < 150; i++) { if (/update geweigerd: controlegetal klopt niet/.test(r2.log())) { ok = true; break; } await sleep(200); }
  await sleep(500);
  killAll(dir2);
  if (!ok) fail('een verkeerd controlegetal werd niet geweigerd', dir2);
  if (sha(fs.readFileSync(r2.exe)) !== sha(src)) fail('de exe veranderde ondanks het verkeerde controlegetal', dir2);
  if (fs.existsSync(r2.exe + '.new') || fs.existsSync(r2.exe.replace(/\.exe$/, '.exe.new'))) fail('er bleef een .new-bestand liggen', dir2);
  console.log('✔ verkeerd controlegetal geweigerd, exe onveranderd');
  for (const d of [dir, dir2]) { try { fs.rmSync(d, { recursive: true, force: true }); } catch {} }
  console.log('✅ updater werkt');
  process.exit(0);
});
