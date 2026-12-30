<script lang="ts">
 import {onMount} from 'svelte';
 import type {Session} from './session.svelte';
 import type {Area,Picture} from './pdf';
 import {canVerify,phrases,type Checked,type Extra,type Proposal,type Summary} from './redact';
 import {w} from './paper';
 import Icon from '../Icon.svelte';
 import RedactionSheet from './RedactionSheet.svelte';
 import RemovalResult from './RemovalResult.svelte';
 let {s,indices}:{s:Session;indices:number[]}=$props();
 const t=(key:string,params?:Record<string,string|number>)=>w('redact.'+key,params);
 const number=(n:number)=>w('pdf.page',{n});
 const request=<T,>(op:string,args:object={})=>s.run<T>('redact',{redact:{op,...args}});
 let file=$state(0);
 let draft=$state(false);
 let opened=$state.raw<Summary>();
 let page=$state(1);
 let image=$state.raw<Picture>();
 let search=$state('');
 let keep=$state('');
 const privateValues=$derived(phrases(search));
 const retained=$derived(phrases(keep));
 let proposal=$state.raw<Proposal>();
 let editing=$state(true);
 const locations=$derived(editing?undefined:proposal?.pages[page-1]);
 let target=$state(0);
 let added=$state<Extra[]>([]);
 const current=$derived(added.flatMap((item,i)=>item.page===page?[{item,i}]:[]));
 let seen=$state<boolean[]>([]);
 let verifying=$state(false);
 let checked=$state.raw<Checked>();
 let blocked=$state(false);
 const ready=$derived(proposal&&!editing&&canVerify(proposal,seen,added));

 async function reset(){
   if(!await s.discard())return;
   search=keep='';target=0;page=1;editing=true;
   checked=opened=image=proposal=undefined;
   added=[];seen=[];draft=blocked=false
 }
 async function read(from?:{ticket:number;keep:string[]}){
   const source=from?{kind:'draft',ticket:from.ticket}:{kind:'file',file:indices[file]};
   const data=await request<Summary>('read',{source});
   if(!data)return;
   draft=!!from;
   opened=data;
   const numbers=data.hints.filter(h=>h.retain&&/^\d[\d .,]*$/.test(h.value)).map(h=>h.value);
   keep=[...new Set(from?.keep.length?from.keep:numbers)].slice(0,8).join('\n');
   await show(1)
 }
 async function show(n:number){
   if(!opened)return;
   page=n;image=undefined;
   image=await request<Picture>('page',{review:opened.review,page:n,plan:proposal?.id??null})
 }
 function append(value:string,retain:boolean){
   const list=(retain?keep:search).split('\n').filter(Boolean);
   if(!list.includes(value))list.push(value);
   if(retain)keep=list.join('\n');else search=list.join('\n')
 }
 async function find(){
   if(!opened||!privateValues?.length||!retained)return;
   proposal=undefined;
   const data=await request<Proposal>('find',{review:opened.review,remove:privateValues,keep:retained});
   if(!data)return;
   added=[];seen=data.pages.map(()=>false);
   proposal=data;editing=false;blocked=false;
   target=data.missing[0]??0;
   await show(1)
 }
 function add(area:Area){
   if(added.length>=128||!locations||!image)return;
   added.push({page,target,area});
   invalidate()
 }
 function invalidate(){
   seen[page-1]=false;blocked=false;s.error=''
 }
 function setUnit(i:number,n:number,value:number){
   added[i].area[n]=Number.isFinite(value)?Math.max(0,Math.min(1000,Math.round(value*10))):0;
   invalidate()
 }
 async function verify(){
   if(!ready||!proposal||!image)return;
   verifying=true;blocked=false;
   const response=await request<Checked>('verify',{plan:proposal.id,extra:$state.snapshot(added)});
   verifying=false;
   if(!response){blocked=!!s.error;return}
   // Only the verified copy can enter the recipient preview.
   opened=proposal=image=undefined;
   added=[];seen=[];search=keep='';target=0;
   checked=response
 }
 onMount(()=>{
   const from=s.takeRemoval();
   if(from)void read(from)
 });
