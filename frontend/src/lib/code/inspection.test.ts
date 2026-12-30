import {describe,expect,it} from 'vitest';
import type {Report} from '../projectView';
import {sampleRun} from '../../dev/code';
import {checkInspection, matchesPackage, type Check, type Inspection, type InspectionPlan} from './inspection';
import {forgetProject,inspectionProfile,recordProjectJob,rememberProject,routeProjectJob} from './session';

function example(){
  const sdk='/opt/node';
  const sha='1'.repeat(64),next='2'.repeat(64);
  const file={id:2,path:'src/time.ts',sha256:sha,editor:null,format:'ts_module'};
  const input={task_id:71,epoch:1,files:[{...file,root:0,active:{sha256:sha}}]} as unknown as Report;
  const command={executable:sdk,args:['--permission','--allow-fs-read=.','--no-addons','--disable-proto=throw','--max-old-space-size=256','--no-warnings','--experimental-vm-modules','node.cjs'],product:false};
  const change={id:2,line:12,before:'const n=read(2;',after:'const n=read(2);',previous:sha,next,merged:false};
  const plan:InspectionPlan={action:'repair',ticket:sha,task_id:71,epoch:1,root:0,profile:3,language:'typescript',version:sha,
    after:next,files:[file],configs:[],omitted:[],changes:[change],timeout:45,phases:['before','target','full','audit'],
    tools:[{path:sdk,sha256:sha}],command,probes:[{executable:sdk,args:['--version'],product:false}],worker_sha256:sha,driver:'driver'};
  const run=sampleRun(71,8,'id','typescript');
  const probe=structuredClone(run.probes[0]);
  probe.program=sdk;
  probe.args=['--version'];
  probe.transcript.pid=235;
  const checks=plan.phases.map((phase,i):Check=>{
    const old=phase==='before';
    const issue={id:2,proposed:{...change},error:{line:12,column:15,code:'SyntaxError',message:'missing )'}};
    const version=old?sha:next;
    const log=structuredClone(probe);
    log.folder='trial-'+i;
    log.args=command.args;
    log.transcript.exit=old?1:0;
    log.transcript.stderr='';
    log.transcript.stdout=JSON.stringify({version,audit:phase==='audit',control:true,files:[{id:2,ok:!old,error:old?issue.error:null,sha256:version}]});
    return {phase,files:[2],issues:old?[issue]:[],complete:true,log,version};
  });
  const data:Inspection={plan,job:8,written:false,restored:false,issue:null,phase:'audit',verdict:'verified',checks,probes:[probe]};
  return {data,input};
}

