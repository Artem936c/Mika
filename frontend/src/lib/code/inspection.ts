// A parser report covers syntax only. The native verifier checks the source
// digests. A stale, partial or mixed response must stay visibly incomplete.
import {complete, phases,type Language,type Log,type Phase,type Plan,type Verdict} from './evidence';
import type {Report} from '../projectView';

type File={id:number;path:string;sha256:string;editor:number|null;format:string};
export type Correction={id:number;line:number;before:string;after:string;previous:string;next:string;merged:boolean};
type ErrorInfo={line:number|null;column:number|null;code:string;message:string};
export type Finding={id:number;error:ErrorInfo;proposed:Correction|null};
export type InspectionPlan={
  task_id:number;epoch:number;ticket:string;action:'scan'|'repair'|'transfer';
  profile:number;language:Language;root:number;version:string;after:string|null;
  files:File[];configs:File[];omitted:string[];tools:Plan['tools'];probes:Plan['probes'];
  types?:{compiler:string;map_sha256:string;after_sha256:string|null};
  setup?:{timeout:number;build:Plan['probes'][number];reuse:string|null};
  command:Plan['probes'][number];driver:string;worker_sha256:string;timeout:number;phases:Phase[];changes:Correction[];
};
export type Check={phase:Phase;version:string;files:number[];issues:Finding[];complete:boolean;log:Log};
export type Inspection={
  plan:InspectionPlan;job:number;phase:Phase|null;verdict:Verdict|null;
  build?:Log;product_sha256?:string;probes:Log[];checks:Check[];written:boolean;restored:boolean;issue:string|null;
};
export type SourceView={id:number;path:string;sha256:string;text:string};

const hash=(value:string)=>/^[a-f0-9]{64}$/.test(value);
function same<T extends number|string>(left:T[],right:readonly T[]){
  return left.length===right.length && left.every((v,i)=>v===right[i]);
}
function sameChange(left:Correction,right:Correction){
  return left.id===right.id && left.line===right.line && left.before===right.before &&
    left.after===right.after && left.previous===right.previous && left.next===right.next;
}

export function parserAvailable(lang:Language){
  return ['javascript','typescript','python','java','go','csharp','rust'].includes(lang);
}

export function parserHelp(lang:Language){
  if(lang==='rust' || lang==='python' || lang==='java' || lang==='go' || lang==='csharp')return `parser.${lang}` as const;
  return 'parser.node';
}

type Program=InspectionPlan['command'];
const name=(path:string)=>path.split(/[\\/]/).at(-1);
const dotnet=[
  'csc','System.Runtime','System.Private.CoreLib','System.Console','System.Collections',
  'System.Collections.Immutable','System.Text.Json','System.Security.Cryptography','System.Memory',
  'System.Threading','System.Text.Encodings.Web','Microsoft.CodeAnalysis','Microsoft.CodeAnalysis.CSharp'
];

function typeChecker(plan:InspectionPlan){
  const {types,tools,command}=plan;
  if(!types || plan.language!=='typescript' || plan.setup || plan.timeout!==120 ||
    !/^(?:5\.(?:[6-9]|[1-9]\d+)|6\.\d+)\.\d+$/.test(types.compiler) ||
    !hash(types.map_sha256) || (plan.action==='scan' ? types.after_sha256!==null :
      !types.after_sha256 || !hash(types.after_sha256) || types.after_sha256===types.map_sha256) ||
    tools.length<6 || tools.length>163 || plan.files.some(file=>file.format!=='typed'))return false;
  const sdk=tools.slice(1).map(t=>t.path.replaceAll('\\','/'));
  if(!sdk[0].endsWith('/package.json'))return false;
  const root=sdk[0].slice(0,-'package.json'.length)+'lib/';
  const libraries=sdk.slice(2);
  if(sdk[1]!==root+'typescript.js' ||
    libraries.some(path=>!path.startsWith(root) || !/^lib(?:\.[a-z0-9]+)*\.d\.ts$/.test(path.slice(root.length))) ||
    !['lib.es5.d.ts','lib.dom.d.ts','lib.es2022.full.d.ts'].every(name=>libraries.includes(root+name)))return false;
  return command.executable===tools[0].path && !command.product && same(command.args,[
    '--permission','--allow-fs-read=.','--no-addons','--disable-proto=throw',
    '--max-old-space-size=512','--no-warnings','typed.cjs'
  ]);
}

