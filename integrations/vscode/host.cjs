'use strict';
// This script only uses a previously installed VS Code. The three temporary
// directories are kept separate so that a picked folder cannot see the profile.
const { spawnSync } = require('node:child_process');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
if (!process.env.VSCODE_PATH || !path.isAbsolute(process.env.VSCODE_PATH)) {
  throw Error('Set VSCODE_PATH to the executable of an installed VS Code desktop host.');
}
const restricted = process.argv.includes('--restricted');
const exercise = process.argv.includes('--paired-exercise');
const paired = exercise || process.argv.includes('--paired');
const debug = process.argv.includes('--debug');
if (debug && (paired || restricted)) throw Error('Use a fresh synthetic debug fixture.');
const base = fs.mkdtempSync(path.join(os.tmpdir(), 'mika-host-'));
try {
  const project = paired ? process.env.MIKA_FIXTURE : path.join(base, 'project');
  if (paired && (!project || !path.basename(project).startsWith('mika-ide-host-'))) {
    throw Error('Expected a dedicated fixture from the Rust test.');
  }
  const profile = path.join(base, 'profile');
  if (!paired) for (const folder of ['first', 'second']) {
    fs.mkdirSync(path.join(project, folder), { recursive: true });
    fs.writeFileSync(path.join(project, folder, 'sample.ts'), 'const held = false;\n');
  }
  if (debug) fs.writeFileSync(path.join(project, 'first', 'demo.js'),
    'const held = true;\nconst ms = 65;\nconsole.log(held && ms);\n');
  fs.mkdirSync(path.join(profile, 'User'), { recursive: true });
  fs.writeFileSync(path.join(profile, 'User', 'settings.json'), JSON.stringify({
    'telemetry.telemetryLevel': 'off', 'update.mode': 'none',
    'extensions.autoUpdate': false, 'extensions.autoCheckUpdates': false,
    'security.workspace.trust.startupPrompt': 'never', 'workbench.startupEditor': 'none', 'files.autoSave': 'off'
  }));
  const result = spawnSync(process.env.VSCODE_PATH, [
    '--disable-extensions', '--disable-telemetry', '--disable-updates', '--disable-gpu',
    '--skip-welcome', '--skip-release-notes',
    ...(restricted ? [] : ['--disable-workspace-trust']),
    '--user-data-dir=' + profile, '--extensions-dir=' + path.join(base, 'extensions'),
    '--extensionDevelopmentPath=' + __dirname, '--extensionTestsPath=' + path.join(__dirname, 'out', 'host.test.js'),
    project
  ], {
    stdio: 'inherit', timeout: debug || exercise ? 185000 : 110000, env: { ...process.env, MIKA_FIXTURE: project, MIKA_RESTRICTED: String(restricted),
      MIKA_TEST_NODE: debug ? process.execPath : '', MIKA_TEST_EXERCISE: String(exercise), MIKA_PAIR_CODE: paired ? process.env.MIKA_PAIR_CODE : '' }
  });
  if (result.error) throw result.error;
  process.exitCode = result.status ?? 1;
} finally {
  fs.rmSync(base, { recursive: true, force: true, maxRetries: 3 });
}
