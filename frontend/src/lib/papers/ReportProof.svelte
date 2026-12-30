<script lang="ts">
 import {papers as s} from './session.svelte';
 import {reportCard,inspectReport} from './report';
 import {w,rubles} from './paper';
 import {desk} from '../widgets/board.svelte';
 import Icon from '../Icon.svelte';
 let {go}:{go:()=>void}=$props();
 const card=$derived(!desk.masked?reportCard(s):null);
 const review=$derived(s.result);
 async function open(file:number){
   if(await inspectReport(s,()=>!desk.masked,{file,cell:'C4'}))go()
 }
</script>
{#if card&&review}
 <section class="report-answer" data-report-chat aria-label={w('bundleTitle')}>
   <div class="row">
     <Icon name="file-spreadsheet" size={19}/>
     <div class="total"><strong>{card.headline}</strong><small>{card.lines?.[0]}</small></div>
     <button onclick={go}>{w('goReport')} <Icon name="arrow-right" size={14}/></button>
     <button title={w('end')} aria-label={w('end')} onclick={()=>s.end(true)}><Icon name="x"/></button>
   </div>
   {#if s.fresh&&review.totals&&!s.bundle?.deck.correction}
     <div class="row">
       <button data-report-proof aria-expanded={s.explanation} onclick={()=>s.explanation=!s.explanation}>{w('showProof')}<Icon name="chevron-down" size={14}/></button>
       <small>{review.totals.at} = {review.totals.formula}</small>
     </div>
     {#if s.explanation}
       <div class="origins" data-report-rows>
         {#each review.rows as r}
           <button disabled={s.busy} data-report-line={r.file} onclick={()=>open(r.file)}>
             <span>{r.source} · C4</span><b>{rubles(r.kopecks)}</b>
           </button>
         {/each}
       </div>
     {/if}
   {:else}
     <small>{card.lines?.slice(1).join(' · ')}</small>
   {/if}
 </section>
{/if}

<style>
 .report-answer{
   display:grid;flex:none;gap:7px;border-radius:15px;color:var(--ink);background:var(--surface);
   border:1px solid var(--line);padding:12px 15px;margin:4px 14px;overflow-wrap:anywhere;
   max-height:min(44vh,300px);overflow:auto;font-size:14px;line-height:1.4;min-width:0;
 }
 .row{display:flex;align-items:center;gap:8px;flex-wrap:wrap}
 .total{display:grid;flex:1;min-width:100px}
 small{color:var(--sub);font-size:12px}
 strong{color:var(--accent);font-size:18px;font-variant-numeric:tabular-nums}
 button{
   background:rgba(var(--v-rgb),.09);border:1px solid transparent;color:var(--accent);
   border-radius:9px;padding:6px 10px;cursor:pointer;font:inherit;font-weight:610;font-size:13px;
   display:flex;align-items:center;gap:8px;text-align:left;min-width:0
 }
 button:hover{border-color:var(--accent)}
 .origins{display:grid;gap:4px}
 .origins button{color:var(--ink);flex-wrap:wrap;justify-content:space-between}
</style>
