import { strict as assert } from 'node:assert';
import { spawn } from 'node:child_process';
import { createHash } from 'node:crypto';
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { setTimeout as delay } from 'node:timers/promises';

const script = new URL('../../crates/mika-tools/src/project_debug/inspector.mjs', import.meta.url);
const template = new URL('../../crates/mika-tools/src/project_examples/templates/gesture.mjs', import.meta.url);
const unpatched = readFileSync(template, 'utf8').replace('    if (held) continue;\n', '');
const digest = bytes => createHash('sha256').update(bytes).digest('hex');
const hash = 'b3ec3de19b893d6a714cd34f846a8e5ba7181c21f2b282fb20c540f6dc95c2ac';

function launch(t, bytes = unpatched) {
  const root = mkdtempSync(join(tmpdir(), 'mika-local-inspector-'));
  const file = name => join(root, name);
  const driver = readFileSync(script);
  writeFileSync(file('inspector.mjs'), driver);
  writeFileSync(file('gesture.mjs'), bytes);
  const child = spawn(process.execPath, ['inspector.mjs'], {
    cwd: root, env: { SystemRoot: process.env.SystemRoot }, stdio: ['ignore', 'pipe', 'pipe'],
  });
  const ended = new Promise((resolve, reject) => {
    child.on('error', reject);
    child.on('exit', resolve);
  });
  t.after(async () => {
    if (child.exitCode === null) child.kill();
    await ended;
    rmSync(root, { recursive: true });
  });
  let output = '';
  child.stdout.on('data', data => output += data.toString());
  child.stderr.on('data', data => output += data.toString());
  async function read(name) {
    for (let count = 0; count < 400; count++) {
      if (existsSync(file(name))) return JSON.parse(readFileSync(file(name), 'utf8'));
      assert.equal(child.exitCode, null, 'inspector stopped early ' + output);
      await delay(25);
    }
    assert.fail('no ' + name);
  }
  return { read, child, file, ended, driver: digest(driver), output: () => output };
}

for (const step of ['over', 'into', 'out']) {
  test('the isolated process binds the actual module and steps ' + step, {timeout: 32000}, async t => {
    assert.equal(digest(unpatched), hash);
    const instance = launch(t);
    const { file, child, read, driver } = instance;
    const pause = await read('paused.json');
    assert.equal(pause.pid, child.pid);
    assert.equal(pause.module, hash);
    assert.equal(pause.driver, driver);
    assert.equal(pause.build, process.version);
    assert.match(pause.script, /^\d+$/);
    assert.ok(pause.breakpoint.length > 0 && pause.breakpoint.length < 128);
    assert.equal(pause.bound, 7);
    assert.equal(pause.frames[0].source, 'gesture');
    assert.equal(pause.frames[0].name, 'firstStop');
    assert.equal(pause.frames[0].line, 7);
    assert.equal(pause.locals.event, 'D65');
    assert.equal(pause.locals.held, true);
    assert.equal(pause.locals.previous, 0);
    assert.equal(pause.locals.ms, undefined);
    assert.ok(!existsSync(file('stepped.json')));
    writeFileSync(file('action'), step);
    const after = await read('stepped.json');
    for (const prop of ['pid','module','driver','build','script','breakpoint','bound']) {
      assert.equal(after[prop], pause[prop]);
    }
    assert.equal(after.step, step);
    assert.equal(after.removed, true);
    if (step === 'out') {
      assert.equal(after.frames[0].source, 'driver');
    } else {
      assert.equal(after.frames[0].line, 8);
      assert.equal(after.locals.ms, 65);
      assert.equal(after.locals.held, true);
    }
    assert.equal(await instance.ended, 0);
    assert.equal(instance.output(), '65\n');
    assert.equal(digest(readFileSync(file('gesture.mjs'))), hash);
  });
}

test('an unexpected source is rejected before import', {timeout: 9000}, async t => {
  const instance = launch(t, 'console.log("must never run")');
  assert.notEqual(await instance.ended, 0);
  assert.equal(instance.output(), '');
  assert.ok(!existsSync(instance.file('paused.json')));
});

test('the control file only accepts a step verb', {timeout: 32000}, async t => {
  const instance = launch(t);
  await instance.read('paused.json');
  writeFileSync(instance.file('action'), 'console.log("must never run")');
  assert.notEqual(await instance.ended, 0);
  assert.equal(instance.output(), '');
  assert.ok(!existsSync(instance.file('stepped.json')));
});

test('ending one paused copy keeps another process and its breakpoint intact', {timeout: 40000}, async t => {
  const first = launch(t);
  const other = launch(t);
  const [a, b] = await Promise.all([first.read('paused.json'), other.read('paused.json')]);
  assert.notEqual(a.pid, b.pid);
  assert.equal(first.child.kill(), true);
  await first.ended;
  assert.equal(other.child.exitCode, null);
  assert.deepEqual(await other.read('paused.json'), b);
  assert.ok(!existsSync(other.file('stepped.json')));
  writeFileSync(other.file('action'), 'over');
  assert.equal((await other.read('stepped.json')).pid, b.pid);
  assert.equal(await other.ended, 0);
});
