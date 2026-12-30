<script lang="ts">
  import { invoke } from '@tauri-apps/api/core';
  import { dateLocale,t } from './i18n';
  import { jobActive, jobStateKey, repeatsLabel, type JobView } from './bgjobs';
  import { cardData } from './chat';
  import { emptyWidget, journalFor, reduceJob, widgetStatus, widgetVisible, type WidgetState } from './widget';
  import { activeRun } from './widgets/results';
  import { jobFeed } from './widgetFeed';
  import AvFilesCard from './AvFilesCard.svelte';
  import RunJournal from './RunJournal.svelte';
  import Icon from './Icon.svelte';

  let { initial, onhide, masked=false, compact=false, panel=false, filtered }: {
    initial?:JobView; onhide?:()=>void; masked?:boolean; compact?:boolean; panel?:boolean; filtered?:boolean
  }=$props();
  let opened=$state('');
  let error=$state('');
  let stopping=$state('');
  let hidden=$derived(masked || $jobFeed.masked);
  // The chat binds one run forever. A standalone card follows the newest job.
  let s=$derived.by(():WidgetState=>{
    const feed=$jobFeed;
    if (hidden) return emptyWidget();
    if (initial) {
      const current=feed.runs[initial.id];
      if (current?.job?.mark?.run===initial.mark?.run && current) return current;
      const state=reduceJob(emptyWidget(),{type:'snapshot',job:initial,now:initial.mark?.updated_ms ?? Date.now()});
      if (!jobActive(initial)) return state;
      return reduceJob(state,{type:feed.online?'gone':'offline',now:Date.now()});
    }
    return activeRun(feed) ?? (feed.online ? emptyWidget() : {...emptyWidget(),connection:'offline'});
  });
  let job=$derived(widgetVisible(s,hidden,false));
  let status=$derived(widgetStatus(s));
  let key=$derived(journalFor(s));
  let counts=$derived(job?.mark?.counts);
  let active=$derived(!!job && jobActive(job));
  $effect(()=>{if(hidden) opened='';});
  let logOpen=$derived(!!key && (filtered!==undefined||key.run===opened));
  let label = $derived.by(()=>{
    if (status==='unknown'||status==='partial'||status==='incomplete'||status==='empty'||status==='unavailable') {
      return t(`job.status.${status}`);
    }
    return job ? t(jobStateKey(job)) : '';
  });
  let outcome=$derived(!active && job?.text && !repeatsLabel(job.text,label) ? job.text : '');
  let files = $derived.by(()=>{
    const result = cardData(job?.data);
    return result?.kind === 'av_files' ? result.files : null;
  });

  const time=(ms:number)=>new Date(ms).toLocaleTimeString(dateLocale(),{hour12:false});
  async function stop() {
    if (!job || !key || stopping || !active || job.state==='stopping') return;
    const run=key.run;
    stopping=run;
    error='';
    try { await invoke('bg_job_stop',{id:job.id,run}); }
    catch { error=run; }
    finally { stopping=''; void jobFeed.refresh(); }
  }
</script>

