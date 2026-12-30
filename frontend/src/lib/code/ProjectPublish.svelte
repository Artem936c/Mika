<script lang="ts">
  import {onDestroy,onMount,untrack} from 'svelte';
  import {invoke} from '@tauri-apps/api/core';
  import {t} from '../i18n';
  import {label} from '../projectView';
  import type {Run} from './evidence';
  import {buildMatches,matchesEdition,type BuildPlan,type PublishStatus,type ReleaseEvidence} from './publish';
  import DeliveryLab from './DeliveryLab.svelte';

  let {run,root,session,lost}:{
    run:Run;root:number;session:number;lost:(key:number)=>void
  }=$props();
  let status=$state.raw<PublishStatus|null>(null);
  let plan=$state.raw<BuildPlan|null>(null);
  let lab=$state(untrack(()=>run.language!=='rust'));
  let busy=$state(false);
  let running=$state('');
  let issue=$state('');
  let saved=$state('');
  let stopping=$state(false);
  let serial=0;
  let timer:ReturnType<typeof setTimeout>|undefined;
  let left=false;
  const edition=$derived(status?.current);
  const result=$derived(status?.release);
  const current=$derived(result && edition && matchesEdition(edition,result.edition));

  function explain(error:string){
    switch(error){
      case 'conflict':return t('publish.conflict');
      case 'unapproved':return t('publish.unapproved');
      case 'unconfirmed':return t('publish.unconfirmed');
      case 'cancelled':return t('publish.cancelled');
      case 'changed':return t('changes.stale');
      default:return label(error);
    }
  }
  async function command<T>(action:string,fields:Record<string,unknown>={}):Promise<T>{
    const id=serial;
    const data=await invoke<T>('project_publish',{key:session,request:{action,...fields}});
    if(left || id!==serial)throw 'stale';
    const ok=await invoke<boolean>('project_is_open',{key:session});
    if(left || id!==serial)throw 'stale';
    if(!ok)throw 'revoked';
    return data;
  }
  async function failed(error:unknown){
    if(left || error==='stale')return;
    if(error==='revoked'){
      const open=await invoke<boolean>('project_is_open',{key:session}).catch(()=>false);
      if(left)return;
      if(!open){lost(session);return;}
      issue='cancelled';
    }else issue=String(error);
    busy=false;
    stopping=false;
    running='';
  }
  function start(){
    clearTimeout(timer);
    serial++;
    busy=true;
    issue='';
  }
  async function inspect(){
    start();
    plan=null;
    try{
      const data=await command<PublishStatus>('status',{profile:run.profile});
      if(data.task_id!==run.task_id || data.epoch!==run.epoch || data.profile!==run.profile ||
        (data.current && (data.current.root!==root || data.current.language!==run.language ||
          data.current.task_id!==data.task_id || data.current.epoch!==data.epoch || data.current.profile!==data.profile))) throw 'changed';
      status=data;
      running=data.running??'';
      if(running){
        timer=setTimeout(()=>void inspect(),800);
        return;
      }
      if(data.last?.state==='unknown')lab=true;
      busy=false;
      stopping=false;
    }catch(error){await failed(error);}
  }
  async function prepare(){
    if(busy || !edition)return;
    start();
    try{
      const reply=await command<BuildPlan>('plan',{profile:run.profile});
      if(!matchesEdition(edition,reply.edition) || !reply.ticket || reply.commands.length!==3 ||
         !reply.driver.includes(edition.version) || !reply.instructions.includes(reply.expected))throw 'unapproved';
      plan=reply;
      busy=false;
    }catch(error){await failed(error);}
  }
  async function stop(){
    const ticket=running || plan?.ticket;
    if(!ticket || stopping)return;
    stopping=true;
    try{
      const ok=await command<boolean>('stop',{ticket});
      if(!ok || !running)await inspect();
    }catch(error){await failed(error);}
  }
  async function build(){
    const shown=plan;
    if(!shown || busy || !edition || !matchesEdition(edition,shown.edition))return;
    start();
    running=shown.ticket;
    plan=null;
    saved='';
    try{
      const reply=await command<ReleaseEvidence>('build',{approved:true,ticket:shown.ticket});
      if(!buildMatches(shown.edition,reply,shown))throw 'unconfirmed';
      await inspect();
    }catch(error){await failed(error);}
  }
  async function save(){
    if(!result || busy || !buildMatches(result.edition,result))return;
    const archive=result.archive.sha256;
    start();
    saved='';
    try{
      if(await command<boolean>('save',{archive}))saved=archive;
      busy=false;
    }catch(error){await failed(error);}
  }
  onMount(()=>{void inspect();});
  onDestroy(()=>{left=true;serial++;clearTimeout(timer);});
</script>

