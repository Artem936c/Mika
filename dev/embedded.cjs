'use strict';
// Compare the actual Tauri resources of this release to this checkout's Vite
// output. Locate their compressed bytes using Cargo's own dependency list.
// Nothing from the executable is run here.
const assert = require('node:assert/strict');
const { hash } = require('node:crypto');
const fs = require('node:fs');
const path = require('node:path');
const { brotliDecompressSync } = require('node:zlib');

const [, , release, binary, dest] = process.argv;
assert(release && binary, 'Usage: node dev/embedded.cjs <release-dir> <mika-gui.exe> [new-temp-dir]');
const exe = fs.readFileSync(binary);
const deps = fs.readFileSync(path.join(release, 'mika-gui.d'), 'utf8');
const names = new Set(Array.from(deps.matchAll(/tauri-codegen-assets[\\/]([0-9a-f]+\.[\w-]+)/gi), m => m[1]));
assert(names.size > 0, 'Missing Tauri release build outputs');
const decoded = new Map();
for (const name of fs.globSync('build/mika-gui*/**/out/tauri-codegen-assets/*', { cwd: release })) {
  const file = path.basename(name);
  if (!names.has(file)) continue;
  const template = fs.readFileSync(path.join(release, name));
  const start = exe.indexOf(template);
  if (start === -1) continue;
  const blob = exe.subarray(start, start + template.length);
  const bytes = brotliDecompressSync(blob);
  decoded.set(hash('sha256', bytes), bytes);
  names.delete(file);
}
assert.equal(names.size, 0, 'Resources absent from release or from EXE: ' + [...names].slice(0, 3).join(', '));

const dist = path.resolve(__dirname, '../frontend/dist');
const matches = new Map();
for (const name of fs.readdirSync(dist, { recursive: true })) {
  const source = path.join(dist, name);
  if (fs.lstatSync(source).isDirectory()) continue;
  assert(fs.lstatSync(source).isFile(), 'Unexpected frontend entry: ' + name);
  const url = '/' + name.split(path.sep).join('/');
  assert(exe.includes(Buffer.from(url)), 'Missing embedded path ' + url);
  const expected = fs.readFileSync(source);
  const actual = decoded.get(hash('sha256', expected));
  assert(actual && actual.equals(expected), 'Mismatched release bytes for ' + url);
  matches.set(name, actual);
}
assert(matches.has('index.html') && matches.size > 1);
assert.equal(new Set(matches.values()).size, decoded.size, 'Extra release resources');
if (dest) {
  // Caller provides a new directory. All relative paths come from the local
  // dist tree, not a filename inside the binary or an archive.
  fs.mkdirSync(dest);
  for (const [name, data] of matches) {
    fs.mkdirSync(path.dirname(path.join(dest, name)), { recursive: true });
    fs.writeFileSync(path.join(dest, name), data, { flag: 'wx' });
  }
}
console.log('All ' + matches.size + ' release assets verified byte-for-byte inside ' + path.basename(binary));
