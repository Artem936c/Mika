<script lang="ts">
  import { t } from '../i18n';
  import { debugBusy, type Action, type DebugTrace, type Position } from './session';

  let { trace, busy, act }: {
    trace?: DebugTrace | null; busy: boolean; act: (action: Action) => void;
  } = $props();

  const running = $derived(debugBusy(trace));
  const steps = ['over', 'into', 'out'] as const;
</script>

{#snippet position(title: string, point: Position)}
  <div class="position">
    <b>{title}</b>
    {#each point.frames as frame}
      <div class="frame"><code>{frame.name}</code><span>{frame.source === 'gesture' ? 'gesture.mjs' : 'inspector.mjs'} · {frame.line}</span></div>
    {/each}
    <div class="values">
      {#each Object.entries(point.locals) as [name, value]}
        {#if value !== null}<code>{name} = {String(value)}</code>{/if}
      {/each}
    </div>
  </div>
{/snippet}

<section class="debug-trace" aria-label={t('ide.trace_heading')}>
  <div class="heading">
    <strong>{t('ide.trace_heading')}</strong>
    {#if trace?.pid}<small>PID {trace.pid}</small>{/if}
  </div>
  {#if trace}
    <p role="status" class:ok={trace.phase === 'done'} class:warn={['failed','unknown','unverified'].includes(trace.phase)}>
      {t(`ide.trace_${trace.phase}`)}
    </p>
    {#if trace.launch}
      {@const launch = trace.launch}
      <small>{t('ide.trace_context', {job: launch.job, line: launch.bound})}</small>
      {#if trace.phase === 'ready'}
        <code class="command">"<bdi>{launch.program}</bdi>" inspector.mjs</code>
        <small>Node.js {launch.build} · D0 D65 D120 U400</small>
        <details>
          <summary>{t('ide.trace_details')}</summary>
          <dl>
            <dt>Node.js</dt><dd>{launch.sha256}</dd>
            <dt>inspector.mjs</dt><dd>{launch.driver}</dd>
            <dt>gesture.mjs</dt><dd>{launch.module}</dd>
          </dl>
        </details>
        <p>{t('ide.trace_limits')}</p>
      {/if}
    {/if}
    {#if trace.hit}{@render position(t('ide.trace_frame'), trace.hit)}{/if}
    {#if trace.after && trace.direction && trace.removed && trace.exit === 0}
      {@render position(t('ide.trace_after') + ' · ' + t(`ide.trace_${trace.direction}`), trace.after)}
    {/if}
    {#if trace.phase === 'paused'}<p>{t('ide.trace_step_help')}</p>{/if}
    {#if running}
      {@const id = trace.id}
      <div class="buttons">
        {#if trace.phase === 'ready' && trace.launch}
          <button class="bt pri" disabled={busy} onclick={() => act({ kind:'start_debug', id })}>{t('ide.trace_start')}</button>
        {:else if trace.phase === 'paused' && trace.hit && trace.pid}
          {#each steps as step}
            <button class="bt" disabled={busy} onclick={() => act({kind:'step_debug', id, step})}>{t(`ide.trace_${step}`)}</button>
          {/each}
        {/if}
        <button class="bt" disabled={busy || trace.phase === 'stopping'} onclick={() => act({kind:'stop_debug', id})}>
          {t('ide.trace_stop')}
        </button>
      </div>
    {/if}
  {:else}
    <p>{t('ide.trace_help')}</p>
  {/if}
  {#if !running && trace?.phase !== 'unknown'}
    <button class="bt" disabled={busy} onclick={() => act({kind:'prepare_debug'})}>{t('ide.trace_check')}</button>
  {/if}
</section>

<style>
  .debug-trace { margin: 12px 0; border: 1px solid var(--line2); border-radius: 12px;
    padding: 12px; background: rgba(var(--v-rgb), .05); font-size: 12px; overflow-wrap: anywhere; }
  .heading, .frame, .values, .buttons { display: flex; flex-wrap: wrap; align-items: center; gap: 6px; }
  .heading, .frame { justify-content: space-between; }
  .heading { font-size: 13px; }
  p, small, summary, .frame span, dt { font-size: 12px; color: var(--ink2); }
  p { margin: 7px 0 10px; }
  code, dd { font: 12px/1.55 'Cascadia Code', Consolas, monospace; user-select: text; }
  .command { display: block; margin: 6px 0; }
  .position { margin: 9px 0; padding: 9px; border-radius: 9px; background: rgba(0,0,0,.18); }
  .frame, .values { margin-top: 5px; }
  .values code { color: var(--ink-v); }
  .buttons, details { margin-top: 8px; }
  summary { cursor: pointer; }
  dl { margin: 6px 0 0; }
  dd { margin: 1px 0 6px; }
  .bt { font-size: 12px; padding: 7px 10px; white-space: normal; }
  .warn { color: var(--warn); }
  .ok { color: var(--ok); }
</style>
