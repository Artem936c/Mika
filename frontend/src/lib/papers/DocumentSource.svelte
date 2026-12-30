<script lang="ts">
 import {t} from '../i18n';
 import Icon from '../Icon.svelte';
 import {w,type Quote} from './paper';
 import type {Session} from './session.svelte';
 let {s,quote}:{s:Session;quote:Quote}=$props();
 const source=$derived(s.view?.files[quote.file]);
 let block=$state<HTMLElement>();
 $effect(()=>{
   if(quote&&block)block.scrollIntoView({block:'nearest'})
 })
</script>
{#if source}
 <section class="paper-quote" data-paper-quote bind:this={block} aria-live="polite">
   <header>
     <h3><Icon name="file-text"/>{w('fragment')}</h3>
     <button data-paper-hide onclick={()=>s.quote=null} title={w('hide')} aria-label={w('hide')}><Icon name="x"/></button>
   </header>
   <small>{quote.file+1} · {source.name} · {source.version}</small>
   <b>{quote.locator}</b>
   <blockquote>{quote.before?'…':''}{quote.text}{quote.after?'…':''}</blockquote>
   {#if quote.partial}<small class="paper-alert">{t('review.partial')}</small>{/if}
 </section>
{/if}
