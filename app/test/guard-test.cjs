// Test de Incheckwacht tegen de nagebootste Blokmap, via de pipe van de app (zonder venster, zonder echte meldingen).
// Seconden in plaats van minuten: kortere tijden via BLOKMAP_GUARD_*_MS en reservaties met createdAt = nu op een
// blok dat al loopt (het check-in-venster begint dan nu en is maar zo lang als scanEnd van de zone).
// Elk scenario heeft zijn eigen nep-Blokmap, eigen datamap, eigen app en eigen taaknaam (BlokmapReserverenTESTG<n>).
//   off             uit: geen enkele oproep, geen taak
//   warn            alleen waarschuwen: melding, geen DELETE, daarna "Check-in gemist"
//   release         waarschuwen en vrijgeven: DELETE met alleen het eerste blok, op tijd; de rest blijft; gebeurtenissen en bestand
//   checked-in      ingecheckt voor het moment: niets
//   race            ingecheckt tussen de waarschuwing en het vrijgeven: geen DELETE
//   hold            "Niet vrijgeven": geen DELETE
//   unhold          "Toch vrijgeven" na het aangekondigde tijdstip: eerst opnieuw waarschuwen, dan pas vrijgeven
//   bad-file        kapot incheckwacht.json: apart gezet (.bad), de wacht staat uit
//   non-scannable   zone zonder check-in: niets
//   mixed-zone      tweede blok in een zone zonder check-in: wel waarschuwen, niet vrijgeven
//   unknown-zone    de zones lezen mislukt: één melding "Einde check-in niet gekend", geen waarschuwing, geen DELETE
//   series          twee aansluitende blokken + één na een pauze: alleen de eerste twee
//   buddies         met een study buddy: waarschuwen en vrijgeven, alleen je eigen eerste blok
//   delete-fails    DELETE mislukt: drie pogingen, melding "niet gelukt", niets als vrijgegeven gemarkeerd
//   late-start      de app start na de vrijgavetijd: eerst waarschuwen, NOTICE later vrijgeven
//   late-safety     de app start binnen SAFETY voor het einde: waarschuwen, "te laat", geen DELETE
//   other-user      aangezet voor een ander account: geen lezing van de reservaties
//   session-expired sessie verlopen: één melding, daarna stil (ook na porren)
//   outage          Blokmap antwoordt niet op het moment: een handvol lezingen (geen lus), daarna toch de waarschuwing
//   outage-quit     idem bij een start door de taak: de app blijft tot er niets meer kan, en stopt dan vanzelf
//   no-rebook       "Vrije plaatsen" boekt een blok, de wacht geeft het vrij, na een herstart wordt het niet opnieuw geboekt
//   task            Windows-taak (test-naam) voor een blok morgen; --guard naast een open app; --guard die vanzelf stopt
//   ended-present   ingecheckt in een eerste blok dat al voorbij is, de volgende blokken Created: één ingecheckte reeks, niets
// Gebruik: node test/guard-test.cjs [scenario ...]   of   APP_EXE="...exe" node test/guard-test.cjs
'use strict';
const { spawn, spawnSync } = require('node:child_process');
const path = require('node:path'); const fs = require('node:fs'); const os = require('node:os');
const { EXE, makeCall, waitReady } = require('./client.cjs');
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const T = { WARN: 60_000, LEAD: 8_000, NOTICE: 3_000, SAFETY: 3_000, AFTER: 2_000 };
const BASE = 48800 + Math.floor(Math.random() * 40) * 25;
const ONLY = process.argv.slice(2);
const PS = ['-NoProfile', '-NonInteractive', '-Command'];
const psSync = (cmd) => (spawnSync('powershell.exe', [...PS, cmd], { encoding: 'utf8' }).stdout || '').trim();
// Asynchroon: spawnSync hield de hele node-lus (alle scenario's tegelijk) seconden op, wat tijdgevoelige scenario's
// (race) deed mislukken.
const ps = (cmd) => new Promise((r) => {
  const p = spawn('powershell.exe', [...PS, cmd], { stdio: ['ignore', 'pipe', 'ignore'] });
  let out = '';
  p.stdout.on('data', (d) => { out += d; });
  p.on('error', () => r(''));
  p.on('close', () => r(out.trim()));
});
const taskExists = async (name) => (await ps(`if (Get-ScheduledTask -TaskName '${name}' -ErrorAction SilentlyContinue) { 'ja' } else { 'nee' }`)) === 'ja';
const taskInfo = (name) => ps(`$t = Get-ScheduledTask -TaskName '${name}' -ErrorAction SilentlyContinue; if ($t) { ($t | Get-ScheduledTaskInfo).NextRunTime.ToString('o') + '|' + $t.Actions[0].Arguments }`);
const removeTasksCmd = (task) => `foreach ($n in @('${task}Wacht', '${task}Vrij', '${task}')) { Unregister-ScheduledTask -TaskName $n -Confirm:$false -ErrorAction SilentlyContinue }`;
const removeTasks = (task) => ps(removeTasksCmd(task));
class Fail extends Error {}
class Skip extends Error {}
const exitOf = (p, ms) => new Promise((r) => { if (p.exitCode !== null) return r(p.exitCode); const t = setTimeout(() => r(null), ms); p.once('exit', (c) => { clearTimeout(t); r(c ?? -1); }); });

