<script lang="ts">
  import FieldPicker from './FieldPicker.svelte';
  import { onMount, tick } from 'svelte';
  import { invoke } from '@tauri-apps/api/core';
  import { listen } from '@tauri-apps/api/event';
  import { t } from './lib/i18n';
  import { cellArea, validFrame, visibleGrid, type Area, type TargetFrame } from './lib/target_grid';

  let frame = $state<TargetFrame | null>(null);
  let accepted = $state(false);
  let cells = $derived(frame?.mode === 'grid' ? visibleGrid(frame.display, frame.path, frame.generation) : []);
  let area = $derived(frame && cellArea(frame.display, frame.path, frame.generation));
  let tiny = $derived(!!frame && !!area && Math.min(area.w, area.h) < 158 * frame.display.scale);
  let lower = $derived(!!frame && !!area && area.y + area.h / 2 > frame.display.y + frame.display.h / 2);

  function place(a: Area, f: TargetFrame): string {
    const { x, y, w, h } = f.display;
    return 'left:' + ((a.x - x) / w * 100) + '%;top:' + ((a.y - y) / h * 100)
      + '%;width:' + (a.w / w * 100) + '%;height:' + (a.h / h * 100) + '%';
  }
  const paint = () => new Promise<void>(resolve => requestAnimationFrame(() => resolve()));

  onMount(() => {
    let request = 0;
    let disposed = false;
    const refresh = async () => {
      const n = ++request;
      const candidate = await invoke<unknown>('target_grid_frame').catch(() => null);
      if (n !== request || disposed) return;
      accepted = false;
      frame = validFrame(candidate) ? candidate : null;
      if (!frame) return;
      const generation = frame.generation;
      await tick();
      await paint();
      await paint();
      if (n !== request || disposed) return;
      const ok = await invoke<boolean>('target_grid_painted', { generation }).catch(() => false);
      if (n === request && !disposed) {
        accepted = ok;
        if (!ok) frame = null;
      }
    };
    const stop = listen<number>('mika://grid', () => void refresh());
    void stop.then(() => refresh()).catch(() => { frame = null; });
    return () => {
      disposed = true;
      void stop.then(unlisten => unlisten()).catch(() => {});
    };
  });
</script>

