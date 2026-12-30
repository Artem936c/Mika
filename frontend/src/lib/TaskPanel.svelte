<script lang="ts">
  // Plan of the running task: steps with their state, progress and a stop button.
  import { invoke } from '@tauri-apps/api/core';
  import Icon from './Icon.svelte';
  import { t } from './i18n';
  import { progress, type TaskView } from './task';

  let { task, onstop, onhide }: { task: TaskView; onstop: () => void; onhide: () => void } = $props();

  const p = $derived(progress(task));
  const waiting = $derived(task.order?.phase === 'paused' || task.order?.phase === 'waiting');
  let sending = $state(false);
  let errorAt = $state(0);

  async function act(action: 'pause' | 'resume' | 'cancel') {
    const order = task.order;
    if (!order) return onstop();
    if (sending && action !== 'cancel') return;
    sending = true;
    errorAt = 0;
    const ok = await invoke<boolean>('order_action', {
      taskId: order.task_id, epoch: order.epoch, action,
    }).catch(() => false);
    if (!ok) errorAt = order.seq;
    sending = false;
  }
</script>

<div class="task" class:fin={task.finished} class:bad={task.finished && !task.ok}>
  <div class="head">
    <b title={task.title}>{task.title}</b>
    <span class="cnt">
      {#if task.order}
        <span role="status" class:wait={waiting}>
          {task.order.phase === 'completed' && !task.ok ? t('task.failed') : t(`task.phase.${task.order.phase}`)}
        </span>
      {:else if task.finished}
        {t(task.ok ? 'task.done' : 'task.failed')}
      {/if}
      {#if p.total}
        {#if task.order || task.finished} · {/if}{t('task.progress', { done: p.done, total: p.total })}
      {/if}
    </span>
    {#if p.total}
      <span class="bar"><i style:width="{(p.done / p.total) * 100}%"></i></span>
    {/if}
    {#if task.finished}
      <button class="ib sm" title={t('task.hide')} aria-label={t('task.hide')} onclick={onhide}><Icon name="x" size={13} /></button>
    {:else}
      <button class="ib sm stop" title={t('task.stop')} aria-label={t('task.stop')} onclick={() => act('cancel')}><Icon name="stop" size={13} /></button>
    {/if}
  </div>
  {#if task.order?.windows}
    <div class="access">
      <Icon name="mon" size={12} />{t('task.phase.windows', { count: task.order.windows })}
      {#if task.order.focus} · {t('task.phase.focus')}{/if}
      {#if task.order.phase === 'paused'}
        <button class="bt sm" disabled={sending} onclick={() => act('resume')}>{t('task.resume')}</button>
      {:else}
        <button class="bt sm" disabled={sending} onclick={() => act('pause')}>{t('task.pause')}</button>
      {/if}
    </div>
  {/if}
  {#if task.order?.seq === errorAt && !task.finished}
    <div class="error" role="alert">{t(task.order.phase === 'paused' ? 'task.resume_failed' : 'task.action_failed')}</div>
  {/if}
  {#if p.total}
  <ol>
    {#each task.steps as s, i (i)}
      <li class={s.status} title={s.status === 'active' && task.order ? t(`task.phase.${task.order.phase}`) : t(`task.status.${s.status}`)}>
        <span class="mk">
          {#if s.status === 'active' && !task.finished}
            {#if waiting}<span class="pause-mark"></span>{:else}<span class="orb"></span>{/if}
          {:else if s.status === 'done'}<Icon name="check" size={12} />
          {:else if s.status === 'failed'}<Icon name="x" size={12} />
          {:else}<i class="dot"></i>{/if}
        </span>
        <span class="tx">{s.text}{#if s.note}<em> · {s.note}</em>{/if}</span>
      </li>
    {/each}
  </ol>
  {/if}
</div>

<style>
  .task {
    flex: none;
    margin: 0 14px 10px;
    padding: 10px 12px;
    border-radius: 16px;
    border: 1px solid rgba(var(--c-rgb), 0.28);
    background: rgba(var(--c-rgb), 0.06);
    font-size: 12.5px;
  }
  .task.fin {
    border-color: rgba(61, 220, 132, 0.3);
    background: rgba(61, 220, 132, 0.05);
  }
  .task.bad {
    border-color: rgba(255, 107, 125, 0.3);
    background: rgba(255, 107, 125, 0.06);
  }
  .head {
    display: flex;
    align-items: center;
    gap: 9px;
  }
  .head b {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: 13px;
    font-weight: 700;
  }
  .access { color: var(--mute); display: flex; flex-wrap: wrap; align-items: center; gap: 6px; margin-top: 6px; font-size: 12px; }
  .access button { margin-left: auto; }
  .error { margin-top: 5px; font-size: 12px; color: var(--bad); }
  .wait { color: var(--warn); }
  .cnt {
    margin-left: auto;
    flex: none;
    color: var(--mute);
    font-variant-numeric: tabular-nums;
  }
  .bar {
    flex: 1;
    min-width: 30px;
    height: 4px;
    border-radius: 2px;
    background: rgba(255, 255, 255, 0.1);
    overflow: hidden;
  }
  .bar i {
    display: block;
    height: 100%;
    border-radius: 2px;
    background: linear-gradient(90deg, var(--c), var(--v));
    transition: width 0.3s;
  }
  .ib.sm {
    flex: none;
    width: 26px;
    height: 26px;
  }
  .ib.stop {
    color: var(--bad);
    border-color: rgba(255, 107, 125, 0.4);
    background: rgba(255, 107, 125, 0.12);
  }
  ol {
    list-style: none;
    margin: 8px 0 0;
    padding: 0;
    max-height: 132px;
    overflow-y: auto;
    display: grid;
    gap: 4px;
  }
  li {
    display: flex;
    align-items: flex-start;
    gap: 8px;
    color: var(--mute);
    line-height: 1.35;
  }
  li.active {
    color: #fff;
    font-weight: 600;
  }
  li.done {
    color: var(--dim);
  }
  li.skipped .tx {
    text-decoration: line-through;
    color: var(--dim);
  }
  li.failed {
    color: var(--bad-ink);
  }
  .mk {
    flex: none;
    width: 14px;
    height: 17px;
    display: grid;
    place-items: center;
  }
  li.done .mk :global(.icon) {
    color: var(--ok);
  }
  li.failed .mk :global(.icon) {
    color: var(--bad);
  }
  .dot {
    width: 5px;
    height: 5px;
    border-radius: 50%;
    background: rgba(255, 255, 255, 0.3);
  }
  .pause-mark {
    width: 7px;
    height: 9px;
    border-inline: 2px solid var(--warn);
    box-sizing: border-box;
  }
  .orb {
    width: 11px;
    height: 11px;
    box-sizing: border-box;
    border-radius: 50%;
    border: 2px solid rgba(255, 255, 255, 0.15);
    border-top-color: var(--c);
    animation: rot 0.8s linear infinite;
  }
  @keyframes rot {
    to {
      rotate: 360deg;
    }
  }
  .tx {
    min-width: 0;
    word-break: break-word;
    user-select: text;
  }
  em {
    font-style: normal;
    font-weight: 400;
    color: var(--dim);
  }
  @media (prefers-reduced-motion: reduce) {
    .orb {
      animation: none;
    }
  }
</style>
