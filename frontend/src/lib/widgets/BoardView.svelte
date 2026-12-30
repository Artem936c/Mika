<script lang="ts">
  import Editor from './EditorView.svelte';
  import {personal} from './editor.svelte';
  import {label,type Design} from './editor';
  import { isSection } from './day';
  import { planner } from './planner.svelte';
  import ReferenceCards from './ReferenceCards.svelte';
  import LoadTile from './LoadTile.svelte';
  import LoadChart from './LoadChart.svelte';
  import {graph} from './load.svelte';
  import Inbox from './InboxView.svelte';
  import {inbox} from './inbox.svelte';
  import Player from './PlayerView.svelte';
  import {music} from './player.svelte';
  import DayTile from './DayTile.svelte';
  import { tick } from 'svelte';
  import { t } from '../i18n';
  import Icon from '../Icon.svelte';
  import ResultWidgets from './ResultWidgets.svelte';
  import type { TaskView } from '../task';
  import Sheet from './Sheet.svelte';
  import EditTile from './EditTile.svelte';
  import WindowField from './WindowField.svelte';
  import { desk, type Page, type Tab } from './board.svelte';
  import { catalog, definition, profileNames, type Profile, type WidgetKey } from './catalog';

  let {browse=false,task,go,settings,hideTask,selectionId}:{
    browse?:boolean;selectionId:string|null;task:TaskView|null;go:(p:Page)=>void;settings:(p:Tab)=>void;hideTask:()=>void
  }=$props();

  function source(k:WidgetKey){
    if(isSection(k)){planner.section=k;go('notes');}
    else if(k==='player')music.display(false);
    else if(k==='inbox')inbox.display();
    else if(k==='load')graph.open=true;
    else if(k==='region')desk.focus='region';
    else if(k==='weather'||k==='rates')settings('tools');
    else go(k==='places'?'places':k==='report'?'docs':k==='game'?'games':k==='quick'?'commands':'orders');
  }
  function execute(d:Design){
    if(desk.masked||personal.active(d.source)?.design!==d)return;
    if(d.button==='trial')personal.edit(d.source,[],true);
    if(d.button==='source')source(d.source);
    if(d.button==='journal')settings('journal');
  }
  let adding=$state(false);
  let reordering=$state(false);
  let editing=$state<WidgetKey|null>(null);
  let active=$derived(desk.visible.find(s=>s.key===editing));
  let dragging=$state<WidgetKey|null>(null);
  let over=$state<WidgetKey|null>(null);
  let focused=$state<WidgetKey|null>(null);
  let query=$state('');
  const matches=$derived(catalog.filter(w=>(t(w.name)+' '+t(w.description)).toLowerCase().includes(query.trim().toLowerCase())));
  function add(key:WidgetKey){
    desk.place({type:'add',key});
    adding=false;
    query='';
    if(browse) go('home');
    desk.focus=key;
  }
  $effect(()=>{
    const key=desk.focus;
    if (!key||browse) return;
    // Keep focus until the tile has mounted, then release it.
    focused=key;
    void tick().then(()=>{
      const root=document.querySelector<HTMLElement>('[data-tile="'+key+'"]');
      root?.focus({preventScroll:true});
      root?.scrollIntoView({block:'nearest'});
    });
    const timer=setTimeout(()=>{if(focused===key) {focused=null;desk.focus=null;}},1700);
    return ()=>{clearTimeout(timer);};
  });
  function drop(key:WidgetKey) {
    if(dragging && dragging!==key) desk.place({key:dragging,type:'move',to:desk.list.findIndex(s=>s.key===key)});
    over=dragging=null;
  }
  function shiftKey(key:WidgetKey,e:KeyboardEvent){
    if(!e.altKey || !['ArrowLeft','ArrowRight','ArrowUp','ArrowDown'].includes(e.key)) return;
    e.preventDefault();
    const direction=['ArrowLeft','ArrowUp'].includes(e.key)?-1:1;
    const to=desk.visible[desk.visible.findIndex(s=>s.key===key)+direction];
    if(to) desk.place({key,type:'move',to:desk.list.findIndex(o=>o.key===to.key)});
  }
</script>

