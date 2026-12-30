<script lang="ts">
  import Icon from '../Icon.svelte';
  import {g,gameName,preset,validProbe,zones,type Probe,type Zone} from './game';
  import {games as s} from './session.svelte';

  const axes=['x','y','w','h'] as const;
  let token=$state<number>();
  let win=$derived(s.choices?.find(w=>w.token===token));
  let area=$state<Probe>(preset('objective'));
  let ready=$derived(win&&validProbe(area,win));
  let limits=$derived({
    x:100-area.w,y:100-area.h,
    w:Math.min(80,100-area.x,Math.floor(5000/area.h)),
    h:Math.min(75,100-area.y,Math.floor(5000/area.w)),
  });
  function choose(zone:Zone){
    area={...preset(zone),label:area.label};
  }
  function center(e:MouseEvent&{currentTarget:HTMLButtonElement}){
    const r=e.currentTarget.getBoundingClientRect();
    const x=e.detail?(e.clientX-r.left)*100/r.width:50;
    const y=e.detail?(e.clientY-r.top)*100/r.height:50;
    area.x=Math.max(0,Math.min(limits.x,Math.round(x-area.w/2)));
    area.y=Math.max(0,Math.min(limits.y,Math.round(y-area.h/2)));
  }
  function sample(){
    if(win&&ready)void s.act('look',{token:win.token,probe:{...area}});
  }
</script>

<section data-game-windows class="gn-panel ga">
  <div class="gn-row">
    <h3>{g(win?'probe':'windows')}</h3>
    <div class="gn-wrap">
      <small class="gn-warm"><Icon name="timer" size={13}/>{g('left',{n:s.seconds})}</small>
      <button class="gn-text" data-game-cancel onclick={()=>s.act('cancel')}>{g('cancel')}</button>
    </div>
  </div>
  {#if s.active}
    <small><Icon name="gamepad-2"/>{gameName(s.active.key)} · {g('slotN',{n:s.active.key.slot})}
      {#if win} · {win.process} · {win.title}{/if}
    </small>
  {/if}
  {#if win}
    <div class="gn-row">
      <div class="gn-wrap">
        {#each zones as z}
          <button data-game-zone={z} aria-pressed={area.zone===z} onclick={()=>choose(z)}>{g('zone.'+z)}</button>
        {/each}
      </div>
      <button class="gn-text" onclick={()=>token=undefined}>{g('changeWindow')}</button>
    </div>
    <small>{g('areaHelp')}</small>
    <div class="ga-plan">
      <button class="ga-window" data-game-map style:aspect-ratio={Math.max(1,Math.min(2.6,win.width/win.height))}
        aria-label={g('mapLabel')} title={g('areaHelp')} onclick={center}>
        <span style:left={area.x+'%'} style:top={area.y+'%'} style:width={area.w+'%'} style:height={area.h+'%'}></span>
      </button>
      <div class="ga-controls">
        {#each axes as axis}
          <label>
            <span>{g(axis)} <b>{area[axis]}%</b></span>
            <input type="range" data-game-axis={axis} min={axis==='w'?10:axis==='h'?5:0} max={limits[axis]} step="1" bind:value={area[axis]}/>
          </label>
        {/each}
      </div>
    </div>
    <small>{g('probeHelp')}</small>
    <div class="ga-submit">
      <label>{g('label')}
        <input data-game-label type="text" maxlength="56" autocomplete="off" spellcheck="false"
          bind:value={area.label} placeholder={g('labelExample')} aria-invalid={!ready}/>
      </label>
      <button class="gn-primary" data-game-read disabled={s.busy||!ready} onclick={sample}>
        <Icon name="scan-eye"/>{g('sample')}
      </button>
    </div>
    {#if !ready}<small class="gn-warm" role="alert">{g('err.zone')}</small>{/if}
  {:else}
    <p>{g('explain')}</p>
    {#each s.choices??[] as w}
      <button class="gn-control ga-choice" data-game-window onclick={()=>token=w.token}>
        <Icon name="gamepad-2"/>{w.title} · {w.process}
      </button>
    {:else}
      <small>{g('noWindows')}</small>
      <button onclick={()=>s.act('windows')}>{g('refresh')}</button>
    {/each}
  {/if}
</section>

<style>
  .ga{container:area / inline-size;gap:10px}
  .ga-submit{display:grid;grid-template-columns:1fr auto;align-items:end;gap:12px}
  .ga-submit button{min-height:42px}
  .ga .ga-choice{justify-content:flex-start;padding:14px;text-align:left}
  .ga-plan{display:grid;grid-template-columns:1.4fr 1fr;align-items:center;gap:18px}
  .ga button.ga-window,.ga button.ga-window:hover:not(:disabled){
    position:relative;width:100%;padding:0;overflow:hidden;cursor:crosshair;
    background-color:#1c1b34;background-image:linear-gradient(#d7c6ff18 1px,transparent 1px),linear-gradient(90deg,#d7c6ff18 1px,transparent 1px);
    background-size:10% 10%;border:1px solid #baa7eb88;border-radius:10px;
  }
  .ga-window span{position:absolute;box-sizing:border-box;border:2px solid #d9ccff;background:#ad8aff50;border-radius:4px}
  .ga-controls{display:grid;gap:6px}
  .ga-controls label{display:grid;gap:2px;font-size:12px}
  .ga-controls span{display:flex;justify-content:space-between;font-variant-numeric:tabular-nums}
  .ga-controls input[type=range]{appearance:auto;accent-color:var(--accent);cursor:pointer;height:15px;margin:0;padding:0}
  @container area (width<420px){
    .ga-plan,.ga-submit{grid-template-columns:1fr;gap:12px}
    .ga-controls{grid-template-columns:1fr 1fr;gap:8px 16px}
  }
</style>