<section data-publish>
  {#if !plan && !running}
    <div class="modes">
      <button aria-pressed={!lab} disabled={busy} onclick={()=>{lab=false;issue='';}}>{t('publish.build')}</button>
      <button aria-pressed={lab} disabled={busy} onclick={()=>{lab=true;issue='';}}>{t('publish.lab')}</button>
    </div>
  {/if}
  {#if issue || status?.issue}
    <p role="alert" class="warn">{explain(issue || status?.issue || '')}</p>
    <button class="bt compact" disabled={busy} onclick={inspect}>{t('code.refresh')}</button>
  {/if}
  {#if running}
    <div class="row">
      <span role="status">{t('publish.running')}</span>
      <button class="bt compact" disabled={stopping} onclick={stop}>{t(stopping?'code.stopping':'code.stop')}</button>
    </div>
  {:else if busy && !status}
    <p role="status">{t('code.preparing')}</p>
  {:else if lab && status}
    <DeliveryLab {status} invoke={command} refresh={inspect} {failed}/>
  {:else}
    {#if edition}
      <details class="files">
        <summary>{t(`publish.${edition.origin}`)} · {edition.version.slice(0,12)}</summary>
        <code>{edition.version}</code>
        {#if edition.source}
          <b>{edition.source.name}</b>
          {#each edition.source.change.commits as id}<code>{id}</code>{/each}
        {/if}
        {#each edition.files as file}
          <div class="row">
            <bdi>{file.name}</bdi><code title={file.sha256}>{file.sha256.slice(0,12)}</code>
          </div>
        {/each}
      </details>
      {#if edition.language!=='rust'}
        <p>{t('publish.unsupported')}</p>
      {:else if plan}
        <article data-build-plan>
          <p>{t('publish.steps')}</p>
          <details>
            <summary>{t('publish.driver')}</summary>
            <pre>{plan.driver}</pre>
          </details>
          <details>
            <summary>{t('publish.commands')}</summary>
            {#each plan.tools as tool}<code>{tool.path}</code><small>SHA-256 · {tool.sha256}</small>{/each}
            {#each [...plan.probes,...plan.commands] as cmd}<pre>{cmd.executable} {JSON.stringify(cmd.args)}</pre>{/each}
          </details>
          <p>{t('publish.private')}</p>
          <div class="row">
            <button class="bt compact" disabled={busy || stopping} onclick={stop}>{t('publish.close')}</button>
            <button class="bt pri compact" data-build-start disabled={busy || stopping} onclick={build}>{t('publish.start')}</button>
          </div>
        </article>
      {:else if !current}
        <p>{t('publish.private')}</p>
        <button class="bt compact" data-build-preview disabled={busy} onclick={prepare}>{t('publish.plan')}</button>
      {/if}
    {/if}
    {#if result && !plan}
      {#if buildMatches(result.edition,result)}
        <article data-build-receipt>
          {#if !current}<p class="warn">{t('publish.previous')}</p>{/if}
          <strong role="status">{t('publish.verified')}</strong>
          <p>{t(result.runs[0].sha256===result.runs[1].sha256?'publish.same':'publish.different')}</p>
          <code>{result.expected}</code>
          <div class="row"><b>{result.archive.name}</b><code>{(result.archive.bytes/1048576).toFixed(2)} MiB</code></div>
          <small>SHA-256 · {result.archive.sha256}</small>
          <details>
            <summary>{t('publish.instructions')}</summary>
            <pre>{result.instructions}</pre>
          </details>
          <details>
            <summary>{t('code.log')}</summary>
            <code>{result.product.name}</code>
            <small>SHA-256 · {result.product.sha256}</small>
            {#each result.runs as attempt,i}
              <b>{t('publish.attempt',{n:i+1})}</b>
              <small>SHA-256 · {attempt.sha256}</small>
              {#each [attempt.library,attempt.build,attempt.smoke] as log}
                <pre>{log.folder}{'\n'}{log.program} {JSON.stringify(log.args)}{'\n'}{log.transcript.stdout}{log.transcript.stderr}</pre>
              {/each}
            {/each}
          </details>
          <small>{t('publish.save_note')}</small>
          <div class="row">
            <button class="bt pri compact" data-build-save disabled={busy} onclick={save}>{t('publish.save')}</button>
            {#if current}
              <button class="bt compact" disabled={busy} onclick={prepare}>{t('publish.plan')}</button>
            {/if}
          </div>
          {#if saved===result.archive.sha256}<p role="status">{t('publish.saved')}</p>{/if}
        </article>
      {:else}
        <p role="alert" class="warn">{t('publish.unconfirmed')}</p>
      {/if}
    {/if}
  {/if}
</section>

<style>
  section { min-width:0; color:var(--ink2); font-size:12px; overflow-wrap:anywhere; padding:1px; }
  article,.files { padding:8px 10px; border:1px solid var(--line2); border-radius:10px; margin:6px 0; }
  .modes,.row { display:flex; align-items:center; gap:6px; flex-wrap:wrap; }
  .row { justify-content:space-between; margin:5px 0; }
  .modes button { cursor:pointer; border:0; padding:6px 9px; border-radius:8px; color:var(--ink2); background:none; font:inherit; }
  .modes button[aria-pressed=true] { color:var(--ink-v); background:rgba(var(--v-rgb),.13); }
  .compact { font-size:12px; padding:7px 10px; }
  b,strong { color:var(--ink); font-weight:650; }
  small { color:var(--mute); font-size:11px; display:block; margin:4px 0; user-select:text; }
  p,details { margin:6px 0; }
  summary { cursor:pointer; color:var(--ink-v); padding:2px 0; }
  code,pre { display:block; max-width:100%; user-select:text; font:11px/1.5 Consolas,'Cascadia Code',monospace; }
  pre { overflow:auto; max-height:165px; scrollbar-width:thin; background:rgba(0,0,0,.13); border-radius:6px; padding:7px; margin:4px 0; white-space:pre-wrap; }
  .warn { color:var(--warn); }
</style>
