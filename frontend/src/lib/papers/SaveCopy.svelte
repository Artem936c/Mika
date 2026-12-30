<script lang="ts">
 import Icon from '../Icon.svelte';
 import type {Session} from './session.svelte';
 import {w,type Saved} from './paper';
 let {s,ticket,label,onSaved,savedLabel}:{s:Session;ticket:number;label:string;onSaved?:()=>void;savedLabel?:string}=$props();
 let saved=$state<Saved>();
 async function save(){
   saved=await s.run<Saved>('save_copy',{ticket});
   if(saved)onSaved?.()
 }
</script>
{#if saved}
  <div class="paper-success" data-copy-saved role="status"><Icon name="check"/>{savedLabel??w('saved')} · {saved.name}</div>
{:else}
  <div class="import-confirm">
    <small>{w('onlyCopy')}</small>
    <button class="paper-primary" disabled={s.busy} data-copy-save onclick={save}>{label}</button>
  </div>
{/if}
