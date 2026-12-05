// Draait de app (zonder venster) tegen de ECHTE Blokmap met je echte login en opgeslagen keuze, en voert de
// "Test of alles klaar staat"-knop uit. Er wordt niets gepland en niets gereserveerd: de proefaanvraag gaat
// alleen door als de gekozen blokken nog niet reserveerbaar zijn (Blokmap weigert ze dan met "nog niet open").
// Gebruik: node test/live-check.cjs            (bron)   of   APP_EXE="...exe" node test/live-check.cjs
// De gewone app moet dicht zijn (anders neemt die de oproep over en stopt deze test meteen).
'use strict';
const { spawn } = require('node:child_process');
const path = require('node:path');
const fs = require('node:fs');
const data = path.join(process.env.LOCALAPPDATA, 'BlokmapReserveren');
const env = { ...process.env, BLOKMAP_NO_WINDOW: '1', BLOKMAP_TASK: process.env.BLOKMAP_TASK || 'BlokmapReserverenTEST' };
delete env.BLOKMAP_API; delete env.BLOKMAP_AUTH; delete env.BLOKMAP_DATA;
const app = spawn(process.env.APP_EXE || process.execPath, process.env.APP_EXE ? [] : [path.join(__dirname, '..', 'main.cjs')], { env, stdio: ['ignore', 'pipe', 'pipe'] });
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const stop = (code) => { try { app.kill(); } catch {} process.exit(code); };
setTimeout(() => { console.log('❌ timeout'); stop(1); }, 90_000);
(async () => {
  let inst = null;
  for (let i = 0; i < 60 && !inst; i++) { await sleep(250); try { const x = JSON.parse(fs.readFileSync(path.join(data, 'instance.json'), 'utf8')); if (x.pid === app.pid) inst = x; } catch {} }
  if (!inst) { console.log('❌ app startte niet (staat de gewone app nog open?)'); stop(1); }
  const call = async (p, body) => (await fetch(`http://127.0.0.1:${inst.port}${p}`, { method: body === undefined ? 'GET' : 'POST', headers: { 'x-token': inst.token, 'Content-Type': 'application/json' }, body: body === undefined ? undefined : JSON.stringify(body) })).json();
  const s = await call('/api/session');
  console.log('sessie:', s.loggedIn ? 'ingelogd' : `NIET ingelogd ${JSON.stringify(s)}`);
  if (!s.loggedIn) stop(1);
  const days = await call('/api/days?loc=70');
  console.log('kiesbare dagen:', (days.days || []).map((d) => `${d.day} (${d.slots.length} blokken, opent ${d.reservableFrom})`).join(' | ') || JSON.stringify(days));
  const fr = await call('/api/friends');
  console.log('vrienden:', (fr.friends || []).length);
  // LIVE_DAYS=2026-12-07,2026-12-08: bewaart eerst een keuze voor die dagen (alle blokken, de vrienden van de
  // vorige keuze), zodat de test-knop hieronder voor elke dag een proefaanvraag doet. Er wordt niets gepland.
  if (process.env.LIVE_DAYS) {
    const want = process.env.LIVE_DAYS.split(',').map((x) => x.trim()).filter(Boolean);
    const first = (days.days || []).find((d) => d.day === want[0]);
    if (!first) { console.log('❌ dag niet kiesbaar: ' + want[0]); stop(1); }
    const old = JSON.parse(fs.readFileSync(path.join(data, 'config.json'), 'utf8'));
    const c = await call('/api/config', { loc: 70, days: want, slotIds: first.slots.map((x) => x.id), friendIds: old.friendIds || [], friendNames: old.friendNames || [] });
    if (!c.ok) { console.log('❌ keuze bewaren mislukt: ' + c.error); stop(1); }
    console.log('keuze bewaard:', c.cfg.days.map((d) => `${d.day} (${d.slotIds.length} blokken)`).join(' | '), '· vrienden:', c.cfg.friendIds.length, '· opent', c.cfg.reservableFrom);
  }
  const ck = await call('/api/check', {});
  for (const c of ck.checks || []) console.log(`  ${c.ok ? '✓' : '✗'} ${c.text.replace(s.me?.name || '\u0000', '<naam>')}`);
  const st = await call('/api/state');
  for (const l of st.log.slice(-6)) console.log(`  log ${l.level}: ${l.msg.replace(s.me?.username || '\u0000', '<gebruiker>')}`);
  const bad = (ck.checks || []).filter((c) => !c.ok && !/geen automatische start/i.test(c.text));
  console.log(bad.length ? '❌ niet alles in orde' : '✅ live-check in orde (op de planning na, die maak je in de app)');
  stop(bad.length ? 1 : 0);
})().catch((e) => { console.log('❌', e.message); stop(1); });
