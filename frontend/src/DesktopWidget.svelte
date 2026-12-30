<script lang="ts">
  import { onMount } from 'svelte';
  import { getCurrentWindow } from '@tauri-apps/api/window';
  import { listen } from '@tauri-apps/api/event';
  import { invoke } from '@tauri-apps/api/core';
  import { definition, parseProjection, type Projection } from './lib/widgets/catalog';
  import { t } from './lib/i18n';
  import { dragRegion } from './lib/drag';
  import Icon from './lib/Icon.svelte';

  let view=$state<Projection|null>(null);
  let spec=$derived(view?definition(view.key):null);
  let generation=0;
  function act(action:'unpin'|'show'|'move') {
    return invoke('desk_gesture',{action}).catch(()=>{view=null;});
  }
  let expire=0;
  async function update(clear=false){
    const seq=++generation;
    if (clear) view=null;
    const raw=await invoke('desk_frame').catch(()=>null);
    if (generation!==seq) return;
    view=parseProjection(raw);
    clearTimeout(expire);
    expire=window.setTimeout(()=>{view=null;},7500);
  }
  onMount(()=>{
    let moved=0;
    const off=listen('mika://desk-refresh',()=>void update()).then(fn=>{void update(true);return fn;});
    const offUi=listen<{action:string}>('mika://ui',e=>{
      if(e.payload?.action==='settings_changed'||e.payload?.action==='language_changed') void update(true);
    });
    const offDrag=import.meta.env.DEV && new URLSearchParams(location.search).has('mock') ?null:
      getCurrentWindow().onMoved(()=>{
        clearTimeout(moved);
        moved=window.setTimeout(()=>void act('move'),210);
      });
    const recovery=setInterval(()=>void update(),5500);
    return ()=>{
      generation++;
      clearTimeout(expire);clearTimeout(moved);clearInterval(recovery);
      for(const p of [off,offUi,offDrag]) if(p) void p.then(f=>f());
    };
  });
</script>

<div class="desk" data-pin-frame={view?.status??'offline'} style:--signal={spec?.tone??'var(--sub)'}>
  <header use:dragRegion title={t('board.drag')}>
    <i><Icon name={spec?.icon??'layout-grid'} size={17}/></i>
    <b>{spec?t(spec.name):t('home.widgets')}</b>
    <button data-reveal title={t('board.home')} aria-label={t('board.home')} onclick={()=>act('show')}><Icon name="out" size={14}/></button>
    <button data-unpin title={t('board.hide')} aria-label={t('board.hide')} onclick={()=>act('unpin')}><Icon name="x" size={15}/></button>
  </header>
  <div class="info">
    {#if view?.status==='live'}
      <strong>{view.headline}</strong>
      {#each view.lines as line}<span>{line}</span>{/each}
      {#if view.progress!==undefined}
        <footer>
          <div class="track" role="progressbar" aria-label={t('board.status')} aria-valuenow={view.progress} aria-valuemin="0" aria-valuemax="100">
            <div style:width={view.progress+'%'}></div>
          </div>
          <b>{view.progress}%</b>
        </footer>
      {/if}
    {:else}
      <small><Icon name={view?.status==='masked'?'lock-keyhole':'wifi-off'}/>{view?.headline??t('board.offline')}</small>
    {/if}
  </div>
</div>

<style>
  .desk{--sub:var(--ink3);display:flex;flex-direction:column;gap:13px;box-sizing:border-box;
    height:100dvh;width:100dvw;min-width:0;min-height:0;overflow:hidden;padding:14px 17px 18px;
    background:linear-gradient(155deg,color-mix(in srgb,var(--raised) 92%,var(--signal)),var(--raised) 85%);
    color:var(--ink);border-radius:19px;border:1px solid var(--line2);font-size:14px}
  header,i,button,footer,small{display:flex;align-items:center;gap:8px}
  header{cursor:move;flex:none;min-width:0;margin-right:-6px;gap:5px}
  header b{margin-right:auto}
  button{padding:0;justify-content:center;cursor:pointer;width:27px;height:27px;border-radius:8px;border:0;flex:none;background:none;color:var(--sub)}
  button:hover{background:var(--line);color:var(--ink)}
  i{color:var(--signal);margin-right:4px}
  .info{min-height:0;flex:1;display:flex;flex-direction:column;justify-content:safe center;gap:6px;font-variant-numeric:tabular-nums;overflow:auto}
  strong,span,b{overflow:hidden;white-space:nowrap;text-overflow:ellipsis;flex-shrink:0}
  header b{flex-shrink:1}
  strong{font-size:clamp(15px,5.6vw,26px);letter-spacing:-.035em}
  span,small{font-size:13px;color:var(--sub)}
  footer{font-size:12px;margin-top:6px;gap:12px}
  .track{background:var(--line);height:6px;flex:1;border-radius:3px;overflow:hidden}
  .track div{height:100%;background:var(--signal)}
  @media(max-height:175px),(max-width:270px){
    .desk{padding:8px 12px 12px;gap:6px;font-size:13px;border-radius:14px}
    .info{gap:3px}
    footer{margin-top:1px}
    header{gap:0}
  }
</style>
