import type { Log,Run } from './evidence';

export type Note = {
  finding:'boundary'|'repeat'|'style'|'old_path'; file:number; path:string; sha256:string;
  first:number; last:number; line:string; observed:number|null;
  sample:{id:string;events:string;expected:number}|null;
};
export type ReviewSheet = {task_id:number;epoch:number;root:number;notes:Note[]};
const sequence=['client_before','regression_before','before_rename','client_after','regression_after'] as const;
type Check=typeof sequence[number];
export type ContractPlan = {
  review:ReviewSheet; signatures:string[]; consumer_sha256:string;
  regression_test:string; instructions:string;
  steps:{kind:Check;version:string;command:{executable:string;args:string[];product:boolean}}[];
};
export type ContractReport = {
  plan:ContractPlan;
  checks:{kind:Check;version:string;accepted:boolean;log:Log}[];
};
type Snapshot = {
  task_id:number;epoch:number;
  files: {id:number;path:string;root:number;active:{sha256:string}}[];
};

export function matchesSource(review:ReviewSheet,view:Snapshot,root:number) {
  return review.task_id===view.task_id && review.epoch===view.epoch && review.root===root &&
    review.notes.length>0 && review.notes.every(note=>{
      const entry=view.files[note.file];
      return entry?.id===note.file && entry.root===root && entry.path===note.path &&
        entry.active.sha256===note.sha256 && note.first>0 && note.last>=note.first;
    });
}

export const boundaryFailures = new Set([
  'at_600','at_limit_offset','held_then_up','release_between_noisy','repeat_timeout','wide_limit'
]);

// Independently guard against a partial, stale or mixed UI response. Native
// Rust additionally parses the named libtest output and every assertion.
export function contractMatches(run:Run, complete:(log:Log,exit:number)=>boolean):boolean {
  if(!run.contract) return true;
  const {plan,checks}=run.contract;
  const note=plan.review.notes.find(n=>n.finding==='boundary');
  const after=run.tests[1]?.version;
  if(run.language!=='rust' || run.verdict!=='verified' || !run.diff || !note ||
      plan.review.task_id!==run.task_id || plan.review.epoch!==run.epoch ||
      note.path!==run.diff.path || note.file!==run.diff.file || note.sha256!==run.diff.before ||
      note.sample?.id!=='at_600' || note.sample.events!=='D0 U150 D600' ||
      note.sample.expected!==600 || note.observed!==-1 ||
      checks.length!==sequence.length || plan.steps.length!==sequence.length || !after ||
      new Set(checks.slice(0,4).map(c=>c.version)).size!==4 ||
      [...boundaryFailures].some(name=>!run.samples.slice(0,48).some(sample=>sample.id===name))) return false;
  return sequence.every((name,i)=>{
    const check=checks[i],step=plan.steps[i];
    const binary=['client','contract','gestures','client','contract'][i];
    const expected=['test','--locked','--offline','--test',binary,'--','--test-threads=1'];
    const {log}=check;
    return step.kind===name && check.kind===name && check.accepted &&
      step.version===check.version && (i!==0 || check.version===run.version) &&
      (i<3 || check.version===after) && complete(log,i===1?101:0) &&
      log.program===step.command.executable && !step.command.product &&
      log.args.length===expected.length && step.command.args.length===expected.length &&
      expected.every((arg,j)=>arg===log.args[j] && arg===step.command.args[j]);
  });
}
