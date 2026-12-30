<script lang="ts">
  import {onMount,onDestroy,untrack} from 'svelte';
  import {t,dateLocale} from './i18n';
  import Icon from './Icon.svelte';
  import type {IconName} from './icons';
  import Demo from './flows/DemoView.svelte';
  import Canvas from './flows/Canvas.svelte';
  import Inspector from './flows/Inspector.svelte';
  import Triggers from './flows/Triggers.svelte';
  import Proposals from './flows/Proposals.svelte';
  import {starts} from './flows/starts.svelte';
  import Trace from './flows/Trace.svelte';
  import Preview from './flows/Preview.svelte';
  import Revisions from './flows/Revisions.svelte';
  import {studio as s} from './flows/studio.svelte';
  import {demonstration as demo} from './flows/demo.svelte';
  import {template,templates,word as w} from './flows/create';
  import './flows/studio.css';
  const {classic,report,selection}:{selection:import('./selection').Selection|null;classic:()=>void;report:()=>void}=$props();
  const exampleIcon:Record<string,IconName>={report:'file-spreadsheet',shorten:'wand-sparkles',contact:'chats',voice:'audio-lines',deliver:'arrow-right',build:'code-xml',sum:'coins'};
  let query=$state(''),removing=$state(0),leaving=$state(false);
  const results=$derived(s.heads.filter(h=>(h.name+' '+h.phrase).toLowerCase().includes(query.trim().toLowerCase())));
  const d=$derived(s.draft);
  const problem=$derived(s.nativeIssue||s.plan?.errors[0]);
  const locked=$derived(s.busy||!!problem||!!d?.unresolved.length);
  onMount(()=>{if(!starts.launch)void s.refresh()});
  $effect(()=>{
    if(starts.launch)untrack(()=>{
      const v=starts.claim();
      if(!v)return;
      if(demo.live||demo.choices)starts.message='occupied';
      else void s.launch(v);
    });
  });
  onDestroy(()=>s.cleanup());
  function exit(){
    if(s.dirty&&!leaving){leaving=true;return;}
    leaving=false;query='';s.library();
  }
  function useDemo(){
    const steps=demo.plan?.steps;
    if(!steps?.length)return;
    if(d){
      s.edit({edit:'replaceDemo',steps,after:s.active||undefined});
      if(!s.error)s.pane='edit';
    }else s.create({via:'demo',steps});
  }
</script>

