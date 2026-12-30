// Local WebView fixture. This never starts a real process or touches user files.
import contract from '../../../dev/fixtures/escape.json';
import {hold, languages, phases, type Language, type Log, type Plan, type Profile, type Result, type Run} from '../lib/code/evidence';
import type {Report} from '../lib/projectView';

const baseline = '321ac960'.repeat(8);
const next = '56830e9b'.repeat(8);
const suite = '274b0fb6'.repeat(8);
const driver = String.raw`C:\Rust\bin\cargo.exe`;
const diff = {file: 0, path: 'src/escape.rs', before: baseline, after: next, start: 16,
  context: ['        if !down {', '            self.held = false;', '            return false;', '        }'],
  added: ['        if self.held {', '            return false;', '        }'],
  following: ['        self.held = true;', '        let previous = self.last;', '        self.last = Some(time);']};
const audit = [
  ['repeat_after_virtual_up', 'D41 u43 D61 U450 D480', 480], ['release_after_repeat', 'D290 D470 U550 D890', 890],
  ['wide_hold', 'D4294967285 D4294967301 U4294967700', -1], ['wide_outside', 'D4294967333 U4294967340 D4294967934', -1]
] as const;
const samples = [...contract, ...audit.map(([id,events,expected]) => ({id,events,expected}))];
const cmd = (args: string[]) => ({executable: driver, args, product:false});
const batches = phases.map(phase => ({phase, commands: [cmd(['test','--locked','--offline','--test',
  phase === 'audit' ? 'control' : 'gestures','--','--test-threads=1',...(phase === 'target' ? ['--exact',hold] : [])])]}));
function log(args: string[], stdout: string, exit: number): Log {
  return {program:driver, folder:String.raw`C:\Temp\mika-check-pilot`,args,transcript:{
    pid:18370,end:'exited',exit,tree_empty:true,elapsed_ms:1412, stdout,stderr:'',complete:true,redacted:false
  }};
}
export function sampleRun(task_id:number, job:number, run:string, language:Language): Run {
  const tests = batches.map(({phase, commands}): Result => {
    const cases = (phase === 'target' ? samples.filter(s => s.id === hold)
      : phase === 'audit' ? samples.slice(48) : samples.slice(0,48)).map(s => {
        const failure = phase === 'before' && s.id === hold;
        return {id:s.id, state:failure ? 'failed' as const : 'passed' as const, actual:failure ? 65 : s.expected};
      });
    const exit = phase === 'before' && language === 'rust' ? 101 : 0;
    return {phase,version:phase === 'before' ? baseline : next,suite,exit,
      filtered:phase === 'target' ? 47 : 0,filter:phase === 'target' ? hold : null, report_complete:true,cases,
      log:[log(commands[0].args,cases.map(c => 'test ' + c.id + ' ... ' + (c.state === 'failed' ? 'FAILED' : 'ok')).join('\n'),exit)]};
  });
  return {task_id,job,run,epoch:1,language,profile:0,version:baseline,suite,diff,
    phase:'audit',verdict:'verified',probes:[log(['--version'],'cargo 1.101.0',0)],tests,history:[],samples};
}

export function codeFixture(params: URLSearchParams) {
  let lesson: Language | null = null;
  let serial = 220;
  let issued = '';
  let trial: Run | null = null;
  let poll = 0;
  function open(language: Language): Report {
    reset();
    lesson=language;
    const active = {sha256:baseline,encoding:'utf8',lines:'lf',bytes:854};
    return {task_id:17,epoch:1,roots:[String.raw`C:\Temp\mika-esc`],bytes:7120,complete:true,
      exclusions:[],skips:[],skip_count:0,
      git:[{state:'absent',branch:null,head:null,index_version:null,deleted:[]}],
      files:['src/escape.rs','Cargo.lock','Cargo.toml','tests/gestures.rs'].map((path,id) => ({
        id,path,root:0,disk:active,active,editor:null,vcs:{disk:'unknown',staged:null,index_blob:null,head_blob:null}
      }))};
  }
  function reset(){ lesson=null; trial=null; issued=''; poll=0; }
  function respond(request: unknown) {
    const {action,profile,ticket,approved,run}=request as {action:string;profile:number;ticket:string;approved:boolean;run:string};
    const language = lesson ?? 'rust';
    if (action==='profiles') {
      const card: Profile = {root:0,language,directory:'',name:lesson?'escape_demo':'Mika',entry:'src/escape.rs',lock:'Cargo.lock',manifest:'Cargo.toml',
        sdk:'>=1.70',workspace:null,hints:lesson?[]:[{source:'ci.yml',command:'cargo test --locked --offline'}]};
      return [card];
    }
    if (action==='prepare') {
      if (profile!==0 || !lesson) throw 'untrusted';
      if (params.has('checkmissing')) throw 'missing_runtime';
      issued = String(++serial).padEnd(64,'a');
      return {task_id:17,epoch:1,language,root:0,profile,ticket:issued,files:['Cargo.toml','Cargo.lock','src/lib.rs','src/escape.rs','tests/gestures.rs'],
        source:'src/escape.rs',timeout:90,batches,version:baseline,suite,diff,tools:[{path:driver,sha256:'03ef'.repeat(16)}],probes:[cmd(['--version'])]} satisfies Plan;
    }
    if(action==='begin') {
      if (!approved || !issued || issued!==ticket) throw 'unapproved';
      issued=''; poll=0;
      trial=sampleRun(17,serial,ticket,language);
      if(params.has('checkskip')) trial.tests[2].cases[1].state='ignored';
      if(params.has('checkchanged')) trial.verdict='changed';
      if(params.has('checktruncated')) trial.tests[2].log[0].transcript.complete=false;
      return serial;
    }
    if(action==='stop' && trial?.run===run){trial.verdict='cancelled';trial.tests=[];trial.diff=null;return true;}
    if(action==='status'){
      if (!trial) return null;
      const data=structuredClone(trial);
      if(data.verdict==='cancelled')return data;
      poll++;
      if(params.has('checklost') && poll === 2) throw 'offline';
      if(params.has('checkmismatch')) data.run='older';
      if(poll<3 || params.has('checkslow')){
        data.verdict=null; data.phase='target'; data.tests=data.tests.slice(0,1);
      }
      return data;
    }
    throw 'revoked';
  }
  return {open,reset,respond,title:() => lesson && languages[lesson]};
}
