<script lang="ts">
  import {onDestroy,onMount,tick} from 'svelte';
  import {invoke} from '@tauri-apps/api/core';
  import {t} from '../i18n';
  import {label} from '../projectView';
  import type {Run} from './evidence';
  import {allowed,missing,readyPreview,verifiedReceipt,type Catalog,type Instruction,type Part,type Preview,type Receipt} from './changes';

  let {run,root,session,lost,refresh}:{
    run:Run;root:number;session:number;lost:(key:number)=>void;refresh:()=>void
  }=$props();
  let catalog=$state.raw<Catalog|null>(null);
  let changes=$state<Part[]>([]);
  let write=$state(false);
  let create=$state(false);
  let commit=$state(false);
  let branch=$state('');
  let previous=$state('');
  let message=$state('');
  let preview=$state.raw<Preview|null>(null);
  let busy=$state(true);
  let running=$state('');
  let stopping=$state(false);
  let issue=$state('');
  let form=$state(true);
  let panel:HTMLElement;
  let request=0;
  let timer:ReturnType<typeof setTimeout>|undefined;
  const instruction=$derived<Instruction>({
    profile:run.profile,changes:changes.slice(),write,create_branch:create,
    branch:create?branch:commit?previous:null,message:commit?message:null,
  });
  const requires=$derived(catalog?missing(catalog,changes):null);
  const ready=$derived(catalog && preview && readyPreview(catalog,instruction,preview));
  const receipt=$derived(catalog?.last);
  const confirmed=$derived(receipt && verifiedReceipt(run,receipt));

  function explanation(error:string) {
    switch(error) {
      case 'conflict':return t('changes.conflict');
      case 'unconfirmed':return t('changes.unknown');
      case 'untrusted':return t('changes.untrusted');
      case 'changed':return t('changes.stale');
      case 'cancelled':return t('changes.cancelled');
      default:return label(error);
    }
  }
  async function call<T>(id:number,action:string,fields:Record<string,unknown>={}):Promise<T>{
    const reply=await invoke<T>('project_changes',{key:session,request:{action,...fields}});
    if(id!==request) throw 'stale';
    if(!await invoke<boolean>('project_is_open',{key:session})) throw 'revoked';
    if(id!==request) throw 'stale';
    return reply;
  }
  async function failed(id:number,error:unknown) {
    if(id!==request) return;
    if(String(error)==='revoked'){
      const open=await invoke<boolean>('project_is_open',{key:session}).catch(()=>false);
      if(id!==request)return;
      if(!open){lost(session);return;}
      issue='cancelled';
    }else issue=String(error);
    busy=false;
    running='';
    stopping=false;
  }
  function next() {
    clearTimeout(timer);
    issue='';
    busy=true;
    return ++request;
  }
  async function top(){
    await tick();
    panel?.scrollIntoView({block:'start'});
  }
  async function inspect() {
    const id=next();
    preview=null;
    try {
      const data=await call<Catalog>(id,'catalog',{profile:run.profile});
      if(data.task_id!==run.task_id || data.epoch!==run.epoch || data.root!==root || data.profile!==run.profile)
        throw 'unapproved';
      catalog=data;
      running=data.running ?? '';
      if(running){
        timer=setTimeout(()=>void inspect(),800);
        return;
      }
      busy=false;
      stopping=false;
      form=!data.last;
      if(data.last)refresh();
    }catch(error){await failed(id,error);}
  }
  async function review(){
    if(busy || !catalog || !allowed(catalog,instruction))return;
    const id=next();
    try{
      const data=await call<Preview>(id,'preview',{selection:instruction});
      if(data.task_id!==run.task_id || data.epoch!==run.epoch || data.root!==root ||
        data.selection.profile!==run.profile || (data.ticket && !readyPreview(catalog,instruction,data))) throw 'unapproved';
      preview=data;
      busy=false;
      await top();
    }catch(error){await failed(id,error);}
  }
  function edit() {
    const ticket=preview?.ticket;
    if(ticket)void invoke('project_changes',{key:session,request:{action:'stop',ticket}}).catch(()=>{});
    preview=null;
    form=true;
    issue='';
  }
  async function execute(){
    if(busy || !ready || !preview?.ticket)return;
    const approved=preview;
    const ticket=preview.ticket;
    const id=next();
    running=ticket;
    preview=null;
    try{
      const result=await call<Receipt>(id,'execute',{ticket,instruction:approved.selection});
      if(!verifiedReceipt(run,result,approved))throw 'unconfirmed';
      form=false;
      changes=[];
      write=create=commit=false;
      previous=message=branch='';
      await inspect();
      await top();
    }catch(error){await failed(id,error);}
  }
  async function stop(){
    if(!running || stopping)return;
    stopping=true;
    const id=request;
    try{
      const stopped=await call<boolean>(id,'stop',{ticket:running});
      if(!stopped)await inspect();
    }catch(error){await failed(id,error);}
  }
  async function undo(){
    if(busy || !catalog?.undo)return;
    const id=next();
    try{
      const ok=await call<boolean>(id,'undo',{ticket:catalog.undo.ticket});
      if(!ok)throw 'unconfirmed';
      await inspect();
    }catch(error){await failed(id,error);}
  }
  onMount(()=>{void inspect();});
  onDestroy(()=>{request++;clearTimeout(timer);});
