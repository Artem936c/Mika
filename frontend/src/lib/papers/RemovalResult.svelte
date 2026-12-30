<script lang="ts">
 import {onMount} from 'svelte';
 import type {Session} from './session.svelte';
 import type {Picture} from './pdf';
 import type {Checked} from './redact';
 import {w} from './paper';
 import Icon from '../Icon.svelte';
 import SaveCopy from './SaveCopy.svelte';
 import RedactionSheet from './RedactionSheet.svelte';
 let {s,checked,reset}:{s:Session;checked:Checked;reset:()=>void}=$props();
 const t=(key:string,args?:Record<string,string|number>)=>w('redact.'+key,args);
 const summary=$derived(checked.coverage);
 let page=$state(1);
 let image=$state.raw<Picture>();
 let saved=$state(false);
 let report=$state<number>();
 async function show(n:number){
   if(saved||s.busy)return;
   page=n;image=undefined;
   image=await s.run<Picture>('pdf',{pdf:{op:'page',ticket:checked.ticket,page:n}})
 }
 async function prepareReport(){
   report=await s.run<number>('redact',{redact:{op:'report',ticket:checked.ticket}})
 }
 onMount(()=>{void show(1)});
</script>
<div class="import-summary" data-redact-checked>
  <div><strong>{t('checked')}</strong><small>{t('stats',{pages:summary.pages,regions:summary.regions,kept:summary.kept})}</small></div>
  <Icon name="circle-check" size={22}/>
</div>
<p>{t('limit')}</p>
<div class="import-title">
  <h3>{t('result')}</h3>
  <button disabled={s.busy} onclick={reset}>{t('change')}</button>
</div>
{#if summary.pages>1}
 <nav aria-label={t('result')}>
   {#each Array(summary.pages) as _,i}
    <button data-redact-page={i+1} aria-pressed={page===i+1} disabled={s.busy||saved} onclick={()=>show(i+1)}>{i+1}</button>
   {/each}
 </nav>
{/if}
<div class="result">
  {#if image}<RedactionSheet {image} disabled={s.busy} result={true}/>{/if}
  <section>
    <h3>{t('checks')}</h3>
    <ul>
      {#each summary.checks as key}
        <li data-redact-channel><Icon name="check" size={16}/>{t(key)}</li>
      {/each}
    </ul>
    {#if saved}
      <small>{t('reportTip')}</small>
      {#if !report}
        <button data-redact-report disabled={s.busy} onclick={prepareReport}>{t('report')}</button>
      {/if}
    {/if}
  </section>
</div>
<div class="paper-bottom">
  {#if image}<SaveCopy {s} ticket={checked.ticket} label={w('saveCopy')} onSaved={()=>saved=true}/>{/if}
  {#if report}<SaveCopy {s} ticket={report} label={t('saveReport')}/>{/if}
</div>
<style>
 nav{display:flex;flex-wrap:wrap;gap:7px}
 .result,section,ul{display:grid;gap:10px;align-content:start;min-width:0}
 ul{gap:8px;padding:0;margin:0 0 8px;list-style:none}
 li{display:flex;align-items:center;gap:7px;font-size:14px}
 li :global(svg){color:var(--accent)}
 @container papers (min-width:780px){.result{grid-template-columns:minmax(0,1.3fr) minmax(250px,1fr);gap:24px}}
</style>
