<script lang="ts">
  import {onDestroy,onMount,tick} from 'svelte';
  import {invoke} from '@tauri-apps/api/core';
  import {t} from '../i18n';
  import {label,type Report} from '../projectView';
  import type {Phase,Profile} from './evidence';
  import {recordProjectJob} from './session';
  import {matchesPackage,matchesRepair,parserHelp,type Inspection,type InspectionPlan,type SourceView} from './inspection';
  import InspectionApproval from './InspectionPlan.svelte';
  import InspectionReport from './InspectionReport.svelte';
  import InspectionSource from './InspectionSource.svelte';

  let {session,root,report,index,profile,lost,activity}:{
    session:number;root:number;report:Report;index:number;profile:Profile;
    lost:(session:number)=>void;activity:(running:boolean)=>void
  }=$props();
  let receipt=$state.raw<InspectionPlan|null>(null);
  let plan=$state.raw<InspectionPlan|null>(null);
  let run=$state.raw<Inspection|null>(null);
  let source=$state.raw<{file:SourceView;phase:Phase;line:number|null}|null>(null);
  let running=$state.raw<{job:number;ticket:string}|null>(null);
  let typed=$state(false);
  let busy=$state(true);
  let stopped=$state(false);
  let stopping=$state(false);
  let problem=$state('');
  let timer:ReturnType<typeof setTimeout>|undefined;
  let serial=0;
  let left=false;
  let panel:HTMLElement;

  function explain(name:string){
    switch(name){
      case 'conflict':return t('parser.conflict');
      case 'changed':return t('parser.changed');
      case 'unapproved':return t('parser.unapproved');
      case 'unconfirmed':return t('parser.unknown');
      case 'unsupported':return t('parser.unavailable');
      default:return label(name);
    }
  }
  function loading(value:boolean){
    busy=value;
    activity(value || !!running);
  }
  async function top(){
    await tick();
    if(!left)panel?.closest('[data-code-checks]')?.scrollTo(0,0);
  }
  function start(){
    clearTimeout(timer);
    problem='';
    stopped=false;
    loading(true);
    return ++serial;
  }
  function valid(value:InspectionPlan){
    return matchesPackage(value,report,root,index,profile.language);
  }
  async function request<T>(id:number,action:string,fields:Record<string,unknown>={}):Promise<T>{
    const reply=await invoke<T>('project_inspection',{key:session,request:{action,...fields}});
    if(action==='begin' && typeof reply==='number')recordProjectJob(session,reply,root,index);
    if(left || id!==serial)throw 'stale';
    const open=await invoke<boolean>('project_is_open',{key:session});
    if(left || id!==serial)throw 'stale';
    if(!open)throw 'revoked';
    return reply;
  }
  function failed(error:unknown,id:number){
    if(left || id!==serial || error==='stale')return;
    if(error==='revoked'){lost(session);return;}
    problem=String(error);
    loading(false);
    stopping=false;
  }
  async function prepare(action:'plan'|'repair'|'transfer'='plan',files:number[]=[],checkTypes=typed){
    if(running)return;
    const id=start();
    const prior=run;
    checkTypes=action==='plan'?checkTypes:!!prior?.plan.types;
    typed=checkTypes;
    const details=action==='plan'?{profile:index}:action==='repair'?{run:prior?.plan.ticket,files}:{run:prior?.plan.ticket};
    plan=null;
    source=null;
    try{
      const result=await request<InspectionPlan>(id,action==='plan' && checkTypes?'typecheck':action,details);
      if(!valid(result) || !!result.types!==checkTypes || result.action!==(action==='plan'?'scan':action) ||
        (action!=='plan' && (!prior || !matchesRepair(prior,result,files))))throw 'unapproved';
      plan=result;
      loading(false);
      await top();
    }catch(error){failed(error,id);}
  }
  function schedule(id:number){
    if(!left && id===serial) timer=setTimeout(()=>void poll(id),600);
  }
  async function poll(id:number){
    try{
      const reply=await request<Inspection|null>(id,'status');
      if(!reply || reply.plan.profile!==index || reply.plan.root!==root){
        if(running)throw 'unconfirmed';
        run=null;
        const prior=await request<InspectionPlan|null>(id,'receipt',{profile:index});
        if(prior){
          if(prior.action!=='transfer' || !valid(prior))throw 'unconfirmed';
          receipt=prior;
          loading(false);
          return;
        }
        receipt=null;
        await prepare();
        return;
      }
      if(!valid(reply.plan) || (running && (reply.job!==running.job || reply.plan.ticket!==running.ticket)))throw 'unconfirmed';
      recordProjectJob(session,reply.job,root,index);
      run=reply;
      typed=!!reply.plan.types;
      receipt=null;
      problem='';
      if(reply.verdict===null){
        running={job:reply.job,ticket:reply.plan.ticket};
        schedule(id);
      }else{
        running=null;
        stopping=false;
      }
      loading(false);
    }catch(error){
      failed(error,id);
      if(running && error!=='revoked')schedule(id);
    }
  }
  async function begin(){
    const visible=plan;
    if(!visible || busy || running || !valid(visible))return;
    const id=start();
    plan=null;
    run=null;
    try{
      const job=await request<number>(id,'begin',{ticket:visible.ticket,approved:true});
      if(!Number.isSafeInteger(job)||job<=0)throw 'unconfirmed';
      running={job,ticket:visible.ticket};
      await top();
      await poll(id);
    }catch(error){failed(error,id);}
  }
  async function stop(){
    const ticket=running?.ticket || plan?.ticket;
    if(!ticket || stopping)return;
    const id=serial;
    stopping=true;
    try{
      const ok=await request<boolean>(id,'stop',{ticket});
      if(!running){
        if(!ok)throw 'unapproved';
        stopped=true;
        if(run)typed=!!run.plan.types;
        plan=null;
        stopping=false;
        await top();
      }else if(!ok){
        stopping=false;
        await poll(start());
      }
    }catch(error){failed(error,id);}
  }
  async function read(phase:Phase,file:number,line:number|null){
    const current=run;
    if(!current || busy || running)return;
    const id=start();
    try{
      const result=await request<SourceView>(id,'source',{run:current.plan.ticket,phase,file});
      const shown=current.plan.files.find(item=>item.id===file);
      const change=phase!=='before' && current.plan.changes.find(item=>item.id===file);
      if(!shown || result.id!==file || result.path!==shown.path ||
        result.sha256!==(change ? change.next : shown.sha256))throw 'changed';
      source={file:result,phase,line};
      loading(false);
      await top();
    }catch(error){failed(error,id);}
  }
  async function undo(){
    const ticket=receipt?.ticket || (run?.written && !run.restored ? run.plan.ticket : null);
    if(!ticket || busy || running)return;
    const id=start();
    try{
      const ok=await request<boolean>(id,'undo',{ticket,approved:true});
      if(!ok)throw 'unconfirmed';
      await poll(id);
      await top();
    }catch(error){failed(error,id);}
  }
  function refresh(){
    if(!busy && !running && !plan && !source)void poll(start());
  }
  onMount(()=>{void poll(start());});
  onDestroy(()=>{
    left=true;
    serial++;
    clearTimeout(timer);
    activity(false);
  });
