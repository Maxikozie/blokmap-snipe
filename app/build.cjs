// Bouwt "Blokmap Reserveren.exe": node.exe + icoon + app (SEA) + GUI-subsystem (geen terminal).
'use strict';
const fs = require('node:fs');
const path = require('node:path');
const { execFileSync } = require('node:child_process');
const H = __dirname;
const OUTDIR = path.resolve(H, '..', 'Blokmap Reserveren');
const OUT = path.join(OUTDIR, 'Blokmap Reserveren.exe');
const WORK = path.join(H, 'build');
fs.mkdirSync(WORK, { recursive: true });
fs.mkdirSync(OUTDIR, { recursive: true });

// 1. icoon (.ico met PNG erin)
const png = fs.readFileSync(path.join(H, 'icon.png'));
const ico = Buffer.alloc(22);
ico.writeUInt16LE(0, 0); ico.writeUInt16LE(1, 2); ico.writeUInt16LE(1, 4);
ico.writeUInt8(0, 6); ico.writeUInt8(0, 7); ico.writeUInt8(0, 8); ico.writeUInt8(0, 9);
ico.writeUInt16LE(1, 10); ico.writeUInt16LE(32, 12); ico.writeUInt32LE(png.length, 14); ico.writeUInt32LE(22, 18);
fs.writeFileSync(path.join(WORK, 'icon.ico'), Buffer.concat([ico, png]));

// 2. SEA-blob
fs.writeFileSync(path.join(WORK, 'sea-config.json'), JSON.stringify({
  main: path.join(H, 'main.cjs'), output: path.join(WORK, 'sea.blob'), disableExperimentalSEAWarning: true, useCodeCache: false,
  assets: { 'ui.html': path.join(H, 'ui.html'), 'icon.png': path.join(H, 'icon.png') },
}));
execFileSync(process.execPath, ['--experimental-sea-config', path.join(WORK, 'sea-config.json')], { stdio: 'inherit' });

// 3. node.exe kopiëren + icoon/versie-info
const tmp = path.join(WORK, 'app.exe');
fs.copyFileSync(process.execPath, tmp);
execFileSync(path.join(H, 'tools/node_modules/rcedit/bin/rcedit-x64.exe'), [tmp,
  '--set-icon', path.join(WORK, 'icon.ico'),
  '--set-version-string', 'ProductName', 'Blokmap Reserveren',
  '--set-version-string', 'FileDescription', 'Blokmap Reserveren',
  '--set-version-string', 'CompanyName', 'Blokmap Reserveren',
  '--set-version-string', 'OriginalFilename', 'Blokmap Reserveren.exe',
  '--set-version-string', 'InternalName', 'BlokmapReserveren',
  '--set-version-string', 'LegalCopyright', '',
  '--set-file-version', '1.2.0', '--set-product-version', '1.2.0'], { stdio: 'inherit' });

// 4. app injecteren
execFileSync(process.execPath, [path.join(H, 'tools/node_modules/postject/dist/cli.js'), tmp, 'NODE_SEA_BLOB', path.join(WORK, 'sea.blob'),
  '--sentinel-fuse', 'NODE_SEA_FUSE_fce680ab2cc467b6e072b8b5df1996b2', '--overwrite'], { stdio: 'ignore' });

// 5. GUI-subsystem (geen consolevenster)
const buf = fs.readFileSync(tmp);
const pe = buf.readUInt32LE(0x3c);
if (buf.toString('latin1', pe, pe + 4) !== 'PE\0\0') throw new Error('geen PE');
const subOff = pe + 24 + 68;
if (buf.readUInt16LE(subOff) !== 3) throw new Error('onverwacht subsystem ' + buf.readUInt16LE(subOff));
buf.writeUInt16LE(2, subOff);
fs.writeFileSync(tmp, buf);
fs.copyFileSync(tmp, OUT);
console.log('gebouwd:', OUT, (fs.statSync(OUT).size / 1e6).toFixed(1) + ' MB');
