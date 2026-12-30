<script lang="ts">
  import { onDestroy } from 'svelte';
  import { invoke } from '@tauri-apps/api/core';
  import { t, isMessageKey } from '../i18n';

  let { session, file }: { session: number; file: number } = $props();
  type Choice = { token: string; title: string; process: string; pid: number; display: number[] };
  type Fragment = { text: string; lines: number[]; limited: boolean; disk: boolean };
  let choices = $state.raw<Choice[]>([]);
  let selected = $state.raw<Choice | undefined>();
  let fragment = $state.raw<Fragment | undefined>();
  let busy = $state(false);
  let seconds = $state(0);
  let error = $state('');
  let generation = 0;
  let timer: ReturnType<typeof setInterval> | undefined;

  function reset() {
    ++generation;
    clearInterval(timer);
    if (choices.length || selected) {
      void invoke('ide_window_cancel', { key: session, file }).catch(() => {});
    }
    choices = [];
    selected = undefined;
    fragment = undefined;
    seconds = 0;
    busy = false;
    error = '';
  }

  function fail(reason: unknown) {
    reset();
    const key = 'ide.' + reason;
    error = isMessageKey(key) ? t(key) : t('ide.window_error');
  }

  async function list() {
    if (busy || selected) return;
    const turn = ++generation;
    error = '';
    busy = true;
    try {
      const result = await invoke<Choice[]>('ide_window_choices', { key: session, file });
      if (turn !== generation) return;
      choices = result;
      if (!choices.length) error = t('ide.window_empty');
      busy = false;
    } catch (reason) {
      if (turn === generation) fail(reason);
    }
  }

  async function read(choice: Choice, turn: number) {
    try {
      const result = await invoke<Fragment>('ide_window_read', { key: session, file, token: choice.token });
      if (turn !== generation) return;
      fragment = result;
      busy = false;
    } catch (reason) {
      if (turn === generation) fail(reason);
    }
  }

  function choose(choice: Choice) {
    if (busy || selected) return;
    const turn = ++generation;
    selected = choice;
    choices = [];
    busy = true;
    seconds = 5;
    timer = setInterval(() => {
      if (turn !== generation) return;
      seconds--;
      if (seconds === 0) {
        clearInterval(timer);
        void read(choice, turn);
      }
    }, 1000);
  }

  onDestroy(reset);
</script>

<section class="window-choice">
  <h5>{t('ide.window_title')}</h5>
  <p>{t('ide.window_scope')}</p>
  {#if error}<p class="warn" role="alert">{error}</p>{/if}
  {#if selected}
    <bdi>{selected.title}</bdi>
    <small>{selected.process} · {selected.pid}</small>
    {#if fragment}
      <pre>{fragment.text}</pre>
      <p>{t(fragment.disk ? 'ide.window_disk' : 'ide.window_copy')}</p>
      {#if fragment.lines.length}
        <p>{t('ide.window_lines', {lines: fragment.lines.join(', ')})}</p>
      {:else}
        <p>{t('ide.window_diff')}</p>
      {/if}
      {#if fragment.limited}<p>{t('ide.window_limit')}</p>{/if}
      <p>{t('ide.window_checks')}</p>
      <button class="bt" onclick={reset}>{t('ide.window_clear')}</button>
    {:else}
      <p role="status">{seconds ? t('ide.window_wait', {n: seconds}) : t('ide.window_reading')}</p>
      <button class="bt" onclick={reset}>{t('ide.window_cancel')}</button>
    {/if}
  {:else if choices.length}
    <p>{t('ide.window_allow')}</p>
    {#each choices as choice}
      <button class="bt item" onclick={() => choose(choice)}>
        <bdi>{choice.title}</bdi>
        <small>{choice.process} · {choice.pid} · {t('ide.window_monitor', {x:choice.display[0], y:choice.display[1]})}</small>
      </button>
    {/each}
    <button class="bt" onclick={reset}>{t('ide.window_cancel')}</button>
  {:else}
    <button class="bt" disabled={busy} onclick={list}>{t('ide.window_choose')}</button>
  {/if}
</section>

<style>
  .window-choice { margin-top: 15px; padding-top: 13px; border-top: 1px solid var(--line); }
  h5 { font-size: 13px; margin: 0 0 8px; }
  p, small { font-size: 12px; color: var(--ink2); margin: 6px 0 10px; }
  small, bdi { display: block; overflow-wrap: anywhere; }
  .warn { color: var(--warn); }
  .bt { font-size: 12px; padding: 7px 10px; white-space: normal; }
  .item { width: 100%; text-align: left; display: block; margin: 7px 0; }
  .item small { margin: 3px 0 0; }
  pre { max-height: 145px; white-space: pre-wrap; overflow: auto; font: 12px/1.6 Consolas, monospace;
    border-radius: 9px; color: var(--ink-v); background: rgba(0,0,0,.2); padding: 9px; }
</style>
