// The desktop service decides whether an exact version passed. The UI also
// refuses to display a green result for an incomplete or mixed response.
import { boundaryFailures, contractMatches, type ContractPlan, type ContractReport } from './contract';

export const languages = {
  rust: 'Rust', python: 'Python', javascript: 'JavaScript', typescript: 'TypeScript',
  csharp: 'C#', c: 'C', cpp: 'C++', java: 'Java', kotlin: 'Kotlin', go: 'Go',
  php: 'PHP', web: 'Web', sql: 'SQL', powershell: 'PowerShell'
} as const;
export type Language = keyof typeof languages;
export const phases = ['before', 'target', 'full', 'audit'] as const;
export type Phase = typeof phases[number];
export type Verdict = 'verified' | 'already_passing' | 'not_reproduced' | 'changed' | 'suite_changed'
  | 'incomplete' | 'failed' | 'unstable' | 'cancelled' | 'timed_out' | 'unconfirmed' | 'runtime' | 'tool_changed';
export const hold = 'hold_is_not_double';

type Command = { executable: string; args: string[]; product: boolean };
type Diff = {
  file: number; path: string; before: string; after: string; start: number;
  context: string[]; removed?: string[]; added: string[]; following: string[]
};
export type Profile = {
  root: number; language: Language; directory: string; name: string | null;
  entry: string | null; workspace: string | null; manifest: string | null;
  lock: string | null; sdk: string | null; hints: {source: string; command: string}[]
};
type Scope = { task_id: number; epoch: number; language: Language; profile: number; version: string; suite: string; diff: Diff | null };
export type Plan = Scope & {
  contract?:ContractPlan;
  ticket: string; root: number; files: string[]; source: string; timeout: number;
  tools: {path: string; sha256: string}[]; probes: Command[];
  batches: {phase: Phase; commands: Command[]}[]
};
export type Log = {
  folder: string; program: string; args: string[];
  transcript: {
    pid: number | null; end: 'exited' | 'cancelled' | 'timeout' | 'spawn_failed' | 'descendants' | 'unknown';
    exit: number | null; tree_empty: boolean; elapsed_ms: number;
    stdout: string; stderr: string; complete: boolean; redacted: boolean;
  }
};
type Case = { id: string; state: 'passed' | 'failed' | 'ignored'; actual: number | null };
export type Result = {
  phase: Phase; version: string; suite: string; filter: string | null; filtered: number;
  exit: number | null; report_complete: boolean; cases: Case[]; log: Log[];
};
export type Run = Scope & {
  contract?:ContractReport;
  run: string; job: number; verdict: Verdict | null; phase: Phase | null;
  probes: Log[]; tests: Result[]; samples: {id: string; events: string; expected: number}[];
  history: {run: string; verdict: Verdict; fixed: number; failed: string[]}[]
};

export function matches(run: Run, task: number, epoch: number, id: string, job: number) {
  return run.task_id === task && run.epoch === epoch && run.run === id && run.job === job;
}
export function sequence(result: Result, failures: boolean) {
  return result.cases.filter(c => !failures || c.state !== 'passed');
}
export function counts(result: Result) {
  const count = (state: Case['state']) => result.cases.filter(c => c.state === state).length;
  return { passed: count('passed'), failed: count('failed'), ignored: count('ignored'),
    total: result.phase === 'target' ? 1 : result.phase === 'audit' ? 4 : 48 };
}

export function complete(log:Log, expected:number) {
  const result=log.transcript;
  return result.complete && result.tree_empty && !result.redacted &&
    result.end==='exited' && result.exit===expected;
}

export function canShow(report: Run): Verdict | null {
  if (report.verdict !== 'verified' && report.verdict !== 'already_passing') return report.verdict;
  const changed = report.verdict === 'verified';
  if(!contractMatches(report,complete)) return 'incomplete';
  const goal=report.contract?'at_600':hold;
  const stages: readonly Phase[] = changed ? phases : ['before', 'audit'];
  const after = report.tests[1]?.version;
  if ((report.language!=='sql' && !report.probes.length) ||
      report.probes.some(probe=>!complete(probe,0)) ||
      report.tests.length !== stages.length || !after || (after !== report.version) !== changed ||
      !!report.diff !== changed || report.samples.length !== 52 ||
      new Set(report.samples.map(s => s.id)).size !== 52) return 'incomplete';
  for (const [i, test] of report.tests.entries()) {
    const target = test.phase === 'target';
    const before = test.phase === 'before';
    const names = target ? [goal] : report.samples.slice(test.phase === 'audit' ? 48 : 0, test.phase === 'audit' ? 52 : 48).map(s => s.id);
    if (!test.report_complete || test.phase !== stages[i] || test.suite !== report.suite ||
        test.version !== (before ? report.version : after) || test.filter !== (target ? goal : null) ||
        test.filtered !== (target ? 47 : 0) || test.exit !== (before && changed && report.language === 'rust' ? 101 : 0) ||
        !test.log.length || test.log.some((log,index)=>!complete(log,index+1===test.log.length ? test.exit! : 0)) ||
        test.cases.length !== names.length || new Set(test.cases.map(c => c.id)).size !== names.length) return 'incomplete';
    for (const item of test.cases) {
      if (!names.includes(item.id) || (report.language!=='rust' && item.actual===null)) return 'incomplete';
      if (before && changed && (report.contract?boundaryFailures.has(item.id):item.id === hold)) {
        if (item.state !== 'failed' || item.actual !== (report.contract?-1:65)) return 'not_reproduced';
      } else if (item.state !== 'passed' ||
          (item.actual !== null && item.actual !== report.samples.find(s => s.id === item.id)?.expected)) {
        return 'incomplete';
      }
    }
  }
  return report.verdict;
}
