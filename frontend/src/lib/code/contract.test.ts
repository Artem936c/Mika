import { describe, expect, it } from 'vitest';
import { sampleRun } from '../../dev/code';
import { canShow, type Run } from './evidence';
import { type ContractReport, type ReviewSheet, matchesSource } from './contract';

const expected=['at_600','at_limit_offset','held_then_up','release_between_noisy','repeat_timeout','wide_limit'];
function example() {
  const run=structuredClone(sampleRun(24,81,'run','rust'));
  const sample=run.samples.find(s=>s.id==='at_600')!;
  const review:ReviewSheet={task_id:24,epoch:1,root:0,notes:[{
    file:0,path:'src/escape.rs',first:21,last:21,sha256:run.diff!.before,finding:'boundary',
    line:'p.is_some_and(|t| ms >= t && ms - t < 600)',sample,observed:-1
  }]};
  for (const row of run.tests[0].cases) {
    row.state=expected.includes(row.id)?'failed':'passed';
    row.actual=row.state==='failed'?-1:null;
  }
  run.tests[1].cases=[{id:sample.id,state:'passed',actual:null}];
  run.tests[1].filter=sample.id;
  const kinds=['client_before','regression_before','before_rename','client_after','regression_after'] as const;
  const versions=[run.version,'case-only','no-rename',run.tests[1].version,run.tests[1].version];
  const inspect:ContractReport={
    plan:{review,signatures:['pub fn first_stop(recording: &str) -> i64 {'],consumer_sha256:'reader',
      regression_test:'assert_eq!(first_stop("D0 U150 D600"), 600);', instructions:'cargo test --locked --offline',
      steps:kinds.map((kind,i)=>({kind,version:versions[i],command:{
        executable:run.probes[0].program,product:false,
        args:['test','--locked','--offline','--test',['client','contract','gestures','client','contract'][i],'--','--test-threads=1']
      }}))},
    checks:[]
  };
  inspect.checks=inspect.plan.steps.map(({kind,version,command},i)=>{
    const log=structuredClone(run.probes[0]);
    log.args=command.args.slice();
    log.transcript.exit=i===1?101:0;
    return {kind,version,log,accepted:true};
  });
  run.contract=inspect;
  return run;
}

describe('public Rust contract proof',()=>{
  it('requires the full six-case regression and all original, intermediate and public consumer checks',()=>{
    const run=example();
    expect(canShow(run)).toBe('verified');
    const corrupt=(mutate:(changed:Run)=>void)=>{
      const changed=structuredClone(run);
      mutate(changed);
      expect(canShow(changed)).not.toBe('verified');
    };
    corrupt(r=>{r.tests[0].cases.find(c=>c.id==='wide_limit')!.state='passed';});
    corrupt(r=>{r.tests[1].filter='hold_is_not_double';});
    corrupt(r=>{r.contract!.checks.pop();});
    corrupt(r=>{r.contract!.checks[1].log.transcript.exit=0;});
    corrupt(r=>{r.contract!.checks[2].version=r.version;});
    corrupt(r=>{r.contract!.checks[3].log.args[4]='other';});
    corrupt(r=>{r.contract!.checks[4].log.transcript.complete=false;});
    corrupt(r=>{r.contract!.plan.review.notes[0].sha256='older';});
  });
  it('binds read-only notes to the selected file and revision',()=>{
    const review=example().contract!.plan.review;
    const record={id:0,path:'src/escape.rs',root:0,active:{sha256:review.notes[0].sha256}};
    const view={task_id:24,epoch:1,files:[record]};
    expect(matchesSource(review,view,0)).toBe(true);
    expect(matchesSource(review,view,1)).toBe(false);
    expect(matchesSource(review,{...view,epoch:3},0)).toBe(false);
    record.active.sha256='changed';
    expect(matchesSource(review,view,0)).toBe(false);
  });
});