</script>
<div class="import-editor removal">
 {#if checked}
   <RemovalResult {s} {checked} {reset}/>
 {:else}
   <div class="import-title">
     <h3>{t('title')}</h3>
     {#if opened}<button disabled={s.busy} onclick={reset}>{t('change')}</button>{/if}
   </div>
   {#if !opened}
     <p>{t('local')}</p>
     <div class="import-controls">
       <label>{w('file')}
         <select data-redact-file bind:value={file} disabled={s.busy}>
           {#each indices as id,i}<option value={i}>{id+1} · {s.view?.files[id].name}</option>{/each}
         </select>
       </label>
       <button class="paper-primary" data-redact-open disabled={s.busy} onclick={()=>read()}><Icon name="scan-eye"/>{t('open')}</button>
     </div>
     <small>{t('loss')}</small>
   {:else}
    <div class="import-recap">
      {#if draft}<span data-redact-draft>{t('draft')}</span>
      {:else}<span>{s.view?.files[indices[file]].name}</span>{/if}
      <span>{w('pdf.total',{count:opened.pages})}</span>
    </div>
    <p>{editing?t('loss'):t('instructions')}</p>
    <nav aria-label={t('areas')}>
      {#each Array(opened.pages) as _,i}
        <button data-redact-page={i+1} aria-pressed={page===i+1} disabled={s.busy} onclick={()=>show(i+1)}>
          {i+1}{#if !editing&&seen[i]}<Icon name="check" size={14}/>{/if}
        </button>
      {/each}
    </nav>
    <div class="work">
     <div class="picture">
      {#if image}
       <RedactionSheet {image} {locations} manual={current.map(({item})=>item.area)} {add} disabled={s.busy}/>
      {/if}
     </div>
     {#if editing}
      <section>
        <label>{t('choose')}
         <textarea rows="2" maxlength="2200" disabled={s.busy} spellcheck="false" autocomplete="off"
           data-redact-remove bind:value={search} aria-invalid={!privateValues}></textarea>
        </label>
        <small>{t('lines')}</small>
        {#if opened.hints.length}
          <h3>{t('hints')}</h3>
          <div class="hints">
            {#each opened.hints as hint}
              <button disabled={s.busy} data-redact-word={!hint.retain?true:undefined}
                onclick={()=>append(hint.value,hint.retain)} aria-pressed={!!(hint.retain?retained:privateValues)?.includes(hint.value)}>
               <small>{hint.retain?t('keep'):t(hint.kind)} · {number(hint.page)}{hint.field?' · '+hint.field:''}</small>
               <b>{hint.value}</b>
              </button>
            {/each}
          </div>
        {/if}
        <label>{t('keep')}
          <textarea rows="2" maxlength="2200" disabled={s.busy} spellcheck="false" autocomplete="off"
            data-redact-keep bind:value={keep} aria-invalid={!retained}></textarea>
        </label>
        <small>{t('keepTip')}</small>
        {#if !retained||!privateValues}<small class="paper-alert">{t('listError')}</small>{/if}
        <button class="paper-primary" data-redact-find disabled={s.busy||!retained||!privateValues?.length} onclick={find}>
          <Icon name="search"/>{t('find')}
        </button>
      </section>
     {:else if locations&&proposal}
      <section>
        <div class="import-title">
         <h3>{t('areas')}</h3>
         <button disabled={s.busy} onclick={()=>{editing=true;blocked=false;s.error='';added=[];seen=[]}}>{t('back')}</button>
        </div>
        <div class="import-recap">
          {#each ['text','field','image'] as key}
            {#if locations[key as 'text'|'image'|'field']}<span>{t(key)}</span>{/if}
          {/each}
        </div>
        <p>{locations.areas.length||current.length?t('count',{count:locations.areas.length+current.length}):t('empty')}</p>
        {#if locations.uncertain}<small class="paper-alert" data-redact-uncertain>{t('uncertain')}</small>{/if}
        <small>{t('draw')}</small>
        {#each proposal.missing as i}
         {#if !added.some(item=>item.target===i)}<small class="paper-alert">{t('missing',{n:i+1})}</small>{/if}
        {/each}
        {#if privateValues&&privateValues.length>1}
          <label>{t('target')}
            <select bind:value={target} disabled={s.busy}>
              {#each privateValues as value,i}<option value={i}>{i+1} · {value}</option>{/each}
            </select>
          </label>
        {/if}
        <button data-redact-add disabled={s.busy||!image||added.length>=128} onclick={()=>add([120,220,300,60])}><Icon name="plus"/>{t('add')}</button>
        {#each current as {item,i},k}
         <div class="import-title">
           <b>{t('manual',{n:k+1})} · {privateValues?.[item.target]}</b>
           <button data-redact-drop aria-label={w('pdf.remove')+' '+(k+1)} disabled={s.busy} onclick={()=>{added.splice(i,1);invalidate()}}><Icon name="trash"/></button>
         </div>
         <div class="coords">
          {#each ['left','top','width','height'] as key,n}
           <label>{w('pdf.'+key)}
            <input type="number" min={n<2?0:0.1} max="100" step="0.1" disabled={s.busy} value={item.area[n]/10}
              oninput={e=>setUnit(i,n,e.currentTarget.valueAsNumber)}/>
           </label>
          {/each}
         </div>
        {/each}
        <label class="ack"><input data-redact-ack type="checkbox" disabled={s.busy||!image} bind:checked={seen[page-1]}/>{t('ack')}</label>
        <small>{t('confirmed',{n:seen.filter(Boolean).length,count:opened.pages})}</small>
        {#if blocked&&s.error}
          <div class="paper-alert" role="alert" data-redact-blocked>
            <strong>{t('blocked')}</strong>
            <p>{w('err.'+s.error)}</p>
          </div>
        {/if}
        {#if verifying}<small role="status">{t('wait')}</small>{/if}
        <button data-redact-verify class="paper-primary" disabled={s.busy||!image||!ready} onclick={verify}>
          <Icon name="list-checks"/>{t('verify')}
        </button>
      </section>
     {/if}
    </div>
   {/if}
 {/if}
 {#if s.error&&!blocked}<p class="paper-alert" role="alert">{w('err.'+s.error)}</p>{/if}
</div>
<style>
 .work,section,.coords{display:grid;gap:11px;min-width:0;align-content:start}
 .picture{min-width:0}
 .removal textarea{min-height:4em;line-height:1.3}
 .removal nav,.hints{display:flex;flex-wrap:wrap;gap:7px}
 .hints{max-height:186px;overflow:auto;padding:2px}
 .hints button{display:grid;gap:3px;justify-content:start;text-align:left;padding:7px 10px;max-width:100%;font-size:13px}
 .hints b{max-width:100%;overflow-wrap:anywhere}
 .removal label.ack{display:flex;align-items:center;gap:9px;padding:10px;border-radius:10px;background:var(--soft);font-size:14px}
 .ack input[type=checkbox]{width:17px;height:17px;flex-shrink:0;accent-color:var(--accent)}
 .coords{grid-template-columns:repeat(2,minmax(0,1fr))}
 .removal .import-title button{font-size:13px;padding:7px 10px}
 @container papers (min-width:780px){
   .work{grid-template-columns:minmax(0,1.3fr) minmax(300px,1fr);gap:22px}
   .picture{position:sticky;top:10px}
 }
</style>
