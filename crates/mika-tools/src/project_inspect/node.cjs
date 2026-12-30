'use strict';
// Parse source strings only. No dynamic import, link(), evaluate(), run*(),
// require of project files or callback from a project enters this worker.
const vm = require('node:vm');
const { stripTypeScriptTypes } = require('node:module');
const { readFileSync } = require('node:fs');
const { createHash } = require('node:crypto');
const request = JSON.parse(readFileSync('sources.json', 'utf8'));

function position(error) {
  const lines = String(error.stack).split('\n');
  const match = /^unit:([0-9]+)$/.exec(lines[0]);
  if (!match) return null;
  const caret = /^\s*\^/.exec(lines[2] || '');
  return {line: Number(match[1]), column: caret ? caret[0].length : null};
}

function report(error, location) {
  return {
    line: location?.line ?? null, column: location?.column ?? null,
    code: error.code || 'SyntaxError', message: error.message.slice(0, 320)
  };
}

function sourceError(text, format, audit) {
  const [language, mode] = format.split('_');
  if (!['js', 'ts'].includes(language) || !['common', 'module', 'auto'].includes(mode)) {
    throw new Error('Wrong parser');
  }
  let value = text;
  if (language === 'ts') {
    try {
      value = stripTypeScriptTypes(text, {mode: audit ? 'transform' : 'strip', sourceUrl: 'unit'});
    } catch (error) {
      if (error.code === 'ERR_UNSUPPORTED_TYPESCRIPT_SYNTAX' && !audit) {
        return sourceError(text, format, true);
      }
      if (error.code !== 'ERR_INVALID_TYPESCRIPT_SYNTAX') throw error;
      return report(error, position(error));
    }
  }
  try {
    if (mode !== 'common') {
      try {
        // Construction parses ESM, without resolving or loading imports.
        new vm.SourceTextModule(value, {identifier: 'unit'});
        return null;
      } catch (error) {
        if (mode !== 'auto' || !(error instanceof SyntaxError)) throw error;
      }
    }
    // Parse as a CommonJS function body. Do not call the resulting function.
    vm.compileFunction(value, ['exports', 'require', 'module', '__filename', '__dirname'], {filename: 'unit'});
    return null;
  } catch (error) {
    if (!(error instanceof SyntaxError)) throw error;
    // V8 may omit ESM positions. Ask the TypeScript parser for an offset only
    // if the same source also fails there. Never invent a line on success.
    let location = language === 'js' ? position(error) : null;
    if (!location) {
      try {
        stripTypeScriptTypes(text, {mode: 'transform', sourceUrl: 'unit'});
      } catch (secondary) {
        if (secondary.code === 'ERR_INVALID_TYPESCRIPT_SYNTAX') location = position(secondary);
      }
    }
    return report(error, location);
  }
}

const audit = request.audit;
const valid = sourceError('export const count: number = 4;', 'ts_module', audit);
const invalid = sourceError('export const bad: number = Math.max(2;', 'ts_module', audit);
const invalidJs = sourceError('const broken = ;', 'js_common', audit);
const control = valid === null && invalid?.line === 1 && invalidJs !== null;
const files = request.files.map(({id, source, format}) => {
  const error = sourceError(source, format, audit);
  return {id, sha256: createHash('sha256').update(source, 'utf8').digest('hex'), ok: error === null, error};
});
process.stdout.write(JSON.stringify({version: request.version, audit, control, files}) + '\n');
process.exitCode = Number(files.some(item => item.error !== null));
