<script lang="ts">
  import {onDestroy,tick} from 'svelte';
  import {invoke} from '@tauri-apps/api/core';
  import {t,type MessageKey} from '../i18n';
  import Icon from '../Icon.svelte';
  import TaskPanel from '../TaskPanel.svelte';
  import type {TaskView} from '../task';
  import {assignments} from '../parallel/tasks.svelte';
  import Widget from '../Widget.svelte';
  import {jobFeed} from '../widgetFeed';
  import {routeProjectJob,isProjectJob} from '../code/session';
  import {games} from '../games/session.svelte';
  import {g} from '../games/game';
  import {papers} from '../papers/session.svelte';
  import {inspectReport,issueCell} from '../papers/report';
  import {w,rubles} from '../papers/paper';
  import {starts} from '../flows/starts.svelte';
  import {studio} from '../flows/studio.svelte';
  import {demonstration} from '../flows/demo.svelte';
  import {desk,type Page} from './board.svelte';
  import type {Projection} from './catalog';
  import {commandLink,gameLink,jobLink,orderLink,selectConfirmedResult,sheetLink,type ResultLink} from './results';

  let {info,go,task,hideTask,selectionId,compact}:{
    info:Projection; go:(p:Page)=>void; task:TaskView|null; hideTask:()=>void;
    selectionId:string|null; compact:boolean
  }=$props();
  let alive=true;
  onDestroy(()=>{alive=false});
  let notice=$state<MessageKey|null>(null);
  let checking=$state(false);
  let expanded=$state.raw<typeof papers.result>(null);
  let origins=$state<HTMLDivElement>();
  async function toggleSources(){
    expanded=sources?null:report;
    await tick();
    if(visible()&&sources)origins?.scrollIntoView({block:'nearest'});
  }
  const key=$derived(info.key);
  const run=$derived(jobLink($jobFeed));
  const report=$derived(papers.result);
  const sources=$derived(!!report&&report===expanded);
  const sheet=$derived(sheetLink(papers.view?.id,report,papers.bundle?.ticket));
  const issue=$derived(report?.issues[0]);
  const badCell=$derived(issue&&issue.file!==report?.template?issueCell(issue.at):null);
  const current=$derived(orderLink(task));
  const playing=$derived(gameLink(games.view));
  const selection=():ResultLink|null=>selectionId?{kind:'selection',id:selectionId}:null;
  const visible=()=>alive&&!desk.masked&&!jobFeed.value.masked;
  function same(link:ResultLink|null,live:ResultLink|null){
    notice=null;
    if(selectConfirmedResult(link,live,!visible()))return true;
    notice='results.changed';
    return false;
  }
  function openJob(expected:typeof run,errors:boolean){
    if(!expected||!same(expected,jobLink(jobFeed.value)))return;
    if(isProjectJob(expected.job)){
      if(routeProjectJob(expected.job,errors))go('code');
      else notice='results.changed';
    }else{
      assignments.batch={job:expected.job,run:expected.run,errors};
      go('orders');
    }
  }
  function openOrders(expected:ResultLink|null){
    if(!visible())return;
    if(expected?.kind==='order'&&task&&!task.finished){
      const live=assignments.book.byId[expected.task];
      if(!same(expected,orderLink(live))) {void assignments.read();return}
      assignments.focusOrder=expected.task;
    }
    go('orders');
  }
  async function openReport(expected:ResultLink|null,at?:{file:number;cell:string}){
    if(checking||!same(expected,sheet))return;
    checking=true;
    try{
      const ok=await inspectReport(papers,visible,at);
      if(!visible())return;
      if(ok&&same(expected,sheet))go('docs');
      else notice='results.changed';
    }finally{checking=false}
  }
  async function command(expected:ReturnType<typeof commandLink>,edit:boolean){
    const button=starts.buttons.find(r=>r.id===expected.rule);
    if(starts.pending||!same(expected,button?commandLink(button):null))return;
    if(edit){
      if(studio.dirty||studio.busy||studio.input.trim()||studio.correction.trim()||
          studio.mic!=='idle'||demonstration.live||demonstration.choices){
        notice='results.saveFirst';return;
      }
      await studio.open({id:expected.id,revision:expected.revision});
      if(visible())go('commands');
    }else{
      const value=await starts.widget(expected.rule);
      if(visible()&&(value||starts.message))go('commands');
    }
  }
  function openSelection(expected:ResultLink|null){
    if(!expected){notice='results.capture';return}
    if(same(expected,selection()))go('chat');
  }
</script>