<section class="job" class:chat={!!initial&&!panel} class:compact data-job-widget={hidden ? 'masked' : status}
  data-run={hidden ? undefined : key?.id} aria-label={t('job.latest')}>
  {#if hidden}
    <div class="line"><Icon name="shield"/>{t($jobFeed.ready?'job.private':$jobFeed.online?'field.wait':'job.status.unknown')}</div>
  {:else if status === 'empty'}
    <div class="line"><Icon name="log"/>{label}</div>
  {:else}
    <header>
      {#if key}<span class="token">{t('job.attempt',{id:key.id})}</span>{/if}
      <span class="status"><i></i>{s.resync && s.connection==='connected'?t('job.resync'):label}</span>
      {#if onhide}<button class="hide" title={t('job.hide')} aria-label={t('job.hide')} onclick={onhide}><Icon name="x" size={14}/></button>{/if}
    </header>
    {#if job}
      <strong class="title">{job.title}</strong>
      {#if counts || active && !job.live}
        <div class="numbers">
          {#if counts}
            <span>{t('job.counts',{passed:counts.passed,total:counts.total})}</span>
            {#if counts.failed}<span class="warn">{t('job.failed',{failed:counts.failed})}</span>{/if}
          {/if}
          {#if active && !job.live}<b>{job.share}%</b>{/if}
        </div>
        <div class="track" role="progressbar" aria-label={job.title}
          aria-valuenow={counts ? counts.passed + counts.failed : job.share} aria-valuemin={0} aria-valuemax={counts?.total ?? 100}>
          <i style:width={(counts?100*counts.passed/counts.total:job.share)+'%'}></i>
          {#if counts?.failed}<i class="bad" style:width={100*counts.failed/counts.total+'%'}></i>{/if}
        </div>
      {/if}
      {#if job.note && active && !compact && !filtered}<span class="note">{job.note}</span>{/if}
      {#if outcome && !compact}<p>{outcome}</p>{/if}
      {#if job.mark && !compact}
        <small>{t('job.lastUpdate',{time:time(job.mark.updated_ms)})}</small>
      {/if}
    {:else if s.lastContact}
      <small>{t('job.lastContact',{time:time(s.lastContact)})}</small>
    {/if}
    <footer>
      {#if key&&filtered===undefined}
        <button data-run-log aria-expanded={logOpen} onclick={()=>opened=logOpen?'':key?.run ?? ''}>
          <Icon name="log" size={14} />{t(logOpen?'job.closeLog':'job.log')}
        </button>
      {/if}
      {#if !job}
        <button data-resync onclick={()=>jobFeed.refresh()}>{t('job.refresh')}</button>
      {:else if active && key}
        <button class="stop" disabled={!!stopping || job.state==='stopping'} title={t(job.live?'rec.stop_title':'bgjob.stop_title')} onclick={stop}>
          <Icon name="stop" size={13}/>{t(job.live?'rec.stop':'bgjob.stop')}
        </button>
      {/if}
    </footer>
    {#if error && error===key?.run && active}<p class="warn">{t('error.bgjob_gone')}</p>{/if}
    {#if logOpen && key}
      {#key key.run}<RunJournal attempt={key} seq={s.job?.mark?.seq ?? 0} errorsOnly={filtered===true}/>{/key}
    {/if}
  {/if}
</section>
{#if files && initial && !hidden && !panel}<AvFilesCard {files}/>{/if}

<style>
  .job{display:flex;flex-direction:column;align-items:stretch;gap:10px;box-sizing:border-box;min-width:0;max-width:100%;
    font-size:13px;line-height:1.5;--signal:var(--c);font-variant-numeric:tabular-nums}
  .job.chat{align-self:flex-start;width:424px;max-width:96%;padding:14px 16px;
    border:1px solid var(--line2);border-radius:17px;background:var(--raised)}
  .job[data-job-widget="unknown"],.job[data-job-widget="queued"],.job[data-job-widget="unavailable"],.job[data-job-widget="stopped"]{--signal:var(--ink3)}
  .job[data-job-widget="done"]{--signal:var(--ok)}
  .job[data-job-widget="failed"]{--signal:var(--bad-hi)}
  .job[data-job-widget="partial"],.job[data-job-widget="incomplete"]{--signal:var(--warn)}
  header,footer,.status,.line,button,.numbers{display:flex;gap:8px;align-items:center}
  header,footer,.numbers{flex-wrap:wrap}
  .status{color:var(--signal);font-weight:690;font-size:12px;line-height:1.35}
  .status i{background:currentColor;width:6px;height:6px;flex:none;border-radius:50%}
  .token,small{color:var(--ink3);font-size:11px}
  .title{font-size:14px;line-height:1.4;font-weight:710}
  .title,.note,p{overflow-wrap:anywhere}
  .note,p,.line{white-space:pre-wrap;color:var(--ink2);font-size:12px;margin:0}
  .numbers{color:var(--ink2);font-size:12px}
  .numbers b,.hide,.stop{margin-left:auto}
  .numbers b{color:var(--ink)}
  .track{border-radius:5px;overflow:hidden;height:6px;background:var(--line);display:flex}
  .track i{background:var(--c)}.track i.bad{background:var(--warn)}
  .warn{color:var(--warn)}
  footer{margin-top:auto}
  button{font:inherit;font-size:12px;font-weight:670;cursor:pointer;min-height:30px;padding:4px 9px;
    border:1px solid var(--line);border-radius:10px;background:var(--line);color:var(--ink2)}
  button.hide{padding:3px 6px}
  button:hover{background:var(--line2);color:var(--ink)}
  button:disabled{opacity:.58;cursor:default}
  .compact .title{white-space:nowrap;text-overflow:ellipsis;overflow:hidden;font-size:13px}
  .compact{gap:7px}
</style>