describe('checked parser runs',()=>{
  it('refuses skipped files, mixed packages and nominal success without evidence',()=>{
    const {data,input}=example();
    expect(matchesPackage(data.plan,input,0,3,'typescript')).toBe(true);
    expect(matchesPackage(data.plan,input,0,2,'typescript')).toBe(false);
    expect(matchesPackage(data.plan,input,0,3,'javascript')).toBe(false);
    expect(checkInspection(data)).toBe('verified');
    const wrong=(change:(report:Inspection)=>void)=>{
      const test=structuredClone(data);
      change(test);
      expect(checkInspection(test)).toBe('incomplete');
    };
    wrong(r=>r.checks.splice(1,1));
    wrong(r=>r.checks[3].files=[]);
    wrong(r=>r.checks[1].log.transcript.complete=false);
    wrong(r=>r.checks[2].log.folder=r.checks[0].log.folder);
    wrong(r=>r.checks[2].log.transcript.stdout='{}');
    wrong(r=>r.checks[3].log.transcript.stdout=r.checks[2].log.transcript.stdout);
    wrong(r=>r.checks[1].version=r.plan.version);
    wrong(r=>r.plan.changes[0].after='different');
    wrong(r=>r.plan.action='transfer');
    const forged=structuredClone(data.plan);
    forged.command.args=['run-from-project.mjs'];
    expect(matchesPackage(forged,input,0,3,'typescript')).toBe(false);
    forged.command=data.plan.command;
    forged.files[0].path='../other.ts';
    expect(matchesPackage(forged,input,0,3,'typescript')).toBe(false);
  });
  it('shows only the agreed Java parser and rejects extra compiler flags',()=>{
    const {data:{plan},input}=example();
    plan.language='java';
    plan.files[0].path=input.files[0].path='src/Price.java';
    plan.files[0].format='java';
    plan.command.args=['-XX:ActiveProcessorCount=1','-Xms16m','-Xmx256m','-Dfile.encoding=UTF-8','-Djava.awt.headless=true','Inspector.java'];
    plan.probes[0].args=['-version'];
    expect(matchesPackage(plan,input,0,3,'java')).toBe(true);
    plan.command.args.unshift('-processor','project.Processor');
    expect(matchesPackage(plan,input,0,3,'java')).toBe(false);
  });
  it('links the approved Go parser to the same private executable and telemetry setting',()=>{
    const {data,input}=example();
    const plan=data.plan;
    plan.language='go';
    plan.files[0].path=input.files[0].path='src/time.go';
    plan.files[0].format='go';
    const sdk=plan.tools[0].path;
    plan.command={executable:'Inspector',args:[],product:true};
    const product='a'.repeat(64);
    plan.setup={
      timeout:360,reuse:product,
      build:{executable:sdk,args:['build','-p=1','-trimpath','-buildvcs=false','-o','Inspector','Inspector.go'],product:false},
    };
    plan.probes=[
      {executable:sdk,args:['version'],product:false},
      {executable:sdk,args:['env','GOTELEMETRY'],product:false},
    ];
    data.probes=plan.probes.map((probe,i)=>{
      const log=structuredClone(data.probes[0]);
      log.folder='probe-'+i;
      log.args=probe.args;
      log.transcript.stdout=i?'off\n':'go version go1.24.1 linux/amd64';
      log.transcript.stderr='';
      return log;
    });
    data.product_sha256=product;
    for(const check of data.checks){
      check.log.program=check.log.folder+'/Inspector';
      check.log.args=[];
    }
    expect(matchesPackage(plan,input,0,3,'go')).toBe(true);
    expect(checkInspection(data)).toBe('verified');
    data.probes[1].transcript.stdout='on';
    expect(checkInspection(data)).toBe('incomplete');
    data.probes[1].transcript.stdout='off';
    data.product_sha256='b'.repeat(64);
    expect(checkInspection(data)).toBe('incomplete');
    data.product_sha256=product;
    data.checks[0].log.program='/outside/Inspector';
    expect(checkInspection(data)).toBe('incomplete');
    plan.setup.build.args.push('user.go');
    expect(matchesPackage(plan,input,0,3,'go')).toBe(false);
  });
  it('pins every Roslyn reference before compiling the bundled parser',()=>{
    const {data:{plan},input}=example();
    plan.language='csharp';
    plan.files[0].path=input.files[0].path='src/Price.cs';
    plan.files[0].format='csharp';
    const sdk=plan.tools[0].path;
    const names=['csc','System.Runtime','System.Private.CoreLib','System.Console','System.Collections',
      'System.Collections.Immutable','System.Text.Json','System.Security.Cryptography','System.Memory',
      'System.Threading','System.Text.Encodings.Web','Microsoft.CodeAnalysis','Microsoft.CodeAnalysis.CSharp'];
    plan.tools.push(...names.map(n=>({path:'/dotnet/'+n+'.dll',sha256:'a'.repeat(64)})));
    plan.command.args=['Inspector.dll'];
    plan.setup={
      timeout:90,reuse:'a'.repeat(64),
      build:{executable:sdk,args:[
        '/dotnet/csc.dll','/noconfig','/nostdlib+','/t:exe','/out:Inspector.dll',
        '/deterministic+','/nologo','/debug-','/utf8output',...names.slice(1).map(n=>'/r:/dotnet/'+n+'.dll'),'Inspector.cs'
      ],product:false},
    };
    expect(matchesPackage(plan,input,0,3,'csharp')).toBe(true);
    plan.setup.build.args.splice(2,0,'/analyzer:unreviewed.dll');
    expect(matchesPackage(plan,input,0,3,'csharp')).toBe(false);
    plan.setup.build.args.splice(2,1);
    plan.tools.pop();
    expect(matchesPackage(plan,input,0,3,'csharp')).toBe(false);
  });
  it('keeps the exact TypeScript SDK and full source map on every pass, including target',()=>{
    const {data,input}=example();
    const plan=data.plan;
    const old='a'.repeat(64),next='b'.repeat(64);
    plan.types={compiler:'6.0.3',map_sha256:old,after_sha256:next};
    plan.timeout=120;
    plan.files[0].format='typed';
    plan.tools.push(...['package.json','lib/typescript.js','lib/lib.d.ts','lib/lib.es2022.full.d.ts','lib/lib.es5.d.ts','lib/lib.dom.d.ts']
      .map(name=>({path:'/sdk/'+name,sha256:old})));
    plan.command.args=['--permission','--allow-fs-read=.','--no-addons','--disable-proto=throw',
      '--max-old-space-size=512','--no-warnings','typed.cjs'];
    for(const check of data.checks){
      check.log.args=plan.command.args;
      const reply=JSON.parse(check.log.transcript.stdout);
      reply.types={compiler:'6.0.3',mapped:1,map_sha256:check.phase==='before'?old:next};
      check.log.transcript.stdout=JSON.stringify(reply);
    }
    expect(matchesPackage(plan,input,0,3,'typescript')).toBe(true);
    expect(checkInspection(data)).toBe('verified');
    const target=data.checks[1].log.transcript;
    const result=JSON.parse(target.stdout);
    for(const altered of [{map_sha256:old},{compiler:'6.0.0'},{mapped:0}]){
      target.stdout=JSON.stringify({...result,types:{...result.types,...altered}});
      expect(checkInspection(data)).toBe('incomplete');
    }
    plan.types.compiler='6.0.0-dev';
    expect(matchesPackage(plan,input,0,3,'typescript')).toBe(false);
    plan.types.compiler='6.0.3';
    plan.tools.at(-1)!.path='/project/lib/lib.dom.d.ts';
    expect(matchesPackage(plan,input,0,3,'typescript')).toBe(false);
  });
  it('accepts only the fixed embedded Rust parser, and checks the parser version',()=>{
    const {data,input}=example();
    const plan=data.plan;
    plan.language='rust';
    plan.files[0].path=input.files[0].path='src/lib.rs';
    plan.files[0].format='rust';
    plan.probes[0].args=['--mika-parse-rust','--version'];
    plan.command.args=['--mika-parse-rust'];
    data.probes[0].args=plan.probes[0].args;
    data.probes[0].transcript.stdout='syn 2.0.119\n';
    data.probes[0].transcript.stderr='';
    for(const step of data.checks)step.log.args=plan.command.args;
    expect(matchesPackage(plan,input,0,3,'rust')).toBe(true);
    expect(checkInspection(data)).toBe('verified');
    data.probes[0].transcript.stdout='other';
    expect(checkInspection(data)).toBe('incomplete');
    plan.command.args.push('build.rs');
    expect(matchesPackage(plan,input,0,3,'rust')).toBe(false);
  });
  it('keeps only the active inspection number on page navigation',()=>{
    rememberProject({key:170,task:1,epoch:2,root:0,focus:null,mode:'checks',example:null});
    recordProjectJob(170,27,1,3);
    expect(inspectionProfile(170,1)).toBe(3);
    expect(inspectionProfile(170,0)).toBeNull();
    expect(routeProjectJob(27,true)).toBe(true);
    recordProjectJob(170,28,1);
    expect(inspectionProfile(170,1)).toBeNull();
    forgetProject(170);
  });
});