async function scenario(i, name, fn) {
  const TASK = `BlokmapReserverenTESTG${i}`;
  const MP = BASE + i;
  const data = fs.mkdtempSync(path.join(os.tmpdir(), `bmguard-${name}-`));
  const mock = spawn(process.execPath, [path.join(__dirname, 'mock.cjs')], { env: { ...process.env, MOCK_PORT: MP, MOCK_SCEN: 'simple', MOCK_LEAD: '3600' }, stdio: 'ignore' });
  const env = {
    ...process.env, BLOKMAP_API: `http://127.0.0.1:${MP}/api`, BLOKMAP_AUTH: `http://127.0.0.1:${MP}/auth/api`, BLOKMAP_DATA: data, BLOKMAP_TASK: TASK,
    BLOKMAP_NO_WINDOW: '1', BLOKMAP_NO_TOAST: '1', BLOKMAP_WATCH_POLL_MS: '600', BLOKMAP_ZONES_KEEP_MS: '0',
    BLOKMAP_GUARD_WARN_MS: String(T.WARN), BLOKMAP_GUARD_LEAD_MS: String(T.LEAD), BLOKMAP_GUARD_NOTICE_MS: String(T.NOTICE), BLOKMAP_GUARD_SAFETY_MS: String(T.SAFETY),
    BLOKMAP_GUARD_AFTER_MS: String(T.AFTER), BLOKMAP_GUARD_POLL_MS: '60000', BLOKMAP_GUARD_RETRY_MS: '800',
  };
  const apps = [];
  const lines = [];
  const h = {
    name, data, TASK, env,
    mock: async (p) => (await fetch(`http://127.0.0.1:${MP}${p}`)).json(),
    stats: () => h.mock('/stats'),
    async seed(q = '') { const s = await h.mock('/seedmine?' + q); if (!s.rows) throw new Skip('te dicht bij middernacht (blokken van vandaag); probeer na 00:25 opnieuw'); h.s = s; return s; },
    cookies(text = 'blokmap_access_token=A1; blokmap_refresh_token=R1') { fs.writeFileSync(path.join(data, 'cookies.txt'), text + '\n'); },
    guard(o) { fs.writeFileSync(path.join(data, 'incheckwacht.json'), JSON.stringify({ mode: 'release', owner: 'me-1', wake: false, leadMin: 5, ...o })); },
    file() { try { return JSON.parse(fs.readFileSync(path.join(data, 'incheckwacht.json'), 'utf8')); } catch { return {}; } },
    async start(args = [], extra = {}) {
      const a = spawn(EXE, args, { env: { ...env, ...extra }, stdio: 'ignore' });
      apps.push(a); h.app = a;
      await waitReady(data);
      h.call = makeCall(data);
      return a;
    },
    spawn(args) { const a = spawn(EXE, args, { env, stdio: 'ignore' }); apps.push(a); return a; },
    async state() { return (await h.call('/api/guard/state')).guard; },
    log() { try { return fs.readFileSync(path.join(data, 'log.txt'), 'utf8'); } catch { return ''; } },
    count(re) { return (h.log().match(re) || []).length; },
    ok(c, m) { if (!c) throw new Fail(m); lines.push('✔ ' + m); },
    async waitFor(pred, ms, what) {
      const until = Date.now() + ms;
      for (;;) { const v = await pred(); if (v) return v; if (Date.now() > until) throw new Fail(what); await sleep(200); }
    },
    // Tot dit tijdstip wachten (klok van de pc; de nep-Blokmap draait op dezelfde pc).
    until: (t) => sleep(Math.max(0, t - Date.now())),
    key: (s) => `${s.slots[0].day}|70|${s.slots[0].startTime.slice(0, 5)}`,
    anchor: (s) => Date.parse(s.rows[0].createdAt),
    kinds: () => (h.file().events || []).filter((e) => e.kind !== 'info').map((e) => e.kind).join(','),
    kill() { for (const a of apps) try { a.kill(); } catch {} },
  };
  try {
    for (let k = 0; ; k++) { try { await h.stats(); break; } catch (e) { if (k > 50) throw e; await sleep(100); } } // nep-Blokmap klaar
    h.cookies();
    await fn(h);
    return { name, ok: true, lines };
  } catch (e) {
    if (e instanceof Skip) return { name, ok: true, skipped: e.message, lines };
    return { name, ok: false, lines, err: e instanceof Fail ? e.message : e.stack, log: h.log() };
  } finally {
    h.kill();
    try { mock.kill(); } catch {}
    await removeTasks(TASK);
    await sleep(300);
    try { fs.rmSync(data, { recursive: true, force: true }); } catch {}
  }
}

