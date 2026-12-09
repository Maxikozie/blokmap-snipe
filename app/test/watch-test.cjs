// Test "Vrije plaatsen" (de watcher) tegen de nagebootste Blokmap, via de pipe van de app (zonder venster).
//  1. volzet blok: de watcher meldt niets en vraagt niets aan
//  2. er komt een plaats vrij: "alleen melden" meldt het één keer (event "free"), nog altijd zonder aanvraag
//  3. "meteen reserveren": iemand anders is eerst sneller (Full), daarna lukt het (status "booked")
//  4. een blok dat je zelf al hebt, wordt overgeslagen en nooit aangevraagd
//  5. een kijkvenster dat later begint, plant een Windows-taak (test-naam) die bij stoppen weer weg is
// Gebruik: node test/watch-test.cjs   of   APP_EXE="...exe" node test/watch-test.cjs
'use strict';
const { spawn, spawnSync } = require('node:child_process');
const path = require('node:path'); const fs = require('node:fs'); const os = require('node:os');
const { EXE, makeCall, waitReady } = require('./client.cjs');
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const MP = 48500 + Math.floor(Math.random() * 90);
const data = fs.mkdtempSync(path.join(os.tmpdir(), 'bmwatch-'));
const TASK = 'BlokmapReserverenTESTA';
const mock = spawn(process.execPath, [path.join(__dirname, 'mock.cjs')], { env: { ...process.env, MOCK_PORT: MP, MOCK_SCEN: 'simple', MOCK_LEAD: '3600' }, stdio: 'ignore' });
const env = { ...process.env, BLOKMAP_API: `http://127.0.0.1:${MP}/api`, BLOKMAP_AUTH: `http://127.0.0.1:${MP}/auth/api`, BLOKMAP_DATA: data, BLOKMAP_TASK: TASK, BLOKMAP_NO_WINDOW: '1', BLOKMAP_NO_TOAST: '1', BLOKMAP_WATCH_POLL_MS: '600' };
let app;
const ps = (cmd) => spawnSync('powershell.exe', ['-NoProfile', '-NonInteractive', '-Command', cmd], { encoding: 'utf8' }).stdout.trim();
const taskExists = () => ps(`if (Get-ScheduledTask -TaskName '${TASK}Vrij' -ErrorAction SilentlyContinue) { 'ja' } else { 'nee' }`) === 'ja';
function done(code, msg) {
  console.log(msg);
  if (code) { try { console.log(fs.readFileSync(path.join(data, 'log.txt'), 'utf8')); } catch {} }
  try { app?.kill(); } catch {} try { mock.kill(); } catch {}
  ps(`Unregister-ScheduledTask -TaskName '${TASK}Vrij' -Confirm:$false -ErrorAction SilentlyContinue`);
  try { fs.rmSync(data, { recursive: true, force: true }); } catch {}
  process.exit(code);
}
setTimeout(() => done(1, '❌ timeout'), 150_000);
const ok = (c, m) => { if (!c) done(1, '❌ ' + m); console.log('✔ ' + m); };
const mockGet = async (p) => (await fetch(`http://127.0.0.1:${MP}${p}`)).json();
(async () => {
  await sleep(600);
  fs.writeFileSync(path.join(data, 'cookies.txt'), 'blokmap_access_token=A1; blokmap_refresh_token=R1\n');
  await mockGet('/seedres?id=902'); // 902 heb je zelf al
  app = spawn(EXE, [], { env, stdio: 'ignore' });
  await waitReady(data);
  const call = makeCall(data);
  const state = async () => (await call('/api/watch/state')).watch;
  const waitFor = async (pred, ms, what) => {
    const until = Date.now() + ms;
    for (;;) { const s = await state(); if (pred(s)) return s; if (Date.now() > until) done(1, `❌ ${what}: ${JSON.stringify({ phase: s.phase, slots: s.slots.map((x) => `${x.id}:${x.status}:${x.free}`), events: s.events.map((e) => e.kind + ' ' + e.text), error: s.error })}`); await sleep(250); }
  };
  const slot = (s, id) => s.slots.find((x) => x.id === id);
  const posts = async () => (await mockGet('/stats')).postIds;

  // Wat kan je volgen?
  const opt = await call('/api/watch/options?loc=70');
  const tom = (opt.days || []).find((d) => d.slots.some((x) => x.id === 901));
  ok(tom && tom.slots.map((x) => x.id).join() === '901,902,903', `opties: morgen (${tom?.day}) met de blokken 901, 902, 903`);
  ok(!opt.days.some((d) => d.slots.some((x) => x.id > 100 && x.id < 200)), 'opties: blokken waarvan de reservatie nog niet open is, staan er niet bij');
  const o = Object.fromEntries(tom.slots.map((x) => [x.id, x]));
  ok(o[901].seats === 10 && o[901].free === 0 && !o[901].mine, '901: 10 plaatsen, volzet');
  ok(o[902].mine && o[903].free === 3, '902 is al van jou, 903 heeft 3 vrije plaatsen');
  ok(o[901].start === '09:00' && o[901].end === '12:00' && o[901].endsAt > o[901].startsAt, '901: uren en tijdstippen kloppen');

  const bad = await call('/api/watch/start', { loc: 70, days: [], untilMs: Date.now() + 600_000 });
  ok(!bad.ok && /minstens één blok/.test(bad.error), `lege keuze geweigerd: ${bad.error}`);

  const base = { loc: 70, locName: 'Mock Bibliotheek', days: [{ day: tom.day, slotIds: [901, 902], slotLabels: ['09:00–12:00', '12:30–16:00'] }], fromMs: Date.now() - 1000, untilMs: Date.now() + 20 * 60_000 };

  // 1. Alleen melden, alles volzet
  const st1 = await call('/api/watch/start', { ...base, autoBook: false });
  ok(st1.ok && st1.watch.running && st1.watch.phase === 'watching', 'alleen melden gestart');
  let s = await waitFor((x) => x.checks >= 3, 15_000, 'kijkt niet');
  ok(slot(s, 901).status === 'watching' && slot(s, 901).free === 0, '901 volzet: de watcher kijkt');
  ok(slot(s, 902).status === 'mine', '902 overgeslagen: je hebt het al');
  ok(!s.events.some((e) => e.kind === 'free'), 'niets gemeld zolang het volzet is');
  ok((await posts()).length === 0, 'geen enkele aanvraag');

  // 2. Er komt een plaats vrij (ook in 902, dat van jou is)
  await mockGet('/setfree?id=901&n=1');
  await mockGet('/setfree?id=902&n=2');
  s = await waitFor((x) => slot(x, 901).status === 'free', 10_000, '901 vrij niet gemeld');
  const c0 = s.checks;
  s = await waitFor((x) => x.checks >= c0 + 4, 15_000, 'kijkt niet verder');
  const frees = s.events.filter((e) => e.kind === 'free');
  ok(frees.length === 1 && /09:00–12:00/.test(frees[0].text), `één melding: "${frees[0]?.text}"`);
  ok(slot(s, 902).status === 'mine', '902 blijft overgeslagen (al van jou), ook nu er plaats is');
  let log = fs.readFileSync(path.join(data, 'log.txt'), 'utf8');
  ok((log.match(/melding: Plaats vrij/g) || []).length === 1, 'precies één Windows-melding (niet herhaald)');
  ok((await posts()).length === 0, 'alleen melden: nog altijd geen enkele aanvraag');
  // weer volzet, en opnieuw vrij → opnieuw gemeld
  await mockGet('/setfree?id=901&n=0');
  await waitFor((x) => slot(x, 901).status === 'watching', 10_000, '901 niet terug "watching" na volzet');
  await mockGet('/setfree?id=901&n=2');
  s = await waitFor((x) => x.events.filter((e) => e.kind === 'free').length === 2, 10_000, 'tweede vrije periode niet gemeld');
  ok(slot(s, 901).status === 'free', 'na opnieuw volzet en weer vrij: opnieuw gemeld');
  ok((await posts()).length === 0, 'alleen melden: geen enkele aanvraag');

  await call('/api/watch/stop', {});
  s = await state();
  ok(!s.running && s.phase === 'idle', 'gestopt');
  const saved = (await call('/api/watch/state')).saved;
  ok(saved && saved.days[0].slotIds.join() === '901,902', 'de keuze blijft bewaard na stoppen');
  ok((await call('/api/watch/resume', {})).running === false, 'na stoppen start "resume" niets opnieuw');

  // 3. Meteen reserveren
  await mockGet('/setfree?id=901&n=0');
  const st2 = await call('/api/watch/start', { ...base, autoBook: true, zoneIds: [152], zoneNames: ['Tafel C'] });
  ok(st2.ok, 'meteen reserveren gestart');
  s = await waitFor((x) => x.checks >= 3, 15_000, 'kijkt niet');
  ok((await posts()).length === 0 && slot(s, 902).status === 'mine', 'volzet: nog geen aanvraag, 902 overgeslagen');
  await mockGet('/setfree?id=901&n=1&race=1'); // iemand anders is sneller
  s = await waitFor((x) => x.events.some((e) => /sneller/.test(e.text)), 10_000, 'Full niet als "iemand was sneller" behandeld');
  ok(slot(s, 901).status === 'watching', 'na "Full": verder kijken');
  ok((await posts()).join() === '901', 'precies één aanvraag, alleen voor 901');
  await mockGet('/setfree?id=901&n=1');
  s = await waitFor((x) => slot(x, 901).status === 'booked', 20_000, 'niet gereserveerd');
  ok(/Tafel C/.test(slot(s, 901).detail), `gereserveerd met detail "${slot(s, 901).detail}"`);
  ok(s.events.some((e) => e.kind === 'booked'), 'event "booked"');
  s = await waitFor((x) => !x.running && x.phase === 'done', 10_000, 'stopt niet uit zichzelf als er niets meer te volgen is');
  ok(s.events[s.events.length - 1].kind === 'info', 'klaar: niets meer te volgen (laatste toestand blijft zichtbaar)');
  const p = await posts();
  ok(p.join() === '901,901', `precies de verwachte aanvragen: [${p}] (nooit 902)`);
  log = fs.readFileSync(path.join(data, 'log.txt'), 'utf8');
  ok(/melding: Gereserveerd/.test(log), 'melding "Gereserveerd" verstuurd');
  ok((await call('/api/watch/resume', {})).running === false, 'afgelopen watcher start niet opnieuw');

  // 4. Later beginnen: Windows-taak (test-naam) gepland en bij stoppen weer weg
  const later = Date.now() + 30 * 60_000;
  const st3 = await call('/api/watch/start', { ...base, fromMs: later, untilMs: later + 3_600_000, autoBook: false });
  ok(st3.ok && st3.watch.phase === 'waiting' && Math.abs(st3.watch.taskAt - later) < 2000, 'later beginnen: fase "waiting" en een geplande start');
  ok(taskExists(), `Windows-taak ${TASK}Vrij bestaat`);
  await call('/api/watch/stop', {});
  ok(!taskExists(), 'na stoppen is de taak weg');
  ok((await posts()).length === 2, 'geen extra aanvragen');
  done(0, '✅ vrije-plaatsen-test geslaagd');
})().catch((e) => done(1, '❌ ' + e.stack));
