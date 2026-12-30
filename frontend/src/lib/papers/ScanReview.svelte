<script lang="ts">
 import {tick} from 'svelte';
 import Icon from '../Icon.svelte';
 import type {Session} from './session.svelte';
 import {w} from './paper';
 import {hasQuestion,unresolved,type Pages,type Fragment,type Language} from './scan';
 import SaveCopy from './SaveCopy.svelte';
 let {s,indices}:{s:Session;indices:number[]}=$props();

 let slot=$state(0);
 const file=$derived(indices[slot]);
 let scan=$state.raw<Pages>();
 let at=$state<[number,number]>();
 let number=$state(1);
 let language=$state<Language|''>('');
 let turn=$state(0);
 let fragment=$state.raw<Fragment>();
 let value=$state('');
 let zoom=$state(false);
 let viewport=$state<HTMLDivElement>();
 let table=$state(false);
 let ticket=$state<number>();
 const page=$derived(scan?.pages[number-1]);
 const row=$derived(at?page?.rows[at[0]]:undefined);
 const cell=$derived(at?row?.cells[at[1]]:undefined);
 const read=$derived(scan?.pages.filter(p=>p.status==='read').length??0);
 const omitted=$derived(scan?scan.total-scan.pages.length:0);
 const questions=$derived(scan?.pages.filter(hasQuestion).length??0);
 const hasTable=$derived(scan?.pages.some(p=>p.rows.some(r=>r.cells.length>1)));
 const request=<T,>(op:string,args:object={})=>s.run<T>('scan',{scan:{op,...args}});
 const label=(key:string,params?:Record<string,string|number>)=>w('scan.'+key,params);

 function clear(){
   fragment=at=ticket=undefined;
   value='';zoom=false;s.error=''
 }
 async function switchFile(){
   clear();
   if(scan)await s.discard();
   scan=undefined;table=false;
 }
 async function start(){
   clear();
   scan=await request<Pages>('read',{file});
   if(scan?.pages.length)await openPage(1)
 }
 async function focus(target?:[number,number]){
   if(!scan||!page)return;
   clear();
   at=target;
   if(!page.width||!page.height)return;
   fragment=await request<Fragment>('fragment',{review:scan.review,page:number,at:target??null});
   if(target&&fragment){
     await tick();
     viewport?.scrollIntoView({block:'nearest'})
   }
 }
 async function openPage(index:number){
   number=index;
   turn=page?.turn??0;
   language=page?.language??'';
   await focus()
 }
 async function retry(){
   if(!scan||!page)return;
   clear();
   const next=await request<Pages>('retry',{review:scan.review,page:number,language:language||null,turn});
   if(next){scan=next;await openPage(number)}
 }
 async function confirm(){
   if(!scan||!fragment?.proof||!value.trim())return;
   const next=await request<Pages>('accept',{review:scan.review,proof:fragment.proof,value:value.trim()});
   if(next){
     scan=next;
     value='';
     fragment={...fragment,proof:null}
   }
 }
 async function prepare(){
   if(!scan?.ready)return;
   ticket=await request<number>('export',{review:scan.review,table})
 }
 async function magnify(){
   zoom=!zoom;
   await tick();
   if(!viewport||!fragment?.image.mark)return;
   const img=fragment.image;
   const mark=fragment.image.mark;
   viewport.scrollLeft=viewport.scrollWidth*(mark.x+mark.w/2)/img.width-viewport.clientWidth/2;
   viewport.scrollTop=viewport.scrollHeight*(mark.y+mark.h/2)/img.height-viewport.clientHeight/2
 }
