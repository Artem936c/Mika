<script lang="ts">
 import Icon from '../Icon.svelte';
 import type {Session} from './session.svelte';
 import {w} from './paper';
 import {range,replaceRange,movePage,turnArea,makePlan,unfilled,
   type Book,type Pick,type Review,type Picture,type Overlay,type Field,type Mapping} from './pdf';
 import SaveCopy from './SaveCopy.svelte';
 import PdfCanvas from './PdfCanvas.svelte';
 import {controls} from './redact';
 import PdfFields from './PdfFields.svelte';
 let {s,indices}:{s:Session;indices:number[]}=$props();
 const t=(key:string,params?:Record<string,string|number>)=>w('pdf.'+key,params);
 const request=<T,>(op:string,args:object={})=>s.run<T>('pdf',{pdf:{op,...args}});
 const name=(file:number)=>s.view?.files[file].name??'';
 const place=(p:Pick)=>name(p.file)+' · '+t('page',{n:p.page});
 const dimensions=(p:Mapping)=>Math.round(p.width)+' × '+Math.round(p.height)+' pt · '+p.turn+'°';
 const caption=(f:Field)=>f.options.find(o=>o.value===f.value)?.label??(f.value==='Off'?t('unknown'):f.value||'—');

 let slot=$state(0);
 const file=$derived(indices[slot]);
 let books=$state<Record<number,Book>>({});
 const book=$derived(books[file]);
 let order=$state('');
 const selected=$derived(book?range(order,book.pages.length):null);
 let pages=$state<Pick[]>([]);
 let active=$state(-1);
 const page=$derived(pages[active]);
 const src=$derived(page?books[page.file]:undefined);
 const size=$derived(src?.pages[page.page-1]);
 const shownWidth=$derived(size?(page.turn%180?size.height:size.width):1);
 const missing=$derived(unfilled(books,pages));
 let focused=$state(-1);
 const fields=$derived(src?.fields.flatMap((field,index)=>field.widgets.some(w=>w.page===page.page)?[{field,index}]:[])??[]);
 const fieldMarks=$derived(src?.fields[focused]?.widgets.filter(w=>w.page===page.page).map(w=>turnArea(w.area,page.turn))??[]);
 let labels=$state<Overlay[]>([]);
 let chosen=$state(-1);
 const label=$derived(labels[chosen]);
 const placed=$derived(labels.flatMap((item,index)=>item.file===page?.file&&item.page===page?.page?[{item,index}]:[]));
 const invalid=$derived(labels.some(o=>!o.value.trim()||o.area[2]<=0||o.area[3]<=0||
   o.area[0]+o.area[2]>1000||o.area[1]+o.area[3]>1000||o.size<6||o.size>48));
 const remaining=$derived(60-pages.filter(p=>p.file!==file).length);
 let image=$state.raw<Picture>();
 let result=$state.raw<Review>();
 let output=$state(0);
 let split=$state(false);
 let part=$state(0);
 let saved=$state(false);
 const separate=$derived(split&&pages.length>1);

 function selectFile(value:string){
   slot=Number(value);
   s.error='';
   const included=pages.filter(p=>p.file===file).map(p=>p.page);
   order=included.join(', ')||(book&&book.pages.length>1?'1-'+book.pages.length:'1')
 }
 async function load(){
   const data=await request<Book>('read',{file,review:s.scanReview});
   if(!data)return;
   books[file]=data;
   selectFile(String(slot))
 }
 async function show(index:number){
   active=index;image=undefined;
   chosen=placed[0]?.index??-1;
   focused=fields[0]?.index??-1;
   if(page)image=await request<Picture>('original',page)
 }
 function keep(picked:Pick[]){
   pages=picked;
   labels=labels.filter(o=>pages.some(p=>p.file===o.file&&p.page===o.page));
   if(pages.length<2)split=false
 }
 async function apply(){
   if(!selected||selected.length>remaining)return;
   keep(replaceRange(pages,file,selected));
   await show(pages.findIndex(p=>p.file===file))
 }
 function move(by:number){
   pages=movePage(pages,active,active+by);active+=by
 }
 async function rotate(){
   for(const {item} of placed)item.area=turnArea(item.area,90);
   pages[active].turn=(page.turn+90)%360;
   await show(active)
 }
 async function remove(){
   keep(pages.filter((_,i)=>i!==active));
   await show(Math.min(active,pages.length-1));
   selectFile(String(slot))
 }
 function clear(){
   keep([]);active=chosen=focused=-1;image=undefined;books={};order='';s.error=''
 }
 function change(n:number,value:string,cell?:number){
   if(!src)return;
   src.fields[n].value=value;src.fields[n].cell=cell;focused=n
 }
 function addLabel(){
   labels.push({file:page.file,page:page.page,value:'',area:[100,Math.min(120+placed.length*90,900),420,55],size:14});
   chosen=labels.length-1
 }
 function position(x:number,y:number){
   if(!label)return;
   const [, ,w,h]=label.area;
   labels[chosen].area=[Math.max(0,Math.min(x,1000-w)),Math.max(0,Math.min(y,1000-h)),w,h]
 }
 function setUnit(i:number,n:number){
   if(!label)return;
   const value=Number.isFinite(n)?Math.round(n*10):0;
   labels[chosen].area[i]=Math.max(0,Math.min(1000,value))
 }
 function setLabel(index:number,value:string,cell?:number){
   chosen=index;labels[index].value=value;labels[index].cell=cell
 }
 function dropLabel(index:number){
   labels.splice(index,1);chosen=placed[0]?.index??-1
 }
 async function present(n:number){
   if(!result||saved)return;
   output=n;image=undefined;
   image=await request<Picture>('page',{ticket:result.ticket,page:n+1})
 }
 async function preview(index=0){
   const selection=separate?[pages[index]]:pages;
   const data=makePlan(books,selection,labels);
   const copy=await request<Review>('preview',{...data,review:s.scanReview});
   if(copy){
     saved=false;result=copy;part=index;
     await present(0)
   }
 }
 async function edit(){
   if(await request<boolean>('edit')){
     result=undefined;saved=false;
     await show(active)
   }
 }
