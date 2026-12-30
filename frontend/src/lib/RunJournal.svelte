<script lang="ts">
  import { invoke } from '@tauri-apps/api/core';
  import { dateLocale, t } from './i18n';
  import { pointStatus, readTrail, type JournalKey, type Trail } from './widget';
  import Icon from './Icon.svelte';

  import {incidents} from './parallel/book';
  let { attempt, seq, errorsOnly=false }: { attempt:JournalKey; seq:number; errorsOnly?:boolean } = $props();
  let data = $state<Trail|null>(null);
  const rows=$derived(!data?[]:errorsOnly?incidents(data.points):data.points);
  let pending = $state(true);
  let reload = $state(0);
  $effect(() => {
    const id=attempt.id, run=attempt.run;
    const latest=seq;
    const delay=reload || latest === 1 ? 0 : 120;
    let stale=false;
    const timer=setTimeout(async()=>{
      const raw=await invoke<unknown>('bg_job_journal',{id,run}).catch(()=>null);
      if(stale) return;
      const received=readTrail(raw,{id,run});
      data=received && (received.points.at(-1)?.seq ?? 0) >= latest ? received : null;
      pending=false;
    },delay);
    return () => { stale=true; clearTimeout(timer); };
  });
</script>

<section class="attempt" data-journal-id={attempt.id} aria-label={t('job.log')}>
  <div class="top">
    <b>{t('job.attempt',{id:attempt.id})}</b>
    <button type="button" onclick={() => reload++} title={t('job.refresh')} aria-label={t('job.refresh')}>
      <Icon name="back" size={14} />
    </button>
  </div>
  {#if data && data.id === attempt.id && data.run === attempt.run}
    {#if data.omitted}<p>{t('job.tail',{count:data.points.length,earlier:data.omitted})}</p>{/if}
    {#if errorsOnly&&!rows.length}<p data-no-incidents>{t('parallel.noErrors')}</p>{/if}
    <ol>
      {#each [...rows].reverse() as point (point.seq)}
        {@const state=pointStatus(point.state,point.counts)}
        <li data-seq={point.seq}>
          <time>{new Date(point.updated_ms).toLocaleTimeString(dateLocale(),{hour12:false})}</time>
          <div>
            <strong>{t(state==='partial'||state==='incomplete'?`job.status.${state}`:`bgjob.state_${state}`)}</strong>
            {#if point.counts}
              <span>{t('job.counts',{passed:point.counts.passed,total:point.counts.total})}</span>
              {#if point.counts.failed}<span class="errors">{t('job.failed',{failed:point.counts.failed})}</span>{/if}
            {/if}
          </div>
          <span>{point.share}%</span>
        </li>
      {/each}
    </ol>
  {:else}
    <p>{t(pending ? 'field.wait':'job.historyOff')}</p>
  {/if}
</section>

<style>
  .attempt{font-size:12px;line-height:1.4;border-radius:12px;background:#05061150;padding:10px 12px}
  .top{display:flex;align-items:center;justify-content:space-between;gap:5px}
  button{display:grid;place-items:center;border:1px solid var(--line2);border-radius:7px;min-width:29px;min-height:26px;cursor:pointer;background:var(--line)}
  button:hover{background:var(--line2)}
  ol{list-style:none;padding:0;margin:6px 0 0;font-variant-numeric:tabular-nums;max-height:190px;overflow:auto}
  li{display:grid;align-items:baseline;grid-template-columns: auto 1fr auto;gap:8px;padding:7px 4px 7px 0;border-top:1px solid var(--line)}
  li div{display:flex;column-gap:6px;flex-wrap:wrap;min-width:0;overflow-wrap:anywhere}
  span,time,p{color:var(--ink3);font-size:11px}
  .errors{color:var(--warn)}
</style>
