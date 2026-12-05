// Start mock + app (zonder venster), doorloopt de flow via de app-API en controleert de uitkomst.
// Gebruik: node test/run-test.cjs <scenario>   (zie mock.cjs voor de scenario's)
'use strict';
const { spawn } = require('node:child_process');
const path = require('node:path');
const fs = require('node:fs');
const os = require('node:os');
const scen = process.argv[2] || 'full';
const MP = 47000 + Math.floor(Math.random() * 900);
const data = fs.mkdtempSync(path.join(os.tmpdir(), 'bmtest-'));
// Scenario's die pas na het instellen "kapot" mogen gaan, starten als 'simple' en wisselen daarna.
const LATE = ['degraded'];
const MULTI = ['multi', 'multifull'].includes(scen); // 3 dagen die samen openen
const LEAD = { degraded: 75, netdown: 40 }[scen] || 40;
const mock = spawn(process.execPath, [path.join(__dirname, 'mock.cjs')], { env: { ...process.env, MOCK_PORT: MP, MOCK_SCEN: LATE.includes(scen) || scen === 'multi' ? 'simple' : scen, MOCK_LEAD: String(LEAD), MOCK_WR: '15', MOCK_DAYS: MULTI ? '3' : '1' }, stdio: ['ignore', 'pipe', 'inherit'] });
const env = { ...process.env, BLOKMAP_API: `http://127.0.0.1:${MP}/api`, BLOKMAP_AUTH: `http://127.0.0.1:${MP}/auth/api`, BLOKMAP_DATA: data, BLOKMAP_TASK: 'BlokmapReserverenTEST', BLOKMAP_NO_WINDOW: '1', BLOKMAP_PROBE_MARGIN_MS: '5000' };
let app, base, token;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const call = async (p, body) => { const r = await fetch(base + p, { method: body === undefined ? 'GET' : 'POST', headers: { 'x-token': token, 'Content-Type': 'application/json' }, body: body === undefined ? undefined : JSON.stringify(body) }); return r.json(); };
const out = [];
const say = (m) => { out.push(m); if (!process.env.QUIET) console.log(m); };
function fail(m) { if (process.env.QUIET) console.log(out.join('\n')); console.log(`❌ [${scen}] ${m}`); cleanup(1); }
function cleanup(code) { try { app.kill(); } catch {} try { mock.kill(); } catch {} process.exit(code); }
setTimeout(() => fail('timeout'), 200_000);
(async () => {
  await sleep(600);
  app = spawn(process.execPath, [path.join(__dirname, '..', 'main.cjs')], { env, stdio: ['ignore', 'pipe', 'pipe'] });
  app.stderr.on('data', (d) => process.stderr.write('[app-err] ' + d));
  await new Promise((res) => app.stdout.on('data', (d) => {
    const s = String(d);
    for (const line of s.split('\n')) {
      const m = line.match(/http:\/\/127\.0\.0\.1:(\d+)\/\?t=([a-f0-9]+)/);
      if (m) { base = `http://127.0.0.1:${m[1]}`; token = m[2]; res(); }
      else if (line.trim() && process.env.VERBOSE) console.log('   app> ' + line);
    }
  }));
  const st0 = await call('/api/session'); if (st0.loggedIn) fail('had niet ingelogd mogen zijn');
  const bad = await call('/api/login/manual', { text: 'blokmap_access_token=X; blokmap_refresh_token=Y' }); if (bad.ok) fail('foute cookies geaccepteerd');
  const lg = await call('/api/login/manual', { text: JSON.stringify([{ name: 'blokmap_access_token', value: 'A1' }, { name: 'blokmap_refresh_token', value: 'R1' }, { name: 'other', value: 'z' }]) });
  if (!lg.ok) fail('login: ' + JSON.stringify(lg));
  say(`✔ login (Cookie-Editor JSON) als ${lg.me.name}`);
  const days = (await call('/api/days?loc=70')).days;
  if (days.length !== (MULTI ? 3 : 1)) fail('verwacht precies ' + (MULTI ? 3 : 1) + ' dag(en) (de al open dag van vandaag moet weg zijn): ' + JSON.stringify(days.map((d) => d.day)));
  say(`✔ dagenlijst: ${days.map((d) => d.day)} (open dag van vandaag correct verborgen)`);
  const badCfg = await call('/api/config', { loc: 70, day: new Date().toLocaleDateString('en-CA', { timeZone: 'Europe/Brussels' }), slotIds: [99] });
  if (badCfg.ok) fail('config voor vandaag geaccepteerd!'); else say('✔ config voor vandaag geweigerd: ' + badCfg.error);
  const friends = (await call('/api/friends')).friends;
  const allSlots = ['full', 'onefull', 'norequeue'].includes(scen);
  const pick = allSlots || scen === 'multifull' ? days[0].slots.map((s) => s.id) : days[0].slots.slice(0, 2).map((s) => s.id);
  const cfg = await call('/api/config', { loc: 70, ...(MULTI ? { days: days.map((d) => d.day).reverse() } : { day: days[0].day }), slotIds: pick, friendIds: scen === 'full' ? [friends[0].id] : [] });
  if (!cfg.ok) fail('config: ' + cfg.error);
  if (!cfg.cfg.profileId) fail('profileId niet bewaard in de keuze');
  say(`✔ config opgeslagen: ${cfg.cfg.slotIds.length} blokken, venster ${cfg.cfg.reservableFrom}`);
  if (MULTI) {
    const dd = cfg.cfg.days;
    if (!Array.isArray(dd) || dd.length !== 3 || dd.some((d, i) => d.day !== days[i].day || d.slotIds.length !== pick.length || d.slotIds.some((id) => !days[i].slots.some((s) => s.id === id)))) fail('dagen niet goed opgeslagen: ' + JSON.stringify(dd));
    if (cfg.cfg.day !== days[0].day || cfg.cfg.slotIds.length !== 3 * pick.length) fail('samenvatting van de keuze klopt niet');
    say(`✔ ${dd.length} dagen opgeslagen, elk met dezelfde uren: ${dd.map((d) => d.day + ' [' + d.slotIds + ']').join(' | ')}`);
  }
  if (scen === 'simple' || scen === 'multi') {
    const ck = await call('/api/check', {});
    const probe = ck.checks.find((c) => /Proefaanvraag/.test(c.text));
    if (!probe || !probe.ok || ck.checks.some((c) => /Proefaanvraag/.test(c.text) && !c.ok)) fail('proefaanvraag in de test-knop faalt: ' + JSON.stringify(ck.checks));
    if (MULTI && !/voor 3 van de 3 dagen/.test(probe.text)) fail('proefaanvraag niet voor elke dag gedaan: ' + probe.text);
    say('✔ test-knop: ' + ck.checks.map((c) => (c.ok ? '✓ ' : '✗ ') + c.text).join(' | '));
  }
  if (LATE.includes(scen)) await fetch(`http://127.0.0.1:${MP}/setscen?s=${scen}`);
  const w = await call('/api/wait', {}); if (!w.ok) fail('wait: ' + w.error);
  let last = '';
  for (;;) {
    await sleep(500);
    const st = await call('/api/state');
    const e = st.engine;
    const line = `${e.phase} | ${e.results.map((r) => `${r.label}:${r.state || '-'}`).join(' ')}`;
    if (line !== last) { say(`   ${new Date().toISOString().slice(11, 19)} ${line}`); last = line; }
    if (!e.running && ['done', 'error', 'idle'].includes(e.phase)) {
      const ms = await (await fetch(`http://127.0.0.1:${MP}/stats`)).json();
      say('--- log ---'); for (const l of st.log) say(`   ${l.level.padEnd(5)} ${l.msg}`);
      say('--- mock --- ' + JSON.stringify(ms));
      const states = e.results.map((r) => r.state);
      const saved = JSON.parse(fs.readFileSync(path.join(data, 'laatste-resultaat.json'), 'utf8'));
      if (saved.phase !== e.phase) fail('laatste-resultaat.json klopt niet met de afloop');
      if (ms.reused) fail('refresh-token hergebruikt!');
      if (ms.mixed) fail('een aanvraag bevatte blokken van meerdere dagen!');
      const allCreated = e.phase === 'done' && states.every((s) => s === 'Created');
      if (scen === 'full') {
        if (!allCreated) fail('verwacht alle 5 blokken Created');
        if (ms.requeues !== 1) fail('verwacht precies 1x "opnieuw indienen" voor het afgewezen blok, kreeg ' + ms.requeues);
      } else if (scen === 'multi') {
        if (!allCreated || states.length !== 6) fail('verwacht 6 blokken (3 dagen x 2) Created: ' + states);
        if (new Set(e.results.map((r) => r.day)).size !== 3) fail('resultaten missen de dag');
        if (ms.posts !== 6) fail('verwacht 3 proefaanvragen + 3 echte aanvragen (één per dag), kreeg ' + ms.posts + ' POSTs');
      } else if (scen === 'multifull') {
        const by = (k) => e.results.filter((r) => r.day === days[k].day).map((r) => r.state);
        if (e.phase !== 'done' || by(0).length !== 5 || !by(0).every((x) => x === 'Created') || !by(2).every((x) => x === 'Created') || by(2).length !== 5) fail('dag 1 en 3 moeten volledig gereserveerd zijn: ' + JSON.stringify([by(0), by(1), by(2)]));
        if (by(1).some((x) => x)) fail('de volzette dag 2 mag niets hebben: ' + by(1));
        if (ms.requeues !== 1) fail('verwacht 1x opnieuw indienen (afgewezen blok van dag 1), kreeg ' + ms.requeues);
      } else if (scen === 'norequeue') {
        if (!allCreated) fail('verwacht alle 5 blokken Created (terugval op nieuwe aanvraag)');
      } else if (scen === 'onefull') {
        if (e.phase !== 'done' || states.filter((s) => s === 'Created').length !== 4 || states[2]) fail('verwacht 4 blokken Created en het volle blok niet: ' + states);
      } else if (['skew', 'netdown', 'simple', 'degraded', 'auth5xx', 'shift'].includes(scen)) {
        if (!allCreated) fail('verwacht alles gereserveerd: ' + states);
        if (scen === 'simple' && ms.posts !== 2) fail('verwacht 1 proefaanvraag + 1 echte aanvraag, kreeg ' + ms.posts + ' POSTs');
      } else if (scen === 'asyncvis') {
        if (!allCreated) fail('verwacht alles gereserveerd: ' + states);
        if (ms.posts !== 1) fail('aanvraag onnodig herhaald: ' + ms.posts + ' POSTs');
      } else if (scen === 'expired') {
        if (e.phase !== 'error' || !/sessie/i.test(e.error)) fail('verwacht nette sessie-fout');
        if (ms.posts) fail('mag niets posten');
      } else if (scen === 'allfull') {
        if (e.phase !== 'done' || states.some((s) => s)) fail('verwacht niets gereserveerd, nette afloop');
        if (ms.posts > 6) fail('te veel POSTs bij Full: ' + ms.posts);
      } else fail('onbekend scenario');
      console.log(`✅ SCENARIO ${scen} geslaagd (${ms.posts} POSTs, ${ms.refreshes} sessieverversingen)`);
      cleanup(0);
    }
  }
})().catch((e) => fail(e.stack));
