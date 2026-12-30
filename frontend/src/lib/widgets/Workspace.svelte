<script lang="ts">
  import QuitButton from '../QuitButton.svelte';
  import { onMount, tick, type Snippet } from 'svelte';
  import { invoke } from '@tauri-apps/api/core';
  import { getCurrentWindow } from '@tauri-apps/api/window';
  import { listen } from '@tauri-apps/api/event';
  import { desk, links, pageTitle, type Page, type Tab } from './board.svelte';
  import { catalog, definition, type WidgetKey } from './catalog';
  import { dateLocale, t, type MessageKey } from '../i18n';
  import type { IconName } from '../icons';
  import type { Emotion } from '../avatar';
  import type { AssistantState } from '../island';
  import type { TaskView } from '../task';
  import { dragRegion,toggleMaximize } from '../drag';
  import { talkingNow } from '../model/voice.svelte';
  import Avatar from '../Avatar.svelte';
  import Icon from '../Icon.svelte';
  import ProjectScope from '../ProjectScope.svelte';
  import Recovery from '../papers/Recovery.svelte';
  import GameNotes from '../games/GameNotes.svelte';
  import Papers from '../papers/Papers.svelte';
  import FlowEditor from '../FlowEditor.svelte';
  import {word as commandText} from '../flows/create';
  import {starts} from '../flows/starts.svelte';
  import {demonstration} from '../flows/demo.svelte';
  import Board from './BoardView.svelte';
  import DayWidgets from './DayWidgets.svelte';
  import Places from './Places.svelte';
  import {planner} from './planner.svelte';
  import {isSection} from './day';
  import Orders from '../parallel/Orders.svelte';
  import Clarify from '../parallel/Clarify.svelte';
  import {jobFeed} from '../widgetFeed';
  import {assignments} from '../parallel/tasks.svelte';
  import Sheet from './Sheet.svelte';
  import logo from '../../assets/home/logo.svg';
  import stamp from '../../../package.json';

  let {page=$bindable(),draft=$bindable(),chat,name,mic,emotion,status,paused,task,selection,
    settings,send,hideTask,pin,stop,disabled=false,automatic=false}:{
    automatic?:boolean;
    page:Page;draft:string;chat:Snippet;name:string;mic:boolean;emotion:Emotion;
    status:AssistantState;paused:boolean;selection:import('../selection').Selection|null;task:TaskView|null;settings:(tab:Tab)=>void;
    send:(text:string)=>Promise<boolean>;hideTask:()=>void;pin:()=>void;stop:()=>void;disabled?:boolean
  }=$props();

  const count=$derived(assignments.count($jobFeed,task));
  type Route={title:string;icon:IconName;open:()=>void};
  let search=$state(false);
  let quick=$state(false);
  let query=$state('');
  let selected=$state(0);
  let busy=$state(false);
  let railWidth=$state(1400);
  let subpage=$state<HTMLElement>();
  let slim=$derived(desk.slim||railWidth<1130);
  let cloud=$state<MessageKey>('home.offline');
  let localNow=$derived(new Date(desk.moment));
  let greeting=$derived.by(()=>{
    const h=localNow.getHours();
    return t(h<5?'home.night':h<12?'home.morning':h<18?'home.day':'home.evening');
  });
  let weekday=$derived(localNow.toLocaleDateString(dateLocale(),{weekday:'long',day:'numeric',month:'long'}));
  let activity=$derived(t(paused?'home.off':status==='listening'?'home.listen':status==='speaking'?'home.speak':
     status==='thinking'?'home.think':status==='awaiting_confirm'?'home.asks':'home.ready'));
  let working=$derived(!!task&&!task.finished);
  let routes=$derived.by(():Route[]=>{
    const out:Route[]=links.map(([key,icon])=>({title:pageTitle(key),icon,open:()=>go(key)}));
    for(const w of catalog) if(!out.some(o=>o.title===t(w.name))) out.push({title:t(w.name),icon:w.icon,open:()=>focus(w.key)});
    return out.filter(item=>item.title.toLocaleLowerCase().includes(query.trim().toLocaleLowerCase()));
  });
  const shortcuts=['orders','region','time','runs'] as const;

  let seq=0;
  async function cloudState() {
    const n=++seq;
    const value=await invoke<{blocked:boolean;grants:unknown[];trusted?:unknown;mode?:string}>('cloud_status').catch(()=>null);
    if(n!==seq)return;
    cloud=value?.blocked?'home.localOnly':(value?.mode==='allow_all'||value?.trusted||value?.grants?.length)?'home.canUseCloud':value?'home.askCloud':'home.offline';
  }
  onMount(()=>{
    void cloudState();
    const off=listen<{action:string}>('mika://ui',e=>{
      if(['settings_changed','cloud_changed','conversation'].includes(e.payload.action)) void cloudState();
    });
    return ()=>{seq++;void off.then(f=>f());};
  });
  function go(p:Page){
    search=quick=false;
    if(p==='persona')return settings('persona');
    if(p==='settings')return settings('general');
    page=p;
    if (subpage) subpage.scrollTop=0;
    void tick().then(()=>document.querySelector<HTMLElement>('nav .item.current')?.scrollIntoView({block:'nearest'}));
  }
  function focus(key:WidgetKey){
    if(key==='places'){go('places');return;}
    if(isSection(key)){planner.section=key;go('notes');return;}
    desk.place({type:'add',key});
    go('home'); desk.focus=key;
  }
  function openSearch(){
    query='';selected=0;search=true;
  }
  function shortcut(e:KeyboardEvent){
    if(disabled||e.isComposing||document.querySelector('dialog[open]'))return;
    if(e.ctrlKey&&e.code==='KeyK'){e.preventDefault();openSearch();}
    if(e.altKey&&e.code==='Home'){e.preventDefault();go('home')}
  }
  async function run(command:string,payload?:Record<string,unknown>){
    desk.failure=null;
    try{
      if(await invoke(command,payload)===false) throw Error();
    }catch {desk.failure='home.error';}
  }
  async function submit(){
    const text=draft.trim();
    if(!text||busy||status!=='idle')return;
    busy=true;
    try{
      const local=await send(text);
      if(draft.trim()===text) draft='';
      if(!local)go('chat');
    }catch {desk.failure='home.error';}
    finally {busy=false;}
  }
  function talk(){
    if(status==='listening') {void run('voice_cancel');return;}
    if(!mic) {settings('voice');return;}
    go('chat');
    void run('voice_listen');
  }