{#snippet dictate(change=false)}
  <button type="button" title={w(s.mic==='live'?'recording':s.mic==='idle'?'record':'sending')}
    aria-label={w(s.mic==='live'?'recording':'record')} aria-pressed={s.mic==='live'}
    class:danger={s.mic==='live'} disabled={s.busy||s.mic==='wait'} data-scheme-mic
    onclick={()=>s.speak(change)}><Icon name={s.mic==='live'?'square':s.mic==='wait'?'audio-lines':'mic'}/></button>
{/snippet}
{#snippet demonstration()}
  <Demo/>
  {#if demo.plan?.steps.length&&!demo.live}
    <button class="primary use" data-scheme-demo onclick={useDemo}><Icon name="workflow"/>{w(d?'demoAdd':'demoUse')}</button>
  {/if}
{/snippet}
<div class="studio">
  <Proposals library={!d}/>
  {#if s.error}
    <div class="bar warn" role="alert"><Icon name="alert"/><span class="flex1">{w('err.'+s.error)}</span>
      {#if s.error==='stale'&&d}<button onclick={()=>s.save(true)}>{w('saveCopy')}</button>{/if}
      <button aria-label={w('done')} onclick={()=>s.error=''}><Icon name="x"/></button></div>
  {/if}
  {#if !d}
    {#if !demo.live&&!demo.choices}
      <div class="create">
        <div class="bar"><span class="symbol"><Icon name="wand-sparkles" size={20}/></span>
          <h2 class="flex1">{w('create')}</h2><small class="offline"><Icon name="shield-check" size={14}/>{w('local')}</small>
        </div>
        <form class="bar prompt" onsubmit={e=>{e.preventDefault();if(s.input.trim())s.create({via:'phrase',input:s.input})}}>
          <input data-scheme-phrase maxlength="480" class="flex1" bind:value={s.input} placeholder={w('placeholder')} aria-label={w('create')}/>
          {@render dictate()}
          <button type="submit" class="primary" data-scheme-from-text disabled={!s.input.trim()||s.busy||s.mic!=='idle'}>{w('make')}<Icon name="arrow-right"/></button>
        </form>
        <div class="bar actions">
          <button data-scheme-new disabled={s.busy} onclick={()=>s.create({via:'manual'})}><Icon name="plus"/>{w('new')}</button>
          <button data-scheme-sources aria-pressed={s.sources!==null} onclick={()=>s.browse()}><Icon name="clock-3"/>{w('sources')}</button>
          <button class="plain" onclick={classic}><Icon name="settings-2"/>{t('home.review')}</button>
        </div>
        {#if s.sources}
          <div class="stack">
            <span class="hint">{w('sourceHint')}</span>
            {#each s.sources as source (source.version_key)}
              <button data-scheme-source={source.version_key} disabled={s.busy} onclick={()=>s.useSource(source.version_key)}>
                <span class="flex1">{source.name||w('history')+' № '+source.source_no}</span>
                <small>{source.captured_at?new Date(source.captured_at).toLocaleString(dateLocale()):w('count')+' · '+source.steps.length}</small><Icon name="chevron-right"/>
              </button>
            {:else}<span class="hint">{w('sourceEmpty')}</span>{/each}
          </div>
        {/if}
      </div>
    {/if}
    <div class="demo">{@render demonstration()}</div>
    {#if !demo.live&&!demo.choices}
      <div class="stack shelf">
        <h2>{w('templates')}</h2>
        <div class="examples">
          {#each templates as item}
            <button data-scheme-template={item} disabled={s.busy} onclick={()=>s.create({via:'template',flow:template(item)})}>
              <Icon name={exampleIcon[item]} size={19}/><span>{w('example.'+item)}</span>
            </button>
          {/each}
        </div>
      </div>
      <div class="stack shelf">
        <div class="bar">
          <h2 class="flex1">{w('library')} <span class="count">{s.heads.length}</span></h2>
          {#if s.heads.length}<input type="search" placeholder={w('filter')} aria-label={w('filter')} bind:value={query}/>{/if}
          <button title={w('library')} aria-label={w('library')} onclick={()=>s.refresh()}><Icon name="refresh-cw" size={14}/></button>
        </div>
        {#each results as h (h.version.id)}
          <div class="bar entry">
            <button class="plain flex1" data-scheme-open={h.version.id} onclick={()=>s.open(h.version)}>
              <span class="symbol"><Icon name="workflow"/></span>
              <span class="flex1 title"><b>{h.name}</b><small>{h.phrase?h.phrase+' · ':''}v{h.version.revision} · {w('count')} {h.count}</small></span>
            </button>
            {#if removing===h.version.id}
              <button class="danger" data-scheme-confirm onclick={()=>{void s.remove(h.version);removing=0}}>{w('confirm')}</button>
              <button onclick={()=>removing=0}>{w('cancel')}</button>
            {:else}
              <button data-scheme-copy title={w('copy')} aria-label={w('copy')} onclick={()=>s.open(h.version,true)}><Icon name="copy"/></button>
              <button data-scheme-delete title={w('delete')} aria-label={w('delete')} onclick={()=>removing=h.version.id}><Icon name="trash"/></button>
            {/if}
          </div>
        {:else}<span class="hint">{w(s.heads.length?'nothing':'empty')}</span>{/each}
      </div>
    {/if}
  {:else if s.pane==='run'}
    <Trace {report} {selection}/>
  {:else}
    <div class="stack editing" data-scheme-editor>
      <div class="bar">
        <button aria-label={w('back')} title={w('back')} data-scheme-back disabled={s.busy} onclick={exit}><Icon name="arrow-left"/></button>
        <input class="flex1 name" maxlength="60" placeholder={w('rename')} aria-label={w('rename')} data-scheme-name
          value={d.flow.name} onchange={e=>s.edit({edit:'title',name:e.currentTarget.value})}/>
        <small data-scheme-version={d.version?.revision??0}>{d.version?'v'+d.version.revision+' · '+w(s.dirty?'changed':'saved'):w('draft')}</small>
        {#if d.version}<button data-scheme-versions onclick={()=>s.versions()}><Icon name="clock-3"/>{w('versions')}</button>{/if}
        <button data-scheme-trial disabled={locked} onclick={()=>s.preview()}><Icon name="play"/>{w('trial')}</button>
        <button data-scheme-run disabled={locked||s.dirty||!d.version} title={s.dirty?w('revisionNeeded'):w('run')} onclick={()=>s.run()}><Icon name="zap"/>{w('run')}</button>
        <button class="primary" data-scheme-save disabled={locked||!s.dirty} onclick={()=>{leaving=false;void s.save()}}><Icon name="check"/>{w('save')}</button>
      </div>
      {#if d.version&&!s.dirty&&s.pane==='edit'}
        {#key d.version}<Triggers version={d.version} phrase={d.flow.phrase}/>{/key}
      {/if}
      {#if leaving}
        <div class="bar warn"><span class="flex1">{w('leave')}</span><button class="danger" onclick={exit}>{w('discard')}</button>
          <button onclick={()=>leaving=false}>{w('stay')}</button></div>
      {/if}
      {#if d.unresolved.length}
        <div class="bar warn"><span class="flex1">{w('unresolved')} · {d.unresolved.join(' ')}</span><button onclick={()=>s.edit({edit:'resolved'})}>{w('approve')}</button></div>
      {/if}
      {#if s.pane==='versions'}<Revisions/>
      {:else if s.pane==='trial'}<Preview/>
      {:else if s.pane==='show'}
        <div class="bar"><button disabled={demo.live} onclick={()=>s.pane='edit'}><Icon name="arrow-left"/>{w('graph')}</button></div>
        <div class="demo">{@render demonstration()}</div>
      {:else}
        <div class="bar tools">
          <button aria-label={w('undo')} title={w('undo')} data-scheme-undo disabled={!d.past.length} onclick={()=>s.history('undo')}><Icon name="rotate-ccw"/></button>
          <button aria-label={w('redo')} title={w('redo')} data-scheme-redo disabled={!d.future.length} onclick={()=>s.history('redo')}><span class="reverse"><Icon name="rotate-ccw"/></span></button>
          <div class="switch">
            <button data-scheme-graph aria-pressed={s.graph} onclick={()=>s.graph=true}><Icon name="workflow"/>{w('graph')}</button>
            <button data-scheme-list aria-pressed={!s.graph} onclick={()=>s.graph=false}><Icon name="list-checks"/>{w('list')}</button>
          </div>
          <button title={t('demo.title')} aria-label={t('demo.title')} data-scheme-show onclick={()=>s.pane='show'}><Icon name="mouse-pointer-click"/></button>
          <form class="flex1 bar" onsubmit={e=>{e.preventDefault();s.adjust()}}>
            <input class="flex1" data-scheme-correction bind:value={s.correction} maxlength="160" aria-label={w('adjust')} placeholder={w('correct')}/>
            {@render dictate(true)}
            <button data-scheme-adjust disabled={!s.correction.trim()||s.mic!=='idle'} type="submit">{w('adjust')}</button>
          </form>
        </div>
        {#if problem}
          <button class="warn" data-scheme-issue={problem.reason} onclick={()=>s.locate(problem)}>
            <Icon name="alert"/>{problem.step} · {w('port.'+problem.port)} · {w('err.'+problem.reason)}
          </button>
        {/if}
        <div class="split"><Canvas/><Inspector/></div>
      {/if}
    </div>
  {/if}
</div>
