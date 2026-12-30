<script lang="ts">
 import {w} from './paper';
 import type {Picture,Area,Overlay} from './pdf';
 let {image,marks=[],annotations=[],result=false,position,busy,width}:{
   image:Picture;marks?:Area[];annotations?:Overlay[];result?:boolean;busy:boolean;width:number;
   position?:(x:number,y:number)=>void
 }=$props();
 const title=$derived(w('pdf.'+(result?'result':position?'placement':'original')));
 function point(event:MouseEvent & {currentTarget:HTMLButtonElement}){
   if(!position||!event.detail)return;
   const b=event.currentTarget.getBoundingClientRect();
   position(Math.round((event.clientX-b.left)/b.width*1000),Math.round((event.clientY-b.top)/b.height*1000))
 }
</script>
<div class="canvas">
  <button class="image" data-pdf-canvas disabled={busy||!position} aria-label={title}
    style:width={'min(100%,'+Math.min(600,Math.max(200,480*image.width/image.height))+'px)'} class:placing={position}
    onclick={point}>
    <img alt={title} data-pdf-image={!result?true:undefined} data-pdf-result-image={result?true:undefined}
      src={'data:image/png;base64,'+image.png} width={image.width} height={image.height}/>
    {#each annotations as item}
      {@const [x,y,b,h]=item.area}
      <span class="placed" style:left={x/10+'%'} style:top={y/10+'%'} style:width={b/10+'%'} style:height={h/10+'%'}
        style:font-size={100*item.size/width+'cqw'}>{item.value}</span>
    {/each}
    {#each marks as [x,y,b,h]}
      <span class="mark" style:left={x/10+'%'} style:top={y/10+'%'} style:width={b/10+'%'} style:height={h/10+'%'}></span>
    {/each}
  </button>
</div>
<style>
 .canvas{display:grid;place-items:center;min-width:0;background:var(--soft);border:1px solid var(--line);padding:10px;border-radius:15px}
 .canvas .image{position:relative;display:block;border:0;border-radius:4px;background:white;opacity:1;padding:0;container-type:inline-size;overflow:hidden;box-shadow:0 5px 16px #10102025}
 .canvas .image.placing{cursor:crosshair}
 .image img{width:100%;height:auto;display:block;user-select:none;pointer-events:none}
 .image span{position:absolute;pointer-events:none}
 .mark{outline:2px solid #7e4bcb;background:#7e4bcb14;border-radius:2px}
 .placed{color:#252332;text-align:left;display:flex;align-items:center;white-space:nowrap;overflow:hidden;padding:0 0.4cqw;font-weight:500;border:1px dashed #8367c8}
</style>