</script>

<svelte:window onkeydown={shortcut} bind:innerWidth={railWidth}/>
{#snippet nav(p:Page,icon:IconName)}
  <button data-nav={p} class="item" title={pageTitle(p)} aria-label={pageTitle(p)} class:current={p===page}
    aria-current={p===page?'page':undefined} onclick={()=>go(p)}>
    <Icon name={icon} size={18}/>{#if !slim}<span>{pageTitle(p)}</span>{/if}
    {#if p==='orders'&&!desk.masked&&count>0}<small class="watch" data-order-count>{count}</small>{/if}
    {#if p==='commands'&&!desk.masked&&starts.offers.length}<small class="watch" data-start-count title={commandText('start.suggested')}>{starts.offers.length}</small>{/if}
    {#if p==='commands'&&demonstration.live}<small class="watch" title={t('demo.order')}>{demonstration.view?.steps.length}</small>{/if}
  </button>
{/snippet}
<div class="workspace" data-page={page} class:slim>
  <aside>
    <div class="brand" use:dragRegion={{ondouble:toggleMaximize}}>
      {#if !slim}<img src={logo} alt=""/><strong>{name}</strong>{/if}
      {#if railWidth>=1130}
        <button class="tiny" title={t(slim?'home.showNav':'home.hideNav')} aria-label={t(slim?'home.showNav':'home.hideNav')} onclick={()=>desk.toggleRail()}>
          <Icon name={slim?'panel-left-open':'panel-left-close'} size={17}/>
        </button>
      {:else}
        <img src={logo} alt={name}/>
      {/if}
    </div>
    <button class="searchbtn" title={t('home.search')+' · Ctrl + K'} aria-label={t('home.search')} onclick={openSearch}>
      <Icon name="search" size={16}/>{#if !slim}{t('home.search')}<kbd>Ctrl+K</kbd>{/if}
    </button>
    <nav>
      {#each links.slice(0,-1) as [p,icon],i}
        {#if i===4||i===9}<div class="section">{#if !slim}{t(i===4?'home.tools':'home.personal')}{/if}</div>{/if}
        {@render nav(p,icon)}
      {/each}
    </nav>
    {@render nav('settings','set')}
    <button class="profile" title={t('home.selectProfile')} aria-label={t('home.selectProfile')} onclick={()=>go('places')}>
      <i><Icon name={desk.current==='play'?'game':desk.current==='call'?'headphones':'briefcase-business'} size={18}/></i>
      {#if !slim}
        <span><b>{t(`board.${desk.current}`)}</b><small>{t('home.selectProfile')}</small></span><Icon name="chevrons-up-down" size={15}/>
      {/if}
    </button>
  </aside>
  <main>
    {#if page==='chat'}
      {#if !desk.masked&&!disabled}<Clarify {go}/>{/if}
      <div class="inner-chat">{@render chat()}</div>
    {:else}
      <div class="top" use:dragRegion={{ondouble:toggleMaximize}}>
        <div class="name">{pageTitle(page)}<small>{stamp.version}</small></div>
        <button class="presence" class:automatic title={t('home.privacy')} onclick={()=>settings('permissions')}>
          <span class="sound" class:playing={status==='listening'||status==='speaking'} aria-hidden="true">
            {#each [4,10,15,8,13,18,11,7,12,5] as h,i}<i style:height={h+'px'} style:animation-delay={-i*90+'ms'}></i>{/each}
          </span>
          {#if automatic}
            <span data-auto-access>{t('permissions.active_all')}</span>
            <span class="scope">{activity}</span>
          {:else}
            {activity}<span class="scope"><i></i>{t(desk.quiet?'board.call':cloud)}</span>
          {/if}
        </button>
        <div class="windowtools">
          <button class="tiny shield" title={t('home.privacy')} aria-label={t('home.privacy')} onclick={()=>settings('permissions')}><Icon name="shield-check" size={17}/></button>
          <button class="tiny" title={t('chat.pin_title')} aria-label={t('home.collapse')} onclick={pin}><Icon name="picture-in-picture-2" size={17}/></button>
          <button class="tiny" title={t('home.minimize')} aria-label={t('home.minimize')} onclick={()=>getCurrentWindow().minimize().catch(()=>{})}><Icon name="minus" size={16}/></button>
          <button class="tiny" title={t('home.maximize')} aria-label={t('home.maximize')} onclick={toggleMaximize}><Icon name="maximize-2" size={15}/></button>
          {#if !disabled}<QuitButton />{/if}
        </div>
      </div>
      {#if !desk.masked&&!disabled}<Clarify {go}/>{/if}
      <div class="scroll" bind:this={subpage} data-scroll>
        {#if page==='home'}
          <section class="home" data-home data-profile-id={desk.current}>
            <div class="hero">
              <div class="copy">
                <div class="date"><Icon name="calendar-days" size={16}/><span>{weekday}</span><i>·</i>{localNow.toLocaleTimeString(dateLocale(),{hour:'2-digit',minute:'2-digit'})}</div>
                <h1>{greeting}</h1>
                <p>{working&&!desk.masked?task?.title:t('home.prompt')}</p>
                <div class="hero-buttons">
                  {#if working}
                    <button class="action primary" onclick={()=>go('orders')}><Icon name="list-checks"/>{t('home.busy')}</button>
                  {:else}
                    <button class="action primary" onclick={talk}><Icon name="audio-lines" size={18}/>{t(status==='listening'?'home.stop':'home.talk')}</button>
                  {/if}
                  <button class="action" onclick={()=>quick=true}><Icon name="zap"/>{t('board.quick')}</button>
                </div>
              </div>
              <div class="actor"><Avatar view="full" {emotion} talking={talkingNow(status==='speaking')} onpoke={part=>invoke<string>('poke_avatar',{part})}/></div>
              <div class="hero-tools">
                <button class="tiny" title={t('home.personalize')} aria-label={t('home.personalize')} onclick={()=>go('persona')}><Icon name="sparkles"/></button>
                <button class="tiny" title={t('home.settings')} aria-label={t('home.settings')} onclick={()=>settings('island')}><Icon name="sliders-horizontal"/></button>
              </div>
            </div>
            {#if !desk.masked&&starts.offers.length}
              <button class="action offer" data-start-home onclick={()=>go('commands')}>
                <Icon name="bell"/>{commandText('start.suggested')} · {starts.offers.length}<span>{starts.offers[0].rule.name}</span><Icon name="arrow-right"/>
              </button>
            {/if}
            <Board selectionId={selection?.id??null} {go} {settings} {task} {hideTask}/>
          </section>
        {:else if page==='places'}
          <Places {go} {settings}/>
        {:else if page==='notes'}
          <DayWidgets {settings} {go} {prompt}/>
        {:else if page==='widgets'}
          <Board browse selectionId={selection?.id??null} {go} {settings} {task} {hideTask}/>
        {:else}
          <section class="page">
            {#if page!=='games'}<h1>{pageTitle(page)}</h1>{/if}
            {#if page==='orders'}
              {#if !desk.masked}<Recovery tasks/>{/if}
              {#if desk.masked}<p>{t('board.masked')}</p>
              {:else}<Orders {go} {task} {hideTask} {stop}/>{/if}
            {:else if page==='pc'}
              <p>{t('home.esc')}</p>
              <div class="buttons">
                <button class="action primary" onclick={()=>run('open_control_lab')}><Icon name="mouse-pointer-click"/>{t('home.lab')}</button>
                <button class="action" onclick={()=>go('places')}><Icon name="mon"/>{t('board.places')}</button>
                <button class="action" onclick={()=>focus('region')}><Icon name="scan"/>{t('board.region')}</button>
                <button class="action" onclick={()=>{go('chat');void run('mic_preference',{action:'explain'})}}><Icon name="mic"/>{t('home.guided')}</button>
                <button class="action" onclick={()=>settings('permissions')}><Icon name="shield-check"/>{t('home.privacy')}</button>
              </div>
            {:else if page==='docs'}
              {#if desk.masked}<p>{t('board.masked')}</p>{:else}<Papers commands={()=>go('commands')}/>{/if}
            {:else if page==='code'}<ProjectScope/>
            {:else if page==='commands'}
              {#if !desk.masked}<FlowEditor {selection} report={()=>go('docs')} classic={()=>settings('extensions')}/>{:else}<p>{t('board.masked')}</p>{/if}
            {:else}
              {#if desk.masked}<p>{t('board.masked')}</p>{:else}<GameNotes/>{/if}
            {/if}
          </section>
        {/if}
      </div>
      <footer>
        {#if desk.failure}
          <div role="alert"><button class="warning" onclick={()=>desk.failure=null}>{t(desk.failure)}<Icon name="x" size={14}/></button></div>
        {/if}
        <form onsubmit={e=>{e.preventDefault();void submit()}}>
          <button type="button" class="tiny plus" aria-label={t('home.full')} title={t('home.full')} onclick={()=>go('chat')}><Icon name="plus" size={19}/></button>
          <input data-input bind:value={draft} autocomplete="off" aria-label={t('home.input')} placeholder={t('home.input')}/>
          <button type="button" class="tiny wand" title={t('board.quick')} aria-label={t('board.quick')} onclick={()=>quick=true}><Icon name="wand-sparkles" size={18}/></button>
          <button type="button" class="tiny" title={t('home.pc')} aria-label={t('home.pc')} onclick={()=>go('pc')}><Icon name="mon" size={17}/></button>
          <span class="divider"></span>
          <button type="button" class="tiny" title={t(mic?'home.talk':'home.mic')} aria-label={t(mic?'home.talk':'home.mic')} onclick={talk}><Icon name="mic" size={18}/></button>
          {#if status==='idle'}
            <button type="submit" class="send" title={t('home.send')} aria-label={t('home.send')} disabled={busy||!draft.trim()}><Icon name="arrow-up" size={21}/></button>
          {:else}
            <button type="button" class="send" title={t('home.stop')} aria-label={t('home.stop')} onclick={stop}><Icon name="stop" size={18}/></button>
          {/if}
        </form>
        <div class="footnote">
          <button title={t('home.privacy')} onclick={()=>settings('permissions')}><Icon name="hard-drive" size={14}/>{t(cloud)}<Icon name="chevron-down" size={12}/></button>
          <button title={t('home.helpStop')} onclick={stop}>{t('home.stop')}<kbd>Esc ×2</kbd></button>
        </div>
      </footer>
    {/if}
  </main>

  {#if search}
    <Sheet title={t('home.goto')} onclose={()=>search=false}>
      <div data-switcher>
        <input type="search" data-start bind:value={query} aria-label={t('home.search')} placeholder={t('home.search')}
          oninput={()=>selected=0} onkeydown={e=>{
            if(e.key==='Enter'&&!e.isComposing){e.preventDefault();routes[selected]?.open()}
            if(e.key==='ArrowDown'||e.key==='ArrowUp'){
              e.preventDefault();
              selected=(selected+(e.key==='ArrowUp'?-1:1)+routes.length)%Math.max(1,routes.length);
              void tick().then(()=>document.querySelector('[data-switcher] .chosen')?.scrollIntoView({block:'nearest'}));
            }
          }}/>
        {#each routes as route,i}
          <button class="item" class:chosen={i===selected} onclick={route.open}><Icon name={route.icon}/>{route.title}</button>
        {:else}<p>{t('home.noMatch')}</p>{/each}
      </div>
    </Sheet>
  {:else if quick}
    <Sheet title={t('home.quickSettings')} onclose={()=>quick=false}>
      <button class="item" onclick={()=>{quick=false;void run('open_control_lab')}}><Icon name="mouse-pointer-click"/>{t('home.lab')}</button>
      {#each shortcuts as key}
        {@const w=definition(key)}
        <button class="item" onclick={()=>focus(key)}><Icon name={w.icon}/>{t(w.name)}</button>
      {/each}
      <button class="item" onclick={()=>go('commands')}><Icon name="workflow"/>{t('home.commandList')}</button>
    </Sheet>
  {/if}
</div>
<style>

  .workspace{
    --accent:color-mix(in srgb,var(--ink-v) 60%,var(--v-hi));
    --sub:color-mix(in srgb,var(--ink3) 61%,#918da3);
    --surface:color-mix(in srgb,var(--raised),var(--ink) 3%);
    --side:color-mix(in srgb,var(--panel),var(--ink) 3.5%);
    --gutter:clamp(19px,2.48vw,36px);
    display:grid;grid-template-columns:clamp(200px,15.4vw,232px) minmax(0,1fr);height:100%;
    color:var(--ink);background:radial-gradient(ellipse 78% 72% at 76% 18%,rgba(var(--v-rgb),.055),transparent),var(--panel);
    text-align:left;font-size:14px;font-weight:550;line-height:1.44
  }
  .workspace :global(*){box-sizing:border-box}
  .workspace :global(.icon svg){stroke-width:1.7}
  button,.brand,.profile i,.name,.top,.presence,.scope,.sound,.windowtools,.date,.hero-buttons,.hero-tools,.buttons,form,.footnote{
    display:flex;align-items:center
  }
  button,input{border:0;margin:0;padding:0;color:inherit;font:inherit;background:none}
  button{cursor:pointer;gap:9px;flex:none;transition:background-color .16s,color .16s}
  button:disabled{cursor:default}
  button:hover{color:var(--ink)}
  .item,.searchbtn,.tiny,.profile,.name,.presence,.profile span,.scope{min-width:0}
  .tiny{justify-content:center;height:34px;width:34px;color:var(--sub);border-radius:10px}
  .tiny:hover,.item:hover,.searchbtn:hover,.profile:hover,.chosen{background:var(--line);color:var(--ink)}
  kbd{border:1px solid var(--line);color:var(--sub);font-weight:600;font-family:inherit;font-size:10px;line-height:16px;border-radius:5px;padding:1px 5px;background:#ffffff06;white-space:nowrap}
  aside,nav,.profile span,main,.scroll,.copy,.page,footer{display:flex;flex-direction:column;min-height:0;min-width:0}
  aside{background:var(--side);border-right:1px solid var(--line);padding:0 12px;color:var(--sub);overflow:hidden}
  .brand{color:var(--ink);padding:0 5px 0 8px;height:clamp(58px,9vh,81px);flex:none;gap:8px}
  .brand img{width:36px;height:36px}
  .brand strong{font-size:23px;letter-spacing:-.052em;overflow:hidden;white-space:nowrap;text-overflow:ellipsis;font-weight:780}
  .brand .tiny,.searchbtn kbd{margin-left:auto}
  .searchbtn{min-height:38px;justify-content:flex-start;font-size:13px;line-height:1.3;background:#ffffff06;border-radius:11px;
    margin:0 3px 17px;border:1px solid var(--line);padding:0 9px 0 12px}
  nav{flex:1;gap:3px;overflow:auto;scrollbar-width:thin}
  .item{justify-content:flex-start;font-weight:610;font-size:14px;letter-spacing:-.012em;
    border-radius:11px;padding:7px 13px;gap:12px;min-height:clamp(34px,4.64vh,43px);color:var(--sub);width:100%;border:1px solid transparent}
  .item.current{color:var(--accent);background:rgba(var(--v-rgb),.14);border-color:rgba(var(--v-rgb),.12);font-weight:700}
  .section{text-transform:uppercase;color:color-mix(in srgb,var(--sub) 77%,var(--surface));letter-spacing:.09em;
    font-weight:690;font-size:10px;padding:clamp(11px,2.2vh,20px) 13px 6px}
  .profile{gap:11px;flex:none;border-top:1px solid var(--line);margin-top:12px;text-align:left;min-height:clamp(56px,8vh,76px);padding:8px 10px}
  .profile i{background:rgba(var(--v-rgb),.13);color:var(--accent);border-radius:10px;width:35px;height:35px;justify-content:center}
  .profile span{margin-right:auto;align-items:flex-start}
  .profile b{font-size:13px;color:var(--ink)}
  .profile small{font-size:11.5px}
  .workspace.slim{grid-template-columns:68px minmax(0,1fr)}
  .slim aside{padding-inline:9px}
  .slim .item,.slim .profile,.slim .brand,.slim .searchbtn{justify-content:center;padding-inline:0}
  .slim .brand .tiny{margin:0}
  .slim .section{padding:0;border-top:1px solid var(--line);margin:6px}
  .slim .item{min-height:clamp(32px,4.8vh,44px)}
  main{container:main / inline-size;position:relative;min-width:0;height:100dvh;overflow:hidden}
  .inner-chat{flex:1;min-width:0;min-height:0}
  .top{height:clamp(51px,7.08vh,64px);justify-content:space-between;position:relative;padding:0 var(--gutter);
    border-bottom:1px solid var(--line);background:color-mix(in srgb,var(--panel) 92%,transparent);flex:none;gap:10px}
  .name{font-weight:730;gap:9px;white-space:nowrap;overflow:hidden}
  .name small{font-weight:580;font-size:10.5px;color:var(--sub);padding:1px 6px;border-radius:6px;border:1px solid var(--line)}
  .presence{position:absolute;left:50%;translate:-50% 0;padding:0 15px;border:1px solid var(--line2);height:37px;
    border-radius:30px;font-size:12px;font-weight:605;color:var(--ink2);gap:9px;background:var(--island);white-space:nowrap}
  .presence:hover{border-color:var(--accent)}
  .presence.automatic{color:var(--warn);border-color:color-mix(in srgb,var(--warn) 52%,transparent)}
  .sound{gap:1.4px}
  .sound i{width:1.6px;background:var(--accent);border-radius:2px}
  .playing i{animation:pulse .56s ease-in-out infinite alternate}
  @keyframes pulse{0%{transform:scaleY(.38)}100%{transform:scaleY(1.17)}}
  @media(prefers-reduced-motion:reduce){.playing i{animation:none}}
  .scope{font-size:12px;color:var(--sub);line-height:14px;border-left:1px solid var(--line);margin-left:4px;padding-left:13px;gap:8px}
  .scope i{width:6px;height:6px;background:var(--ok);border-radius:50%}
  .windowtools{gap:3px}
  .offer{align-self:flex-start;max-width:100%}
  .offer span{white-space:nowrap;text-overflow:ellipsis;overflow:hidden;color:var(--sub)}
  .scroll{overflow-y:auto;overflow-x:hidden;padding:clamp(14px,2.67vh,25px) var(--gutter) 5px;flex:1 1 auto}
  .home,.page{width:100%;max-width:1680px;align-self:center;flex:none}
  .hero{isolation:isolate;position:relative;display:flex;align-items:center;overflow:hidden;border-radius:23px;
    height:clamp(268px,min(41.2vh,34cqw),480px);background:#211c3a url('../../assets/home/studio.png') center center/cover;
    border:1px solid #ffffff1c;color:#faf8ff}
  .hero::before{content:'';position:absolute;inset:0;z-index:-1;background:linear-gradient(90deg,rgba(14,11,31,.98),rgba(16,12,35,.88) 24%,rgba(21,15,43,.27) 51%,transparent 73%),linear-gradient(0deg,rgba(20,14,43,.45),transparent 40%)}
  .copy{z-index:1;align-items:flex-start;margin-left:4.45%;max-width:51%;pointer-events:none}
  .date{gap:9px;color:#e1dcf1ce;font-size:13px;font-weight:630;letter-spacing:-.01em}
  .date span::first-letter{text-transform:uppercase}
  .date i{font-style:normal;opacity:.6}
  .hero h1{font-size:clamp(31px,4.36cqw,58px);line-height:1.14;letter-spacing:-.055em;margin:16px 0 8px;font-weight:800}
  .hero p{font-size:clamp(14px,1.55cqw,19px);letter-spacing:-.022em;font-weight:510;margin:0;max-width:100%;
    color:#ded8e9;white-space:nowrap;overflow:hidden;text-overflow:ellipsis}
  .hero-buttons,.buttons{gap:11px;margin-top:clamp(20px,3.5vh,36px);pointer-events:auto}
  .action{border-radius:12px;min-height:45px;padding:10px 19px;justify-content:center;gap:8px;font-size:14px;font-weight:710;
    letter-spacing:-.013em;background:var(--surface);border:1px solid var(--line2);color:var(--ink)}
  .hero .action:not(.primary){backdrop-filter:blur(18px);background:#241b3dbf;color:#fcf8ff;border:1px solid #ffffff2d}
  .primary,.send{background:var(--accent);color:#141224;border-color:transparent}
  .action:hover,.send:enabled:hover{filter:brightness(1.12)}
  .primary:hover,.send:hover{color:#141224}
  .actor{position:absolute;left:68.5%;top:8%;height:159%;aspect-ratio:3/4;transform:translateX(-50%);pointer-events:auto}
  .actor :global(.avatar){height:100%;width:100%}
  .hero-tools{position:absolute;top:17px;right:18px;gap:8px;z-index:1}
  .hero-tools .tiny{border-radius:50%;height:36px;width:36px;color:#f8f4ff;background:#160e2f94;border:1px solid #ffffff33;backdrop-filter:blur(12px)}
  .hero-tools .tiny:hover{background:#160e2fce}


  .watch{border-radius:9px;background:var(--ink-v);color:var(--panel);padding:2px 6px;font-size:10px}
  .page h1{font-size:27px;margin:4px 0 17px;letter-spacing:-.032em}
  .page p{font-size:15px;max-width:660px;color:var(--sub);margin:0 0 18px}
  .page .action{align-self:flex-start}
  .buttons{margin-top:0;flex-wrap:wrap}
  .warning{font-size:13px;color:var(--warn);padding-bottom:7px}
  footer{padding:clamp(10px,1.6vh,18px) var(--gutter) clamp(13px,3.1vh,28px);flex:none;margin-top:auto}
  form{border:1px solid color-mix(in srgb,var(--line2),var(--accent) 7%);border-radius:19px;
    background:color-mix(in srgb,var(--surface) 95%,var(--v));height:clamp(54px,7.1vh,65px);gap:6px;padding:7px 14px}
  form:focus-within{border-color:var(--accent)}
  form input{flex:1;min-width:0;color:var(--ink);outline:none;padding:0 9px}
  input::placeholder{color:var(--sub);opacity:.92}
  .send{width:40px;height:40px;justify-content:center;border-radius:13px;margin-left:6px}
  .plus{border-radius:50%;border:1px solid var(--line2);background:#ffffff06}
  .divider{height:18px;width:1px;background:var(--line);margin:0 5px}
  .footnote{justify-content:space-between;padding:12px 6px 0;color:var(--sub);font-size:12px}
  .footnote button{gap:7px}
  [data-switcher] input{font-size:15px;background:var(--panel);padding:12px 14px;border-radius:10px;width:100%;margin-bottom:8px}
  @container main (width < 970px) {
    .top .name small{display:none}
    .hero-buttons{gap:8px}
    .action{padding:8px 14px;min-height:41px;font-size:13px}
    .hero h1{margin:12px 0 5px}
    .copy{max-width:53%;margin-left:4%}
    .actor{left:71%;top:9%;height:145%}
    .hero-tools{right:12px;top:12px}
    .hero-tools .tiny{width:31px;height:31px}
  }
  @container main (width < 800px) {
    .scope{display:none}
    .hero{height:clamp(212px,37vh,275px);border-radius:18px}
    .actor{left:75%;top:10%;height:141%}
    .hero .action{min-height:37px;padding:6px 11px;font-size:12px}
    .copy{max-width:59%}
    .hero-buttons{margin-top:16px}
    .hero-tools .tiny:first-child{display:none}
    .footnote{font-size:11px;padding-top:9px}
    .date{font-size:11px}
    .windowtools{gap:0}
  }
  @container main (width < 645px){
    .hero-buttons .action:last-child{display:none}
    .top .shield,.presence .sound,.wand{display:none}
    .presence{font-size:11px;height:29px;padding:0 9px}
    .actor{left:76%;top:14%;height:126%}
    .hero h1{font-size:27px}
    .name{font-size:13px}
    .scroll{padding-top:11px}
    .footnote{display:none}
    .plus,.send,.tiny{height:31px;width:31px}
    form{border-radius:15px;padding-inline:10px}
  }
  @media(max-height:740px){
    .brand{height:54px}
    .section{padding-top:8px}
    .profile,.searchbtn{margin-block:5px}
    .profile{min-height:51px}
    .item{font-size:13px}
    .footnote{padding-top:8px}
    footer{padding-block:9px 12px}
    .hero{height:clamp(206px,35vh,260px)}
  }
  @media(max-height:665px){
    .slim .item{min-height:29px;padding-block:4px}
    .slim .section{margin:2px 7px}
    .slim nav{gap:2px}
    .slim .brand{height:49px}
    .slim .searchbtn{min-height:34px;margin-top:0}
  }
  @media(max-height:580px){.footnote{display:none}.hero{height:204px}}
</style>
