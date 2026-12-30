<script lang="ts">
  import { invoke } from '@tauri-apps/api/core';
  import { t } from './lib/i18n';
  import Icon from './lib/Icon.svelte';
  import { fieldCell, fieldDrag, type EdgePair, type FieldBox, type TargetFrame } from './lib/target_grid';

  let { frame, active }: { frame: TargetFrame; active: boolean } = $props();
  let viewport = $derived(frame.tags[0]);
  let grid = $state(false);
  let route = $state<number[]>([]);
  let first = $state<EdgePair | null>(null);
  let cursor = $state<FieldBox | null>(null);
  let bad = $state(false);
  let busy = $state(false);
  let failed = $state(false);
  let selected = $derived(grid ? fieldCell(viewport, route) : cursor);
  let cells = $derived(Array.from({length: 9}, (_, n) => ({
    n: n + 1, box: fieldCell(viewport, [...route,n + 1])
  })).filter(item => item.box));

  let narrow = $derived(grid && selected && ((selected[2]-selected[0])*viewport.w<120*frame.display.scale
    || (selected[3]-selected[1])*viewport.h<98*frame.display.scale));
  function local(e: PointerEvent): EdgePair {
    return [e.clientX / window.innerWidth, e.clientY / window.innerHeight];
  }
  function start(e: PointerEvent) {
    if (!active || busy || e.button !== 0 || !e.isPrimary) return;
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
    first = local(e);
    cursor = null;
    bad = false;
  }
  function drag(e: PointerEvent, done: boolean) {
    if (!first || !e.isPrimary) return;
    cursor = fieldDrag(viewport, first, local(e));
    if (done) {
      first = null;
      bad = !cursor;
    }
  }
  function position([x,y,r,b]: FieldBox) {
    return 'left:' + x*100 + '%;top:' + y*100 + '%;width:' + (r-x)*100 + '%;height:' + (b-y)*100 + '%';
  }
  async function finish(area: FieldBox | null) {
    if (!active || busy) return;
    busy = true;
    try {
      await invoke('widget_fragment', { generation: frame.generation, area });
    } catch {
      failed = true;
      busy = false;
    }
  }
</script>

<div class="picker" data-guide={active ? 'painted' : 'pending'} class:chosen={!!selected}>
  {#if !grid}
    <button type="button" class="draw" aria-label={t('field.dragging')} disabled={!active || busy}
      onpointerdown={start} onpointermove={e => drag(e, false)} onpointerup={e => drag(e, true)}
      onpointercancel={() => { first = null; cursor = null; }}></button>
  {/if}
  {#if selected}
    <div class="area" style={position(selected)}><i></i><i></i><i></i><i></i></div>
  {/if}
  {#if grid}
    {#each cells as cell (cell.n)}
      {#if cell.box}
        <button disabled={!active || busy} class="cell" style={position(cell.box)}
          aria-label={t('field.zoom', { n: cell.n })} onclick={() => route = [...route, cell.n]}>
          <span>{cell.n}</span>
        </button>
      {/if}
    {/each}
  {/if}

  {#if narrow && cells.length}
    <aside class:right={selected && selected[0] < .5} aria-label={t('field.grid')}>
      {#each cells as cell (cell.n)}
        <button type="button" onclick={() => route = [...route,cell.n]}
          disabled={!active || busy} aria-label={t('field.zoom',{n:cell.n})}>{cell.n}</button>
      {/each}
    </aside>
  {/if}
  <div class="tools" class:above={selected && selected[1] > 0.5} class:drawing={!!first}>
    <span class="hint" class:invalid={bad || failed}>
      <Icon name="shield" size={15}/>
      {failed ? t('field.blocked') : bad ? t('field.small') : selected ? t('field.local') : t('field.drag')}
    </span>
    {#if grid && route.length}
      <button type="button" aria-label={t('field.zoomBack')} title={t('field.zoomBack')}
        onclick={() => route = route.slice(0,-1)}><Icon name="back" /> {route.join(' › ')}</button>
    {/if}
    <button type="button" aria-pressed={grid} onclick={() => { grid = !grid; route = []; cursor = null; bad = false; }}>
      {grid ? t('field.dragging') : t('field.grid')}
    </button>
    {#if selected}
      <button class="confirm" type="button" disabled={!active || busy} onclick={() => finish(selected)}>
        <Icon name="check" />{t('field.confirm')}
      </button>
    {/if}
    <button type="button" disabled={!active || busy} title={t('field.cancel')} aria-label={t('field.cancel')} onclick={() => finish(null)}>
      <Icon name="x" />
    </button>
  </div>
</div>

<style>
  .picker{position:fixed;inset:0;border:2px solid var(--c);background:#06092223;box-sizing:border-box}
  .picker.chosen{background:transparent}
  button{border:0;background:transparent;cursor:pointer}
  .draw{position:fixed;inset:0;width:100%;height:100%;cursor:crosshair;touch-action:none}
  .area,.cell{position:fixed;box-sizing:border-box}
  .area{border:2px solid var(--c);box-shadow:0 0 0 110vmax #05081965;pointer-events:none}
  .area i{position:absolute;width:7px;height:7px;border-radius:2px;background:white;box-shadow:0 0 0 1px #06092263}
  .area i:nth-child(odd){left:-4px}.area i:nth-child(even){right:-4px}
  .area i:nth-child(-n+2){top:-4px}.area i:nth-child(n+3){bottom:-4px}
  .cell{display:grid;place-items:center;padding:0;border:1px solid #fff9;overflow:clip}
  .cell span{background:#11152e;color:white;padding:2px 7px;border-radius:6px;line-height:1.5}
  aside{display:grid;grid-template-columns:repeat(3,1fr);gap:3px;padding:6px;background:#0b0f21f7;border:1px solid #efefff30;
    border-radius:15px;position:fixed;top:50%;left:12px;transform:translateY(-50%);box-shadow:0 3px 18px #06082059}
  aside.right{left:auto;right:12px}
  aside button{display:grid;place-items:center;box-sizing:border-box;height:28px;width:30px;font-size:14px;font-weight:700;
    background:#ffffff16;border-radius:7px}
  aside button:hover{color:var(--c);background:#ffffff30}
  .cell:hover{background:#73d2ff38}
  .tools{display:flex;align-items:center;gap:5px;position:fixed;left:50%;transform:translateX(-50%);bottom:12px;
    padding:6px;max-width:calc(100vw - 22px);width:max-content;flex-wrap:wrap;justify-content:center;
    background:#0b0f21f7;color:#fafaff;border:1px solid #efefff30;border-radius:16px;box-shadow:0 4px 18px #05051e50}
  .tools.drawing{visibility:hidden}.tools.above{bottom:auto;top:12px}
  .hint,.tools button{display:inline-flex;align-items:center;justify-content:center;gap:6px;min-height:30px;
    font-size:12px;font-weight:680;padding:0 9px}
  .hint :global(i){color:var(--c)}.invalid{color:#ffc65c}
  .tools button{border-radius:10px;background:#ffffff13}
  .tools button:hover,.tools button[aria-pressed=true]{background:#ffffff23}
  .tools button.confirm{background:var(--c);color:#0b1421;font-weight:800}
  @media(max-width:535px),(max-height:110px){.hint{display:none}.tools{bottom:3px;padding:3px;gap:3px}.tools button{font-size:11px;padding:0 6px}}
</style>
