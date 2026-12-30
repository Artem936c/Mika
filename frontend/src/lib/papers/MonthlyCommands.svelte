<script lang="ts">
 import {onDestroy} from 'svelte';
 import Icon from '../Icon.svelte';
 import {template} from '../flows/create';
 import {call,studio} from '../flows/studio.svelte';
 import {sameVersion} from '../flows/starts';
 import type {Offer} from './monthly';
 import type {Session} from './session.svelte';
 import {w} from './paper';
 import {dateLocale} from '../i18n';

 let {s,commands,period}:{s:Session;commands:()=>void;period?:string}=$props();
 let offers=$state.raw<Offer[]|null>(null);
 let error=$state(''),loading=$state(false),alive=true;
 let occupied=$derived(studio.dirty||!!studio.input.trim()||!!studio.correction.trim()||
   studio.mic!=='idle'||studio.pane==='run'||!!Object.keys(studio.draft?.once??{}).length);
 let locked=$derived(s.busy||studio.busy||loading);
 onDestroy(()=>{alive=false});
 async function list(){
   if(locked)return;
   error='';
   if(offers){offers=null;return}
   loading=true;
   try{
     const choices=await call<Offer[]>('reports');
     if(alive)offers=choices
   }catch{if(alive)error='stale'}
   finally{loading=false}
 }
 async function edit(offer?:Offer){
   if(locked||!alive)return;
   if(occupied){error='occupied';return}
   loading=true;
   error='';
   try{
     if(offer){
       await studio.open(offer.version);
       const saved=studio.draft?.version;
       if(!alive||!saved||!sameVersion(saved,offer.version)||studio.error||occupied){error='stale';return}
       await studio.run();
       if(!alive||studio.pane!=='run'||!studio.expansion?.monthly){error='stale';return}
     }else{
       const flow=template('report');
       flow.params[0].preset=period?String(Number(period.slice(-2))):null;
       studio.create({via:'template',flow});
       if(studio.error){error='stale';return}
     }
     commands();
   }finally{loading=false}
 }
</script>

{#if period}
 <div class="monthly-new">
   <div><b>{w('repeat.create')}</b>
     <small>{w('repeat.keep',{month:new Date(period+'-01T12:00:00').toLocaleDateString(dateLocale(),{month:'long'})})}</small></div>
   <button data-paper-monthly-create disabled={locked} onclick={()=>edit()}><Icon name="plus" size={15}/>{w('repeat.edit')}</button>
 </div>
{:else}
 <button disabled={locked} data-paper-monthly aria-expanded={!!offers} onclick={list}><Icon name="refresh-cw" size={16}/>{w('repeat.title')}</button>
 {#if offers}
  <div class="monthly-list">
    <b>{w('repeat.choose')}</b>
    <small>{w('repeat.new')}</small>
    {#each offers as offer}
      <button disabled={locked} data-paper-monthly-open={offer.version.id} onclick={()=>edit(offer)}>
        {offer.name} · v{offer.version.revision}<Icon name="chevron-right" size={14}/>
      </button>
    {:else}<small>{w('repeat.none')}</small>{/each}
    <button data-paper-monthly-create disabled={locked} onclick={()=>edit()}><Icon name="plus" size={15}/>{w('repeat.create')}</button>
  </div>
 {/if}
{/if}
{#if error}<p role="alert" class="paper-alert">{w('repeat.'+error)}</p>{/if}

<style>
 .monthly-list,.monthly-new{padding:14px 16px;border:1px solid var(--line);border-radius:14px;margin:12px 0;background:var(--bg)}
 .monthly-new{display:flex;flex-wrap:wrap;align-items:center;gap:10px}
 .monthly-new>div{flex:1 1 260px}
 small{display:block;margin-top:5px;line-height:1.5}
 button{max-width:100%;overflow-wrap:anywhere;white-space:normal}
</style>
