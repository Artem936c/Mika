<script lang="ts">
  import Icon from '../Icon.svelte';
  import type {IconName} from '../icons';
  import {word as w} from './create';
  import {studio as s,opTitle,title} from './studio.svelte';
  import {layout} from './trial';
  import type {Node,Op} from './model';
  const f=$derived(s.draft!.flow);
  let zoom=$state(1),width=$state(620),height=$state(450),search=$state(''),cursor=$state(0);
  let link=$state<{id:string;port:'next'|'fallback'}|null>(null);
  const icons:Record<Op['kind'],IconName>={do:'zap',check:'workflow',ask:'message-circle',element:'mouse-pointer-click',call:'puzzle',
    wait:'timer',repeat:'refresh-cw',parallel:'layout-grid',legacy:'log'};
  const rows=$derived(layout(f));
  const coords=$derived.by(()=>{
    const spots=new Map<string,{x:number;y:number}>();
    for(const {id,row,col} of rows){
      const siblings=rows.some(r=>r.row===row&&r.col>0);
      const right=f.nodes.some(n=>n.fallback===id&&n.next!==id);
      spots.set(id,{x:siblings?col*260+26:right?272:60,y:20+row*94});
    }
    return spots;
  });
  const graphWidth=$derived(Math.max(338,...[...coords.values()].map(p=>p.x+264)));
  const graphHeight=$derived(Math.max(185,...[...coords.values()].map(p=>p.y+92)));
  const scale=$derived(Math.max(.74,Math.min(1.05,(width-18)/graphWidth,(height-8)/graphHeight))*zoom);
  const filtered=$derived(f.nodes.filter(n=>(title(f,n.id)+' '+opTitle(n.op)+' '+n.id).toLowerCase().includes(search.trim().toLowerCase())));
  const invalid=(id:string)=>s.plan?.errors.some(i=>i.step===id);
  function line(from:string,to:string,conditional:boolean){
    const a=coords.get(from)!,b=coords.get(to);
    if(!b)return '';
    const start=a.x+(conditional?182:68),finish=b.x+(conditional?176:70);
    if(a.y>=b.y){
      const x=Math.max(a.x,b.x)+247;
      return 'M '+start+' '+(a.y+66)+' v 11 H '+x+' V '+Math.max(5,b.y-11)+' H '+finish+' V '+b.y;
    }
    const mid=a.y+80;
    return 'M '+start+' '+(a.y+66)+' V '+mid+' H '+finish+' V '+b.y;
  }
  function focus(id:string){
    if(link){
      s.edit({edit:'link',id:link.id,port:link.port,to:id});
      link=null;
    }
    s.select(id);
  }
  function findNext(){
    if(!filtered.length)return;
    const n=filtered[cursor++%filtered.length];
    s.select(n.id);
    document.querySelector('[data-scheme-node="'+n.id+'"]')?.scrollIntoView({block:'nearest',inline:'nearest'});
  }
  function add(){
    s.edit({edit:'add',after:f.nodes.some(n=>n.id===s.active)?s.active:undefined,op:{kind:'do',job:'present',args:[]}});
  }
  function drop(e:DragEvent,n:Node){
    e.preventDefault();
    if(link&&e.dataTransfer?.getData('text/x-mika-link')===link.id)focus(n.id);
    link=null;
  }
