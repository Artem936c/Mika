<script lang="ts">
  import { onMount } from 'svelte';
  import { invoke } from '@tauri-apps/api/core';
  import { listen } from '@tauri-apps/api/event';
  import { voicePreview, formatPlayback, type VoicePreview } from './voiceNote';
  import { t } from './i18n';
  import Icon from './Icon.svelte';

  let {origin}:{origin?:string}=$props();
  let note = $state<VoicePreview | null>(null);
  let playing = $state(false);
  let elapsed = $state(0);
  let trouble = $state('');
  let editing = $state(false);
  let making = $state(false);
  let phrase = $state('');
  let audio: HTMLAudioElement | null = null;
  let revision = 0;

  function unload() {
    if (audio) {
      audio.onended = audio.onpause = audio.onplaying = audio.ontimeupdate = null;
      audio.pause();
      audio.removeAttribute('src');
      audio.load();
      audio = null;
    }
    playing = false;
    trouble = '';
    elapsed = 0;
    making = editing = false;
    phrase = '';
    note = null;
  }

  async function refresh() {
    const seq = ++revision;
    const incoming = voicePreview(await invoke('voice_note_preview',{origin}).catch(() => null));
    if (seq !== revision || incoming?.id === note?.id) return;
    unload();
    note = incoming;
  }

  onMount(() => {
    let closed = false;
    const subscribed = listen<{action?:string}>('mika://ui', e => {
      if (e.payload.action === 'voice_note' && !closed) void refresh();
    });
    void subscribed.then(() => { if (!closed) void refresh(); });
    return () => {
      closed = true;
      revision++;
      unload();
      void subscribed.then(off => off());
    };
  });

  function player() {
    if (!audio && note) {
      const a = new Audio(note.url);
      audio = a;
      a.onplaying = () => playing = true;
      a.onpause = () => playing = false;
      a.ontimeupdate = () => elapsed = a.currentTime * 1000;
      a.onended = () => { playing = false; elapsed = 0; a.currentTime = 0; };
    }
    return audio;
  }

  async function play() {
    const a = player();
    if (!a) return;
    trouble = '';
    if (!a.paused) {
      a.pause();
      return;
    }
    try { await a.play(); }
    catch { if (a === audio) trouble = t('note.failed'); }
  }

  function seek(ms: number) {
    const a = player();
    if (!a || !Number.isFinite(ms)) return;
    a.currentTime = ms / 1000;
    elapsed = ms;
  }

  function edit() {
    audio?.pause();
    phrase = note?.text ?? '';
    editing = true;
    trouble = '';
  }

  async function retake() {
    const id = note?.id;
    if (!id || making || !phrase.trim()) return;
    making = true;
    trouble = '';
    try {
      const ok = await invoke<boolean>('voice_note_retake', { id, text: phrase.trim() });
      if (note?.id !== id) return;
      if (ok) await refresh();
      else trouble = t('note.retakeFailed');
    } catch {
      if (note?.id === id) trouble = t('note.retakeFailed');
    } finally {
      if (note?.id === id) making = false;
    }
  }

  async function discard() {
    const id = note?.id;
    if (!id) return;
    audio?.pause();
    try {
      await invoke('voice_note_discard', { id });
      if (note?.id === id) await refresh();
    } catch {
      if (note?.id === id) trouble = t('note.deleteFailed');
    }
  }
</script>

{#if note}
  <section class="note" aria-label={t('note.local')}>
    <div class="top">
      <div class="heading">
        <span><Icon name="mic" size={13} />{t('note.local')}</span>
        <strong dir="auto">{note.recipient}</strong>
      </div>
      <button aria-label={t('note.discard')} title={t('note.discard')} onclick={discard}><Icon name="trash" /></button>
    </div>
    {#if editing}
      <textarea aria-label={t('note.edit')} maxlength="640" rows="2" disabled={making} bind:value={phrase}></textarea>
      <div class="controls">
        <button class="label" disabled={making || !phrase.trim()} onclick={retake}>{making ? t('note.progress') : t('note.retake')}</button>
        <button class="label" disabled={making} onclick={() => { editing = false; trouble = ''; }}>{t('note.cancel')}</button>
      </div>
    {:else}
    <p dir="auto">{note.text}</p>
    <div class="controls">
      <button class="play" aria-label={playing ? t('note.pause') : t('note.play')} onclick={play}>
        <Icon name={playing ? 'stop' : 'vol'} size={17} />
      </button>
      <input type="range" aria-label={t('note.position')} min="0" max={note.millis} step="10" value={elapsed}
        oninput={e => seek(e.currentTarget.valueAsNumber)} />
      <time>{formatPlayback(elapsed)} / {formatPlayback(note.millis)}</time>
    </div>
    {/if}
    <div class="bottom">
      <small>{note.account} · {t('note.private')}</small>
      {#if !editing}<button class="label" onclick={edit}>{t('note.edit')}</button>{/if}
    </div>
    {#if trouble}<small role="alert">{trouble}</small>{/if}
  </section>
{/if}

<style>
  .note {
    flex: none; margin: 0 14px 10px; padding: 12px 14px; border-radius: 18px;
    border: 1px solid var(--line); background: var(--glass); overflow: auto;
    display: grid; gap: 7px; max-height: min(208px, 36vh);
    min-width: 0; overflow-wrap: anywhere;
  }
  .top, .heading span, .controls { display: flex; align-items: center; gap: 8px; }
  .heading { flex: 1; display: grid; gap: 3px; font-size: 14px; }
  .heading span { font-size: 11px; color: var(--mute); font-weight: 700; letter-spacing: .04em; }
  p { margin: 0; font-size: 13px; line-height: 1.45; max-height: 54px; overflow: auto; user-select: text; }
  time, small { font-size: 11px; color: var(--mute); }
  time { font-variant-numeric: tabular-nums; white-space: nowrap; }
  input { flex: 1; min-width: 35px; accent-color: var(--accent, #ad96ff); cursor: pointer; }
  button { flex: none; width: 30px; height: 30px; display: grid; place-items: center;
    border: 0; border-radius: 50%; background: transparent; cursor: pointer; color: inherit; }
  .bottom { display: flex; flex-wrap: wrap; gap: 3px 10px; align-items: center; justify-content: space-between; }
  textarea { background: #0003; color: inherit; width: 100%; min-width: 0; box-sizing: border-box;
    padding: 6px 9px; border: 1px solid var(--line); border-radius: 9px; resize: none; font: inherit; font-size: 13px; }
  button.label { display: inline-flex; height: auto; width: auto; border-radius: 6px; padding: 4px 0;
    color: #c5baff; font: inherit; font-weight: 700; font-size: 11px; }
  button:disabled { opacity: .55; cursor: default; }
  button:hover { background: var(--glass); }
  button:focus-visible { outline: 2px solid currentColor; }
  button.play { background: #baa8ff; color: #201735; }
  small[role="alert"] { color: #ffafac; }
</style>