const NOTE = /melding: Nog niet ingecheckt — Mock Bibliotheek \d\d:\d\d–\d\d:\d\d: /;
const scen = {
  async off(h) {
    await h.mock('/setzone?id=152&scanEnd=20');
    await h.seed('created=now');
    h.guard({ mode: 'off' });
    await h.start();
    await h.call('/api/guard/wake', {});
    await sleep(5000);
    const st = await h.stats();
    h.ok(st.reqs === 0 && st.authReqs === 0, `uit: geen enkele oproep naar Blokmap (${st.reqs})`);
    const g = await h.state();
    h.ok(g.mode === 'off' && !g.active && g.series.length === 0 && g.taskAt == null && g.nextAt == null, 'toestand: uit, niets gevolgd, geen volgend moment, geen taak');
    h.ok(!(await taskExists(h.TASK + 'Wacht')), 'geen Windows-taak');
    h.ok(h.count(/melding:/g) === 0, 'geen melding');
  },

  async warn(h) {
    await h.mock('/setzone?id=152&scanEnd=20');
    const s = await h.seed('created=now');
    h.guard({ mode: 'warn' });
    await h.start();
    await h.waitFor(() => h.count(/melding: Nog niet ingecheckt/g) === 1, 8000, 'geen waarschuwing');
    const line = h.log().split('\n').find((l) => /melding: Nog niet ingecheckt/.test(l));
    h.ok(NOTE.test(line) && /scan je QR-code vóór \d\d:\d\d, of annuleer in de app\.\s*$/.test(line), `waarschuwing: "${line.trim().slice(line.indexOf('melding'))}"`);
    await h.waitFor(() => h.count(/melding: Check-in gemist/g) === 1, h.anchor(s) + 20_000 + 12_000 - Date.now(), 'geen "Check-in gemist"');
    h.ok(/Blokmap heeft je plaats vrijgegeven\./.test(h.log()), 'melding "Check-in gemist"');
    const st = await h.stats();
    h.ok(st.deletes.length === 0 && st.mine.join() === '801:Absent,802:Absent,803:Created', 'nooit een DELETE; Blokmap zette de reeks op afwezig');
    h.ok(h.kinds() === 'warn,missed' && h.file().series[h.key(s)].missed === true, `gebeurtenissen: ${h.kinds()}`);
    h.ok(h.count(/melding: Nog niet ingecheckt/g) === 1, 'één waarschuwing, niet herhaald');
  },

  async release(h) {
    await h.mock('/setzone?id=152&scanEnd=20');
    const s = await h.seed('created=now');
    const [B1, B2] = s.rows.map((r) => r.id);
    const a = h.anchor(s), closes = a + 20_000;
    h.guard({});
    await h.start();
    await h.waitFor(() => h.count(/melding: Nog niet ingecheckt/g) === 1, 8000, 'geen waarschuwing');
    const line = h.log().split('\n').find((l) => /melding: Nog niet ingecheckt/.test(l));
    h.ok(NOTE.test(line) && /check in vóór \d\d:\d\d\. Om \d\d:\d\d geeft de app je blok van \d\d:\d\d–\d\d:\d\d vrij; de blokken erna blijven staan\. Kom je nog\? Open de app en kies ‘Niet vrijgeven’\./.test(line), 'waarschuwing kondigt het vrijgeven van het eerste blok aan');
    const g = await h.state();
    const gs = g.series.find((x) => x.key === h.key(s));
    h.ok(g.active && gs && gs.willRelease && gs.warned && gs.closes === closes && gs.releaseAt === a + 12_000 && !gs.whyNot && /^\d\d:\d\d–\d\d:\d\d$/.test(gs.releaseBlock || ''), `toestand: actief, reeks ${gs?.label} wordt vrijgegeven om +12 s, check-in tot +20 s`);
    await h.waitFor(() => h.file().series?.[h.key(s)]?.released, closes + 5000 - Date.now(), 'niet vrijgegeven');
    const st = await h.stats();
    h.ok(st.deletes.length === 1 && JSON.stringify(st.deletes[0]) === JSON.stringify([B1]), 'precies één DELETE, met alleen het eerste blok');
    const m = h.file().series[h.key(s)];
    h.ok(st.delAt[0] >= a + 12_000 - 1100 && st.delAt[0] >= m.announced + T.NOTICE - 1100 && st.delAt[0] < closes - T.SAFETY + 500, `op tijd: ${((st.delAt[0] - a) / 1000).toFixed(1)} s na het begin van de check-in (vrijgeven vanaf 12 s, uiterlijk 17 s)`);
    h.ok(m.released && m.announced && m.warned && m.attempts === 0, 'bestand: aangekondigd, gewaarschuwd, vrijgegeven');
    const nr = h.file().norebook.map((n) => n.slot).sort().join();
    h.ok(nr === '801', `"Vrije plaatsen" mag 801 niet opnieuw boeken, 802 wel (${nr})`);
    h.ok(h.kinds() === 'warn,release' && h.count(/melding: Plaats vrijgegeven — Mock Bibliotheek \d\d:\d\d–\d\d:\d\d: je was niet ingecheckt\. Dat blok is weer vrij voor iemand anders\. Je blokken erna staan nog op je naam: check daarvoor op tijd in\./g) === 1, 'gebeurtenissen warn → release, melding "Plaats vrijgegeven"');
    h.ok(st.mine.join() === '802:Created,803:Created', 'blok 802 (erna) en 803 (andere reeks) blijven staan');
    await h.until(closes + T.AFTER + 2000);
    const st2 = await h.stats();
    h.ok(st2.deletes.length === 1 && !/Check-in gemist/.test(h.log()), 'daarna niets meer (geen tweede DELETE, geen "gemist")');
    h.ok(/incheckwacht: vrijgeven — Mock Bibliotheek .* \([0-9a-f]{8}\)/.test(h.log()) && !h.log().includes(B1) && !h.log().includes(B2), 'het logboek toont alleen verkorte ids');
  },

  async 'checked-in'(h) {
    await h.mock('/setzone?id=152&scanEnd=20');
    const s = await h.seed('created=now');
    await h.mock(`/setstate?id=${s.rows[0].id}&state=Present`);
    h.guard({});
    await h.start();
    await h.until(h.anchor(s) + 20_000 + T.AFTER + 1000);
    const st = await h.stats();
    h.ok(st.resReads > 0 && st.deletes.length === 0, 'gelezen, maar geen DELETE');
    h.ok(h.count(/melding:/g) === 0 && h.kinds() === '', 'geen waarschuwing, geen melding');
  },

  async race(h) {
    await h.mock('/setzone?id=152&scanEnd=20');
    const s = await h.seed('created=now');
    h.guard({});
    await h.start();
    await h.waitFor(() => h.count(/melding: Nog niet ingecheckt/g) === 1, 8000, 'geen waarschuwing');
    const gs = (await h.state()).series.find((x) => x.key === h.key(s));
    h.ok(gs?.willRelease, `vrijgeven gepland om +${((gs?.releaseAt - h.anchor(s)) / 1000).toFixed(1)} s`);
    // Net voor het moment ingecheckt (4 s ervoor: de wacht leest pas op het moment zelf opnieuw).
    await h.until(gs.releaseAt - 4000);
    await h.mock(`/setstate?id=${s.rows[0].id}&state=Present`);
    await h.until(h.anchor(s) + 20_000 + T.AFTER + 1000);
    const st = await h.stats();
    h.ok(st.deletes.length === 0, 'geen DELETE: de verse lezing vlak voor het vrijgeven zag de check-in');
    h.ok(!/melding: (Plaats vrijgegeven|Vrijgeven is niet gelukt|Check-in gemist)/.test(h.log()), 'geen verdere meldingen');
  },

  async hold(h) {
    await h.mock('/setzone?id=152&scanEnd=20');
    const s = await h.seed('created=now');
    h.guard({});
    await h.start();
    await h.waitFor(() => h.count(/melding: Nog niet ingecheckt/g) === 1, 8000, 'geen waarschuwing');
    h.ok((await h.call('/api/guard/hold', { key: h.key(s), hold: true })).ok, '"Niet vrijgeven" gekozen');
    const gs = (await h.state()).series.find((x) => x.key === h.key(s));
    h.ok(gs.hold && !gs.willRelease && gs.whyNot === 'je koos ‘Niet vrijgeven’', 'toestand: vastgehouden, wordt niet vrijgegeven');
    await h.waitFor(() => /melding: Check-in gemist/.test(h.log()), h.anchor(s) + 20_000 + 12_000 - Date.now(), 'geen "Check-in gemist"');
    const st = await h.stats();
    h.ok(st.deletes.length === 0 && h.file().series[h.key(s)].hold, 'geen DELETE; "Niet vrijgeven" bewaard');
    h.ok(!/Te laat|Vrijgeven is niet gelukt/.test(h.log()), 'geen "te laat"-melding voor een vastgehouden reeks');
  },

  async unhold(h) {
    // "Niet vrijgeven", dan na het aangekondigde tijdstip "Toch vrijgeven": eerst een nieuwe waarschuwing, pas NOTICE
    // daarna vrijgeven (nooit meteen op de oude aankondiging). Vrijgeven vanaf +30 s, uiterlijk +57 s.
    await h.mock('/setzone?id=152&scanEnd=60');
    const s = await h.seed('created=now');
    const a = h.anchor(s), closes = a + 60_000;
    h.guard({});
    await h.start([], { BLOKMAP_GUARD_LEAD_MS: '30000' });
    await h.waitFor(() => h.count(/melding: Nog niet ingecheckt/g) === 1, 8000, 'geen waarschuwing');
    h.ok((await h.call('/api/guard/hold', { key: h.key(s), hold: true })).ok, '"Niet vrijgeven" gekozen');
    await h.until(a + 31_000);
    const t = Date.now();
    h.ok((await h.call('/api/guard/hold', { key: h.key(s), hold: false })).ok, '"Toch vrijgeven" gekozen, na het aangekondigde tijdstip');
    await h.waitFor(() => h.count(/melding: Nog niet ingecheckt/g) === 2, 10_000, 'geen nieuwe waarschuwing na "Toch vrijgeven"');
    await h.waitFor(() => h.file().series?.[h.key(s)]?.released, closes + 5000 - Date.now(), 'niet vrijgegeven');
    const st = await h.stats();
    const m = h.file().series[h.key(s)];
    h.ok(st.deletes.length === 1 && m.announced >= t - 500 && st.delAt[0] >= m.announced + T.NOTICE - 1100, `vrijgegeven ${((st.delAt[0] - t) / 1000).toFixed(1)} s na "Toch vrijgeven", NOTICE na de nieuwe waarschuwing`);
  },

  async 'bad-file'(h) {
    // Een kapot bestand: apart gezet als .bad, met een gebeurtenis; de wacht staat uit en leest niets.
    fs.writeFileSync(path.join(h.data, 'incheckwacht.json'), '{ "mode": "release", "series": { kapot');
    await h.start();
    await h.call('/api/guard/wake', {});
    await h.waitFor(() => fs.existsSync(path.join(h.data, 'incheckwacht.json.bad')), 6000, 'geen incheckwacht.json.bad');
    await sleep(3000);
    const f = h.file();
    h.ok(f.mode === 'off' && (f.events || []).some((e) => e.kind === 'error' && /onleesbaar/.test(e.text)), 'nieuw bestand: uit, met een gebeurtenis');
    h.ok((await h.stats()).resReads === 0, 'uit: geen reservaties gelezen');
  },

  async 'non-scannable'(h) {
    await h.mock('/setzone?id=152&scannable=0');
    const s = await h.seed('created=now');
    h.guard({});
    await h.start();
    await sleep(6000);
    const st = await h.stats();
    h.ok(st.resReads > 0 && st.deletes.length === 0 && h.count(/melding:/g) === 0, 'zone zonder check-in: gelezen, geen waarschuwing, geen DELETE');
    const g = await h.state();
    h.ok(g.active && !g.series.some((x) => x.key === h.key(s)), 'de reeks staat niet bij de bewaakte reeksen');
  },

  async 'mixed-zone'(h) {
    await h.mock('/setzone?id=151&scannable=0');
    await h.mock('/setzone?id=152&scanEnd=20');
    const s = await h.seed('created=now&zones=152,151,150');
    h.guard({});
    await h.start();
    await h.waitFor(() => h.count(/melding: Nog niet ingecheckt/g) === 1, 8000, 'geen waarschuwing');
    h.ok(/De app geeft deze reservatie niet zelf vrij \(niet elke zone van deze reeks heeft een gekende check-in\)\./.test(h.log()), 'waarschuwing zegt dat de app niet zelf vrijgeeft, en waarom');
    await h.until(h.anchor(s) + 20_000 + 1000);
    h.ok((await h.stats()).deletes.length === 0 && !/Te laat/.test(h.log()), 'geen DELETE, geen "te laat"');
  },

  async 'unknown-zone'(h) {
    // Het eerste blok begon 20 min geleden: het einde van de check-in is niet te lezen, dus één melding (nooit vrijgeven).
    await h.mock('/setflag?f=zonefail');
    await h.mock('/setzone?id=152&scanEnd=20');
    await h.seed('created=now');
    h.guard({});
    await h.start();
    await h.waitFor(() => h.count(/melding: Einde check-in niet gekend/g) === 1, 8000, 'geen melding "Einde check-in niet gekend"');
    await sleep(4000);
    const st = await h.stats();
    h.ok(/melding: Einde check-in niet gekend — Mock Bibliotheek \d\d:\d\d–\d\d:\d\d: de app weet niet tot wanneer je kan inchecken\. Check op tijd in; de app geeft deze reservatie niet zelf vrij\./.test(h.log()), 'melding: einde check-in niet gekend, de app geeft niet zelf vrij');
    h.ok(st.resReads > 0 && st.deletes.length === 0 && h.count(/melding:/g) === 1, 'zones onbekend: één melding, geen waarschuwing, geen DELETE');
    h.ok((await h.state()).series.length === 0, 'geen bewaakte reeksen');
  },

  async series(h) {
    await h.mock('/setzone?id=152&scanEnd=20');
    const s = await h.seed('created=now&zones=152,152,152');
    const [B1, B2] = s.rows.map((r) => r.id);
    h.guard({});
    await h.start();
    await h.waitFor(() => h.file().series?.[h.key(s)]?.released, h.anchor(s) + 25_000 - Date.now(), 'niet vrijgegeven');
    const st = await h.stats();
    h.ok(st.deletes.length === 1 && JSON.stringify(st.deletes[0]) === JSON.stringify([B1]), 'alleen het eerste blok van de reeks');
    h.ok(st.mine.join() === '802:Created,803:Created', 'het aansluitende blok en het blok na de pauze blijven staan');
  },

  async buddies(h) {
    await h.mock('/setzone?id=152&scanEnd=20');
    const s = await h.seed('created=now&buddy=1');
    const [B1] = s.rows.map((r) => r.id);
    h.guard({});
    await h.start();
    await h.waitFor(() => h.count(/melding: Nog niet ingecheckt/g) === 1, 8000, 'geen waarschuwing');
    h.ok(/geeft de app je blok van \d\d:\d\d–\d\d:\d\d vrij/.test(h.log()), 'waarschuwing kondigt het vrijgeven aan, ook samen met een buddy');
    await h.waitFor(() => h.file().series?.[h.key(s)]?.released, h.anchor(s) + 25_000 - Date.now(), 'niet vrijgegeven');
    const st = await h.stats();
    h.ok(st.deletes.length === 1 && JSON.stringify(st.deletes[0]) === JSON.stringify([B1]), 'precies één DELETE, met alleen je eigen eerste blok');
  },

  async 'delete-fails'(h) {
    await h.mock('/setflag?f=delfail');
    await h.mock('/setzone?id=152&scanEnd=30');
    const s = await h.seed('created=now');
    h.guard({});
    await h.start([], { BLOKMAP_GUARD_LEAD_MS: '10000' });
    await h.waitFor(() => /melding: Vrijgeven is niet gelukt/.test(h.log()), h.anchor(s) + 32_000 - Date.now(), 'geen melding "niet gelukt"');
    const st = await h.stats();
    h.ok(st.deletes.length === 3, `drie pogingen (${st.deletes.length} DELETEs)`);
    h.ok(st.delAt.every((t) => t < h.anchor(s) + 30_000 - T.SAFETY + 500), 'alle pogingen voor einde − SAFETY');
    const m = h.file().series[h.key(s)];
    h.ok(!m.released && m.attempts === 3 && m.late && h.file().norebook.length === 0, 'niets als vrijgegeven gemarkeerd, geen blok geblokkeerd');
    h.ok(!/Plaats vrijgegeven/.test(h.log()) && /melding: Vrijgeven is niet gelukt — Mock Bibliotheek .*: annuleer zelf in de app of op blokmap\.com, of check nog in\./.test(h.log()), 'melding "Vrijgeven is niet gelukt"');
    await sleep(3000);
    h.ok((await h.stats()).deletes.length === 3 && h.count(/melding: Vrijgeven is niet gelukt/g) === 1, 'daarna geen poging meer, één melding');
  },

  async 'late-start'(h) {
    // Venster van 40 s, vrijgeven 15 s voor het einde, NOTICE 5 s. De app start ruim 25 s na het begin: de vrijgavetijd
    // (25 s) is al voorbij, dus eerst waarschuwen en pas 5 s later vrijgeven (ruim voor einde − SAFETY = 37 s).
    await h.mock('/setzone?id=152&scanEnd=40');
    const s = await h.seed('created=-25000');
    const a = h.anchor(s);
    h.guard({});
    await h.start([], { BLOKMAP_GUARD_LEAD_MS: '15000', BLOKMAP_GUARD_NOTICE_MS: '5000' });
    await h.waitFor(() => h.file().series?.[h.key(s)]?.released, a + 40_000 - Date.now(), 'niet vrijgegeven');
    const st = await h.stats();
    const m = h.file().series[h.key(s)];
    h.ok(m.announced > a + 25_000, `pas gewaarschuwd na de vrijgavetijd (+${((m.announced - a) / 1000).toFixed(1)} s)`);
    h.ok(st.deletes.length === 1 && st.delAt[0] - m.announced >= 5000 - 1100, `vrijgegeven ${((st.delAt[0] - m.announced) / 1000).toFixed(1)} s na de waarschuwing (NOTICE 5 s)`);
    h.ok(st.delAt[0] < a + 40_000 - T.SAFETY, 'voor einde − SAFETY');
  },

  async 'late-safety'(h) {
    // Venster van 40 s, SAFETY 8 s; de app start 34 s na het begin, dus binnen SAFETY: waarschuwen, nooit vrijgeven.
    await h.mock('/setzone?id=152&scanEnd=40');
    const s = await h.seed('created=-33000');
    h.guard({});
    await h.start([], { BLOKMAP_GUARD_SAFETY_MS: '8000' });
    await h.waitFor(() => h.count(/melding: Nog niet ingecheckt/g) === 1, 5000, 'geen waarschuwing');
    h.ok(/De app geeft deze reservatie niet zelf vrij \(te weinig tijd om je eerst te verwittigen\)\./.test(h.log()), 'waarschuwing zonder aankondiging (te weinig tijd)');
    await h.waitFor(() => (h.file().events || []).some((e) => /^Te laat om nog vrij te geven/.test(e.text)), 5000, 'geen gebeurtenis "te laat"');
    await h.waitFor(() => /melding: Check-in gemist/.test(h.log()), h.anchor(s) + 40_000 + 10_000 - Date.now(), 'geen "Check-in gemist"');
    h.ok((await h.stats()).deletes.length === 0, 'geen DELETE');
    h.ok(!/melding: Vrijgeven is niet gelukt/.test(h.log()), 'geen melding "niet gelukt" (er was niets aangekondigd)');
  },

  async 'other-user'(h) {
    await h.mock('/setzone?id=152&scanEnd=20');
    await h.seed('created=now');
    h.guard({ owner: 'iemand-anders' });
    await h.start();
    await h.call('/api/guard/wake', {});
    await sleep(5000);
    const st = await h.stats();
    h.ok(st.resReads === 0 && st.deletes.length === 0 && h.count(/melding:/g) === 0, 'geen lezing van de reservaties, geen DELETE, geen melding');
    const g = await h.state();
    h.ok(!g.active && /ander Blokmap-account/.test(g.whyInactive || ''), `niet actief: "${g.whyInactive}"`);
  },

  async 'session-expired'(h) {
    h.cookies('blokmap_access_token=BAD; blokmap_refresh_token=BAD');
    await h.mock('/setzone?id=152&scanEnd=20');
    await h.seed('created=now');
    h.guard({});
    await h.start();
    await h.waitFor(() => /melding: Incheckwacht kan niet werken — Je bent uitgelogd bij Blokmap\. Open de app en log opnieuw in\./.test(h.log()), 8000, 'geen melding "kan niet werken"');
    const a0 = (await h.stats()).authReqs;
    await h.call('/api/guard/wake', {});
    await sleep(3000);
    await h.call('/api/guard/wake', {});
    await sleep(3000);
    const st = await h.stats();
    h.ok(st.authReqs === a0 && st.resReads === 0, `daarna stil: geen oproepen meer met de login (${a0} → ${st.authReqs})`);
    h.ok(h.count(/melding: Incheckwacht kan niet werken/g) === 1 && (h.file().events || []).filter((e) => e.kind === 'error').length === 1, 'één melding, één gebeurtenis');
    const g = await h.state();
    h.ok(!g.active && /uitgelogd/.test(g.whyInactive || ''), `niet actief: "${g.whyInactive}"`);
  },

  async outage(h) {
    // Blokmap antwoordt niet op het moment zelf (waarschuwen om +30 s): een handvol lezingen, geen lus van 250 ms;
    // zodra Blokmap weer antwoordt, komt de waarschuwing alsnog (check-in tot +120 s).
    await h.mock('/setzone?id=152&scanEnd=120');
    const s = await h.seed('created=now');
    const a = h.anchor(s);
    h.guard({ mode: 'warn' });
    await h.start([], { BLOKMAP_GUARD_WARN_MS: '90000' });
    await h.waitFor(async () => (await h.state()).nextAt, 8000, 'geen volgend moment');
    await h.mock('/setflag?f=resfail');
    h.ok(h.count(/melding:/g) === 0, 'voor het moment: nog geen waarschuwing');
    await h.until(a + 29_000);
    const r0 = (await h.stats()).resReads;
    await h.until(a + 55_000);
    const r1 = (await h.stats()).resReads;
    h.ok(r1 - r0 >= 2 && r1 - r0 <= 6, `25 s storing vanaf het moment: ${r1 - r0} lezingen (eerst snel, dan trager)`);
    const g = await h.state();
    h.ok(g.active && g.error && h.count(/melding:/g) === 0, `toestand: fout "${g.error}", geen waarschuwing zonder lezing`);
    await h.mock('/setflag?f=resfail&on=0');
    await h.waitFor(() => h.count(/melding: Nog niet ingecheckt/g) === 1, 40_000, 'geen waarschuwing nadat Blokmap weer antwoordt');
    h.ok(/incheckwacht: Blokmap antwoordt weer/.test(h.log()) && Date.now() < a + 120_000, `de wacht pikt het weer op en waarschuwt alsnog (+${((Date.now() - a) / 1000).toFixed(0)} s)`);
    h.ok(!(await h.state()).error, 'fout weg');
  },

  async 'outage-quit'(h) {
    // Start door de taak (--guard), daarna antwoordt Blokmap niet meer. Het moment (+10 s) mislukt; zolang er voor die
    // reeks nog iets kan (check-in tot +25 s, nalezing +2 s), blijft de app; daarna valt het moment weg en stopt ze.
    await h.mock('/setzone?id=152&scanEnd=25');
    const s = await h.seed('created=now');
    const a = h.anchor(s);
    h.guard({ mode: 'warn' });
    const app = await h.start(['--guard'], { BLOKMAP_GUARD_WARN_MS: '15000' });
    await h.waitFor(async () => (await h.state()).nextAt, 8000, 'geen volgend moment');
    await h.mock('/setflag?f=resfail');
    const r0 = (await h.stats()).resReads;
    await h.until(a + 22_000);
    h.ok(app.exitCode === null, 'na het gemiste moment, voor het einde van de check-in: de app blijft');
    const code = await exitOf(app, a + 45_000 - Date.now());
    h.ok(code === 0 && Date.now() >= a + 27_000, `daarna stopt ze vanzelf (+${((Date.now() - a) / 1000).toFixed(0)} s)`);
    h.ok(/voor het gemiste moment kan niets meer/.test(h.log()) && /incheckwacht: niets te doen binnen 30 min — app stopt/.test(h.log()), 'logboek: moment weggevallen, app gestopt');
    const n = (await h.stats()).resReads - r0;
    h.ok(n <= 6, `tijdens de storing ${n} lezingen`);
    h.ok(h.count(/melding:/g) === 0 && (await h.stats()).deletes.length === 0, 'geen melding, geen DELETE');
  },

  async 'no-rebook'(h) {
    await h.mock('/setzone?id=152&scanEnd=30');
    const s = await h.seed('none=1');
    await h.mock('/setfree?id=803&n=0'); // 803 volzet, 801 heeft plaats
    h.guard({});
    await h.start();
    const day = s.slots[0].day;
    const cfg = { loc: 70, locName: 'Mock Bibliotheek', days: [{ day, slotIds: [801, 803], slotLabels: ['', ''] }], fromMs: Date.now() - 1000, untilMs: Date.now() + 20 * 60_000, autoBook: true, zoneIds: [152], zoneNames: ['Tafel C'] };
    h.ok((await h.call('/api/watch/start', cfg)).ok, 'Vrije plaatsen: meteen reserveren voor 801 en 803');
    await h.waitFor(() => /melding: Gereserveerd/.test(h.log()), 15_000, 'niet gereserveerd');
    h.ok(/melding: Gereserveerd: .*Check in vóór \d\d:\d\d\./.test(h.log()), 'melding "Gereserveerd" noemt het einde van de check-in');
    await h.waitFor(() => (h.file().norebook || []).some((n) => n.slot === 801 && n.day === day), 40_000, 'het geboekte blok werd niet vrijgegeven');
    let st = await h.stats();
    h.ok(st.deletes.length === 1 && st.deletes[0].length === 1 && /^[0-9a-f-]{36}$/.test(st.deletes[0][0]) && h.kinds() === 'warn,release', 'de wacht gaf het geboekte blok vrij (één DELETE met de UUID)');
    // Herstart: de watcher gaat verder, ziet 801 vrij, maar boekt het niet opnieuw.
    h.app.kill(); await exitOf(h.app, 10_000);
    await h.start();
    await h.waitFor(async () => (await h.call('/api/watch/state')).watch.events.some((e) => /Niet opnieuw gereserveerd: je gaf dit blok zelf vrij\./.test(e.text)), 15_000, 'geen "Niet opnieuw gereserveerd"');
    const w0 = (await h.call('/api/watch/state')).watch;
    await sleep(3000);
    const w = (await h.call('/api/watch/state')).watch;
    st = await h.stats();
    h.ok(st.postIds.join() === '801' && w.checks > w0.checks, `na de herstart geen nieuwe aanvraag (aanvragen: ${st.postIds.join()}), de watcher kijkt verder`);
    h.ok(w.events.filter((e) => /Niet opnieuw gereserveerd/.test(e.text)).length === 1 && !/melding: Plaats vrij:/.test(h.log()), 'één keer gezegd, geen melding "Plaats vrij"');
  },

  async 'ended-present'(h) {
    // 801 (110–20 min geleden, voor 01:55: 25–16 min) Present, 802 en 803 sluiten aan en zijn Created, alles aangemaakt "nu". Wie alleen
    // 802+803 ziet, rekent een venster van 20 s vanaf nu en zou ze vrijgeven.
    await h.mock('/setzone?id=152&scanEnd=20');
    const s = await h.seed('ended=1&created=now');
    h.guard({});
    await h.start();
    await h.until(h.anchor(s) + 20_000 + T.AFTER + 1000);
    const st = await h.stats();
    h.ok(st.resReads > 0 && st.deletes.length === 0 && h.count(/melding:/g) === 0 && h.kinds() === '', 'gelezen; geen waarschuwing, geen melding, geen DELETE');
    h.ok(st.mine.join() === '801:Present,802:Created,803:Created', 'alles staat er nog');
    const g = await h.state();
    h.ok(g.active && !g.series.some((x) => x.willRelease), 'niets gepland om vrij te geven');
    const L = await h.call('/api/reservations');
    h.ok(L.ok && L.series.length === 1 && L.series[0].blocks.map((b) => b.id).join() === s.rows.map((r) => r.id).join() && L.series[0].checkin.kind === 'done', 'één ingecheckte reeks met alle drie de blokken (ook het voorbije)');
  },

  async task(h) {
    const s = await h.seed('day=tomorrow');
    const W = h.TASK + 'Wacht';
    await h.start();
    let r = await h.call('/api/guard/set', { mode: 'release', leadMin: 5, wake: true });
    h.ok(r.ok && r.guard.mode === 'release' && r.guard.leadMin === 5 && r.guard.wake, 'aangezet: waarschuwen en vrijgeven, ook als de app gesloten is');
    h.ok(h.file().owner === 'me-1', 'eigenaar = het ingelogde profiel');
    // Het eerste moment: waarschuwen om einde check-in (10:30 morgen) − WARN; de taak 90 s daarvoor.
    const expect = Date.parse(s.slots[0].startsAt) + 1800e3 - T.WARN - 90e3;
    const g = await h.waitFor(async () => { const x = await h.state(); return x.taskAt ? x : null; }, 30_000, 'geen taak gepland');
    h.ok(Math.abs(g.taskAt - expect) < 1500, `taak gepland voor ${new Date(g.taskAt).toLocaleString('nl-BE')}`);
    const [next, args] = (await taskInfo(W)).split('|');
    h.ok(Math.abs(Date.parse(next) - expect) < 60_000 && args === '--guard', `Windows-taak ${W}: volgende start ${next}, argument ${args}`);
    // Een tweede start met --guard terwijl de app open is: geeft het door en stopt.
    const second = h.spawn(['--guard']);
    h.ok((await exitOf(second, 40_000)) === 0, 'tweede start (--guard) stopt meteen');
    await h.waitFor(() => /incheckwacht: gewekt/.test(h.log()), 5000, 'de open app werd niet gewekt');
    h.ok(true, 'de open app kreeg het door ("gewekt")');
    // Uit: de taak verdwijnt.
    r = await h.call('/api/guard/set', { mode: 'off', leadMin: 5, wake: true });
    await h.waitFor(() => h.file().taskAt == null, 30_000, 'taakAt blijft staan na uitzetten');
    h.ok(!(await taskExists(W)), 'uitgezet: de Windows-taak is weg');
    // Opnieuw aan; dan de app sluiten en starten zoals de taak dat doet.
    await h.call('/api/guard/set', { mode: 'release', leadMin: 5, wake: true });
    await h.waitFor(() => h.file().taskAt, 30_000, 'geen taak na opnieuw aanzetten');
    h.app.kill(); await exitOf(h.app, 10_000);
    const fresh = h.spawn(['--guard']);
    h.ok((await exitOf(fresh, 40_000)) !== null, 'start door de taak (--guard), niets te doen binnen 30 min: de app stopt vanzelf');
    h.ok(/app gestart \(Incheckwacht\)/.test(h.log()) && /incheckwacht: niets te doen binnen 30 min — app stopt/.test(h.log()), 'logboek: gestart door de taak, vanzelf gestopt');
    h.ok(await taskExists(W), 'de taak voor morgen blijft staan');
    // Uit (in het bestand), maar de taak staat er nog: een start met --guard ruimt ze op en stopt.
    h.guard({ ...h.file(), mode: 'off' });
    const stale = h.spawn(['--guard']);
    h.ok((await exitOf(stale, 40_000)) !== null, 'start met --guard terwijl de wacht uit staat: stopt vanzelf');
    h.ok(!(await taskExists(W)) && h.file().taskAt == null, 'en haalt de oude taak weg');
  },
};

