<script lang="ts">
 import type {Picture,Area} from './pdf';
 import {rectangle,type Point,type Locations} from './redact';
 import {w} from './paper';
 import Icon from '../Icon.svelte';
 let {image,locations,manual=[],add,disabled,result=false}:{
   image:Picture;locations?:Locations;manual?:Area[];
   add?:(area:Area)=>void;disabled:boolean;result?:boolean
 }=$props();
 let zoom=$state(false);
 let start=$state<Point>();
 let draft=$state<Area|null>(null);
 let pointer=-1;
 const title=$derived(w(result?'redact.result':locations?'redact.draw':'pdf.original'));
 type DrawEvent=PointerEvent&{currentTarget:HTMLButtonElement};
 function begin(e:DrawEvent){
   if(!locations||!add||disabled||!e.isPrimary||e.button!==0)return;
   e.currentTarget.setPointerCapture(e.pointerId);
   pointer=e.pointerId;
   start=[e.clientX,e.clientY]
 }
 function move(e:DrawEvent){
   if(start&&pointer===e.pointerId)draft=rectangle(start,[e.clientX,e.clientY],e.currentTarget.getBoundingClientRect())
 }
 function clear(){
   pointer=-1;start=undefined;draft=null
 }
 function end(e:DrawEvent){
   if(pointer!==e.pointerId)return;
   move(e);
   if(draft&&!disabled)add?.(draft);
   clear()
 }
</script>
<div class="sheet">
  <div class="view">
    <button class="surface" data-redact-draw={locations?true:undefined} disabled={disabled||!locations}
      class:drawing={!!locations} class:zoom aria-label={title}
      style:width={zoom?image.width+'px':'min(100%,'+Math.max(280,545*image.width/image.height)+'px)'}
      onpointerdown={begin} onpointermove={move} onpointerup={end} onpointercancel={clear}
      onkeydown={e=>{if(e.key==='Escape')clear()}}
      onclick={e=>{if(e.detail===0&&locations)add?.([120,220,300,60])}}>
      <img src={'data:image/png;base64,'+image.png} alt={title} draggable="false" width={image.width} height={image.height}
        data-redact-result={result?true:undefined}/>
      {#if locations}
        {#each locations.areas as r}
          <span data-redact-mark aria-hidden="true"
            style:left={100*r.x/locations.width+'%'} style:top={100*r.y/locations.height+'%'}
            style:width={100*r.w/locations.width+'%'} style:height={100*r.h/locations.height+'%'}></span>
        {/each}
        {#each draft?[...manual,draft]:manual as [x,y,b,h]}
          <span data-redact-manual class="manual" aria-hidden="true" style:left={x/10+'%'} style:top={y/10+'%'}
            style:width={b/10+'%'} style:height={h/10+'%'}></span>
        {/each}
      {/if}
    </button>
  </div>
  <button class="zoom-button" disabled={disabled} aria-pressed={zoom} onclick={()=>zoom=!zoom}>
    <Icon name="search"/>{w(zoom?'scan.fit':'scan.zoom')}
  </button>
</div>
<style>
 .sheet{min-width:0;display:grid;justify-items:end;gap:8px;align-self:start}
 .view{width:100%;max-height:min(72vh,630px);overflow:auto;overscroll-behavior:contain;padding:9px;border-radius:13px;background:var(--soft);border:1px solid var(--line)}
 .view button.surface,.view button.surface:disabled{display:block;position:relative;margin:auto;padding:0;border:0;border-radius:4px;opacity:1;filter:none;cursor:default;overflow:hidden;background:white}
 .view button.surface.zoom{max-width:none}
 .view button.surface.drawing{cursor:crosshair;touch-action:none;user-select:none}
 .view img{display:block;width:100%;height:auto;pointer-events:none}
 .surface span{position:absolute;background:#e77c2940;box-shadow:inset 0 0 0 2px #ac5108;pointer-events:none}
 .surface .manual{background:#5442ca36;box-shadow:inset 0 0 0 2px #5841c8}
 .sheet .zoom-button{padding:5px 10px;font-size:13px}
</style>
