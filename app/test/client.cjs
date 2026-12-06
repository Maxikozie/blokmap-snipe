// Praat met de app over haar named pipe: één regel JSON heen, één regel JSON terug.
'use strict';
const net = require('node:net');
const path = require('node:path');
const fs = require('node:fs');
const crypto = require('node:crypto');
const EXE = process.env.APP_EXE || path.join(__dirname, '..', 'target', 'debug', 'blokmap-reserveren.exe');
const pipeName = (data) => String.raw`\\.\pipe\BlokmapReserveren-` + crypto.createHash('sha1').update(data.toLowerCase()).digest('hex').slice(0, 16);
function raw(data, m, p, b, timeout = 60000) {
  return new Promise((resolve, reject) => {
    const s = net.connect(pipeName(data));
    let buf = '';
    const t = setTimeout(() => { s.destroy(); reject(new Error('timeout ' + p)); }, timeout);
    s.on('connect', () => s.write(JSON.stringify({ m, p, b: b ?? {} }) + '\n'));
    const finish = () => { clearTimeout(t); try { resolve(JSON.parse(buf)); } catch { reject(new Error('geen antwoord op ' + p)); } s.destroy(); };
    s.on('data', (d) => { buf += d; if (buf.includes('\n')) finish(); });
    s.on('error', () => finish());
    s.on('close', () => finish());
  });
}
// Zelfde vorm als vroeger: geeft het antwoord (body) terug.
const makeCall = (data) => async (p, body) => (await raw(data, body === undefined ? 'GET' : 'POST', p, body)).body;
async function waitReady(data, ms = 15000) {
  const until = Date.now() + ms;
  while (Date.now() < until) {
    try { const r = await raw(data, 'GET', '/api/ping', undefined, 2000); if (r.body?.ok) return r.body; } catch {}
    await new Promise((r) => setTimeout(r, 150));
  }
  throw new Error('app antwoordt niet');
}
module.exports = { EXE, pipeName, raw, makeCall, waitReady, fs, path };
