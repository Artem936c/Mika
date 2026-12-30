<script lang="ts">
 import {w} from './paper';
 import type {Session} from './session.svelte';
 import type {TextView,Charset,Detection,Revision} from './imports';
 import type {WordReview,Paragraph} from './author';
 import SaveCopy from './SaveCopy.svelte';
 import Minutes from './Minutes.svelte';
 import DocumentPreview from './DocumentPreview.svelte';
 import './word.css';
 let {s,indices}:{s:Session;indices:number[]}=$props();
 let slot=$state(0);
 const file=$derived(indices[slot]);
 const docx=$derived(/\.docx$/i.test(s.view?.files[file].name??''));
 let charset=$state<Charset>('utf8');
 let encoding=$state.raw<Detection>();
 let notes=$state.raw<TextView>();
 let paragraphs=$state.raw<Paragraph[]>();
 let index=$state(0);
 let after=$state('');
 const before=$derived(paragraphs?.find(p=>p.index===index)?.text??'');
 let revision=$state.raw<Revision>();
 let document=$state.raw<WordReview>();
 function clear(){
   s.error=after='';index=0;
   paragraphs=notes=encoding=revision=document=undefined
 }
 async function load(){
   clear();
   if(docx){
     paragraphs=await s.run<Paragraph[]>('word_sections',{file});
   }else{
     encoding=await s.run<Detection>('text_guess',{file});
     if(encoding)await scan(encoding.charset)
   }
 }
 async function scan(c:Charset){
   charset=c;
   notes=undefined;
   notes=await s.run<TextView>('text_view',{file,charset})
 }
 async function change(){
   revision=await s.run<Revision>('word_change',{file,patch:{index,before,after}})
 }
 async function back(){
   if(await s.run('discard'))revision=document=undefined
 }
</script>

<div class="import-editor">
 {#if !revision&&!document}
   <div class="import-controls">
     <label>{w('file')}
       <select disabled={s.busy} data-word-file value={String(slot)} onchange={e=>{clear();slot=Number(e.currentTarget.value)}}>
         {#each indices as i,n}<option value={String(n)}>{i+1} · {s.view?.files[i].name}</option>{/each}
       </select>
     </label>
     {#if encoding}
       <label>{w('encoding')}
         <select disabled={s.busy||encoding.options.length===1} value={charset} onchange={e=>scan(e.currentTarget.value as Charset)}>
           {#each encoding.options as id}<option value={id}>{w('charset.'+id)}</option>{/each}
         </select>
       </label>
     {:else if !paragraphs}
       <button class="paper-primary" data-word-read disabled={s.busy} onclick={load}>{w('load')}</button>
     {/if}
   </div>
   {#if (encoding?.options.length??0)>1}<small class="paper-alert">{w('chooseCharset')}</small>{/if}
 {/if}
 {#if notes}
    <Minutes {s} {file} {charset} {notes} bind:document/>
 {:else if paragraphs}
    {#if revision}
      <h3>{s.view?.files[file].name} · {w('paragraph')} {index}</h3>
      <div class="import-compare">
        <div><small>{w('before')}</small><p>{revision.before}</p></div>
        <div><small>{w('after')}</small><p data-word-after>{revision.after}</p></div>
      </div>
    {:else if paragraphs.length}
      <h3>{w('wordLabel')}</h3>
      <p>{w('wordIntro')}</p>
      <label>{w('paragraph')}
        <select data-word-target disabled={s.busy} value={String(index)}
          onchange={e=>{index=Number(e.currentTarget.value);after=before;s.error=''}}>
          <option value="0">{w('chooseSection')}</option>
          {#each paragraphs as p}<option value={String(p.index)}>{p.index} · {p.text.slice(0,110)}</option>{/each}
        </select>
      </label>
      {#if before}
        <label>{w('change')}
          <textarea data-word-edit rows="5" disabled={s.busy} maxlength="4000" bind:value={after}></textarea>
        </label>
        <button class="paper-primary" data-word-compare disabled={s.busy||!after.trim()||before===after} onclick={change}>{w('diff')}</button>
      {/if}
    {:else}
      <p>{w('wordEmpty')}</p>
    {/if}
 {:else}
   <h3>{w(docx?'wordLabel':'asMinutes')}</h3>
   <p>{w(docx?'wordIntro':'wordHint')}</p>
 {/if}
 {#if document}
    <DocumentPreview doc={document.outline}/>
 {/if}
 {#if document||revision}
    <div class="paper-bottom">
      <button data-word-back disabled={s.busy} onclick={back}>{w(revision?'continueEdit':'backToNotes')}</button>
      <SaveCopy {s} ticket={(document??revision)!.ticket} label={w('saveWord')}/>
    </div>
 {/if}
</div>