</script>

<div class="import-editor pdf">
 {#if result}
  <div class="import-summary" data-pdf-verified>
   <div>
     {#if separate}<small data-pdf-part>{t('part',{n:part+1,count:pages.length})}</small>{/if}
     <strong>{t('verified')}</strong>
   </div>
   <Icon name="circle-check" size={24}/>
  </div>
  <p>{t('checked')}</p>
  <div class="import-title"><h3>{t('mapping')}</h3><button data-pdf-edit disabled={s.busy} onclick={edit}>{t('edit')}</button></div>
  <nav aria-label={t('mapping')}>
    {#each result.pages as target,i}
      <button data-pdf-result-page={i} disabled={s.busy||saved} aria-pressed={output===i} onclick={()=>present(i)}>
        <img alt="" src={'data:image/png;base64,'+result.pictures[i].png}/>
        <span>{target.file+1} · {target.page} → {target.output}</span>
      </button>
    {/each}
  </nav>
  {@const target=result.pages[output]}
  <div class="import-recap"><span>{place(target)} → {t('target',{n:target.output})}</span><span>{dimensions(target)}</span></div>
  <div class="work" class:paired={result.fields.length>0||result.overlays.length>0}>
    {#if image}<PdfCanvas {image} result={true} width={target.width} busy={s.busy}/>{/if}
    <div class="summary">
      {#if result.fields.length}
        <section data-pdf-readback>
          <h3>{t('readback')}</h3>
          {#each result.fields as field}
            <div><small>{field.name} · {t('page',{n:field.widgets[0].page})}</small><b>{caption(field)}</b></div>
          {/each}
        </section>
      {/if}
      {#if result.overlays.length}
        <section data-pdf-overlays>
          <h3>{t('overlayReview',{count:result.overlays.length})}</h3>
          {#each result.overlays as o}
            <div><small>{t('page',{n:o.page})} · {o.area[0]/10}%, {o.area[1]/10}% · {o.size} pt</small><b>{o.value}</b></div>
          {/each}
        </section>
      {/if}
      {#if result.linked.length}
        <section data-pdf-linked>
          <h3>{t('linked')}</h3>
          {#each result.linked as item}
            <div><small>{name(item.file)} · {t('cell',{page:item.page,row:item.row,column:item.column})}</small>
              <b>{item.value}{item.compact?' → '+item.compact:''}</b></div>
          {/each}
        </section>
      {/if}
    </div>
  </div>
  <div class="paper-bottom">
    {#if image}
      {#key result.ticket}<SaveCopy {s} ticket={result.ticket} label={w('saveCopy')} onSaved={()=>saved=true}/>{/key}
    {/if}
    {#if image&&!saved&&!separate}
      <button data-pdf-redact disabled={s.busy} onclick={()=>result&&s.removeFromPdf(result.ticket,controls(result.linked))}>
        <Icon name="lock-keyhole"/>{w('redact.start')}
      </button>
    {/if}
    {#if saved&&separate&&part+1<pages.length}
      <button class="paper-primary" data-pdf-next disabled={s.busy} onclick={()=>preview(part+1)}>{t('next')}<Icon name="arrow-right"/></button>
    {/if}
  </div>
 {:else}
   <div class="import-controls">
     <label>{w('file')}
       <select data-pdf-file value={String(slot)} disabled={s.busy} onchange={e=>selectFile(e.currentTarget.value)}>
         {#each indices as i,n}<option value={String(n)}>{i+1} · {name(i)}</option>{/each}
       </select>
     </label>
     {#if !book}<button class="paper-primary" data-pdf-load disabled={s.busy} onclick={load}><Icon name="file"/>{t('open')}</button>{/if}
   </div>
   {#if book}
     <div class="import-recap">
       <span>{t('total',{count:book.pages.length})}</span>
       <span>{book.fields.length?t('fields',{count:book.fields.length}):t('noFields')}</span>
       {#if book.cells.length}<span>{t('verifiedCells',{count:book.cells.length})}</span>{/if}
     </div>
     <div class="import-controls">
       <label>{t('range')}
         <input data-pdf-range bind:value={order} maxlength="256" disabled={s.busy} aria-invalid={!selected||selected.length>remaining}/>
       </label>
       <button class="paper-primary" data-pdf-add disabled={!selected||selected.length>remaining||s.busy} onclick={apply}>
         <Icon name="plus"/>{pages.some(p=>p.file===file)?t('apply'):t('add')}
       </button>
     </div>
     <small class:paper-alert={!selected||selected.length>remaining}>{!selected||selected.length>remaining?t('rangeError'):t('tip')}</small>
   {:else}<p>{t('local')}</p>{/if}

   {#if pages.length&&page&&src&&size}
     <div class="import-title"><h3>{t('order',{count:pages.length})}</h3><button data-pdf-clear disabled={s.busy} onclick={clear}>{t('clear')}</button></div>
     <nav aria-label={t('order',{count:pages.length})}>
      {#each pages as p,i}
        {@const source=books[p.file]}
        <button data-pdf-page={i} title={place(p)} aria-pressed={active===i} class:missing={missing.includes(i)}
          disabled={s.busy} onclick={()=>show(i)}>
          <img alt="" style:transform={'rotate('+p.turn+'deg)'} src={'data:image/png;base64,'+source.pictures[p.page-1].png}/>
          <span>{i+1} · {p.file+1}/{p.page}</span>
          <small>{(source.pages[p.page-1].turn+p.turn)%360}°{missing.includes(i)?' · !':''}</small>
        </button>
      {/each}
     </nav>
     <div class="import-title">
       <h3>{place(page)}</h3>
       <div class="tools">
         <button data-pdf-move-up aria-label={t('before')} disabled={s.busy||active===0} onclick={()=>move(-1)}><Icon name="arrow-left"/></button>
         <button data-pdf-move-down aria-label={t('after')} disabled={s.busy||active===pages.length-1} onclick={()=>move(1)}><Icon name="arrow-right"/></button>
         <button data-pdf-rotate disabled={s.busy} onclick={rotate}><Icon name="refresh-cw"/>{t('rotate')}</button>
         <button disabled={s.busy} onclick={remove}><Icon name="trash"/>{t('remove')}</button>
       </div>
     </div>
     {#if fields.length}<small>{t('editTip')}</small>{/if}
     <div class="work paired">
       {#if image}
         <PdfCanvas {image} busy={s.busy} width={shownWidth} marks={label?[label.area]:fieldMarks}
           annotations={placed.map(o=>o.item)} position={label?position:undefined}/>
       {/if}
       {#if fields.length}
          {#key page.file+'-'+page.page}
           <PdfFields items={fields} busy={s.busy} cells={src.cells} {focused} {change} focus={n=>focused=n}/>
          {/key}
       {:else}
        <div class="labels">
          <h3>{t('overlayTitle')}</h3>
          <small>{t('overlayHelp')}</small>
          {#each placed as {item,index},i}
            <div class="row">
              <label>{t('text')} {i+1}
                <input data-pdf-label={i} value={item.value} disabled={s.busy} autocomplete="off" spellcheck="false" maxlength="512"
                  onfocus={()=>chosen=index} oninput={e=>setLabel(index,e.currentTarget.value)}/>
              </label>
              <button disabled={s.busy} aria-label={t('remove')+' '+(i+1)} onclick={()=>dropLabel(index)}><Icon name="trash"/></button>
            </div>
            {#if src.cells.length}
             <label>{t('fromScan')}
              <select value={item.cell===undefined?'':String(item.cell)} disabled={s.busy} onchange={e=>{
                const n=e.currentTarget.value;
                const cell=n?src?.cells[Number(n)]:undefined;
                setLabel(index,cell?.compact??cell?.value??item.value,cell?Number(n):undefined)
              }}>
               <option value="">{t('manual')}</option>
               {#each src.cells as cell,n}<option value={String(n)}>{cell.value}{cell.compact?' → '+cell.compact:''}</option>{/each}
              </select>
             </label>
            {/if}
          {/each}
          <button data-pdf-label-add disabled={s.busy||labels.length>=64} onclick={addLabel}><Icon name="plus"/>{t('newLabel')}</button>
          {#if label}
            <small>{t('overlayTip')}</small>
            <div class="coords">
              {#each ['left','top','width','height'] as key,n}
               <label>{t(key)}
                <input data-pdf-x={n===0?true:undefined} data-pdf-y={n===1?true:undefined}
                  type="number" min={n<2?0:0.1} max="100" step="0.1" value={label.area[n]/10} disabled={s.busy}
                  oninput={e=>setUnit(n,e.currentTarget.valueAsNumber)}/>
               </label>
              {/each}
              <label>{t('points')}
                <input type="number" min="6" max="48" step="1" value={label.size} disabled={s.busy}
                 oninput={e=>labels[chosen].size=Math.round(e.currentTarget.valueAsNumber||0)}/>
              </label>
            </div>
          {/if}
        </div>
       {/if}
     </div>
     {#if missing.length}
       <button data-pdf-required class="paper-alert" disabled={s.busy} onclick={()=>show(missing[0])}>{t('required',{n:missing[0]+1})}</button>
     {/if}
     {#if invalid}<small class="paper-alert">{t('invalid')}</small>{/if}
     <div class="paper-bottom">
       {#if pages.length>1}
         <label class="separate"><input data-pdf-split type="checkbox" bind:checked={split} disabled={s.busy}/>{t('split')}</label>
       {/if}
       <button data-pdf-preview class="paper-primary" disabled={!image||s.busy||!!missing.length||invalid} onclick={()=>preview()}>
        <Icon name="list-checks"/>{t('prepare')}
       </button>
     </div>
   {/if}
 {/if}
</div>
<style>
 .pdf nav{display:flex;gap:9px;overflow:auto;overscroll-behavior:contain;padding:2px 1px 6px}
 .pdf nav button{padding:8px;display:grid;min-width:90px;gap:5px;font-size:12px;scroll-margin-inline:10px}
 .pdf nav img{width:74px;height:74px;object-fit:contain}
 .pdf nav .missing small{color:var(--warning)}
 .tools,.labels .row{display:flex;gap:7px;align-items:flex-end;flex-wrap:wrap}
 .tools button,.pdf .import-title>button{padding:7px 10px;font-size:13px}
 .work,.labels,.summary,.summary section{display:grid;gap:11px;align-content:start;min-width:0}
 .work>*{min-width:0}
 .labels .row label{flex:1;min-width:100px}
 .labels button{align-self:end}
 .coords{display:grid;grid-template-columns:repeat(auto-fit,minmax(98px,1fr));gap:9px}
 .summary:empty{display:none}
 .summary section{padding:14px;border:1px solid var(--line);border-radius:14px}
 .summary section>div{display:grid;gap:2px;user-select:text}
 .summary b{font-size:15px}
 .pdf .separate{display:flex;gap:9px;align-items:center}
 .pdf .separate input{min-height:0;width:17px;height:17px;accent-color:var(--accent);margin:0}
 @container papers (min-width:875px){
   .work.paired{display:grid;grid-template-columns:minmax(0,1.12fr) minmax(0,1fr);align-items:start}
   .work.paired :global(.canvas){position:sticky;top:10px}
 }
</style>
