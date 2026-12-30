'use strict';
const { test } = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const read = p => fs.readFileSync(path.join(__dirname, '..', p), 'utf8');
const json = p => JSON.parse(read(p));

test('Svelte component and rune imports must be unambiguous on Windows', () => {
  const paths = fs.readdirSync(path.join(__dirname, '../frontend/src'), { recursive: true });
  const components = new Set(paths.filter(p => p.endsWith('.svelte')).map(p => p.toLowerCase()));
  const ambiguous = paths.filter(p => p.endsWith('.svelte.ts') && components.has(p.slice(0, -3).toLowerCase()));
  assert.deepEqual(ambiguous, []);
});

test('Предварительная сборка имеет отдельное имя, профиль WebView и версию', () => {
  const settings = json('crates/mika-gui/tauri.conf.json');
  assert.match(settings.version, /^\d+\.\d+\.\d+-(?:dev|rc)\.\d+$/);
  assert.equal(settings.productName, 'Mika Dev');
  assert.equal(settings.identifier, 'dev.mika.assistant.dev');
  const lock = json('frontend/package-lock.json');
  assert.equal(lock.version, settings.version);
  assert.equal(lock.packages[''].version, settings.version);
  assert.equal(json('frontend/package.json').version, settings.version);
  assert.equal(read('Cargo.toml').match(/^version = "([^"]+)"/m)[1], settings.version);
  const packages = Array.from(read('Cargo.lock').matchAll(/^name = "(mika-[^"]+)"\r?\nversion = "([^"]+)"/gm));
  assert.ok(packages.length >= 6);
  for (const [, crate, version] of packages) assert.equal(version, settings.version, crate);
});

test('В сборке используется согласованная запись голоса из прототипа', () => {
  const sample = fs.readFileSync(path.join(__dirname, '..', 'frontend/src/assets/voice/mika-intro.mp3'));
  const digest = require('node:crypto').createHash('sha256').update(sample).digest('hex');
  assert.equal(digest, 'a140664ede72d0af9cdcf7dbd5bcc8d16ff0c0fa787525325821b36711715b99');
});

test('Черновик содержит проверенную запись Мики для голосового в Ogg/Opus', () => {
  const note = fs.readFileSync(path.join(__dirname, '..', 'crates/mika-tools/assets/mika-intro.ogg'));
  const digest = require('node:crypto').createHash('sha256').update(note).digest('hex');
  assert.equal(digest, '574d01ab5c00587cdc12495608247417d4139bf89aa9d649e7e681d8f6212687');
});