</script>
<div class="import-editor scan">
 <div class="import-controls">
   <label>{w('file')}
     <select data-scan-file bind:value={slot} disabled={s.busy} onchange={switchFile}>
       {#each indices as i,n}<option value={n}>{i+1} · {s.view?.files[i].name}</option>{/each}
     </select>
   </label>
   {#if !scan}<button data-scan-read class="paper-primary" disabled={s.busy} onclick={start}><Icon name="scan"/>{label('read')}</button>{/if}
 </div>
 {#if !scan}
   <p>{label('local')}</p>
 {:else}
  <div class="import-summary">
    <div><small>{label('coverage')}</small><strong>{read} / {scan.total}</strong></div>
    {#if read<scan.total}
      <b data-scan-missing class="paper-alert">{label('missing',{n:scan.total-read})}</b>
    {:else if questions}
      <b class="paper-alert">{label('questions',{n:questions})}</b>
    {:else}
      <span class="paper-safety"><Icon name="circle-check"/>{label('checked')}</span>
    {/if}
  </div>
  {#if scan.signed}<p class="paper-alert">{label('signed')}</p>{/if}
  {#if omitted}<p class="paper-alert">{label('omitted',{from:scan.pages.length+1,to:scan.total})}</p>{/if}
  <nav aria-label={label('pages')}>
   {#each scan.pages as item}
     <button data-scan-page={item.number} aria-pressed={number===item.number}
       class:attention={hasQuestion(item)} disabled={s.busy}
       title={label('status.'+item.status)} aria-label={label('page',{n:item.number})+' · '+label('status.'+item.status)}
       onclick={()=>openPage(item.number)}>{item.number}{#if hasQuestion(item)}<i aria-hidden="true">!</i>{/if}</button>
   {/each}
  </nav>
  {#if page}
   <div class="import-title">
     <h3>{label('page',{n:page.number})}</h3>
     <small class:paper-alert={page.layer!=='verified'&&page.layer!=='none'}>{label('layer.'+page.layer)}</small>
   </div>
   {#if page.status==='no_language'}
     <p data-scan-no-language class="paper-alert">{label('status.no_language')}</p>
   {:else if page.status!=='read'}
     <p class="paper-alert">{label('status.'+page.status)}</p>
   {/if}
   <div class="import-controls">
      <label>{label('language')}
       <select data-scan-language disabled={s.busy} bind:value={language}>
         <option value="">{label('auto')}</option>
         {#each ['ru','en','profile'] as id}
           {@const installed=scan.installed.includes(id as Language)}
           {#if id!=='profile'||installed}
             <option disabled={!installed} value={id}>{label('language.'+id)}{installed?'':' · '+label('notInstalled')}</option>
           {/if}
         {/each}
       </select>
      </label>
      <label>{label('turn')}
        <select data-scan-turn bind:value={turn} disabled={s.busy}>
          {#each [0,90,180,270] as angle}<option value={angle}>{angle}°</option>{/each}
        </select>
      </label>
      <button data-scan-retry disabled={s.busy||!scan.installed.length} onclick={retry}>{label('retry')}</button>
   </div>
   {#if page.rows.some(r=>r.cells.some(c=>c.confirmed))}
     <small class="paper-alert" data-scan-retry-warning>{label('retryWarning')}</small>
   {/if}
   {#if page.skew}<small>{label('deskew',{angle:page.skew.toFixed(1)})}</small>{/if}
   {#if page.rows.length}
     <small>{label('pick')}</small>
     <div class="import-scroll cells">
       <table aria-label={label('review')}><tbody>
        {#each page.rows as item,r}
         <tr class:import-problem={item.shifted||item.invalid||item.check?.matches===false||item.cells.some(unresolved)} class:heading={item.header}>
          <th scope="row">{r+1}</th>
          {#each item.cells as entry,c}
            <td>
              <button data-scan-cell={r+'-'+c} disabled={s.busy} aria-pressed={at?.[0]===r&&at[1]===c}
               class:uncertain={unresolved(entry)} onclick={()=>focus([r,c])}>
                {entry.confirmed??entry.text}
                {#if unresolved(entry)}<span>?</span>{:else if entry.confirmed}<Icon name="check" size={14}/>{/if}
              </button>
            </td>
          {/each}
         </tr>
         {#if item.shifted||item.invalid||item.repeated||item.check?.matches===false}
           <tr><td colspan={item.cells.length+1}>
             {#if item.shifted}
               <small data-scan-shifted class="paper-alert">{label('shifted',{order:item.cells.map((_,i)=>i+1).join(' · '),columns:item.columns.map(c=>c===null?'?':c+1).join(' · ')})}</small>
             {:else if item.invalid}<small data-scan-invalid class="paper-alert">{label('invalid')}</small>
             {:else if item.repeated}<small>{label('repeat')}</small>
             {:else}<small class="paper-alert">{label('mismatch')}</small>{/if}
           </td></tr>
         {/if}
        {/each}
       </tbody></table>
     </div>
   {/if}
   {#if fragment}
     {@const img=fragment.image}
     <section class="source">
      <div class="import-title">
        <h3>{cell?label('source'):label('overview')}</h3>
        <div>
         {#if cell}<button disabled={s.busy} onclick={()=>focus()}>{label('overview')}</button>{/if}
         <button data-scan-zoom aria-pressed={zoom} onclick={magnify}><Icon name="search" size={14}/>{zoom?label('fit'):label('zoom')}</button>
        </div>
      </div>
      <div class="viewport" class:detail={cell} bind:this={viewport}>
        <div class:zoom>
         <img data-scan-crop alt={cell?label('source'):label('overview')} src={'data:image/png;base64,'+img.png} width={img.width} height={img.height}/>
         {#if img.mark}
          <span data-scan-mark style:left={100*img.mark.x/img.width+'%'} style:top={100*img.mark.y/img.height+'%'}
            style:width={100*img.mark.w/img.width+'%'} style:height={100*img.mark.h/img.height+'%'}></span>
         {/if}
        </div>
      </div>
      {#if cell&&row&&at}
        {@const original=cell.original}
        <small>{label('location',{page:number,row:at[0]+1,col:at[1]+1})} · {original.x}, {original.y} · {original.w} × {original.h} px</small>
        <div class="compare">
          <div><small>{label('original')}</small><b data-scan-original>{cell.text}</b></div>
          {#if cell.suggestion}<div><small>{label('possible')}</small><b>{cell.suggestion}</b></div>{/if}
          {#if fragment.reread}<div><small>{label('second')}</small><b>{fragment.reread}</b></div>{/if}
        </div>
        {#if row.check}
         <div data-scan-arithmetic class="arithmetic">
            <span>{row.check.quantity} × {row.check.price} = {row.check.expected}</span>
            {#if row.check.matches===true}<span class="paper-safety" data-scan-verified><Icon name="check"/>{label('agrees')}</span>
            {:else}<small class="paper-alert">{row.check.matches===false?label('mismatch'):label('verify')}</small>{/if}
         </div>
        {/if}
        {#if cell.confirmed}<p class="paper-safety">{label('accepted')} · {cell.confirmed}</p>{/if}
        {#if fragment.proof}
         <form class="import-controls" onsubmit={e=>{e.preventDefault();void confirm()}}>
          <label>{label('value')}
            <input autocomplete="off" spellcheck="false" data-scan-value maxlength="120" bind:value disabled={s.busy}/>
          </label>
          <button data-scan-confirm disabled={!value.trim()||s.busy} class="paper-primary">{label('confirm')}</button>
         </form>
         <small>{label('unclear')}</small>
        {/if}
      {/if}
     </section>
   {/if}
   {#if page.text}
    <details><summary>{label('raw')}</summary><blockquote>{page.text}</blockquote></details>
   {/if}
  {/if}
  <div class="paper-bottom">
   {#if !ticket&&scan.ready&&s.view?.files.some(f=>f.kind==='pdf')&&scan.pages.some(p=>p.rows.some(r=>!r.header&&r.cells.some(c=>c.confirmed)))}
     <button data-scan-transfer disabled={s.busy} onclick={()=>scan&&s.transferScan(scan.review)}><Icon name="copy"/>{w('pdf.transfer')}</button>
   {/if}
   {#if ticket}
    <div data-scan-ready>{#key ticket}<SaveCopy {s} {ticket} label={w('saveCopy')}/>{/key}</div>
   {:else}
    <div class="import-controls">
      <label>{label('format')}
        <select data-scan-format bind:value={table} disabled={s.busy}>
         <option value={false}>{label('text')}</option>
         <option value={true} disabled={!hasTable}>{label('table')}</option>
        </select>
      </label>
      <button data-scan-export disabled={s.busy||!scan.ready||(table&&!hasTable)} class="paper-primary" onclick={prepare}>{label('prepare')}</button>
    </div>
    <small>{!scan.ready?label('blocked'):table?label('csvNote'):label('copyNote')}</small>
   {/if}
  </div>
 {/if}
</div>
<style>
 .scan nav,.source .import-title>div,.compare,.arithmetic{display:flex;gap:7px;align-items:center;flex-wrap:wrap}
 .scan nav{max-height:105px;overflow:auto}
 .scan nav button{min-width:38px;padding:7px 10px;font-variant-numeric:tabular-nums}
 .attention i,.uncertain span{font-style:normal;font-weight:800;color:var(--warning)}
 .scan .cells{max-height:min(31vh,365px)}
 .scan .cells td,.scan .cells th{padding:4px;min-width:auto;vertical-align:middle}
 .scan .cells th:first-child{padding:7px 9px;min-width:32px;width:32px}
 .heading{background:var(--soft)}
 .scan .cells td button{background:transparent;border-color:transparent;padding:5px 8px;text-align:left;font-weight:570;max-width:260px;white-space:pre-wrap;overflow-wrap:anywhere}
 .scan .cells td button.uncertain{background:color-mix(in srgb,var(--warning) 14%,transparent);color:var(--warning);font-weight:720}
 .scan .cells td button[aria-pressed=true]{border-color:var(--accent);color:var(--accent);background:var(--glow)}
 .scan .cells td small{padding:4px 9px}
 .source{display:grid;gap:10px;padding:14px;background:var(--soft);border:1px solid var(--line);border-radius:14px}
 .source>*{min-width:0}
 .source .import-title button{padding:6px 9px;font-size:12px}
 .viewport{overflow:auto;overscroll-behavior:contain;max-height:36vh;min-width:0;border-radius:8px;background:var(--soft);border:1px solid var(--line)}
 .viewport>div{position:relative;width:min(100%,390px);margin:auto}
 .viewport.detail>div{width:100%}
 .viewport>div.zoom{width:180%}
 .viewport img{display:block;width:100%;height:auto;user-select:none}
 [data-scan-mark]{position:absolute;outline:2px solid #7e4bcb;outline-offset:3px;border-radius:2px}
 .compare,.arithmetic{justify-content:space-between}
 .compare>div{flex:1 1 140px}
 .compare b{display:block;font-size:17px;color:var(--ink);user-select:text}
 .arithmetic{font-size:14px;font-weight:660;font-variant-numeric:tabular-nums}
 .scan details{font-size:13px;color:var(--sub)}
 .scan blockquote{user-select:text;white-space:pre-wrap;max-height:240px;overflow:auto;padding-top:10px;color:var(--ink)}
 .scan .paper-bottom .import-controls{flex:1 1 350px}
</style>