</script>

<svelte:window onfocus={refresh}/>

<section bind:this={panel} data-inspection>
  {#if profile.language==='typescript' && !source && !running && !receipt && (!plan || plan.action==='scan') &&
    (!run || !run.written || run.restored)}
    <div class="choices">
      <button data-inspect-syntax class="bt" aria-pressed={!typed} disabled={busy || !typed}
        onclick={()=>void prepare('plan',[],false)}>{t('parser.syntax')}</button>
      <button data-inspect-types class="bt" aria-pressed={typed} disabled={busy || typed}
        onclick={()=>void prepare('plan',[],true)}>{t('parser.types')}</button>
    </div>
  {/if}
  {#if problem || run?.issue && !plan}
    <div class="issue" role="alert">
      {explain(problem || run?.issue || '')}
      {#if problem==='missing_runtime'}<p>{t(typed?'parser.type_help':parserHelp(profile.language))}</p>{/if}
      {#if !running && !busy}<button class="bt" onclick={()=>void poll(start())}>{t('code.refresh')}</button>{/if}
    </div>
  {/if}
  {#if running}
    <div class="active">
      <span role="status">{run?.phase ? t(`parser.${run.phase}`) : run?.plan.setup ? t('parser.building') : t('code.queued')}</span>
      <button data-inspect-stop class="bt" disabled={stopping} onclick={stop}>{t(stopping?'code.stopping':'code.stop')}</button>
    </div>
  {:else if receipt}
    <p>{t('parser.published')} · {receipt.after?.slice(0,12)}</p>
    {#each receipt.changes as item}
      <code>{receipt.files.find(f=>f.id===item.id)?.path}</code>
    {/each}
    <button class="bt" disabled={busy} onclick={undo}>{t('parser.undo')}</button>
  {:else if plan}
    {#key plan.ticket}
      <InspectionApproval {plan} {profile} {busy} {begin} cancel={stop} limited={!report.complete}/>
    {/key}
  {:else if run}
    {#if source}
      <InspectionSource {...source} back={()=>{source=null;void top();}}/>
    {/if}
    <div hidden={!!source}>
      {#key run.job}
        <InspectionReport {run} {busy} {read} repair={(files)=>prepare('repair',files)}
          transfer={()=>prepare('transfer')} {undo} restart={()=>prepare()}/>
      {/key}
    </div>
  {:else if busy}
    <p role="status">{t('code.preparing')}</p>
  {:else}
    {#if stopped}<p>{t('parser.stopped')}</p>{/if}
    <button class="bt" onclick={()=>void prepare()}>{t('parser.fresh')}</button>
    {#if profile.hints.length}
      <p>{t('code.hints')}</p>
      {#each profile.hints as hint}<code>{hint.command}</code>{/each}
    {/if}
  {/if}
</section>
<style>
  section { margin-top:6px; }
  .choices { display:flex; flex-wrap:wrap; gap:6px; margin:6px 0 10px; }
  .choices button[aria-pressed=true] { opacity:1; background:rgba(var(--v-rgb),.16); color:var(--ink-v); }
  .issue { color:var(--warn); margin:8px 0; }
  .active { display:flex; flex-wrap:wrap; justify-content:space-between; align-items:center; gap:10px; }
  button { padding:6px 9px; font-size:12px; }
  code { display:block; color:var(--ink2); margin:4px 0; }
</style>
