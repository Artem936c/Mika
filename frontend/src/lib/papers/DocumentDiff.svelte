<script lang="ts">
 import {w} from './paper';
 import type {Session} from './session.svelte';
 import {others,result,type Comparison,type Format,type Copy} from './versions';
 import SaveCopy from './SaveCopy.svelte';
 import Icon from '../Icon.svelte';

 let {s,indices}:{s:Session;indices:number[]}=$props();
 const files=$derived(s.view?.files??[]);
 let left=$state(0),right=$state(0);
 const base=$derived(indices[left]);
 const candidates=$derived(others(files,base));
 const other=$derived(candidates[right]);
 let diff=$state.raw<Comparison>();
 let take=$state<number[]>([]);
 let proof=$state.raw<Copy>();
 const items=$derived(diff?.changes.items??[]);
 const target=$derived(diff?.extension==='docx'?'paragraph':'line');
 const choices=$derived(result(items,proof?.taken??take));
 const words=$derived(new Map(choices.flatMap(row=>typeof row.value==='string'?[[row.index,row.value] as const]:[])));
 const field=(i:number)=>w('compare.'+target,{n:i});
 const label=(i:number)=>(i+1)+' · '+files[i].name+' · '+files[i].version;
 function properties(value:Format){
   const labels:string[]=[];
   for(const prop of ['bold','italic','underline'] as const){
     if(value[prop]!==null)labels.push(w('compare.'+prop+(value[prop]?'':'Off')))
   }
   if(value.half_points!==null)labels.push(w('compare.size',{n:value.half_points/2}));
   return labels.join(' · ')||w('compare.normal')
 }
 async function select(side:'base'|'other',value:number){
   if(s.busy)return;
   diff=proof=undefined;
   take=[];
   if(side==='base'){left=value;right=0}
   else right=value;
   await s.discard()
 }
 async function inspect(){
   if(s.busy||base===undefined||other===undefined)return;
   diff=proof=undefined;
   take=[];
   diff=await s.run<Comparison>('compare',{base,other})
 }
 async function prepare(){
   if(!diff||!take.length||s.busy)return;
   const copy=await s.run<Copy>('compare_copy',{review:diff.review,take:[...take]});
   if(!copy)return;
   if(copy.taken.length!==take.length||copy.taken.some((v,i)=>take[i]!==v)){
     await s.discard();
     diff=undefined;
     s.error='compare_check';
     return
   }
   proof=copy
 }
</script>

<div class="import-editor" data-comparison>
  <h3>{w('compare.title')}</h3>
  <p>{w('compare.help')}</p>
  <div class="import-controls">
    <label>{w('compare.base')}
      <select data-version-base value={left} disabled={s.busy} onchange={e=>select('base',Number(e.currentTarget.value))}>
        {#each indices as i,j}<option value={j}>{label(i)}</option>{/each}
      </select>
    </label>
    <label>{w('compare.other')}
      <select data-version-other value={right} disabled={s.busy} onchange={e=>select('other',Number(e.currentTarget.value))}>
        {#each candidates as i,j}<option value={j}>{label(i)}</option>{/each}
      </select>
    </label>
  </div>
  <button class:paper-primary={!diff} data-version-read disabled={s.busy||other===undefined} onclick={inspect}>
    <Icon name="copy"/>{w(diff?'compare.restart':'compare.read')}
  </button>
  {#if diff}
    <div class="import-recap" data-version-count>
      <span>{w('compare.compared',{n:diff.changes.compared})}</span>
      <span>{w('compare.count',{n:items.length})}</span>
      <span>{w('compare.selected',{n:take.length})}</span>
    </div>
    {#if diff.changes.retained}<p class="paper-alert" data-version-retained>{w('compare.retained')}</p>{/if}
    {#if proof}
      <h3 data-version-checked>{w('compare.checked')}</h3>
      {#each choices as row,i}
        <div class="decision" data-version-result={i}>
          <small>{field(row.index)} · {w(row.accepted?'compare.taken':'compare.kept')}</small>
          <p>{typeof row.value==='string'?row.value:properties(row.value)}</p>
        </div>
      {/each}
      {#key proof.ticket}
        <SaveCopy {s} ticket={proof.ticket} label={w('compare.save',{ext:diff.extension.toUpperCase()})}/>
      {/key}
    {:else if items.length}
      <p>{w('compare.choice')}</p>
      {#each items as item,i}
        <section class="version-item" data-version-item={i}>
          <div class="import-title">
            <strong>{field(item.index)} · {w('compare.'+item.kind)}</strong>
            <small>{w(take.includes(i)?'compare.taken':'compare.kept')}</small>
          </div>
          {#if item.kind==='style'}
            <p>{words.get(item.index)??item.words}</p>
          {:else if item.previous}
            <small>{w('compare.previous')} · {item.previous}</small>
          {/if}
          <div class="import-compare">
            {#each ['before','after'] as side,j}
              {@const value=side==='before'?item.before:item.after}
              <div class:chosen={take.includes(i)===!!j}>
                <small>{w('compare.'+side)}</small>
                <p>{typeof value==='string'?value:properties(value)}</p>
              </div>
            {/each}
          </div>
          {#if item.kind==='text'}
            {#each ['numbers','dates'] as field}
              {@const values=field==='dates'?item.dates:item.numbers}
              {#if values}
                <div class="figures" data-version-facts={field}>
                  <small>{w('compare.'+field)}</small>
                  <span>{values.before.join(' · ')||'—'}</span>
                  <span aria-hidden="true">→</span>
                  <b>{values.after.join(' · ')||'—'}</b>
                </div>
              {/if}
            {/each}
          {/if}
          <button data-version-take={i} disabled={s.busy} aria-pressed={take.includes(i)}
            onclick={()=>take=take.includes(i)?take.filter(v=>v!==i):[...take,i]}>
            {#if take.includes(i)}<Icon name="check"/>{/if}
            {w(take.includes(i)?'compare.undo':'compare.take')}
          </button>
        </section>
      {/each}
      <button class="paper-primary" data-version-prepare disabled={s.busy||!take.length} onclick={prepare}>
        {w('compare.prepare',{n:take.length})}
      </button>
    {:else}
      <p role="status">{w('compare.same')}</p>
    {/if}
  {/if}
</div>

<style>
 .version-item,.decision{display:grid;gap:10px;border-top:1px solid var(--line);padding-top:14px;min-width:0}
 .version-item button{justify-self:start}
 .version-item .import-compare>div{background:var(--soft);border:1px solid transparent}
 .version-item .import-compare>.chosen{border-color:color-mix(in srgb,var(--accent) 35%,transparent);background:var(--glow)}
 .decision p{white-space:pre-wrap}
 .figures{display:flex;flex-wrap:wrap;align-items:baseline;gap:8px;font-variant-numeric:tabular-nums}
 .figures b{color:var(--accent)}
 [data-comparison] .import-controls label{flex:1 1 220px}
 [data-comparison] .import-controls select{width:100%}
</style>