{#if frame?.mode === 'fragment'}
  {#key frame.generation}
    <FieldPicker {frame} active={accepted} />
  {/key}
{:else if frame}
  {@const f = frame}
  <div class="guide" class:tiny class:lower data-guide={accepted ? 'painted' : 'pending'} aria-hidden="true">
    {#if f.mode === 'grid'}
      {#if f.path.length && area}<div class="spotlight" style={place(area, f)}></div>{/if}
      {#each cells as cell (cell.n)}
        <div class="cell" data-cell={cell.n} style={place(cell, f)}>
          {#if !tiny}
            <span class="badge">{cell.n}</span>
            <i class="cross"></i>
          {/if}
        </div>
      {/each}
      {#if tiny}
        <div class="lens">
          {#each cells as cell}<span>{cell.n}</span>{/each}
        </div>
      {/if}
    {:else if f.mode === 'point' && f.point}
      <div class="ring" data-cell="point"
        style:left={((f.point.x - f.display.x) / f.display.w * 100) + '%'}
        style:top={((f.point.y - f.display.y) / f.display.h * 100) + '%'}>
        <i class="cross"></i>
      </div>
    {:else}
      {#each f.tags as tag (tag.n)}
        <div class="tag" class:scroll={f.mode==='scroll'} data-cell={tag.n} style={place(tag, f)}>
          {#if f.mode === 'arrow'}
            <svg class="arrow" class:flip={tag.y - f.display.y < 56 * f.display.scale} viewBox="0 0 36 44" fill="none">
              <path d="M17 4v32M5 24l12 12 12-12" stroke="#121528" stroke-width="9" stroke-linecap="round" stroke-linejoin="round"/>
              <path d="M17 4v32M5 24l12 12 12-12" stroke="currentColor" stroke-width="5" stroke-linecap="round" stroke-linejoin="round"/>
            </svg>
          {:else}
            <span class="badge">{#if f.mode === 'scroll'}<svg width="12" height="16" viewBox="0 0 12 16" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M2.5 5 6 1.5 9.5 5M6 1.5v13M2.5 11 6 14.5 9.5 11"/></svg>{/if}{tag.n}</span>
          {/if}
        </div>
      {/each}
    {/if}
    <div class="ribbon">
      <svg viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.6" aria-hidden="true">
        <rect x="1.75" y="2.75" width="16.5" height="12" rx="2"/><path d="M10 15v2M6 17.5h8"/>
      </svg>
      <strong>{t('guide.screen')} {f.display.id}</strong>
      {#if f.path.length}<b>{f.path.join(' › ')}</b>{/if}
      <span>{f.mode === 'grid' ? t('guide.grid') : f.mode === 'numbers' ? t('guide.numbers') : f.mode === 'scroll' ? t('guide.scroll') : f.mode === 'fields' ? t('field.guide') : t('guide.point')}</span>
      {#if f.path.length && f.mode === 'grid'}<span class="back">{t('guide.back')}</span>{/if}
      <span class="exit" title={t('guide.close')}><kbd>Esc</kbd> × 2</span>
    </div>
  </div>
{/if}

<style>
  .guide {
    position:fixed; inset:0; pointer-events:none; color:var(--c); font-variant-numeric:tabular-nums;
    --dark:#0c1123; --shade:0 3px 12px #0606204d;
  }
  .cell,.tag,.ring,.spotlight {position:absolute; box-sizing:border-box}
  .spotlight {box-shadow:0 0 0 110vmax #090c2030,0 0 0 2px var(--c)}
  .cell {border:1px solid #ecfaffd9; box-shadow:inset 0 0 0 1px #070e2c82}
  .tiny .cell {border-width:0 1px 1px 0; box-shadow:none}
  .badge {display:grid; place-items:center; box-sizing:border-box; width:31px; height:31px; font-weight:800;
    background:var(--dark); border:1.5px solid currentColor; box-shadow:var(--shade);
    font-size:16px; border-radius:11px; position:absolute; left:10px; top:10px}
  .cross {position:absolute; top:50%; left:50%; width:13px; height:13px; transform:translate(-50%,-50%);
    filter:drop-shadow(0 0 1px var(--dark))}
  .cross::before,.cross::after {content:''; position:absolute; background:#fff; border-radius:2px}
  .cross::before {left:0; width:100%; top:45%; height:2px}
  .cross::after {top:0; height:100%; left:45%; width:2px}
  .tag,.ring {border:2px solid var(--c); box-shadow:0 0 0 1px var(--dark),inset 0 0 0 1px var(--dark),var(--shade)}
  .tag {border-radius:7px}
  .tag .badge {top:-1px; left:-1px; width:25px; height:23px; font-size:13px; border-radius:6px}
  .tag.scroll {border-radius:12px; background:rgb(119 139 255 / 5%)}
  .tag.scroll .badge {display:flex;justify-content:center;align-items:center;gap:6px;top:7px;left:7px;border-radius:10px;width:49px;height:30px;font-size:15px}
  .arrow {position:absolute; left:50%; width:36px; height:44px; bottom:calc(100% + 5px); transform:translateX(-50%)}
  .arrow.flip {top:calc(100% + 5px); bottom:auto; transform:translateX(-50%) rotate(180deg)}
  .ring {width:42px; height:42px; transform:translate(-50%,-50%); border-radius:50%}
  .lens,.ribbon {position:absolute; left:50%; transform:translateX(-50%); bottom:18px; border:1px solid #b7c7f259;
    border-radius:17px; background:var(--dark); box-shadow:var(--shade); color:#f4f7ff}
  .lower .ribbon,.lower .lens {top:18px; bottom:auto}
  .ribbon {display:flex; padding:10px 16px; align-items:center; gap:10px; font-size:13px; white-space:nowrap}
  .ribbon svg {width:18px; height:18px; color:var(--c)}
  .ribbon strong,.ribbon b {color:var(--c)}
  .ribbon span {padding-left:12px; border-left:1px solid #ffffff35}
  .ribbon .back,.exit {color:#c2c9e6}
  kbd {font:inherit; padding:1px 5px; background:#262a42; border-radius:5px; border:1px solid #ffffff33}
  .lens {display:grid; grid-template-columns:repeat(3,1fr); gap:3px; padding:6px; bottom:73px}
  .lower .lens {top:73px}
  .lens span {display:grid; place-items:center; color:var(--c); background:#232940; border-radius:8px;
    font-size:16px; font-weight:750; width:42px; height:34px}
  @media (max-width:690px) { .ribbon .back {display:none} }
  @media (max-width:490px) { .ribbon span:not(.exit) {display:none} }
  @media (forced-colors:active) {
    .cell,.tag,.ring,.badge,.lens,.ribbon {border-color:Highlight}
    .cross::before,.cross::after {background:Highlight}
    .arrow {color:Highlight}
  }
</style>
