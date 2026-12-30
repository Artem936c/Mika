<script lang="ts">
  import {onDestroy, untrack} from 'svelte';
  import {invoke} from '@tauri-apps/api/core';
  import {desk,type Page,type Tab} from './board.svelte';
  import {profileNames} from './catalog';
  import {bounds,projectScreens,visiblePicks,initialPicks,box,style,type Action,type Review,type Preview,type Mode,type Tuning} from './places';
  import {t,type MessageKey} from '../i18n';
  import Icon from '../Icon.svelte';
  import Sheet from './Sheet.svelte';

  let {go,settings}:{go:(p:Page)=>void;settings:(p:Tab)=>void}=$props();
  const account=$derived(desk.profiles);
  const native=(request:Action)=>invoke<Preview|null>('desk_places',{request});
  let data=$state.raw<Preview|null>(null);
  let active=$state<Review|null>(null);
  let selected=$state<number[]>([]);
  let binding=$state<string[]>([]);
  let name=$state('');
  let mode=$state<Mode>('work');
  let sending=$state(false);
  let message=$state<MessageKey|null>(null);
  let error=$state<MessageKey|null>(null);
  let remove=$state<number|null>(null);
  let seq=0;
  const picks=$derived(data?visiblePicks(data,binding):[]);
  const capture=$derived(active?.action==='scan');
  const frames=$derived(data?(capture?selected.map(i=>({area:data!.windows[i].frame,i}))
    :(picks??[]).map(({slot,candidate})=>({area:data!.steps[slot].frame,i:candidate}))):[]);
  const outer=$derived(bounds(data?.screens??[]));
  let tune=$state<Tuning>({tips:true,volume:null,initiative:'usual'});
  let loaded='';
  $effect(()=>{
    const a=account;
    if(!a||desk.masked){
      loaded='';
      untrack(clear);
      return;
    }
    const id=a.primary+JSON.stringify(a[a.primary]);
    if(loaded!==id){loaded=id;tune={...a[a.primary]};}
    if(desk.workday && !desk.busy){
      desk.workday=false;
      const i=a.workday;
      if(i!==null)untrack(()=>void review({action:'review',index:i,name:a.names[i]}));
    }
  });

  function clear(){
    ++seq;
    if(data)void native({action:'close',ticket:data.ticket}).catch(()=>{});
    data=null;active=null;selected=[];binding=[];sending=false;name='';remove=null;message=error=null;
  }
  onDestroy(clear);
  function fail(e:unknown){
    const key:Record<string,MessageKey>={changed:'places.changed',duplicate:'places.duplicate',busy:'places.busy',stopped:'places.stop'};
    error=key[String(e)]??'places.failure';
  }
  async function review(r:Review){
    if(sending||desk.masked)return;
    clear();
    const stamp=seq;
    sending=true;active=r;
    try {
      const p=await native(r);
      if(!p)throw Error();
      if(seq!==stamp||desk.masked){void native({action:'close',ticket:p.ticket}).catch(()=>{});return;}
      data=p;
      binding=initialPicks(p);
      mode=p.mode;
    }catch(e){if(seq===stamp)fail(e);}
    finally{if(seq===stamp)sending=false;}
  }
  async function commit(a:Action,text:MessageKey|null){
    if(sending||desk.masked)return;
    const stamp=seq;
    sending=true;
    message=error=null;
    try {
      await native(a);
      if(seq===stamp){data=null;active=null;name='';selected=[];binding=[];message=text;}
    }catch(e){if(seq===stamp){data=null;fail(e);}}
    finally {
      await desk.profile().catch(()=>{desk.failure='home.profileBusy'});
      if(seq===stamp)sending=false;
    }
  }
  async function tuneProfile(){
    if(desk.masked||sending)return;
    sending=true;
    try{
      await desk.profile({action:'tune',mode:desk.primary,tuning:{...tune}});
      clear();message='places.tuned';
    }catch(e){fail(e);}finally{sending=false;}
  }
  async function forget(index:number){
    if(!account||desk.masked)return;
    try{await desk.profile({action:'remove',index,name:account.names[index]});clear();}
    catch(e){remove=null;fail(e);}
  }
