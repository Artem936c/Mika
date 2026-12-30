<script lang="ts">
  import { onMount } from 'svelte';
  import { invoke } from '@tauri-apps/api/core';
  import { getCurrentWindow } from '@tauri-apps/api/window';
  import { onLiveEvent } from './model/live.svelte';
  import { listen } from '@tauri-apps/api/event';
  import { t } from './i18n';
  import Icon from './Icon.svelte';

  type Action = 'missing' | 'choose' | 'permission' | 'point' | 'select' | 'changed' | 'ready' | 'measure' | 'no_signal' | 'verified';
  type View = { revision: number; selected: string; target: string | null; devices: string[];
    allowed: boolean; quiet: boolean; action: Action; levels: number[] };
  let view = $state<View | null>(null);
  let pending = $state(false);
  let problem = $state('');
  let requests = 0;
  let stage = $derived(view?.action);
  let listening = $derived(stage === 'measure');
  let verified = $derived(stage === 'verified');

  let button = $state<HTMLButtonElement>();
  $effect(() => {
    const target = button;
    const revision = view?.revision;
    if (!target || !revision || stage !== 'point') return;
    let frame = 0;
    let closed = false;
    let pointing = false;
    const hint = (position: number[] | null) =>
      void invoke('mic_hint', { revision, position }).catch(() => {});
    const clear = () => {
      if (!pointing) return;
      pointing = false;
      onLiveEvent({ type: 'body_target', source: 'lesson', revision });
      hint(null);
    };
    const measure = () => {
      if (closed) return;
      const rect = target.getBoundingClientRect();
      const x = rect.x + rect.width / 2, y = rect.y + rect.height / 2;
      if (!rect.width || !rect.height || document.hidden || !target.contains(document.elementFromPoint(x, y))) {
        clear();
        return;
      }
      pointing = true;
      hint([x / innerWidth, y / innerHeight]);
      const figure = target.closest('.chat')?.querySelector('.girlbox')?.getBoundingClientRect();
      if (!figure) return;
      const dx = x - (figure.left + figure.width / 2);
      const dy = y - (figure.top + figure.height * 0.61);
      onLiveEvent({ type: 'body_target', source: 'lesson', revision,
        side: dx < 0 ? -1 : 1, pitch: dy / Math.max(80, Math.abs(dx) * 0.8) });
    };
    const request = () => {
      cancelAnimationFrame(frame);
      if (!closed) frame = requestAnimationFrame(measure);
    };
    const observer = new ResizeObserver(request);
    observer.observe(target);
    const box = target.closest('section');
    if (box) observer.observe(box);
    document.addEventListener('visibilitychange', request);
    window.addEventListener('resize', request);
    document.addEventListener('scroll', request, true);
    let off: Promise<() => void> | undefined;
    try { off = getCurrentWindow().onMoved(request).catch(() => () => {}); } catch { /* browser */ }
    request();
    return () => {
      closed = true;
      cancelAnimationFrame(frame);
      observer.disconnect();
      document.removeEventListener('visibilitychange', request);
      window.removeEventListener('resize', request);
      document.removeEventListener('scroll', request, true);
      void off?.then(fn => fn());
      clear();
    };
  });

  async function refresh() {
    const sequence = ++requests;
    const next = await invoke<View | null>('mic_lesson').catch(() => null);
    if (sequence !== requests) return;
    if (view?.revision !== next?.revision) problem = '';
    view = next;
  }

  async function act(action: string, name?: string) {
    if (!view || pending) return;
    pending = true;
    problem = '';
    try {
      const ok = await invoke<boolean>('mic_action', { revision: view.revision, action, name });
      await refresh();
      if (!ok) problem = t('coach.error');
    } catch { problem = t('coach.error'); }
    finally { pending = false; }
  }

  onMount(() => {
    let closed = false;
    const off = listen<{action?:string}>('mika://ui', ({payload}) => {
      if (!closed && payload.action === 'mic_lesson') void refresh();
    });
    void off.then(() => { if (!closed) void refresh(); }).catch(() => {});
    return () => {
      closed = true;
      requests++;
      void off.then(fn => fn()).catch(() => {});
    };
  });
</script>