{#snippet catalogue()}
  <div class="filter"><Icon name="search"/><input data-start type="search" bind:value={query} placeholder={t('home.search')} aria-label={t('home.search')}/></div>
  <div class="catalogue">
    {#each matches as w (w.key)}
      {@const visible=desk.visible.some(s=>s.key===w.key)}
      <button class="choice" data-add-key={w.key} onclick={()=>add(w.key)} title={t(visible?'board.home':'board.add')}>
        <span style:color={w.tone}><Icon name={w.icon} size={20}/></span>
        <div><b>{t(w.name)}</b><small>{t(w.description)}</small></div>
        <i class:visible aria-label={t(visible?'board.visible':'board.add')}><Icon name={visible?'check':'plus'} size={15}/></i>
      </button>
    {:else}
      <p>{t('home.noMatch')}</p>
    {/each}
  </div>
{/snippet}
{#if browse}
  <section class="directory"><h1>{t('board.browse')}</h1>{@render catalogue()}</section>
{:else}
  <div class="row">
    <h2>{t('board.mine')}</h2>
    <div class="profile">
      <Icon name={desk.current==='play'?'game':desk.current==='call'?'headphones':'briefcase-business'} size={16}/>
      <select data-profile disabled={desk.busy} value={desk.current} aria-label={t('home.selectProfile')}
        onchange={e=>{const node=e.currentTarget;void desk.select(node.value as Profile).then(()=>node.value=desk.current)}}>
        {#each profileNames as p}<option value={p}>{t(`board.${p}`)}</option>{/each}
      </select>
      <Icon name="chevron-down" size={13} />
    </div>
    <button class="ib sort" aria-pressed={reordering} title={t('home.edit')} aria-label={t('home.edit')} onclick={()=>reordering=!reordering}><Icon name="sliders-horizontal"/></button>
    {#if !desk.masked}
      <button class="add" data-personal onclick={()=>personal.edit()}><Icon name="sparkles" size={15}/>{t('pw.mine')}</button>
    {/if}
    <button class="add" data-add-widget onclick={()=>{query='';adding=true}}><Icon name="plus" size={15}/>{t('board.add')}</button>
  </div>

  {#if reordering}
    <div class="reorder">
      <button class="add" onclick={()=>desk.place('reset')}><Icon name="rotate-ccw" size={14}/>{t('board.reset')}</button>
      <button class="add" onclick={()=>reordering=false}>{t('board.finish')}</button>
    </div>
  {/if}

  <div class="tiles">
    {#each desk.visible as e (e.key)}
      {@const k=e.key}
      {@const spec=definition(k)}
      {@const info=desk.project(k)}
      {@const entry=!desk.masked?personal.active(k):undefined}
      {@const design=entry?.design}
      {@const signal=personal.signal(entry)}
      <section class="tile" data-tile={k} data-size={e.size} data-pinned={String(e.pinned)} tabindex="-1"
        aria-label={t(spec.name)} class:active={over===k||focused===k} class:sm={e.size==='S'} class:lg={e.size==='L'}
        ondragover={ev=>{if(dragging){ev.preventDefault();over=k}}} ondrop={ev=>{if(dragging){ev.preventDefault();drop(k)}}}>
        <header>
          <button class="handle" draggable="true" ondragstart={ev=>{dragging=k; ev.dataTransfer?.setData('text/plain',k)}}
            ondragend={()=>{dragging=over=null}} onkeydown={ev=>shiftKey(k,ev)}
            title={t('board.drag')+' · Alt + ← →'} aria-label={t('board.menu',{name:t(spec.name)})} onclick={()=>editing=k}>
            <i style:color={spec.tone}><Icon name={reordering?'move':spec.icon} size={18}/></i>
            <strong>{design?.name??t(spec.name)}</strong>
          </button>
          {#if e.pinned}<span class="pinned" title={t('board.pinEdit')}><Icon name="pin" size={13}/></span>{/if}
          <button class="ib more" data-edit title={t('board.menu',{name:t(spec.name)})}
            aria-label={t('board.menu',{name:t(spec.name)})} onclick={()=>editing=k}><Icon name="ellipsis" size={18}/></button>
        </header>
        <div class="contents" data-state={info.status}>
          {#if info.status==='masked'}
            <div class="empty"><Icon name="lock-keyhole" size={20}/><span>{t('board.masked')}</span></div>
          {:else if design&&k!=='region'}
            <div class="values" data-personal-card={design.format}>
              {#if signal?.collapse}
                <span>{t('pw.ready')}</span>
              {:else}
                <b>{info.headline}</b>
                {#if info.progress!==undefined&&design.format==='gauge'}<progress value={info.progress} max="100"></progress>{/if}
                {#each info.lines as line}<span>{line}</span>{/each}
              {/if}
            </div>
          {:else if isSection(k)}
            <DayTile section={k} {info} compact={e.size==='S'} open={s=>{planner.section=s;go('notes')}}/>
          {:else if k==='rates'||k==='weather'}
            <ReferenceCards kind={k} {info} configure={()=>settings('tools')}/>
          {:else if k==='inbox'}
            <div class="values">
              <b>{info.headline}</b>
              {#each info.lines as line}<span>{line}</span>{/each}
              <button data-review-open class="link" onclick={()=>inbox.display()}>{t('inb.open')} <Icon name="arrow-right" size={13}/></button>
              {#if info.status==='unlinked'}
                <button class="link" onclick={()=>settings('permissions')}>{t('home.privacy')}</button>
              {/if}
            </div>
          {:else if k==='load'}
            <LoadTile/>
          {:else if k==='player'}
            <div class="values">
              <b>{info.status==='empty'?t('player.silent'):info.headline}</b>
              {#each info.lines as line}<span>{line}</span>{/each}
              <button class="link" data-open-player onclick={()=>music.display(false)}>{t('player.open')} <Icon name="arrow-right" size={14}/></button>
            </div>
          {:else if k==='places'}
            <div class="values"><b>{t("board."+desk.current as "board.work"|"board.call"|"board.play")}</b>
              <span>{t('places.count',{n:desk.profiles?.names.length??0})}</span>
              <button class="link" onclick={()=>go('places')}>{t('places.preview')}<Icon name="arrow-right" size={14}/></button>
            </div>
          {:else if k==='runs'||k==='orders'||k==='game'||k==='report'||k==='quick'}
            <ResultWidgets {info} {go} {task} {hideTask} {selectionId} compact={e.size==='S'}/>
          {:else if k==='region'}
            <WindowField masked={desk.masked} {design} collapsed={signal?.collapse}
              onchange={desk.fieldData} home
              ondesign={fields=>personal.edit('region',fields)}/>
          {:else if info.status==='live'}
            <div class="values"><b>{info.headline}</b>
              {#each info.lines as line}<span>{line}</span>{/each}
              {#if info.progress!==undefined}<progress value={info.progress} max="100"></progress>{/if}
            </div>
          {:else}
            <div class="empty">
              <i style:color={spec.tone}><Icon name={info.status==='offline'?'wifi-off':spec.icon} size={21}/></i>
              <span>{info.headline}</span>
            </div>
          {/if}
        </div>
        {#if signal}
          <div class="actions" data-signal>
            {#if signal.fired}<span role="status">{t(signal.code)}</span>{/if}
            {#if signal.reaction==='offer'}<button class="link" onclick={()=>source(k)}>{t('pw.do.source')}</button>{/if}
            <button class="link" onclick={()=>personal.dismiss(k)}>{t(signal.collapse?'pw.expand':'board.close')}</button>
          </div>
        {/if}
        {#if design&&design.button!=='none'}
          <button class="link" data-personal-button onclick={()=>execute(design)}>{label('do.'+design.button)} <Icon name="arrow-right" size={14}/></button>
        {/if}
      </section>
    {:else}
      <div class="empty">{t('board.none')}</div>
    {/each}
  </div>
  {#if personal.start&&!desk.masked}<Editor start={personal.start}/>{/if}
  {#if adding}
    <Sheet wide title={t('board.browse')} onclose={()=>adding=false}>{@render catalogue()}</Sheet>
  {/if}
  {#if active}
    <EditTile entry={active} onclose={()=>editing=null}/>
  {/if}
{/if}

{#if inbox.open&&!desk.masked}<Inbox {settings}/>{:else if music.open&&!desk.masked}<Player/>{:else if graph.open&&desk.known&&!desk.busy}<LoadChart/>{/if}
<style>
  .row,.profile,.ib,.add,.handle,.more,header,.reorder,.filter,.link,.pinned,i,.choice>span{display:flex;align-items:center}
  [data-signal]{color:var(--ink-v);font-size:12px}
  [data-personal-card=gauge] progress{width:100%;accent-color:var(--accent)}
  .row{flex-wrap:wrap;gap:10px;margin:clamp(14px,2.55vh,25px) 0 13px}
  h1,h2{letter-spacing:-.035em;line-height:1.28;margin:0;font-weight:770}
  h1{font-size:26px;margin:3px 0 21px}
  h2{font-size:clamp(16px,1.5vw,20px)}
  .profile{margin-left:14px;font-size:12px;font-weight:650;color:var(--sub);position:relative;gap:5px}
  .profile :global(.icon){pointer-events:none}
  select{font:inherit;background:none;appearance:none;color:inherit;field-sizing:content;cursor:pointer;border:0;padding:6px 22px 6px 22px;margin:0 -22px;min-width:98px}
  option{background:var(--panel);color:var(--ink)}
  button{background:none;border:none;color:var(--sub);cursor:pointer;padding:0;justify-content:center;font:inherit}
  button:hover{color:var(--ink)}
  .ib{border-radius:9px;height:32px;width:32px}
  .ib:hover,.add:hover,.choice:hover,.ib[aria-pressed=true]{background:var(--line);color:var(--ink)}
  .ib[aria-pressed=true],.pinned{color:var(--accent)}
  .add{height:33px;border:1px solid var(--line);gap:6px;padding-inline:12px;border-radius:10px;background:#ffffff04;font-size:12px;font-weight:675}
  .sort,.more{margin-left:auto}
  .tiles,.catalogue{display:grid;grid-template-columns:repeat(3,minmax(0,1fr));gap:15px;grid-auto-flow:row;align-items:stretch}
  .tile{min-width:0;display:flex;flex-direction:column;gap:13px;min-height:clamp(183px,24.6vh,240px);
    background:linear-gradient(148deg,#FFFFFF03,transparent 82%),var(--surface);border-radius:19px;border:1px solid var(--line);padding:18px 20px 19px}
  .tile.active,.tile:focus-visible{border-color:var(--accent);outline:none;box-shadow:0 0 0 2px #ab97ff20}
  .tile.lg{grid-column:span 2;min-height:260px}
  .tile.sm{min-height:152px;align-self:start;gap:8px;padding-block:13px}
  .tile.sm .empty{min-height:86px}
  header{gap:8px;min-height:28px}
  .handle{gap:10px;color:var(--ink);font-size:14px;line-height:1.3;font-weight:740;cursor:grab;min-width:0;text-align:left;justify-content:flex-start}
  .handle:active{cursor:grabbing}
  .handle strong{font-weight:inherit;overflow-wrap:anywhere}
  .more{width:28px;height:28px;margin-right:-5px;flex:none}
  .contents,.values,.empty{display:flex;flex-direction:column;flex:1;min-width:0;color:var(--sub);font-size:13px}
  .values{justify-content:center;gap:8px;overflow-wrap:anywhere}
  .values b{font-size:20px;font-weight:700;color:var(--ink)}
  .empty{align-items:center;justify-content:center;gap:9px;padding:6px;text-align:center;line-height:1.45;font-size:13px;font-weight:570}
  .empty>i,.choice>span{display:grid;place-items:center;width:36px;height:36px;border-radius:12px;background:var(--line)}
  .link{color:var(--accent);font-size:12px;font-weight:680;gap:5px}
  .reorder{justify-content:space-between;margin-bottom:12px}
  .directory{padding:2px 0 14px}
  .catalogue{grid-template-columns:repeat(auto-fit,minmax(min(100%,300px),1fr));gap:8px}
  .choice{display:grid;grid-template-columns:auto minmax(0,1fr) 22px;align-items:center;gap:12px;min-height:78px;
    background:var(--surface,var(--panel));border-radius:13px;border:1px solid var(--line);padding:10px 14px;text-align:left}
  .choice b{font-size:14px;color:var(--ink)}
  .choice small{display:block;font-size:12px;margin-top:4px}
  .choice i{justify-content:center;height:22px;border-radius:6px;background:var(--line);color:var(--ink2)}
  .choice i.visible{background:#6fe3bb17;color:var(--ok)}
  .filter{gap:10px;border:1px solid var(--line);background:var(--panel);border-radius:11px;padding:10px 14px;margin-bottom:14px;color:var(--sub)}
  .filter input{font:inherit;font-size:14px;background:none;flex:1;color:var(--ink);padding:0;border:none;outline:none}
  .filter:focus-within{border-color:var(--accent)}
  @container main (width < 950px){
    .tile{padding:13px 14px 15px}
    .tiles{gap:10px}
    .profile{margin-left:4px}
    .row{gap:6px}
  }
  @container main (width < 750px){
    .tiles{grid-template-columns:repeat(2,minmax(0,1fr))}
    .tile.lg{grid-column:1/-1}
    .tile{min-height:171px}
  }
  @container main (width < 512px){
    .tiles{grid-template-columns:minmax(0,1fr)}
    .row{flex-wrap:wrap}
    .tile{min-height:155px}
    .add{padding-inline:8px}
    .profile{margin-left:0}
  }
</style>
