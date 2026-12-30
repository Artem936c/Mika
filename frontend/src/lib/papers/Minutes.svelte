<script lang="ts">
 import {w} from './paper';
 import type {Session} from './session.svelte';
 import {lines,type TextView,type Charset} from './imports';
 import type {WordReview,Role} from './author';
 let {s,file,charset,notes,document=$bindable()}:
   {s:Session;file:number;charset:Charset;notes:TextView;document?:WordReview}=$props();
 let title=$state('');
 let selection=$state<Record<number,Role|undefined>>({});
 const size=7;
 let page=$state(0);
 const pages=$derived(Math.ceil(notes.passages.length/size));
 const choices=$derived(Object.entries(selection).filter(([,role])=>!!role).map(([k,role])=>({line:Number(k),role})));
 const selected=$derived(choices.length);
 async function preview(){
   document=await s.run<WordReview>('minutes',{file,charset,title:title.trim(),choices:$state.snapshot(choices)})
 }
</script>

{#if !document}
 {#if !notes.passages.length}
   <p>{w('emptyText')}</p>
 {:else}
   <h3>{w('asMinutes')}</h3>
   <p>{w('minutesLead')}</p>
   <label>{w('meetingTitle')}<input data-minutes-title disabled={s.busy} maxlength="70" bind:value={title}/></label>
   <div class="minutes-list">
     {#each notes.passages.slice(page*size,(page+1)*size) as n (n.start)}
       <div class:selected={!!selection[n.start]}>
          <small>{lines(n)}</small>
          <div>{#if n.heading}<small>{n.heading}</small>{/if}{n.sample}</div>
          <select aria-label={w('includeLine',{line:n.start})} data-minutes-line={n.start}
            value={selection[n.start]??''} disabled={s.busy||selected>=12&&!selection[n.start]}
            onchange={e=>selection[n.start]=(e.currentTarget.value||undefined) as Role|undefined}>
            <option value="">{w('role.skip')}</option>
            {#each ['decision','proposal','question','information'] as role}
              <option value={role}>{w('role.'+role)}</option>
            {/each}
          </select>
       </div>
     {/each}
   </div>
   {#if pages>1}
      <div class="import-title">
        <button disabled={!page||s.busy} onclick={()=>page--}>{w('previous')}</button>
        <small>{page+1} / {pages}</small>
        <button disabled={page>=pages-1||s.busy} onclick={()=>page++}>{w('next')}</button>
      </div>
   {/if}
   <div class="paper-bottom">
     <small>{w('selectedLines',{n:selected})}</small>
     <button class="paper-primary" data-minutes-preview disabled={s.busy||!title.trim()||!selected} onclick={preview}>{w('reviewMinutes')}</button>
   </div>
 {/if}
{/if}