</script>
{#snippet block(n:Node)}
  <button class="node" class:muted={!filtered.includes(n)} class:bad={invalid(n.id)}
    aria-pressed={s.active===n.id} data-scheme-node={n.id}
    onclick={()=>focus(n.id)} ondragover={e=>{if(link)e.preventDefault()}} ondrop={e=>drop(e,n)}>
    <span class="glyph" class:branch={n.op.kind==='check'} class:ask={n.op.kind==='ask'}><Icon name={icons[n.op.kind]} size={18}/></span>
    <span class="flex1 title">
      <small>{n.id.toUpperCase()} · {w('op.'+n.op.kind)}</small>
      <b>{title(f,n.id)}</b>
    </span>
    {#if invalid(n.id)}<Icon name="alert" size={15}/>{/if}
  </button>
{/snippet}
<div class="canvas stack">
  <div class="bar">
    <form class="bar flex1" onsubmit={e=>{e.preventDefault();findNext()}}>
      <input class="flex1" type="search" aria-label={w('search')} placeholder={w('search')} bind:value={search} oninput={()=>cursor=0}/>
    </form>
    {#if s.graph}
      <button title={w('less')} aria-label={w('less')} onclick={()=>zoom=Math.max(.55,zoom-.1)}><Icon name="minus" size={14}/></button>
      <button title={w('fit')} aria-label={w('fit')} onclick={()=>zoom=1}><Icon name="maximize-2" size={14}/></button>
      <button title={w('more')} aria-label={w('more')} onclick={()=>zoom=Math.min(1.75,zoom+.1)}><Icon name="plus" size={14}/></button>
    {/if}
    <button data-scheme-add class="primary" disabled={f.nodes.length>=20} onclick={add}><Icon name="plus" size={14}/>{w('add')}</button>
  </div>
  {#if link}
    <div class="bar hint link"><b>{link.id} · {w('port.'+link.port)}</b>{w('select')}
      <button onclick={()=>link=null}>{w('cancel')}</button></div>
  {/if}
  {#if !f.nodes.length}
    <div class="blank"><Icon name="workflow" size={39}/><span>{w('noSteps')}</span><button class="primary" onclick={add}>{w('add')}</button></div>
  {:else if s.graph}
    <div class="visual" bind:clientWidth={width} bind:clientHeight={height} data-scheme-drawing>
      <div class="zoom" style:height={graphHeight*scale+'px'} style:width={graphWidth*scale+'px'}>
        <div class="drawing" style:transform={'scale('+scale+')'} style:width={graphWidth+'px'} style:height={graphHeight+'px'}>
          <svg width={graphWidth} height={graphHeight} aria-hidden="true">
            {#each f.nodes as n}
              {#each ['next','fallback'] as port}
                {@const fallback=port==='fallback'}
                <path class:fallback d={line(n.id,fallback?n.fallback:n.next,fallback)}/>
              {/each}
            {/each}
          </svg>
          {#each f.nodes as n (n.id)}
            {@const at=coords.get(n.id)}
            <div class="point" style:top={(at?.y??0)+'px'} style:left={(at?.x??0)+'px'}>
              {@render block(n)}
              {#if f.first===n.id}<span class="first"><Icon name="play" size={11}/></span>{/if}
              {#each ['next','fallback'] as p}
                {@const port=p==='next'?'next':'fallback'}
                {@const target=n[port]}
                <button class="port" class:right={port==='fallback'} draggable="true"
                  ondragstart={e=>{link={id:n.id,port};e.dataTransfer?.setData('text/x-mika-link',n.id)}}
                  ondragend={()=>link=null}
                  title={w('port.'+port)+' · '+title(f,target)} aria-label={w('port.'+port)+' · '+title(f,target)}
                  onclick={()=>link=link?.id===n.id&&link?.port===port?null:{id:n.id,port}}>
                  {#if !coords.has(target)}{title(f,target)}{:else}<Icon name="chevron-down" size={12}/>{/if}
                </button>
              {/each}
            </div>
          {/each}
        </div>
      </div>
    </div>
  {:else}
    <div class="path-list stack">
      {#each filtered as n (n.id)}
        <div class="bar step-line">
          {@render block(n)}
          <div class="arrows">
            <span>{w('port.next')} · {title(f,n.next)}</span>
            <span>{w('port.fallback')} · {title(f,n.fallback)}</span>
          </div>
        </div>
      {:else}<span class="hint">{w('nothing')}</span>{/each}
    </div>
  {/if}
  <small class="bar hint legend"><span>{w('start')} · {f.first.toUpperCase()||'—'}</span>
    <span class="route">{w('port.next')}</span><span class="other">{w('port.fallback')}</span>
    <span class="flex1"></span>{f.nodes.length} / 20
  </small>
</div>
<style>
  .canvas{border:1px solid var(--line);background:var(--surface);border-radius:18px;overflow:hidden;padding:12px;align-self:start}
  .visual,.blank,.path-list{border:1px solid var(--line);background-color:var(--panel);border-radius:13px;overflow:auto;min-height:260px;max-height:clamp(305px,51vh,650px)}
  .visual{height:clamp(300px,45vh,590px)}
  .visual,.blank{background-image:radial-gradient(circle at center,var(--line2) 1px,transparent 1.2px);background-size:16px 16px}
  .blank{display:flex;flex-direction:column;align-items:center;justify-content:center;text-align:center;padding:20px;color:var(--sub);gap:14px}
  .blank>span{max-width:300px}
  .zoom{margin:auto;position:relative;overflow:hidden}
  .drawing{transform-origin:top left;position:relative}
  path{fill:none;stroke:var(--ok);stroke-opacity:.75;stroke-width:1.8;stroke-linejoin:round}
  path.fallback{stroke:#eba557;stroke-dasharray:5 3}
  .point{position:absolute;width:224px;height:66px}
  :global(.studio) button.node{background:var(--raised);text-align:left;padding:9px 12px 12px;justify-content:flex-start;width:100%;height:66px;border-radius:13px}
  :global(.studio) button.node:global([aria-pressed=true]){background:color-mix(in srgb,var(--raised),var(--ink-v) 12%);border-color:var(--ink-v);box-shadow:0 0 0 3px rgba(var(--v-rgb),.15)}
  :global(.studio) button.node.bad{border-color:#dc775d}
  .muted{opacity:.42}
  .glyph,.first{display:grid;place-items:center;color:var(--ink-v);background:rgba(var(--v-rgb),.15);border-radius:9px;width:33px;height:33px}
  .branch{color:#62ddc2;background:#52c9c422}.ask{color:#f4bf89;background:#eba55722}
  .first{position:absolute;left:-23px;top:22px;width:20px;height:20px;background:var(--surface);color:var(--ok)}
  :global(.studio) button.port{min-height:16px;height:16px;width:max-content;white-space:nowrap;overflow-wrap:normal;background:var(--raised);color:var(--ok);position:absolute;top:58px;left:68px;transform:translateX(-50%);font-size:10px;border-radius:9px;padding:0 6px;border-color:currentColor;cursor:crosshair}
  :global(.studio) button.port.right{left:182px;color:#eba557}
  .path-list{padding:10px}
  .step-line .node{flex:1 1 190px}
  .arrows{min-width:0;flex:1 1 154px;display:grid;color:var(--sub);font-size:11.5px;gap:3px}
  .arrows span{overflow:hidden;text-overflow:ellipsis;white-space:nowrap}
  .route,.other,.legend span{display:inline-flex;align-items:center;gap:5px}
  .other::before,.route::before{content:'';display:inline-block;width:16px;border-top:2px solid var(--ok)}
  .other::before{border-top:2px dashed #eba557}
  .legend{padding:0 3px}
</style>