function parserCommands(plan:InspectionPlan){
  const {tools,probes,language,command,setup}=plan;
  const go=language==='go', csharp=language==='csharp', python=language==='python', java=language==='java';
  if(!parserAvailable(language) || !tools.length || (!plan.types && tools.length!==(csharp?dotnet.length+1:1)) ||
      tools.some(t=>!t.path || !hash(t.sha256)) || new Set(tools.map(t=>t.path)).size!==tools.length ||
      probes.length!==(go?2:1))return false;
  const installed=(p:Program)=>p.executable===tools[0].path && !p.product;
  const rust=language==='rust';
  const version=rust?['--mika-parse-rust','--version']:python?['-I','-S','--version']:java?['-version']:go?['version']:['--version'];
  if(!probes.every(installed) || !same(probes[0].args,version) ||
    (go && !same(probes[1].args,['env','GOTELEMETRY'])))return false;
  if(plan.types)return typeChecker(plan);
  if(go || csharp){
    if(!setup || setup.timeout!==(go?360:90) || !installed(setup.build) ||
      (plan.action==='scan'?setup.reuse!==null:!setup.reuse || !hash(setup.reuse)))return false;
    if(go){
      const product=command.executable;
      return command.product && (product==='Inspector' || product==='Inspector.exe') && !command.args.length &&
        same(setup.build.args,['build','-p=1','-trimpath','-buildvcs=false','-o',product,'Inspector.go']);
    }
    return installed(command) && same(command.args,['Inspector.dll']) &&
      dotnet.every((lib,i)=>name(tools[i+1].path)===lib+'.dll') &&
      same(setup.build.args,[
        tools[1].path,'/noconfig','/nostdlib+','/t:exe','/out:Inspector.dll',
        '/deterministic+','/nologo','/debug-','/utf8output',...tools.slice(2).map(t=>'/r:'+t.path),'Inspector.cs'
      ]);
  }
  const args=rust ? ['--mika-parse-rust'] : python ? ['-I','-S','-B','-X','utf8','python.py'] : java ? [
    '-XX:ActiveProcessorCount=1','-Xms16m','-Xmx256m','-Dfile.encoding=UTF-8','-Djava.awt.headless=true','Inspector.java'
  ] : [
    '--permission','--allow-fs-read=.','--no-addons','--disable-proto=throw',
    '--max-old-space-size=256','--no-warnings','--experimental-vm-modules','node.cjs'
  ];
  return !setup && installed(command) && same(command.args,args);
}

function executed(log:Log,expected:Program){
  if(!log.transcript.pid || !same(log.args,expected.args))return false;
  if(!expected.product)return log.program===expected.executable;
  return ['/', '\\'].some(separator=>log.program===log.folder+separator+expected.executable);
}

function preparationEvidence(run:Inspection){
  const {plan,probes,build,product_sha256:product}=run;
  if(!parserCommands(plan) || probes.length!==plan.probes.length ||
     probes.some((log,i)=>!complete(log,0) || !executed(log,plan.probes[i])))return false;
  if(plan.language==='rust' && (probes[0].transcript.stdout.trim()!=='syn 2.0.119' || probes[0].transcript.stderr))return false;
  if(plan.language==='go' && (probes[1].transcript.stdout.trim()!=='off' || probes[1].transcript.stderr))return false;
  if(!plan.setup)return !build && !product;
  if(!product || !hash(product))return false;
  if(plan.action!=='scan')return !build && plan.setup.reuse===product;
  return !!build && complete(build,0) && executed(build,plan.setup.build) &&
    !build.transcript.stdout && !build.transcript.stderr;
}

export function matchesPackage(plan:InspectionPlan,report:Report,root:number,index:number,language:Language){
  if(!parserAvailable(language) || plan.language!==language || plan.task_id!==report.task_id ||
    plan.epoch!==report.epoch || plan.root!==root || plan.profile!==index || !hash(plan.ticket) ||
    !hash(plan.version) || !hash(plan.worker_sha256) || !plan.driver || !plan.files.length || plan.files.length>384 ||
    !['scan','repair','transfer'].includes(plan.action) || plan.changes.length>16 ||
    !parserCommands(plan))return false;
  const scan=plan.action==='scan';
  if(!same(plan.phases,scan?['before','audit']:phases) || (scan?plan.after!==null || plan.changes.length>0
    : !plan.after || !hash(plan.after) || plan.after===plan.version || !plan.changes.length)) return false;
  const origin=new Map(report.files.filter(file=>file.root===root).map(file=>[file.id,file]));
  if(new Set(plan.files.map(f=>f.id)).size!==plan.files.length ||
     new Set(plan.changes.map(f=>f.id)).size!==plan.changes.length) return false;
  for(const item of [...plan.files,...plan.configs]){
    const file=origin.get(item.id);
    const merged=plan.action==='transfer' && plan.changes.some(c=>c.id===item.id && c.merged);
    if(!file || file.path!==item.path || item.editor!==file.editor || !hash(item.sha256) ||
      (!merged && file.active.sha256!==item.sha256))return false;
  }
  return plan.changes.every(change=>Boolean(plan.files.find(f=>f.id===change.id && f.sha256===change.previous)) &&
    change.line>=1 && change.after!==change.before && hash(change.next) && change.previous!==change.next &&
    (plan.action==='transfer' || !change.merged));
}

