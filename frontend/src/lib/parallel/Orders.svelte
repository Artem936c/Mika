<script lang="ts">
  import {onMount,onDestroy,tick} from 'svelte';
  import Icon from '../Icon.svelte';
  import {t} from '../i18n';
  import type {Page} from '../widgets/board.svelte';
  import type {TaskView} from '../task';
  import TaskPanel from '../TaskPanel.svelte';
  import {jobFeed} from '../widgetFeed';
  import {jobActive,type JobView} from '../bgjobs';
  import Widget from '../Widget.svelte';
  import {games} from '../games/session.svelte';
  import {routeProjectJob,isProjectJob} from '../code/session';
  import {assignments as a} from './tasks.svelte';
  let {go,task,hideTask,stop}:{go:(p:Page)=>void;task:TaskView|null;hideTask:()=>void;stop:()=>void}=$props();
  const jobs=$derived(Object.values($jobFeed.runs).flatMap(s=>s.job?.mark?[s.job]:[]).sort((x,y)=>y.id-x.id));
  const running=$derived(jobs.filter(jobActive));
  let all=$state(false);
  const recent=$derived(jobs.filter(j=>!jobActive(j)));
  const limit=$derived(recent.length>3&&!all);
  const featured=$derived(a.batch&&jobs.find(j=>j.id===a.batch!.job&&j.mark?.run===a.batch!.run));
  const count=$derived(a.count($jobFeed,task));
  onMount(()=>{
    void a.read();void jobFeed.refresh();
    const focus=a.focusOrder;
    if(focus)void tick().then(()=>{
      if(a.focusOrder===focus&&!$jobFeed.masked)
        document.querySelector<HTMLElement>('[data-assignment="'+focus+'"]')?.scrollIntoView({block:'nearest'});
    });
  });
  onDestroy(()=>{a.focusOrder=null});
  function code(id:number,errors?:boolean){
    if(routeProjectJob(id,errors))go('code');
    else void jobFeed.refresh();
  }
  async function endGame(){
    await games.start('end');
    if(games.leaving)go('games');
  }
</script>