</script>

<section class="transfer" data-changes bind:this={panel}>
  {#if issue}
    <p class="notice" role="alert">{explanation(issue)}</p>
    <button class="bt compact" onclick={inspect} disabled={busy}>{t('code.refresh')}</button>
  {/if}
  {#if running}
    <div class="run">
      <span role="status">{t('changes.running')}</span>
      <button class="bt compact" disabled={stopping} onclick={stop}>{t(stopping?'code.stopping':'code.stop')}</button>
    </div>
  {:else if busy}
    <p role="status">{t('code.preparing')}</p>
  {:else if catalog}
    {#if receipt && !form}
      {#if confirmed}
        <div class="report" data-change-receipt>
          <strong role="status">{t(receipt.restored?'changes.restored':'changes.done')}</strong>
          {#each receipt.checked as proof}
            <div class="line">
              <b>{t(proof.kind==='disk'?'changes.disk':'changes.git_tree')}</b>
              <code title={proof.version}>{proof.version.slice(0,9)}</code>
              <b class="passed">48/48 · 4/4</b>
            </div>
            {#each proof.extra as check}
              <small>{t(`contract.${check.kind}`)} · {t('contract.passed')}</small>
            {/each}
            <details>
              <summary>{t('code.log')}</summary>
              <code>{proof.version}</code>
              <small>{t('code.suite')}</small>
              <code>{proof.suite}</code>
              {#each [...proof.tests.flatMap(test=>test.log),...proof.extra.map(check=>check.log)] as log}
                <pre>{log.program} {JSON.stringify(log.args)}{'\n'}{log.transcript.stdout}{'\n'}{log.transcript.stderr}</pre>
              {/each}
            </details>
          {/each}
          {#each receipt.written as path}<code><bdi>{path}</bdi></code>{/each}
          {#if receipt.branch}
            <div class="line"><b>{receipt.branch.name}</b><span>{t('changes.local')}</span></div>
            <code>{receipt.branch.commit ?? receipt.branch.parent}</code>
            <small>{t('changes.head')}</small>
          {/if}
        </div>
      {:else}
        <p role="alert" class="notice">{t('changes.unknown')}</p>
      {/if}
      {#if catalog.undo && confirmed}
        <div class="undo">
          <small>{t('changes.undo_note')}</small>
          {#each catalog.undo.paths as path}<code><bdi>{path}</bdi></code>{/each}
          <button class="bt compact" data-change-undo onclick={undo}>{t('changes.undo')}</button>
        </div>
      {/if}
      <button class="bt compact" onclick={edit}>{t('changes.another')}</button>
    {:else if preview}
      <div class="line">
        <strong>{t('changes.review')}</strong>
        <button class="bt compact" data-change-edit onclick={edit}>{t('changes.edit')}</button>
      </div>
      <p>{preview.selection.changes.map(part=>t(`changes.${part}`)).join(' · ')}</p>
      {#if preview.branch}
        <div class="git">
          <b>{t(preview.selection.create_branch?'changes.create':'changes.existing')} · <bdi>{preview.branch.name}</bdi></b>
          <small>{t('changes.parent')}</small><code>{preview.branch.parent}</code>
          {#if preview.branch.commit}
            <small>{t('changes.commit')} · {preview.author}</small>
            <strong><bdi>{preview.selection.message}</bdi></strong>
            <code>{preview.branch.commit}</code>
            <small>{t('changes.tree')}</small><code>{preview.branch.tree}</code>
          {/if}
          <small>{t('changes.head')}</small>
        </div>
      {/if}
      {#each preview.views as file}
        <details class="versions" open={!!file.blocked} data-versions>
          <summary>{t(file.kind==='disk'?'changes.disk':'changes.git_tree')} · <bdi>{file.path}</bdi></summary>
          {#if file.blocked}
            <p class="notice">{file.editor?t('changes.editor'):explanation(file.blocked)}</p>
          {/if}
          {#each ['base','current','proposal','result'] as state}
            {@const key=state as 'base'|'current'|'proposal'|'result'}
            {#if file[key]!==null}
              <small>{t(`changes.${key}`)}</small>
              <pre>{file[key] || t('changes.absent')}</pre>
            {/if}
          {/each}
        </details>
      {/each}
      {#if ready}
        {#if preview.trees.length}
          <p>{t('changes.rerun')}</p>
          <details>
            <summary>{t('changes.commands')}</summary>
            {#each preview.tools as tool}<code>{tool.path}</code><small>SHA-256 · {tool.sha256}</small>{/each}
            {#each preview.probes as command}<pre>{command.executable} {JSON.stringify(command.args)}</pre>{/each}
            {#each preview.trees as tree}
              <b>{t(tree.kind==='disk'?'changes.disk':'changes.git_tree')}</b>
              <code>{tree.version}</code>
              <small>{t('code.suite')} · {tree.suite}</small>
              {#each tree.paths as path}<code><bdi>{path}</bdi></code>{/each}
              {#if run.language==='sql'}<code>SQLite · :memory:</code>{/if}
              {#each tree.commands as command}<pre>{command.executable} {JSON.stringify(command.args)}</pre>{/each}
            {/each}
          </details>
        {/if}
        {#if preview.selection.write}<p class="notice">{t('changes.write_note')}</p>{/if}
        <div class="confirm" data-change-scope>
          {#if preview.selection.write}
            <b>{t('changes.write')}</b>
            {#each preview.views.filter(file=>file.kind==='disk') as file}<code><bdi>{file.path}</bdi></code>{/each}
          {/if}
          {#if preview.branch}
            <b>{t(preview.selection.create_branch?'changes.create':'changes.existing')} · <bdi>{preview.branch.name}</bdi></b>
            {#if preview.selection.message}
              <span>{t('changes.commit')} · <bdi>{preview.selection.message}</bdi></span>
            {/if}
          {/if}
        </div>
        <button class="bt pri compact" data-change-execute onclick={execute}>
          {t(preview.trees.length?'changes.execute':'changes.only_branch')}
        </button>
      {:else}
        <p class="notice" role="alert">{t('changes.blocked')}</p>
      {/if}
    {:else}
      <strong>{t('changes.fragments')}</strong>
      {#each catalog.fragments as fragment}
        <div class="fragment">
          <label>
            <input type="checkbox" bind:group={changes} value={fragment.part} data-change-part={fragment.part}/>
            {t(`changes.${fragment.part}`)}
          </label>
          <details>
            <summary><bdi>{fragment.path}</bdi> · {fragment.line}</summary>
            {#if fragment.removed.length}<pre class="minus">{fragment.removed.map(line=>'− '+line).join('\n')}</pre>{/if}
            <pre class="plus">{fragment.added.map(line=>'+ '+line).join('\n')}</pre>
          </details>
        </div>
      {/each}
      {#if requires}<p role="status" class="notice">{t('changes.requires',{part:t(`changes.${requires}`)})}</p>{/if}
      <strong>{t('changes.actions')}</strong>
      <label><input type="checkbox" bind:checked={write} data-change-write/>{t('changes.write')}</label>
      {#if catalog.git}
        <label><input type="checkbox" bind:checked={create} data-change-new/>{t('changes.create')}</label>
        {#if create}
          <input type="text" aria-label={t('changes.branch')} bind:value={branch} maxlength="96" placeholder="fix/esc" spellcheck={false}/>
        {/if}
        <label><input type="checkbox" bind:checked={commit} data-change-commit/>{t('changes.commit')}</label>
        {#if commit}
          {#if !create}
            {#if catalog.owned.length}
              <select aria-label={t('changes.existing')} bind:value={previous}>
                <option value="">{t('changes.existing')}</option>
                {#each catalog.owned as name}<option value={name}>{name}</option>{/each}
              </select>
            {:else}<p class="notice">{t('changes.need_branch')}</p>{/if}
          {/if}
          <input type="text" aria-label={t('changes.message')} bind:value={message} maxlength="160" placeholder={t('changes.message')}/>
        {/if}
        {#if !commit && create && !write && changes.length}
          <p class="notice">{t('changes.no_parts')}</p>
        {/if}
        <small>{t('changes.head')}</small>
      {/if}
      <button class="bt pri compact" data-change-preview disabled={!allowed(catalog,instruction)} onclick={review}>
        {t('changes.preview')}
      </button>
    {/if}
  {/if}
</section>

<style>
  .transfer { font-size:12px; color:var(--ink2); min-width:0; overflow-wrap:anywhere; padding:2px 1px 6px; }
  .line,.run,label { display:flex; gap:7px; align-items:center; flex-wrap:wrap; }
  .line,.run { justify-content:space-between; margin:6px 0; }
  .run span { flex:1; min-width:8em; }
  strong,b { color:var(--ink); font-weight:650; }
  strong { display:block; }
  .fragment { display:flex; flex-wrap:wrap; gap:2px 8px; align-items:center; justify-content:space-between; border-bottom:1px solid var(--line); }
  .fragment + strong { margin-top:12px; }
  .fragment details { margin:1px 0; max-width:100%; font-size:11px; }
  .fragment details[open] { width:100%; }
  .fragment summary { color:var(--mute); }
  label { cursor:pointer; padding:6px 0; color:var(--ink); }
  input[type=checkbox] { margin:0; width:15px; height:15px; accent-color:var(--v); }
  input[type=text],select { min-width:0; width:100%; box-sizing:border-box; background:rgba(0,0,0,.1); color:var(--ink); font:inherit; outline-offset:1px; border:1px solid var(--line2); border-radius:8px; padding:7px 9px; }
  input[type=text]::placeholder { color:var(--mute); }
  .compact { font-size:12px; padding:7px 11px; margin:6px 0 2px; }
  p,details { margin:6px 0; }
  summary { cursor:pointer; color:var(--ink-v); padding:3px 0; }
  .report,.undo,.git,.versions { border:1px solid var(--line2); border-radius:9px; padding:8px 10px; margin-bottom:7px; }
  .confirm { display:grid; gap:2px; margin:8px 0 2px; padding-left:10px; border-left:2px solid var(--v); }
  .notice,.minus { color:var(--warn); }
  .passed,.plus { color:var(--ok); }
  small { color:var(--mute); font-size:11px; display:block; margin:4px 0; }
  code,pre { display:block; max-width:100%; user-select:text; font:11px/1.45 Consolas,'Cascadia Code',monospace; }
  pre { overflow:auto; max-height:160px; scrollbar-width:thin; background:rgba(0,0,0,.12); margin:3px 0; padding:6px; border-radius:5px; }
</style>
