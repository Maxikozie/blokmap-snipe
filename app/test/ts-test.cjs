// Bewijst het hele plan-pad met de echte Windows Taakplanner:
//   1. de app registreert zijn taak (testnaam BlokmapReserverenTEST) met hoofdstart + reservestarts;
//   2. Windows start de exe zelf met --auto, vanuit de map met spaties.
// Veilig: de exe die Windows start, vindt een zelftest-aanvraag (max. 5 min geldig) en schrijft dan alleen een
// uitslagbestand, zonder iets anders te doen. De testtaak wordt altijd weer verwijderd.
// Gebruik: APP_EXE="..\Blokmap Reserveren\Blokmap Reserveren.exe" node test/ts-test.cjs   (duurt ± 3 min, gewone app dicht)
'use strict';
const { spawn, execFileSync } = require('node:child_process');
const path = require('node:path'); const fs = require('node:fs'); const os = require('node:os');
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const EXE = path.resolve(process.env.APP_EXE || '');
if (!process.env.APP_EXE || !fs.existsSync(EXE)) { console.log('❌ zet APP_EXE op de exe'); process.exit(1); }
const TASK = 'BlokmapReserverenTEST';
const REAL = path.join(process.env.LOCALAPPDATA, 'BlokmapReserveren');
const REQ = path.join(REAL, 'zelftest.json'); const RES = path.join(REAL, 'zelftest-uitslag.json');
const MP = 48500 + Math.floor(Math.random() * 90);
const data = fs.mkdtempSync(path.join(os.tmpdir(), 'bmts-'));
const LEAD = 12 * 60 + 100; // eerste start (10 min vooraf) valt dan over ± 3,5 min
const ps = (script) => execFileSync('powershell.exe', ['-NoProfile', '-NonInteractive', '-Command', script], { encoding: 'utf8' }).trim();
const mock = spawn(process.execPath, [path.join(__dirname, 'mock.cjs')], { env: { ...process.env, MOCK_PORT: MP, MOCK_SCEN: 'simple', MOCK_LEAD: String(LEAD), MOCK_WR: '900' }, stdio: 'ignore' });
const env = { ...process.env, BLOKMAP_API: `http://127.0.0.1:${MP}/api`, BLOKMAP_AUTH: `http://127.0.0.1:${MP}/auth/api`, BLOKMAP_DATA: data, BLOKMAP_TASK: TASK, BLOKMAP_NO_WINDOW: '1' };
let app;
function cleanup() {
  try { fs.unlinkSync(REQ); } catch {}
  try { ps(`Unregister-ScheduledTask -TaskName '${TASK}' -Confirm:$false -ErrorAction SilentlyContinue`); } catch {}
  try { const pid = Number(fs.readFileSync(path.join(data, 'wakker.json.pid'), 'utf8')); if (pid) process.kill(pid); } catch {}
  try { app.kill(); } catch {} try { mock.kill(); } catch {}
}
function done(code, msg) { console.log(msg); cleanup(); const left = ps(`@(Get-ScheduledTask -TaskName '${TASK}' -ErrorAction SilentlyContinue).Count`); console.log(left === '0' ? '✔ testtaak verwijderd' : '❌ TESTTAAK STAAT ER NOG'); process.exit(left === '0' ? code : 1); }
process.on('SIGINT', () => done(1, 'afgebroken'));
setTimeout(() => done(1, '❌ timeout'), 6 * 60_000);
(async () => {
  await sleep(700);
  if (fs.existsSync(path.join(REAL, 'instance.json'))) {
    try { const i = JSON.parse(fs.readFileSync(path.join(REAL, 'instance.json'), 'utf8')); process.kill(i.pid, 0); done(1, '❌ de gewone app staat nog open: sluit ze eerst'); } catch {}
  }
  app = spawn(EXE, [], { env, stdio: 'ignore' });
  let inst = null;
  for (let i = 0; i < 80 && !inst; i++) { await sleep(250); try { const x = JSON.parse(fs.readFileSync(path.join(data, 'instance.json'), 'utf8')); if (x.pid === app.pid) inst = x; } catch {} }
  if (!inst) done(1, '❌ exe startte niet');
  const call = async (p, body) => (await fetch(`http://127.0.0.1:${inst.port}${p}`, { method: body === undefined ? 'GET' : 'POST', headers: { 'x-token': inst.token, 'Content-Type': 'application/json' }, body: body === undefined ? undefined : JSON.stringify(body) })).json();
  const lg = await call('/api/login/manual', { text: 'blokmap_access_token=A1; blokmap_refresh_token=R1' }); if (!lg.ok) done(1, '❌ login');
  const days = (await call('/api/days?loc=70')).days;
  const cfg = await call('/api/config', { loc: 70, day: days[0].day, slotIds: days[0].slots.map((s) => s.id), friendIds: [] }); if (!cfg.ok) done(1, '❌ config');
  const rf = Date.parse(cfg.cfg.reservableFrom);
  const sch = await call('/api/schedule', {});
  if (!sch.ok || sch.mode !== 'task') done(1, '❌ plannen: ' + JSON.stringify(sch));
  console.log('✔ de app heeft de taak geregistreerd: eerste start ' + sch.when);
  const t = JSON.parse(ps(`$t = Get-ScheduledTask -TaskName '${TASK}'; @{ exe = $t.Actions[0].Execute; args = $t.Actions[0].Arguments; dir = $t.Actions[0].WorkingDirectory; triggers = @($t.Triggers | % { $_.StartBoundary }); wake = $t.Settings.WakeToRun; batt = $t.Settings.DisallowStartIfOnBatteries; stopBatt = $t.Settings.StopIfGoingOnBatteries; avail = $t.Settings.StartWhenAvailable; prio = $t.Settings.Priority; multi = [string]$t.Settings.MultipleInstances; limit = $t.Settings.ExecutionTimeLimit; logon = [string]$t.Principal.LogonType; state = [string]$t.State } | ConvertTo-Json -Compress`));
  console.log('   taak:', JSON.stringify(t));
  const offs = t.triggers.map((s) => Math.round((Date.parse(s) - rf) / 60000));
  if (path.resolve(t.exe).toLowerCase() !== EXE.toLowerCase() || t.args !== '--auto') done(1, '❌ taak wijst niet naar de exe met --auto');
  if (JSON.stringify(offs) !== JSON.stringify([-10, -5, -2, 3, 8])) done(1, '❌ starttijden kloppen niet: ' + offs);
  if (!t.wake || t.batt || t.stopBatt || !t.avail || t.prio !== 4 || t.state !== 'Ready') done(1, '❌ taakinstellingen kloppen niet');
  console.log('✔ taak klopt: hoofdstart + 4 reservestarts (min t.o.v. opening: ' + offs.join(', ') + '), pc wekken aan, ook op batterij, normale prioriteit');
  const plan = await call('/api/plan');
  if (!plan.task || Math.abs(plan.task.next - (rf - 10 * 60000)) > 60000) done(1, '❌ de app leest de planning niet goed terug: ' + JSON.stringify(plan.task));
  const ck = await call('/api/check', {});
  console.log('   test-knop: ' + ck.checks.map((c) => (c.ok ? '✓ ' : '✗ ') + c.text).join(' | '));
  if (ck.checks.some((c) => !c.ok)) done(1, '❌ test-knop meldt een probleem');
  let helperPid = 0; try { helperPid = Number(fs.readFileSync(path.join(data, 'wakker.json.pid'), 'utf8')); process.kill(helperPid, 0); } catch { done(1, '❌ wakker-hou-hulpje draait niet'); }
  console.log('✔ wakker-hou-hulpje draait (pid ' + helperPid + ')');

  // Nu de echte start door Windows afwachten.
  try { fs.unlinkSync(RES); } catch {}
  fs.writeFileSync(REQ, JSON.stringify({ until: Date.now() + 4.7 * 60_000 }));
  const first = Date.parse(t.triggers[0]);
  console.log(`… wachten tot Windows de taak start (${new Date(first).toLocaleTimeString('nl-BE')}, over ${Math.round((first - Date.now()) / 1000)} s)`);
  let r = null;
  while (!r && Date.now() < first + 75_000) { await sleep(1000); try { r = JSON.parse(fs.readFileSync(RES, 'utf8')); } catch {} }
  if (!r) done(1, '❌ Windows heeft de exe NIET gestart (geen uitslag)');
  console.log('   uitslag van de door Windows gestarte exe:', JSON.stringify({ ...r, vertragingSec: Math.round((r.at - first) / 100) / 10 }));
  if (!r.auto || !r.sea || path.resolve(r.execPath).toLowerCase() !== EXE.toLowerCase() || path.resolve(r.data).toLowerCase() !== REAL.toLowerCase()) done(1, '❌ de exe startte, maar niet zoals verwacht');
  if (fs.existsSync(REQ)) done(1, '❌ zelftest-aanvraag niet opgeruimd door de exe');
  const info = ps(`$i = Get-ScheduledTask -TaskName '${TASK}' | Get-ScheduledTaskInfo; "$($i.LastTaskResult) $($i.NextRunTime.ToString('HH:mm:ss'))"`);
  console.log('   Taakplanner: laatste resultaat en volgende (reserve)start: ' + info);
  console.log(`✔ Windows startte de exe zelf met --auto, ${Math.round((r.at - first) / 100) / 10} s na het geplande tijdstip`);
  const c = await call('/api/cancel', {});
  await sleep(1500);
  let helperAlive = true; try { process.kill(helperPid, 0); } catch { helperAlive = false; }
  if (!c.ok || helperAlive) done(1, '❌ annuleren ruimde niet alles op');
  console.log('✔ annuleren verwijdert de taak en stopt het hulpje');
  done(0, '✅ Taakplanner-test geslaagd');
})().catch((e) => done(1, '❌ ' + e.stack));