{#if key==='runs'}
  <Widget {compact} masked={desk.masked}/>
  {#if run}
    {#key run.run}
      {@const pinned=run}
      <div class="actions">
        <button data-open-run={pinned.job} onclick={()=>openJob(pinned,false)}>
          {t('results.run',{id:pinned.job})}<Icon name="arrow-right" size={14}/>
        </button>
        <button data-open-failures={pinned.job} onclick={()=>openJob(pinned,true)}>{t('results.errors')}</button>
      </div>
    {/key}
  {:else}
    <button onclick={()=>go('orders')}>{t('results.idle')}<Icon name="arrow-right" size={14}/></button>
  {/if}
{:else if key==='orders'}
  {#if task}
    {#key task.order?.task_id}
      <TaskPanel {task} onstop={()=>invoke('stop')} onhide={hideTask}/>
    {/key}
  {:else}
    <span>{info.headline}</span>
  {/if}
  <div class="actions">
    <button data-open-orders onclick={()=>openOrders(current)}>{t('results.show')}<Icon name="arrow-right" size={14}/></button>
    {#if !task}<button onclick={()=>go('chat')}>{t('home.chat')}</button>{/if}
  </div>
{:else if key==='game'&&playing&&info.status==='live'}
  {#key games.view?.task}
    {@const slot=playing}
    <div class="values" data-game-info>
      <b>{info.headline}</b>
      {#each info.lines as text}<span>{text}</span>{/each}
      <div class="actions">
        <button data-game-open onclick={()=>same(slot,gameLink(games.view))&&go('games')}>{t('home.open')} <Icon name="arrow-right" size={14}/></button>
        <button data-game-nudge disabled={games.busy||!!games.view?.offer||!!games.view?.evidence?.ticket||!!games.choices} onclick={()=>same(slot,gameLink(games.view))&&games.act('hint',{depth:'nudge'})}>{g('hint')}</button>
      </div>
    </div>
  {/key}
{:else if key==='report'&&report&&info.status==='live'}
  {#key report}
    {@const link=sheet}
    <div class="values" data-sheet-result>
      <b>{info.headline}</b>
      {#each info.lines as line}<span>{line}</span>{/each}
      <div class="actions">
        <button data-report-open disabled={checking||papers.busy} onclick={()=>openReport(link)}>
          {w(issue||papers.bundle?.deck.correction?'reviewIssue':'goReport')} <Icon name="arrow-right" size={14}/>
        </button>
        {#if badCell&&issue}
          {@const at={file:issue.file,cell:badCell}}
          <button data-open-issue disabled={checking||papers.busy} onclick={()=>openReport(link,at)}>{badCell}</button>
        {:else if report.totals&&papers.fresh&&!papers.bundle?.deck.correction}
          <button data-open-sources aria-expanded={sources} onclick={toggleSources}>{w('showProof')}</button>
        {/if}
        <button disabled={checking} onclick={()=>same(link,sheet)&&papers.end(true)}>{w('end')}</button>
      </div>
      {#if sources&&report.totals&&papers.fresh&&!papers.bundle?.deck.correction}
        <div class="sources" bind:this={origins}>
          {#each report.rows as row(row.file)}
            <button disabled={checking||papers.busy} data-source-file={row.file} onclick={()=>openReport(link,{file:row.file,cell:'C4'})}>
              <span>{t('results.source',{name:row.source,cell:'C4'})}</span>
              <strong>{rubles(row.kopecks)}</strong>
            </button>
          {/each}
        </div>
      {/if}
    </div>
  {/key}
{:else if key==='quick'}
  {#each starts.buttons as b(b.id)}
    {@const link=commandLink(b)}
    <div class="command">
      <button class="pill run" data-start-button={b.id} title={b.name} disabled={starts.pending} onclick={()=>command(link,false)}>
        <Icon name="zap"/><span>{b.name}</span>
      </button>
      <button data-version={b.id} aria-label={t('results.command',{name:b.name,n:b.version.revision})}
          title={t('results.command',{name:b.name,n:b.version.revision})} disabled={studio.busy||starts.pending} onclick={()=>command(link,true)}>
        <Icon name="workflow" size={14}/>v{b.version.revision}
      </button>
    </div>
  {/each}
  <div class="actions">
    {#key selectionId}
      {@const chosen=selection()}
      <button class="pill" data-quick-selection class:ready={!!chosen} onclick={()=>openSelection(chosen)}><Icon name="copy"/>{t('results.select')}</button>
    {/key}
    <button class="pill" onclick={()=>go('pc')}><Icon name="mouse-pointer-click"/>{t('home.pc')}</button>
    <button class="pill" onclick={()=>go('docs')}><Icon name="file-text"/>{t('home.docs')}</button>
    <button class="pill" onclick={()=>go('code')}><Icon name="code-xml"/>{t('home.code')}</button>
  </div>
{:else}
  <span>{info.headline}</span>
  <button onclick={()=>go(key==='report'?'docs':'games')}>{t('home.open')}<Icon name="arrow-right" size={14}/></button>
{/if}
{#if notice}
  <div class="notice" role="status">
    <span>{t(notice)}</span>
    <button aria-label={t('parallel.dismiss')} onclick={()=>notice=null}><Icon name="x" size={14}/></button>
  </div>
{/if}


<style>
  .values,.sources{display:flex;flex-direction:column;min-width:0;gap:8px;overflow-wrap:anywhere}
  .values{flex:1;justify-content:center}
  .values b{font-size:20px;font-weight:700;color:var(--ink)}
  button,.actions,.notice,.command{display:flex;align-items:center;min-width:0}
  .actions,.command{flex-wrap:wrap;gap:8px 12px}
  .actions,.command+.command,.command+.actions{margin-top:7px}
  button{font:inherit;background:none;border:0;cursor:pointer;color:var(--accent);gap:5px;font-size:12px;font-weight:680;text-align:left;
    min-height:28px;overflow-wrap:anywhere;max-width:100%;border-radius:7px;padding:2px}
  button:hover:not(:disabled),button:focus-visible{background:var(--line);color:var(--ink)}
  .pill{border:1px solid var(--line);padding:7px 10px;border-radius:10px;background:#ffffff04;color:var(--sub)}
  .run,.ready{background:rgba(var(--v-rgb),.16);color:var(--ink-v)}
  .run{flex:1 1 110px}
  .run span{white-space:nowrap;overflow:hidden;text-overflow:ellipsis}
  .notice{gap:8px;justify-content:space-between;color:var(--sub);font-size:12px}
  .sources{scroll-margin:18px;gap:0}
  .sources button{justify-content:space-between;gap:8px;flex-wrap:wrap;border-top:1px solid var(--line);border-radius:0;padding:6px 0}
  strong{color:var(--ink)}
  button:disabled{opacity:.55;cursor:default}
  button:focus-visible{outline:2px solid var(--accent);outline-offset:2px}
</style>
