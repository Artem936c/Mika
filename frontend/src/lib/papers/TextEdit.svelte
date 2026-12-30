<script lang="ts">
 import type {Session} from './session.svelte';
 import {w} from './paper';
 import {lines,type TextView,type Detection,type Charset,type Revision} from './imports';
 import SaveCopy from './SaveCopy.svelte';
 let {s,indices}:{s:Session;indices:number[]}=$props();
 let slot=$state(0);
 const file=$derived(indices[slot]);
 let guess=$state.raw<Detection>();
 let charset=$state<Charset>('utf8');
 let view=$state.raw<TextView>();
 let start=$state(0);
 let source=$state('');
 let replacement=$state('');
 let change=$state.raw<Revision>();
 function clear(){
   s.error='';source=replacement='';start=0;view=undefined;
 }
 async function load(reuse=false){
   clear();
   if(!reuse){
     guess=await s.run<Detection>('text_guess',{file});
     if(!guess)return;
     charset=guess.charset
   }
   view=await s.run<TextView>('text_view',{file,charset})
 }
 async function choose(at:number){
   start=at;source=replacement='';
   if(start)source=replacement=(await s.run<string>('text_content',{file,charset,start}))??'';
 }
 async function preview(){
   change=await s.run<Revision>('text_change',{file,charset,start,replacement})
 }
 async function revise(){
   if(await s.run('discard'))change=undefined
 }
</script>
<div class="import-editor">
 <div class="import-controls">
  <label>{w('file')}
    <select disabled={s.busy||!!change} bind:value={slot} onchange={()=>{clear();guess=undefined}}>
      {#each indices as i,n}<option value={n}>{i+1} · {s.view?.files[i].name}</option>{/each}
    </select>
  </label>
  {#if guess}
    <label>{w('encoding')}
      <select disabled={s.busy||!!change||guess.options.length===1} value={charset}
        onchange={e=>{charset=e.currentTarget.value as Charset;void load(true)}}>
       {#each guess.options as id}<option value={id}>{w('charset.'+id)}</option>{/each}
      </select>
    </label>
  {:else}
    <button class="paper-primary" data-text-read disabled={s.busy} onclick={()=>load()}>{w('load')}</button>
  {/if}
 </div>
 {#if (guess?.options.length??0)>1&&!change}<p class="paper-alert">{w('chooseCharset')}</p>{/if}
 {#if view}
   {#if !change}
     <p>{w(view.markdown?'sectionHint':'textIntro')}</p>
     <small>{w('sectionCount',{count:view.passages.length,locked:view.protected})}</small>
     {#if view.passages.length}
       <label>{w('section')}
        <select data-text-section disabled={s.busy} value={String(start)} onchange={e=>choose(Number(e.currentTarget.value))}>
          <option value="0">{w('chooseSection')}</option>
          {#each view.passages as p}
            <option value={String(p.start)}>{lines(p)} · {p.heading?p.heading+' / ':''}{p.sample}</option>
          {/each}
        </select>
       </label>
     {:else}<p>{w('emptyText')}</p>{/if}
     {#if source}
       <label>{w('change')}
         <textarea rows="5" data-text-change bind:value={replacement} maxlength="32768" disabled={s.busy}></textarea>
       </label>
       <button class="paper-primary" data-text-diff disabled={s.busy||!replacement.trim()||source===replacement} onclick={preview}>{w('diff')}</button>
     {/if}
   {:else}
     <h3>{w('section')} · {lines(view.passages.find(p=>p.start===start)!)}</h3>
     <div class="import-compare">
       <div><small>{w('before')}</small><p data-text-before>{change.before}</p></div>
       <div><small>{w('after')}</small><p data-text-after>{change.after}</p></div>
     </div>
     <div class="paper-bottom">
       <button data-text-again disabled={s.busy} onclick={revise}>{w('continueEdit')}</button>
       <SaveCopy {s} ticket={change.ticket} label={w('saveCopy')}/>
     </div>
   {/if}
 {:else if !guess}
   <p>{w(/\.txt$/i.test(s.view?.files[file].name??'')?'textIntro':'sectionHint')}</p>
 {/if}
</div>