{#if view && stage}
  {@const v = view}
  <section data-mic-lesson={stage} class:verified class:listening aria-label={t('coach.title')}>
    <header>
      <i><Icon name={verified ? 'check' : 'mic'} size={17} /></i>
      <strong>{t('coach.title')}</strong>
      {#if v.quiet}<span class="quiet" data-on-call><Icon name="mute" size={13}/>{t('coach.quiet')}</span>{/if}
      <button class="dismiss" data-dismiss aria-label={t('coach.close')} onclick={() => act('close')}><Icon name="x" size={14}/></button>
    </header>
    <p aria-live="polite">
      {#if stage === 'point' && v.target && !problem}
        <button class="suggest" bind:this={button} data-mic-target disabled={pending} onclick={() => act('choose', v.target ?? undefined)}>
          <span aria-hidden="true">→</span> {v.target}
        </button>
        {t('coach.pick')}
      {:else}
        {problem || t(`coach.${stage}`, { name: v.target ?? '' })}
      {/if}
    </p>
    <div class="actions">
      <select class:aim={stage === 'point'} aria-label={t('coach.input')} value={v.selected}
        disabled={pending || listening || !v.devices.length}
        onchange={e => act('choose', e.currentTarget.value)}>
        {#if !v.devices.includes(v.selected)}<option value="" disabled>{t('coach.empty')}</option>{/if}
        {#each v.devices as name}
          <option value={name} disabled={v.devices.indexOf(name) !== v.devices.lastIndexOf(name)}>{name}</option>
        {/each}
      </select>
      {#if !listening}
        {#if verified}
          <button class="primary" onclick={() => act('close')}>{t('coach.done')}</button>
        {:else if ['point','ready','no_signal'].includes(stage)}
          <button class="primary" data-next disabled={pending || !v.allowed}
            onclick={() => act(stage === 'no_signal' ? 'retry' : 'next')}>
            {t(stage === 'point' ? 'coach.hand' : stage === 'ready' ? 'coach.test' : 'coach.retry')}
          </button>
        {:else}
          <button class="primary" disabled={pending} onclick={() => act('refresh')}>{t('coach.refresh')}</button>
        {/if}
      {/if}
    </div>
    <footer>
      <div class="scale" role="meter" aria-label={t('coach.level')} aria-valuemin="0" aria-valuemax="100" aria-valuenow={v.levels.at(-1) ?? 0}>
        {#each Array(40) as _, i}
          {@const level = v.levels[i] ?? 0}
          <b data-level class:full={level > 0} style:height={Math.max(14, level) + '%'}></b>
        {/each}
      </div>
      <small>{t('coach.local')}</small>
    </footer>
  </section>
{/if}

<style>
  section { margin:0 13px 8px; padding:12px 14px 10px; flex:none; min-width:0;
    background:linear-gradient(120deg,rgba(var(--v-rgb),.11),transparent 88%),var(--raised);
    border:1px solid rgba(var(--v-rgb),.35); border-radius:16px; container-type:inline-size;
    max-height:38vh; overflow:auto; }
  section.verified {border-color:color-mix(in srgb,var(--ok),transparent 55%)}
  header,footer,.actions,.quiet {display:flex; align-items:center; gap:8px; min-width:0}
  strong {font-size:14px; line-height:1.3; color:var(--ink)}
  header > i {display:grid; place-items:center; color:var(--ink-v); flex:none}
  .verified header > i {color:var(--ok)}
  .quiet {gap:5px; font-size:11px; color:var(--c); font-weight:700}
  button,select {border:1px solid var(--line2); background:var(--panel); border-radius:10px; min-height:33px; cursor:pointer; font-size:12px}
  button {padding:0 11px; font-weight:750; flex:none}
  button.suggest {border:none; background:transparent; color:var(--c); padding:0; min-height:22px;
    text-align:left; margin-right:4px; overflow-wrap:anywhere; font-size:13px}
  .suggest span {font-size:15px}
  .suggest:hover {text-decoration:underline}
  .dismiss {margin-left:auto; display:grid; place-items:center; min-height:24px; width:24px; padding:0; border:none; background:transparent; color:var(--ink2)}
  select {flex:1; min-width:0; color:var(--ink); padding:0 7px; text-overflow:ellipsis}
  select.aim {border-color:var(--c); box-shadow:0 0 0 2px rgba(var(--c-rgb),.1)}
  button.primary {background:var(--v-deep); border-color:var(--v-mid); color:var(--on-v)}
  button:hover {filter:brightness(1.2)}
  button:disabled, select:disabled {opacity:.65; cursor:default}
  p {font-size:12px; color:var(--ink2); margin:5px 0 10px; overflow-wrap:anywhere}
  footer {margin-top:8px; justify-content:space-between; gap:14px}
  small {color:var(--ink3); font-size:10.5px}
  .scale {min-width:60px; flex:1; display:flex; align-items:center; gap:2px; height:21px}
  .scale b {min-width:1px; flex:1; background:var(--dim); border-radius:3px}
  .scale b.full {background:var(--c)}
  .verified .scale b.full {background:var(--ok)}
  @container (max-width:310px) {
    .actions {flex-wrap:wrap} select {flex:1 1 130px} .actions button {flex:1 0 auto}
    header {gap:5px} strong {font-size:12px} footer {gap:6px} .scale {gap:1px}
    small {max-width:58%; text-align:right}
  }
</style>