</script>
<section class="places" data-places>
  <header class="bar">
    <h1>{t('board.places')}</h1>
    {#if !desk.masked && account?.available}
      {#if account.undo}<button class="light" data-previous disabled={sending} onclick={()=>review({action:'previous'})}><Icon name="rotate-ccw" size={15}/>{t('places.prev')}</button>{/if}
      <button class="primary" data-new-layout disabled={sending} onclick={()=>review({action:'scan'})}><Icon name="plus" size={16}/>{t('places.capture')}</button>
    {/if}
  </header>
  {#if desk.quiet}
    <section class="card private" data-call>
      <i><Icon name="headphones" size={26}/></i>
      <h2>{t('places.call')}</h2>
      <p>{t('places.privacy')}</p>
      <button class="primary" data-end-call disabled={desk.busy} onclick={()=>desk.select(desk.primary)}>{t('places.end')}</button>
    </section>
  {:else if desk.masked||!account}
    <p>{t(desk.masked?'board.masked':'places.failure')}</p>
  {:else}
    <div class="columns">
      <div class="column">
        {#if !account.available}
          <div class="card">
            <p>{t('places.locked')}</p>
            <button class="light" onclick={()=>settings('tools')}><Icon name="set"/>{t('home.tools')}</button>
          </div>
        {:else if account.names.length}
          <div class="shelf" aria-label={t('places.shelf')} role="group">
            {#each account.names as title,i}
              <div class="chip" class:chosen={active?.action==='review'&&active.index===i}>
                <button data-review={i} disabled={sending} onclick={()=>review({action:'review',index:i,name:title})}>
                  <Icon name={account.workday===i?'briefcase-business':'layout-grid'} size={16}/><span>{title}</span>
                </button>
                <button class="tiny" aria-label={t('places.remove')+' · '+title} title={t('places.remove')} onclick={()=>remove=i}><Icon name="x" size={13}/></button>
              </div>
            {/each}
          </div>
        {/if}
        {#if error}
          <div class="warning" role="alert"><Icon name="alert" size={17}/>{t(error)}
            {#if active}<button class="light" onclick={()=>active&&review(active)}>{t('places.refresh')}</button>{/if}
          </div>
        {/if}
        {#if message}<div class="positive" role="status"><Icon name="circle-check"/>{t(message)}</div>{/if}
        {#if data && active}
          {@const d=data}
          {@const id=d.ticket}
          <div class="card stage">
            <div class="bar">
              <h2>{active.action==='review'?active.name:capture?t('places.new'):t('places.undo')}</h2>
              {#if !capture}<span class="hint"><Icon name="eye" size={15}/>{t('places.inspect')}</span>{/if}
              <button class="tiny" title={t('places.refresh')} aria-label={t('places.refresh')} disabled={sending} onclick={()=>active&&review(active)}><Icon name="refresh-cw" size={16}/></button>
              <button class="tiny" title={t('board.close')} aria-label={t('board.close')} disabled={sending} onclick={clear}><Icon name="x" size={18}/></button>
            </div>
            {#if capture}
              <div class="naming">
                <input data-layout-name type="text" maxlength="60" bind:value={name} placeholder={t('places.example')} aria-label={t('places.layoutName')}/>
                <select bind:value={mode} aria-label={t('home.selectProfile')}><option value="work">{t('board.work')}</option><option value="play">{t('board.play')}</option></select>
              </div>
            {/if}
            <div class="map">
              <div class="space" style:aspect-ratio={outer[2]+'/'+outer[3]} style:width={'min(94%,'+Math.ceil(155*outer[2]/outer[3])+'px)'}>
                {#each projectScreens(d.screens) as r,i}
                  <div class="monitor" style={style(r)}><span>{i+1}</span></div>
                {/each}
                {#each frames as f}
                  {@const w=d.windows[f.i]}
                  <div data-map-window class="app" style={style(box(f.area,outer))} style:--tone={['#b299ff','#75dfcb','#f4b575','#75beff'][f.i%4]} title={w.title}>
                    <div><i></i><i></i><i></i></div>
                    <b>{w.process.replace(/\.exe$/i,'')}</b>
                  </div>
                {/each}
              </div>
            </div>
            <div class="legend">
              {#each d.screens as s,i}
                <span><Icon name="mon" size={14}/>{t('places.monitor',{n:i+1})} · {s.full[2]} × {s.full[3]} · {s.scale}%</span>
              {/each}
            </div>
            {#if d.steps.some(s=>s.fallback)}
              <div class="warning" data-fallback><Icon name="alert" size={15}/>{t('places.missing')}</div>
            {/if}
            {#if capture}
              <h3>{t('places.chosen')}</h3>
              {#each d.windows as w,i}
                <div class="row">
                  <label>
                    <input data-window={i} type="checkbox" value={i} bind:group={selected} disabled={!w.movable}/>
                    <span class="label"><b>{w.title}</b><small>{w.movable?w.process:t('places.noMove')}</small></span>
                  </label>
                  <button class="tiny" aria-label={t('places.raise')+' · '+w.title} title={t('places.raise')} onclick={()=>commit({action:'focus',ticket:id,index:i},null)}><Icon name="arrow-up" size={15}/></button>
                </div>
              {:else}<p>{t('places.noWindows')}</p>{/each}
            {:else}
              {#each d.steps as s,i}
                {@const chosen=binding[i]!==''?d.windows[Number(binding[i])]:null}
                <div class="row">
                  <em style:color={['#b299ff','#75dfcb','#f4b575','#75beff'][Number(binding[i]||i)%4]}><Icon name="mon" size={17}/></em>
                  <span class="label"><b>{s.process}</b>
                    <small>{s.fallback?t('places.secondary'):t('places.monitor',{n:s.screen+1})} · {s.frame[2]} × {s.frame[3]}</small>
                  </span>
                  {#if s.status==='launch'}
                    <button class="light" disabled={sending} onclick={()=>commit({action:'launch',ticket:id,slot:i},'places.opened')}>{t('places.open')}</button>
                  {:else if s.status==='unavailable'}
                    <small class="reason">{t('places.noWindows')}</small>
                  {:else}
                    <select data-pick={i} bind:value={binding[i]} aria-label={t('places.manual')+' · '+s.process} class:waiting={!chosen}>
                      <option value="">{t(s.status==='choose'?'places.manual':'places.skip')}</option>
                      {#each d.windows as w,j}
                        {#if w.movable&&w.process===s.process}<option value={String(j)}>{w.title}</option>{/if}
                      {/each}
                    </select>
                  {/if}
                </div>
              {/each}
            {/if}
            {#if !picks}<div class="warning" role="alert">{t('places.many')}</div>{/if}
            <div class="bottom">
              <p><Icon name="shield-check" size={16}/>{t(capture?'places.only':'places.authorize')}</p>
              {#if capture}
                <button class="primary" data-save-layout disabled={sending||!name.trim()||!selected.length||selected.length>32} onclick={()=>commit({action:'save',ticket:id,name,mode,selected:[...selected]},'places.saved')}>{t('plan.save')}</button>
              {:else}
                <button class="primary" data-move disabled={sending||!picks?.length} onclick={()=>picks&&commit({action:'move',ticket:id,choices:picks},'places.moved')}><Icon name="move" size={15}/>{t('places.move',{n:picks?.length??0})}</button>
              {/if}
            </div>
          </div>
        {:else if sending}<p>{t('places.loading')}</p>
        {:else if account.available && !error}
          <div class="card empty">
            <div class="outline"><Icon name="layout-dashboard" size={39}/><Icon name="mon" size={32}/></div>
            <h2>{t('places.shelf')}</h2>
            <p>{t(account.names.length?'places.restoreHelp':'places.blank')}</p>
            <button class="light" onclick={()=>review({action:'scan'})}><Icon name="plus" size={15}/>{t('places.new')}</button>
          </div>
        {/if}
      </div>
      <aside class="card">
        <div class="bar"><h2>{t('places.entry')}</h2><Icon name="sliders-horizontal" size={17}/></div>
        <div class="modes">
          {#each profileNames as key}
            <button aria-pressed={key===desk.current} data-mode={key} disabled={(sending&&key!=='call')||desk.busy} onclick={()=>desk.select(key)}>
              <Icon name={key==='work'?'briefcase-business':key==='play'?'game':'headphones'} size={18}/>
              {t(('board.'+key) as MessageKey)}
            </button>
          {/each}
        </div>
        <label class="volume">
          <span><Icon name={tune.volume===0?'mute':'vol'} size={16}/>{t('places.level')}<output>{tune.volume??100}%</output></span>
          <input data-level type="range" min="0" max="100" step="1" value={tune.volume??100} oninput={e=>tune.volume=e.currentTarget.valueAsNumber}/>
        </label>
        <label class="tips"><input type="checkbox" bind:checked={tune.tips}/>{t('places.tips')}</label>
        <label class="initiative">
          {t('places.initiative')}
          <select bind:value={tune.initiative}>
            {#each ['usual','important','quiet'] as level}<option value={level}>{t(('places.'+level) as MessageKey)}</option>{/each}
          </select>
        </label>
        <button class="light" data-save-profile disabled={sending} onclick={tuneProfile}>{t('places.apply')}</button>
        <button class="link" onclick={()=>go('widgets')}><Icon name="layout-grid" size={16}/>{t('places.widgets',{n:desk.visible.length})}<Icon name="arrow-right" size={16}/></button>
        <p><Icon name="mic" size={16}/>{t('places.workday')}</p>
      </aside>
    </div>
    {#if remove!==null}
      {@const at=remove}
      <Sheet title={t('places.remove')} onclose={()=>remove=null}>
        <p>{t('places.confirm',{name:account.names[at]})}</p>
        <div class="bar">
          <button class="light" data-start onclick={()=>remove=null}>{t('plan.close')}</button>
          <button class="primary" onclick={()=>forget(at)}>{t('places.remove')}</button>
        </div>
      </Sheet>
    {/if}
  {/if}
</section>

<style>
  .places{width:100%;max-width:1510px;align-self:center;font-size:13px;container-type:inline-size}
  .column,.card,.stage,.label,.volume,.initiative{display:flex;flex-direction:column;min-width:0}
  .columns{display:grid;grid-template-columns:minmax(0,1fr) minmax(280px,29%);gap:18px;align-items:start}
  .column{gap:12px}
  .card{background:var(--surface);border:1px solid var(--line);border-radius:18px;gap:16px;padding:20px}
  .stage{gap:9px}
  h1,h2,h3,p{margin:0}
  h1,h2{color:var(--ink);margin-right:auto;min-width:0;overflow-wrap:anywhere}
  h1{font-size:clamp(22px,2.5vw,31px);letter-spacing:-.04em}
  h2{font-size:17px;font-weight:620;letter-spacing:-.02em}
  h3{font-size:13px;font-weight:600}
  .bar,.bottom,.legend,.shelf,.chip,.row,label,button,p,.hint,.positive,.warning,.volume span{display:flex;align-items:center;gap:9px;min-width:0}
  .bar,.bottom,.shelf,.legend,.naming{flex-wrap:wrap}
  header.bar{margin-bottom:17px}
  p,small,.hint,.legend{line-height:1.5;color:var(--sub);font-size:12px}
  p{align-items:flex-start}
  .places :global(svg){flex:none}
  button,select,input{font:inherit;line-height:1.4;color:inherit;border-radius:10px;min-width:0;cursor:pointer}
  button{justify-content:center;background:none;border:0;padding:9px 13px;font-size:12.5px;font-weight:550}
  .primary{background:var(--v-deep);color:var(--on-v)}
  .light,select,input[type=text]{background:color-mix(in srgb,var(--ink) 5%,transparent);border:1px solid var(--line);padding:9px 12px}
  button:hover:not(:disabled){background:var(--line)}
  button.primary:hover:not(:disabled){background:var(--v-mid)}
  button:disabled{opacity:.46;cursor:default}
  :is(button,input,select):focus-visible{outline:2px solid var(--accent);outline-offset:2px}
  option{background:var(--raised);color:var(--ink)}
  input[type=text]{cursor:text}
  .tiny{padding:6px;color:var(--sub);flex:none}
  .chip{gap:0;border:1px solid var(--line);border-radius:11px;padding-right:4px}
  .chip button:first-child{padding:9px 10px}
  .chip button span,.label b,.label small{white-space:nowrap;text-overflow:ellipsis;overflow:hidden}
  .chip.chosen,.modes button[aria-pressed=true]{background:rgba(var(--v-rgb),.14);color:var(--accent);border-color:rgba(var(--v-rgb),.34)}
  .map{background:radial-gradient(circle at 1px 1px,var(--line) 1px,transparent 1.5px) 0 0/15px 15px,var(--panel);
    border-radius:13px;display:flex;justify-content:center;align-items:center;min-height:158px;padding:11px;overflow:hidden}
  .space{position:relative;isolation:isolate}
  .monitor,.app{position:absolute;border-radius:10px;color:var(--sub);display:grid;place-items:center;border:1px solid var(--line2);background:var(--raised);outline:1px solid var(--panel)}
  .monitor>span{font-size:24px;font-weight:600;opacity:.5}
  .app{overflow:hidden;color:var(--tone);border:1px solid color-mix(in srgb,var(--tone) 53%,transparent);border-radius:7px;outline:2px solid var(--panel);
    background:color-mix(in srgb,var(--tone) 17%,var(--raised))}
  .app b{font-size:11px;max-width:100%;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;margin-top:13px}
  .app>div{position:absolute;inset:0 0 auto;display:flex;gap:4px;padding:6px;background:color-mix(in srgb,var(--tone) 10%,transparent)}
  .app i{height:4px;width:4px;border-radius:50%;background:currentColor}
  .legend{justify-content:center;gap:4px 16px;font-size:11px}
  .legend span{display:inline-flex;align-items:center;gap:6px}
  .warning,.positive{border-radius:10px;padding:10px 12px;font-size:12px;line-height:1.5}
  .warning,.waiting{color:#edba73}
  .warning{background:#ffb75c0e}
  .positive{color:#6adfbf;background:#64e8c20c}
  .naming{display:grid;grid-template-columns:minmax(0,1fr) minmax(108px,26%);gap:10px}
  .row{padding-top:8px;border-top:1px solid var(--line)}
  .row label,.row .label,.bottom p{flex:1}
  .row b{font-weight:550;font-size:13px}
  .row small{font-size:11px}
  .row em{flex:none;background:color-mix(in srgb,currentColor 8%,transparent);border-radius:10px;width:33px;height:33px;display:grid;place-items:center}
  .label{gap:1px}
  .row select,.reason{width:46%;max-width:340px;text-overflow:ellipsis;padding:7px;font-size:12px}
  .row .light{max-width:52%}
  .bottom{border-top:1px solid var(--line);padding-top:10px}
  .bottom p{min-width:min(100%,220px)}
  .bottom button{margin-left:auto}
  .private,.empty{align-items:center;text-align:center;justify-content:center;min-height:275px;padding:36px 14px}
  .private i,.outline{display:flex;gap:7px;align-items:center;color:var(--accent);padding:17px;border-radius:18px;background:rgba(var(--v-rgb),.09)}
  .private h2,.empty h2{margin:0}
  .private p,.empty p{max-width:440px;font-size:13px}
  .modes{display:grid;grid-template-columns:repeat(3,minmax(0,1fr));background:var(--panel);border-radius:12px;padding:4px;gap:3px}
  .modes button{flex-direction:column;padding:11px 3px;font-size:12px}
  .volume,.initiative{gap:9px;align-items:stretch}
  output{margin-left:auto;color:var(--accent);font-variant-numeric:tabular-nums;font-weight:600}
  .volume input{width:100%;margin:0}
  .tips input{margin:0;width:16px;height:16px}
  .tips,.volume,.initiative{font-size:12.5px}
  .link{border-top:1px solid var(--line);border-radius:0;padding:15px 0 0;justify-content:flex-start;color:var(--accent)}
  .link :global(.icon:last-child){margin-left:auto}
  .places input{accent-color:var(--accent)}
  @container (max-width:875px){
    .columns{grid-template-columns:1fr;gap:14px}
    .card{padding:15px}
    header.bar{margin-bottom:14px}
    .column{gap:10px}
  }
  @container (max-width:560px){
    h1{width:100%}
    .card{padding:12px}
    .stage{gap:10px}
    .bottom p{min-width:100%}
    .bottom button{width:100%}
    .bar{gap:7px}
    .map{padding:8px;min-height:140px}
    .naming{grid-template-columns:1fr}
  }
</style>
