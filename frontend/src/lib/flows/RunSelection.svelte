<script lang="ts">
  import {onDestroy,onMount} from 'svelte';
  import {invoke} from '@tauri-apps/api/core';
  import Icon from '../Icon.svelte';
  import {t} from '../i18n';
  import type {HotkeysView} from '../hotkeys';
  import {difference,type Selection,type Rewrite,type SelectionPath} from '../selection';
  import type {Version} from './model';

  // The parent keys this component by native range id. A second shortcut
  // discards the previous diff, error state and one-shot button together.
  let {selection,path,version}:{selection:Selection|null;path:SelectionPath;version:Version}=$props();
  let shortcut=$state<string|null>(null);
  let preview=$state.raw<Rewrite|null>(null);
  let status=$state<'working'|'inserting'|'done'|null>(null);
  let error=$state('');
  let spent=$state(false);
  let alive=true;
  const diff=$derived(selection&&preview?difference(selection.text,preview.text):null);
  const active=$derived(status==='working'||status==='inserting');
  onMount(()=>{
    if(!selection)void invoke<HotkeysView>('hotkeys_get').then(view=>{
      if(alive)shortcut=view.hotkeys.find(row=>row.id==='selection'&&row.status==='on')?.combo??'';
    }).catch(()=>{if(alive)shortcut=''});
  });
  onDestroy(()=>{alive=false});

  async function prepare(action:'compact_local'|'shorter'){
    if(!selection||status||spent)return;
    const id=selection.id;
    status='working';error='';preview=null;
    try{
      const next=await invoke<Rewrite|null>('selection_action',{id,action,version});
      if(alive&&selection?.id===id){
        if(next)preview=next;
        else error=t('selection.no_answer');
      }
    }catch(e){if(alive)error=e instanceof Error?e.message:String(e)}
    finally{if(alive)status=null}
  }

  async function applyOnce(){
    if(!selection||!path.apply||!preview?.preview_id||!preview.can_replace||spent||status)return;
    const id=selection.id;
    status='inserting';error='';spent=true;
    try{
      await invoke<void>('selection_paste',{id,preview:preview.preview_id});
      if(alive&&selection?.id===id)status='done';
    }catch(e){
      if(alive){error=e instanceof Error?e.message:String(e);status=null}
    }
  }
</script>

<div class="stack selection-flow" data-selection-command={path.input}>
  <div class="bar">
    <span class="tinyid">{path.shorten}</span>
    <h2 class="flex1">{t('selectionFlow.title')}</h2>
    {#if selection}<span class="tag"><bdi>{selection.app}</bdi></span>{/if}
  </div>
  {#if !selection}
    <div class="entry stack" data-selection-wait>
      {#if shortcut}
        <div class="bar"><span>{t('selectionFlow.waiting')}</span><kbd>{shortcut}</kbd></div>
      {:else if shortcut!==null}
        <strong>{t('selectionFlow.keys')}</strong>
      {/if}
      <span class="hint">{t('selectionFlow.privacy')}</span>
    </div>
  {:else if status==='done'}
    <div class="bar good" role="status" data-selection-verified>
      <Icon name="circle-check"/>{t('selectionFlow.inserted')}
    </div>
  {:else}
    {#if !spent}
      <div class="bar">
        <button class="primary" disabled={active} data-selection-local onclick={()=>prepare('compact_local')}>
          <Icon name="wand-sparkles"/>{t('selectionFlow.local')}
        </button>
        <button disabled={active} data-selection-model onclick={()=>prepare('shorter')}>{t('selectionFlow.model')}</button>
      </div>
      {#if !preview}<span class="hint">{t('selectionFlow.choose')}</span>{/if}
    {/if}
    <div class="compare">
      <div class="entry stack">
        <small>{t('selectionFlow.original')}</small>
        <div class="passage" dir="auto" data-selection-original>{#if diff}{diff.begin}<del>{diff.before}</del>{diff.end}{:else}{selection.text}{/if}</div>
      </div>
      {#if preview&&diff}
        <div class="entry stack">
          <div class="bar"><small>{t('selectionFlow.revision')}</small><span class="flex1"></span>
            <small>{t('selection.count',{old:diff.from,now:diff.to})}</small></div>
          <div class="passage" dir="auto" data-selection-suggestion>{diff.begin}<ins>{diff.after}</ins>{diff.end}</div>
          {#if preview.local}<small class="good">{t('selection.private')}</small>{/if}
        </div>
      {/if}
    </div>
    {#if active}
      <div role="status" class="bar">{t(status==='inserting'?'selection.inserting':'selection.working')} · Esc × 2</div>
    {:else if error}
      <div class="bar warn" role="alert" data-selection-error><Icon name="alert"/><span>{error}</span></div>
    {:else if preview&&diff}
      {#if preview.facts_changed}
        <span class="warn" role="alert" data-selection-changed>{t('selectionFlow.terms')}</span>
      {:else if selection.text===preview.text}
        <span class="hint" data-selection-unchanged>{t('selectionFlow.noChange')}</span>
      {:else if diff.to>=diff.from}
        <span class="hint">{t('selectionFlow.longer')}</span>
      {:else if !path.apply}
        <span class="hint" data-selection-readonly>{t('selectionFlow.previewOnly')}</span>
      {:else if !preview.can_replace||!preview.preview_id}
        <span class="hint">{t('selection.kept')}</span>
      {:else if !spent}
        <div class="bar review">
          <span class="tinyid">{path.apply}</span>
          <span class="hint flex1">{t('selectionFlow.check')}</span>
          <button data-selection-replace onclick={applyOnce} title={t('selectionFlow.fields')}>{t('selection.paste')}</button>
        </div>
      {/if}
    {/if}
  {/if}
</div>

<style>
  .selection-flow{gap:13px}
  .compare{display:grid;grid-template-columns:repeat(auto-fit,minmax(min(300px,100%),1fr));gap:12px}
  .compare .entry{align-content:start;min-width:0;background:var(--panel)}
  .passage{white-space:pre-wrap;overflow:auto;overflow-wrap:anywhere;line-height:1.65;max-height:clamp(125px,28vh,310px);user-select:text}
  ins,del{border-radius:3px;padding-block:1px}
  del{background:rgb(252 124 145/.14);text-decoration-color:#e37892}
  ins{background:rgb(68 201 167/.15);text-underline-offset:3px;text-decoration-color:var(--ok)}
  .review{padding-top:10px;border-top:1px solid var(--line)}
  kbd{font-family:inherit;color:var(--ink-v);padding:4px 8px;border-radius:7px;border:1px solid var(--line2)}
</style>