{#snippet card(j:JobView)}
  {@const project=j.kind==='project_checks'&&isProjectJob(j.id)}
  {@const batch=j.kind==='av_folder'&&j.mark}
  {@const chosen=featured===j}
  <article data-task-run={j.id} class:chosen>
    <Widget initial={j} panel filtered={chosen?a.batch?.errors:undefined}/>
    {#if project}
      <div class="tools">
        <button data-task-check={j.id} onclick={()=>code(j.id)}><Icon name="code-xml" size={16}/>{t('parallel.review')}</button>
        <button data-task-failed={j.id} onclick={()=>code(j.id,true)}>{t('parallel.errorsOnly')}</button>
      </div>
    {:else if batch}
      <div class="tools">
        <button aria-pressed={chosen&&!a.batch?.errors} data-task-filter-all={j.id} onclick={()=>a.batch={job:j.id,run:batch.run,errors:false}}>{t('parallel.everything')}</button>
        <button aria-pressed={chosen&&a.batch?.errors} data-task-filter-errors={j.id} onclick={()=>a.batch={job:j.id,run:batch.run,errors:true}}>{t('parallel.errorsOnly')}</button>
        {#if chosen}
          <button class="mini" data-task-unpin aria-label={t('parallel.dismiss')} onclick={()=>a.batch=null}><Icon name="x" size={14}/></button>
        {/if}
      </div>
    {/if}
  </article>
{/snippet}

<section class="board" data-assignment-board>
  <header>
    <span class="stamp"><Icon name="list-checks" size={21}/></span>
    <div class="grow"><h2>{t('parallel.active')} <span data-active-count>{count}</span></h2><small>{t('parallel.private')}</small></div>
    <button class="mini" title={t('parallel.retry')} aria-label={t('parallel.retry')} onclick={()=>{void a.read();void jobFeed.refresh()}}><Icon name="refresh-cw" size={16}/></button>
  </header>
  {#if !$jobFeed.ready||!$jobFeed.online}
    <p role="status">{t('parallel.connection')}</p>
  {/if}
  {#if !count&&$jobFeed.ready&&$jobFeed.online}
    <p>{t('home.noTask')}</p>
  {/if}
  {#if a.list.length||games.view||task&&!task.order&&!task.finished||running.length||featured}
    <div class="grid">
      {#if featured}
        {@render card(featured)}
      {/if}
      {#if games.view}
        <article class="game" data-assignment-game>
          <header>
            <span class="stamp"><Icon name="gamepad-2" size={19}/></span>
            <b class="grow">{t('parallel.game')}</b>
            <i></i>
          </header>
          <small>{t(games.dirty?'parallel.unsaved':'parallel.notes')}</small>
          <div class="tools">
            <button data-assignment-open-game onclick={()=>go('games')}>{t('parallel.open')}<Icon name="arrow-right" size={15}/></button>
            <button data-assignment-end-game disabled={games.busy} onclick={endGame}><Icon name="stop" size={13}/>{t('parallel.end')}</button>
          </div>
        </article>
      {/if}
      {#each running as j (j.mark?.run)}
        {#if featured!==j}{@render card(j)}{/if}
      {/each}
      {#each a.list as item (item.order?.task_id)}
        <article data-assignment={item.order?.task_id} class:chosen={item.order?.task_id===a.focusOrder}>
          <small>{t('parallel.topic',{n:item.order!.task_id})}</small>
          <TaskPanel task={item} onstop={stop} onhide={hideTask}/>
        </article>
      {/each}
      {#if task&&!task.order&&!task.finished}
        <article><TaskPanel {task} onstop={stop} onhide={hideTask}/></article>
      {/if}
    </div>
  {/if}
  {#if jobs.some(j=>j.kind==='av_folder'||j.kind==='project_checks')}
    <div class="hint"><Icon name="audio-lines" size={17}/>{t('parallel.tune')}</div>
  {/if}
  {#if task?.finished||recent.some(j=>j!==featured)}
    <header>
      <h2 class="grow">{t('parallel.done')}</h2>
      {#if recent.length>3}
        <button class="mini" aria-expanded={all} aria-label={t('parallel.done')} onclick={()=>all=!all}>{recent.length} <Icon name="chevron-down" size={14}/></button>
      {/if}
    </header>
    <div class="grid">
      {#if task?.finished}<article><TaskPanel {task} onhide={hideTask} onstop={stop}/></article>{/if}
      {#each recent.filter(j=>j!==featured).slice(0,limit?3:undefined) as j (j.mark?.run)}{@render card(j)}{/each}
    </div>
  {/if}
</section>

<style>
 .board{display:grid;gap:16px;line-height:1.5;margin-top:4px}
 header,.tools,.hint,button{display:flex;align-items:center;gap:10px}
 h2{margin:0;font-size:16px;letter-spacing:-.025em}
 h2 span{font-weight:550;font-size:13px;display:inline-block;background:var(--line);border-radius:7px;min-width:26px;text-align:center;vertical-align:1px;margin-left:4px}
 .stamp{display:grid;place-items:center;width:36px;height:36px;border-radius:11px;background:rgba(var(--c-rgb),.13);color:var(--ink-v)}
 .grow{min-width:0;flex:1}
 small,.hint{font-size:12px;color:var(--ink3)}
 p{font-size:14px;margin:0;padding:6px 0 8px;color:var(--ink3)}
 .grid{display:grid;grid-template-columns:repeat(auto-fit,minmax(min(356px,100%),1fr));gap:13px}
 article{box-sizing:border-box;display:flex;flex-direction:column;gap:12px;min-width:0;padding:16px 18px;border-radius:17px;background:var(--surface);border:1px solid var(--line2)}
 article.chosen{border-color:rgba(var(--c-rgb),.55)}
 article :global(.task){margin:0;border:0;padding:0;background:none}
 article :global(.task .head){flex-wrap:wrap}
 article :global(.task .head b){flex:1 1 130px}
 article :global(.task .cnt){margin-left:auto}
 .tools{margin-top:auto;border-top:1px solid var(--line);padding-top:12px;gap:7px;flex-wrap:wrap}
 button{color:inherit;letter-spacing:inherit;font-weight:600;font-size:12px;gap:6px;min-height:32px;padding:6px 11px;
   border:1px solid var(--line2);background:var(--line);border-radius:10px;cursor:pointer}
 button:hover:not(:disabled),button[aria-pressed=true]{border-color:var(--c);color:var(--ink-v)}
 button:disabled{opacity:.5;cursor:default}
 button.mini{padding:7px 9px}
 i{border-radius:50%;background:var(--ok);width:7px;height:7px;margin:6px}
 .game b{font-size:14px}
 .game .tools button:last-child{margin-left:auto}
 @media(max-width:700px){.grid{gap:9px}article{padding:13px}.stamp{width:29px;height:29px}.board{gap:12px}}
</style>
