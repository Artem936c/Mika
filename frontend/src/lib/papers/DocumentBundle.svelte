<script lang="ts">
 import {onMount,untrack} from 'svelte';
 import Icon from '../Icon.svelte';
 import {type Review,rubles,w} from './paper';
 import type {Session} from './session.svelte';
 import type {Bundle,Kind} from './bundle';
 import DocumentPreview from './DocumentPreview.svelte';
 import './bundle.css';
 import './word.css';

 let {s,bundle,review}:{s:Session;bundle:Bundle;review:Review}=$props();
 const correction=$derived(bundle.deck.correction);
 const peak=$derived(Math.max(1,...review.rows.map(r=>r.kopecks)));
 let opened=$state<Kind>(untrack(()=>bundle.deck.correction?'pptx':'xlsx'));
 let panel:HTMLElement;
 const headings:Record<Kind,string>={xlsx:'tableLocations',docx:'wordLocations',pptx:'slidesLocations',pdf:'pdfLocations'};
 onMount(()=>{panel.scrollIntoView({block:'start'})});
</script>

<section data-bundle bind:this={panel} aria-label={w('bundleTitle')}>
 <div class="bundle-title">
   <h2>{s.receipt?.folder??bundle.folder}</h2>
   <button data-bundle-back onclick={()=>s.discard()} disabled={s.busy}><Icon name="arrow-left" size={15}/>{w('returnBook')}</button>
 </div>
 {#if bundle.templates.length}
   <small>{w('template')} · {bundle.templates.join(' · ')}</small>
 {/if}
 {#if correction}
   <div class="paper-warn" role="alert">
     <h3><Icon name="alert"/>{w('bundleCover')}</h3>
     <div><span class="bundle-diff"><del>{correction.from}</del><Icon name="arrow-right"/><b>{correction.to}</b></span></div>
     <p>{w('fixDescription')}</p>
     <button class="paper-primary" data-bundle-fix disabled={s.busy} onclick={()=>s.fixBundle()}>{w('fixCover')}</button>
   </div>
 {:else if s.receipt}
   <div class="paper-success" role="status" data-bundle-done>
     <Icon name="circle-check"/>{w(s.receipt.reused?'bundleReused':'bundleSaved')} · {s.receipt.folder}
   </div>
   <div class="bundle-sources">
     <h3>{w('openOutput')}</h3>
     {#each bundle.documents as doc}
       <button data-bundle-open={doc.kind} disabled={s.busy} onclick={()=>s.openResult(doc.kind)}>
         {doc.name}<Icon name="arrow-right" size={14}/>
       </button>
     {/each}
     {#if s.opened}<small data-bundle-launched={s.opened} role="status">{w('requested')} · {s.opened.toUpperCase()}</small>{/if}
   </div>
 {:else}
   <div class="bundle-save">
     <div class="paper-safety" data-bundle-ready><Icon name="shield-check" size={19}/>{w('bundleReady')}</div>
     <button class="paper-primary" data-bundle-save disabled={s.busy} onclick={()=>s.publish(false)}>
       <Icon name="folder"/>{w('bundleSave')}
     </button>
   </div>
   {#if s.error==='bundle_conflict'}
     <div class="paper-warn" role="alert">
       <p>{w('err.bundle_conflict')}</p>
       <button data-bundle-another disabled={s.busy} onclick={()=>s.publish(true)}><Icon name="copy"/>{w('bundleCopy')}</button>
     </div>
   {:else}
     <small>{w('bundleLead')}</small>
   {/if}
 {/if}
 <div class="paper-counts">
   <div><small>{w('verifiedSum')}</small><strong>{rubles(bundle.kopecks)}</strong><code>{review.totals?.at} = {review.totals?.formula}</code></div>
   <div><small>{w('delta',{a:review.rows[0].region,b:review.rows[1].region})}</small><strong>{rubles(bundle.delta)}</strong><code>C3 − C4</code></div>
 </div>
 <div class="bundle-switch" role="group" aria-label={w('checkLocations')}>
   {#each bundle.documents as doc}
     <button data-bundle-file={doc.kind} class:conflict={!!correction&&doc.kind==='pptx'}
       aria-pressed={doc.kind===opened} disabled={s.busy} onclick={()=>{opened=doc.kind;s.quote=null}}>
       <b>{doc.kind.toUpperCase()}
        {#if !correction}<Icon name="check" size={13}/>{:else if doc.kind==='pptx'}<Icon name="alert" size={13}/>{/if}
       </b>
       <small>{doc.name}</small>
     </button>
   {/each}
 </div>
 {#if !correction}
   <p class="bundle-location">{w('checkLocations')} · {w(headings[opened],{n:review.rows.length+3})}</p>
 {/if}
 {#if opened==='xlsx'}
   <div class="paper-ledger">
     <table>
       <thead><tr><th>{w('region')}</th><th>{w('date')}</th><th>{w('amount')}</th></tr></thead>
       <tbody>
         {#each review.rows as row,i}
           <tr><th scope="row"><span>{i+3}</span>{row.region}</th>
             <td><button disabled={s.busy} onclick={()=>s.open(row.file,'B4')}>{row.date}</button></td>
             <td><button disabled={s.busy} onclick={()=>s.open(row.file,'C4')}>{rubles(row.kopecks)}</button></td>
           </tr>
         {/each}
       </tbody>
     </table>
   </div>
 {:else if opened==='pptx'}
   <div class="bundle-slides" data-bundle-slides>
     <section>
       <span>{w('slide',{n:1})} · {bundle.deck.theme}</span>
       <strong>{bundle.deck.cover}</strong>
       <div>{bundle.deck.comparison}</div>
       {#each review.rows as row}
         <div class="bundle-chart"><b>{row.region}</b>
           <i style:width={100*row.kopecks/peak+'%'}></i>
           <b>{rubles(row.kopecks)}</b>
         </div>
       {/each}
     </section>
     <p>{w('note')} · {bundle.deck.notes[0]}</p>
     <section class="word-page monthly">
       <div>{w('slide',{n:2})} · {bundle.deck.theme}</div>
       <div class="word-overflow">
         <table>
           <thead><tr>{#each bundle.deck.rows[0] as col}<th scope="col">{col}</th>{/each}</tr></thead>
           <tbody>{#each bundle.deck.rows.slice(1) as cells}<tr>{#each cells as cell}<td>{cell}</td>{/each}</tr>{/each}</tbody>
         </table>
       </div>
     </section>
     <p>{w('note')} · {bundle.deck.notes[1]}</p>
   </div>
 {:else}
   {#if opened==='pdf'}<p>{w('pdfExport')}</p>{/if}
   <DocumentPreview doc={bundle.outline}/>
 {/if}
 <div class="bundle-sources">
   <h3>{w('address')}</h3>
   {#each review.rows as row}
     <button data-bundle-source={row.file} disabled={s.busy} onclick={()=>s.open(row.file,'C4')}>
       {row.source} · C4
     </button>
   {/each}
 </div>
</section>
