<script lang="ts">
  import { onDestroy, onMount, tick } from 'svelte';
  import { invoke } from '@tauri-apps/api/core';
  import { t } from '../i18n';
  import { label, type Report } from '../projectView';
  import Icon from '../Icon.svelte';

  type Assumption='demo_data'|'graphic'|'narrow'|'empty'|'approximate'|'layout'|'theme';
  type Draft = {
    task_id:number; epoch:number; root:number; version:string; original:string;
    srcdoc:string; files:Record<string,string>; changes:string[];
    spec:{ title:string; filter:boolean; layout:'rows'|'cards'; dark:boolean;
      assumptions:Assumption[]; dimensions:[number,number]|null };
  };
  let { session, root, report, lost }: {
    session:number; root:number; report:Report; lost:(key:number)=>void;
  } = $props();
  let view=$state.raw<Draft|null>(null);
  let reading=$state(false);
  let issue=$state('');
  let mode=$state<'live'|'files'|'notes'>('live');
  let name=$state('index.html');
  let narrow=$state(false);
  let frame=$state<HTMLIFrameElement>();
  let disposed=false;

  async function load(add=false) {
    if(reading || (add && (!view || view.spec.filter))) return;
    reading=true;
    issue='';
    const request=add && view ? { action:'filter',root,version:view.version,approved:true } : {action:'inspect',root};
    try {
      const next=await invoke<Draft>('project_preview',{key:session,request});
      if(disposed) return;
      if(next.task_id!==report.task_id || next.epoch!==report.epoch || next.root!==root ||
         !await invoke<boolean>('project_is_open',{key:session})) {
        if(!disposed) lost(session);
        return;
      }
      if(disposed) return;
      if(add && (next.original!==view?.version || !next.spec.filter || next.version===view.version)) {
        view=null;
        issue=t('project.changed');
        return;
      }
      view=next;
      if(add) {
        mode='live';
        await tick();
        if(!disposed) frame?.focus();
      }
    } catch(e) {
      if(disposed) return;
      if(String(e)==='revoked') lost(session);
      else issue=String(e)==='untrusted' ? t('draft.unknown') : label(String(e));
    } finally {
      if(!disposed) reading=false;
    }
  }
  onMount(()=>{void load();});
  onDestroy(()=>{disposed=true;});
</script>

<section class="draft" data-code-draft aria-busy={reading}>
  {#if issue}<p role="alert" class="error">{issue}</p>{/if}
  {#if view}
    <div class="controls">
      <div class="switch">
        {#each ['live','files','notes'] as option}
          <button aria-pressed={mode===option} onclick={()=>mode=option as typeof mode}>
            {t(option==='live'?'draft.preview':option==='files'?'draft.files':'draft.notes')}
          </button>
        {/each}
      </div>
      {#if !view.spec.filter}
        <button class="bt add" disabled={reading} onclick={()=>load(true)}><Icon name="plus" size={14}/>{t('draft.add')}</button>
      {/if}
    </div>
    {#if mode==='live'}
      <div class="line">
        <span>{t('draft.only_copy')} · {view.version.slice(0,9)}</span>
        <label><input type="checkbox" bind:checked={narrow}/>{t('draft.phone')}</label>
      </div>
      <div class="viewport">
        <iframe bind:this={frame} class:narrow sandbox="allow-scripts" referrerpolicy="no-referrer"
          srcdoc={view.srcdoc} title={t('draft.frame',{title:view.spec.title})}></iframe>
      </div>
      {#if view.changes.length}
        <small role="status">{t('draft.updated',{count:view.changes.length})} · {view.changes.join(', ')}</small>
      {/if}
    {:else if mode==='files'}
      <div class="line">
        <select aria-label={t('draft.files')} bind:value={name}>
          {#each Object.keys(view.files) as path}
            <option value={path}>{view.changes.includes(path)?'● ':''}{path}</option>
          {/each}
        </select>
        <span>{view.changes.includes(name)?t('draft.edited'):t('draft.same')}</span>
      </div>
      <pre>{view.files[name]}</pre>
    {:else}
      <div class="notes">
        <h4>{view.spec.title}</h4>
        <p>{t(view.spec.layout==='rows'?'draft.rows':'draft.cards')} · {t(view.spec.dark?'draft.dark':'draft.light')} · {t(view.spec.filter?'draft.included':'draft.omitted')}</p>
        {#if view.spec.dimensions}<p>{t('draft.original')} · {view.spec.dimensions.join(' × ')}</p>{/if}
        <h4>{t('draft.assumptions')}</h4>
        <ul>{#each view.spec.assumptions as assumption}<li>{t(`draft.assume_${assumption}`)}</li>{/each}</ul>
        <h4>{t('draft.try')}</h4>
        <p>{t(view.spec.filter?'draft.try_filter':'draft.try_run')}</p>
        <p>{t('draft.instructions')}</p>
      </div>
    {/if}
  {:else if reading}
    <p role="status">{t('draft.loading')}</p>
  {/if}
</section>

<style>
  .draft { display:flex; flex-direction:column; min-width:0; gap:8px; height:clamp(245px,calc(100cqh - 198px),650px); max-width:100%; overflow:auto; scrollbar-width:thin }
  .controls,.switch,.line,.line label { display:flex; align-items:center; gap:6px }
  .controls,.line { justify-content:space-between; flex-wrap:wrap }
  .switch { border:1px solid var(--line2); border-radius:10px; padding:3px; gap:2px }
  .switch button { background:none; border:none; border-radius:7px; color:var(--ink2); font:inherit; font-size:12px; cursor:pointer; padding:6px 10px }
  .switch button[aria-pressed=true] {color:var(--ink-v); background:rgba(var(--v-rgb),.16)}
  .add { font-size:12px; padding:7px 10px }
  .line,small { font-size:12px; color:var(--ink2); overflow-wrap:anywhere }
  .line label { cursor:pointer }
  .line input { accent-color:var(--v); margin:0 }
  .line select { color:var(--ink); border-radius:7px; border:1px solid var(--line2); background:var(--island); font:inherit; padding:5px }
  .viewport,pre,.notes { display:block; min-height:180px; flex:1; overflow:auto; border-radius:13px; background:rgba(0,0,0,.11); border:1px solid var(--line2); margin:0; scrollbar-width:thin }
  iframe { display:block; width:100%; height:100%; border:0; margin:0 auto }
  iframe.narrow { max-width:360px }
  iframe:focus-visible {outline:2px solid var(--v);outline-offset:-2px}
  .notes,pre { padding:14px; font-size:12px; line-height:1.6; color:var(--ink2); overflow-wrap:anywhere }
  pre { font-family:ui-monospace,Consolas,monospace; white-space:pre-wrap; user-select:text }
  h4 { margin:12px 0 4px; font-size:13px; color:var(--ink) }
  h4:first-child,p,ul {margin:0}
  ul {padding-left:19px}
  .error { color:var(--bad) }
</style>