export function matchesRepair(prior:Inspection,plan:InspectionPlan,ids:number[]){
  const repair=plan.action==='repair';
  if(!['repair','transfer'].includes(plan.action) || prior.plan.ticket===plan.ticket || prior.plan.profile!==plan.profile ||
    prior.plan.worker_sha256!==plan.worker_sha256 || prior.plan.tools.length!==plan.tools.length ||
    prior.plan.tools.some((t,i)=>t.path!==plan.tools[i].path || t.sha256!==plan.tools[i].sha256) ||
    prior.product_sha256!==plan.setup?.reuse || prior.plan.types?.compiler!==plan.types?.compiler) return false;
  if(plan.types && (repair || !plan.changes.some(c=>c.merged)) &&
     (prior.plan.types?.map_sha256!==plan.types.map_sha256 ||
      (!repair && prior.plan.types.after_sha256!==plan.types.after_sha256)))return false;
  if(repair){
    const issues=prior.checks[0]?.issues;
    return prior.plan.action==='scan' && checkInspection(prior)==='failed' && plan.version===prior.plan.version &&
      ids.length===plan.changes.length && ids.every(id=>plan.changes.some(c=>c.id===id &&
       issues?.some(item=>item.proposed && sameChange(item.proposed,c))));
  }
  return prior.plan.action==='repair' && checkInspection(prior)==='verified' &&
    prior.plan.changes.length===plan.changes.length && plan.changes.every(c=>prior.plan.changes.some(old=>
      c.merged ? c.id===old.id && c.before===old.before && c.after===old.after : sameChange(c,old)));
}

function sameFindings(a:Finding[],b:Finding[]){
  return a.length===b.length && a.every((item,i)=>item.id===b[i].id && sameError(item.error,b[i].error));
}
function sameError(a:ErrorInfo,b:ErrorInfo){
  return a.line===b.line && a.column===b.column && a.code===b.code && a.message===b.message;
}
type Readback={types?:{compiler:string;mapped:number;map_sha256:string};version:string;audit:boolean;control:boolean;files:Array<{id:number;ok:boolean;error:ErrorInfo|null;sha256:string}>};
function exactPass(plan:InspectionPlan,pass:Check){
  const audit=pass.phase==='audit';
  const expected=plan.files.map(item=>item.id).filter(id=>pass.phase!=='target' || plan.changes.some(c=>c.id===id));
  if(audit)expected.reverse();
  const expectedVersion=pass.phase==='before'?plan.version:(plan.after??plan.version);
  if(!pass.complete || !expected.length || !same(pass.files,expected) || pass.version!==expectedVersion ||
      !executed(pass.log,plan.command) || pass.log.transcript.stderr || !complete(pass.log,pass.issues.length?1:0))return false;
  try{
    const reply:Readback=JSON.parse(pass.log.transcript.stdout);
    if(plan.types){
      const map=pass.phase==='before'?plan.types.map_sha256:(plan.types.after_sha256??plan.types.map_sha256);
      if(!reply.types || reply.types.compiler!==plan.types.compiler || reply.types.mapped!==plan.files.length ||
        reply.types.map_sha256!==map)return false;
    }else if(reply.types)return false;
    return reply.version===expectedVersion && reply.audit===audit && reply.control===true &&
      reply.files.length===expected.length && reply.files.filter(row=>!row.ok).length===pass.issues.length &&
      reply.files.every((row,i)=>{
        const issue=pass.issues.find(f=>f.id===row.id);
        return row.id===expected[i] && hash(row.sha256) && row.ok===!issue &&
          (issue ? !!row.error && sameError(row.error,issue.error) : row.error===null);
      });
  }catch{return false;}
}

export function checkInspection(run:Inspection):Verdict|null {
  const verdict=run.verdict;
  if(verdict!=='verified' && verdict!=='failed' && verdict!=='already_passing') return verdict;
  const plan=run.plan, scan=plan.action==='scan';
  const checks=run.checks;
  const commands=[...run.probes,...(run.build?[run.build]:[]),...checks.map(c=>c.log)];
  if(!preparationEvidence(run) || checks.length!==(scan?2:4) ||
    !same(checks.map(c=>c.phase),scan?['before','audit']:phases) ||
    new Set(commands.map(c=>c.folder)).size!==commands.length || checks.some(c=>!exactPass(plan,c)) ||
    !sameFindings(checks.at(-1)!.issues,checks.at(-2)!.issues))return 'incomplete';
  if(scan){
    if(run.written || run.restored || verdict!==(checks[0].issues.length?'failed':'already_passing'))return 'incomplete';
  }else{
    const ok=checks.slice(1).every(c=>!c.issues.length);
    if(!plan.changes.length || !plan.changes.every(change=>checks[0].issues.some(item=>item.proposed && sameChange(change,item.proposed))) ||
      verdict!==(ok?'verified':'failed') || run.written!==(ok && plan.action==='transfer') || (run.restored && !run.written)) return 'incomplete';
  }
  return verdict;
}