(async () => {
  const names = Object.keys(scen).filter((n) => !ONLY.length || ONLY.includes(n));
  if (!names.length) { console.log('onbekend scenario; kies uit: ' + Object.keys(scen).join(', ')); process.exit(1); }
  const t0 = Date.now();
  const kill = setTimeout(() => { console.log('❌ timeout'); for (const n of names) psSync(removeTasksCmd(`BlokmapReserverenTESTG${Object.keys(scen).indexOf(n)}`)); process.exit(1); }, 8 * 60_000);
  const results = [];
  let next = 0;
  const worker = async () => {
    while (next < names.length) {
      const n = names[next++];
      const r = await scenario(Object.keys(scen).indexOf(n), n, scen[n]);
      results.push(r);
      console.log(`${r.ok ? (r.skipped ? '⏭' : '✅') : '❌'} ${n}${r.skipped ? ' — overgeslagen: ' + r.skipped : ''}`);
      for (const l of r.lines) console.log('   ' + l);
      if (!r.ok) { console.log('   ❌ ' + r.err); console.log(r.log.split('\n').map((l) => '      | ' + l).join('\n')); }
    }
  };
  await Promise.all(Array.from({ length: 5 }, worker));
  clearTimeout(kill);
  const bad = results.filter((r) => !r.ok);
  const left = await ps(`(Get-ScheduledTask -TaskName 'BlokmapReserverenTESTG*' -ErrorAction SilentlyContinue | Measure-Object).Count`);
  if (left !== '0') { console.log(`❌ er bleven ${left} test-taken staan`); process.exit(1); }
  console.log(bad.length ? `❌ ${bad.length} scenario('s) mislukt: ${bad.map((r) => r.name).join(', ')}` : `✅ incheckwacht-test geslaagd (${results.length} scenario's, ${Math.round((Date.now() - t0) / 1000)} s)`);
  process.exit(bad.length ? 1 : 0);
})().catch((e) => { console.log('❌ ' + e.stack); process.exit(1); });
