'use strict';
// The only executable dependency is the reviewed, separate TypeScript SDK.
// The compiler sees a sealed map. It cannot open source paths or load plugins.
const { readFileSync } = require('node:fs');
const { createHash } = require('node:crypto');
const path = require('node:path').posix;
const ts = require('./compiler.cjs');
const read = file => JSON.parse(readFileSync(file, 'utf8'));
const input = read('sources.json');
const libs = read('stdlib.json');
const sha = value => createHash('sha256').update(value, 'utf8').digest('hex');

function check(valid, message) {
  if (!valid) throw new Error(message);
}
check(input.compiler === ts.version, 'Compiler changed');
const options = {
  target: ts.ScriptTarget.ES2022, lib: ['lib.es2022.full.d.ts'],
  module: ts.ModuleKind.ESNext, moduleResolution: ts.ModuleResolutionKind.Bundler,
  jsx: ts.JsxEmit.Preserve, strict: true, skipDefaultLibCheck: true,
  noEmit: true, allowImportingTsExtensions: true, noUncheckedSideEffectImports: true, types: []
};

function compile(files, control) {
  const source = new Map();
  const dirs = new Set(['/']);
  function add(name, text) {
    check(!source.has(name) && name === path.normalize(name), 'Invalid file identity');
    source.set(name, text);
    for (let p=path.dirname(name); p!=='/'; p=path.dirname(p)) dirs.add(p);
  }
  if (!control) {
    for (const [name, text] of Object.entries(libs)) add('/sdk/'+name, text);
  }
  const roots = files.map(row => {
    const name = '/project/' + row.path;
    add(name, row.source);
    return name;
  });
  const host = {
    getSourceFile(name, languageVersion) {
      const text = source.get(name);
      return text === undefined ? undefined : ts.createSourceFile(name, text, languageVersion);
    },
    getDefaultLibFileName: () => '/sdk/lib.es2022.full.d.ts',
    getDefaultLibLocation: () => '/sdk',
    getCurrentDirectory: () => '/project',
    getDirectories: () => [],
    directoryExists: dir => dirs.has(dir),
    getCanonicalFileName: name => name,
    useCaseSensitiveFileNames: () => true,
    getNewLine: () => '\n',
    fileExists: name => source.has(name),
    readFile: name => source.get(name),
    writeFile: () => { throw new Error('Emit is disabled'); }
  };
  const config = control ? {...options, lib: undefined, noLib: true} : options;
  const program = ts.createProgram(roots, config, host);
  check(program.getSourceFiles().every(unit=>source.get(unit.fileName)===unit.text), 'Foreign source');
  check(roots.every(name=>program.getSourceFile(name)?.text === source.get(name)), 'Skipped source');
  return {program, roots};
}

function controls() {
  const {program, roots} = compile([
    {path:'model.ts', source:'export interface Row { amount: number; }'},
    {path:'valid.ts', source:"import type { Row } from './model'; export const get=(row:Row)=>row.amount;"},
    {path:'invalid.ts', source:"import type { Row } from './model'; export const get=(row:Row)=>row.amonut;"},
  ], true);
  const diagnostics = program.getSemanticDiagnostics();
  return diagnostics.length===1 && diagnostics[0].file?.fileName===roots[2] && diagnostics[0].code===2551;
}

function at(file, offset, code, message) {
  const {line, character} = file.getLineAndCharacterOfPosition(offset);
  return {code, line:line+1, column:character+1, message:Array.from(message).slice(0,300).join('')};
}

function first(file, reports) {
  const blocked = /^[ \t]*(?:\/\/\/?|\/\*+)[ \t]*@ts-(?:nocheck|ignore|expect-error)\b/m.exec(file.text);
  const directive = file.checkJsDirective?.enabled === false ? file.checkJsDirective.pos
    : file.commentDirectives?.[0]?.range?.pos ?? blocked?.index;
  if (directive !== undefined) return at(file, directive, 'TS_SUPPRESSED', 'A directive suppresses type checking');
  const error = reports.get(file.fileName);
  if (!error) return null;
  return at(file, error.start, 'TS'+error.code, ts.flattenDiagnosticMessageText(error.messageText, ' '));
}

const control = controls();
const {program, roots} = compile(input.files, false);
const findings = input.audit ? ts.getPreEmitDiagnostics(program)
  : ts.sortAndDeduplicateDiagnostics([
      ...program.getOptionsDiagnostics(), ...program.getGlobalDiagnostics(),
      ...program.getSyntacticDiagnostics(), ...program.getSemanticDiagnostics()
    ]);
const reports = new Map();
for (const d of findings) {
  if (d.category !== ts.DiagnosticCategory.Error) continue;
  check(d.file && d.start !== undefined && roots.includes(d.file.fileName), 'Global compiler diagnostic '+d.code);
  if (!reports.has(d.file.fileName)) reports.set(d.file.fileName,d);
}
const identities = [];
const selected = new Set(input.selected);
const files = [];
input.files.forEach((item, i) => {
  const source = program.getSourceFile(roots[i]);
  const sha256 = sha(source.text);
  identities.push([item.id, item.path, sha256]);
  if (selected.has(item.id)) {
    const error = first(source, reports);
    files.push({id:item.id, sha256, ok:error===null, error});
  }
});
const map_sha256 = sha(JSON.stringify(identities.sort((a,b)=>a[0]-b[0])));
const answer = {version:input.version, audit:input.audit, control, files,
  types:{compiler:ts.version, map_sha256, mapped:identities.length}};
process.stdout.write(JSON.stringify(answer)+'\n');
process.exitCode = Number(files.some(item => !item.ok));
