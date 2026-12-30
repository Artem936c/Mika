<script lang="ts">
  import { onDestroy } from 'svelte';
  import { prefersReducedMotion } from 'svelte/motion';
  import source from '../../assets/voice/mika-intro.mp3?url';
  import { frameUrl, HEAD_CROP } from '../avatar';
  import { t } from '../i18n';

  let { disabled = false }: { disabled?: boolean } = $props();
  // The approved 4.2-second recording, split into 64 intervals.
  // Heights are sqrt(RMS / peak RMS) of the original mono signal.
  const peaks = [
    10, 14, 78, 96, 80, 55, 59, 64, 78, 24, 14, 8, 7, 6, 6, 52,
    49, 75, 99, 96, 71, 73, 60, 66, 31, 22, 68, 52, 25, 9, 5, 5,
    5, 5, 73, 75, 74, 64, 81, 100, 52, 29, 27, 26, 66, 79, 62, 82,
    93, 59, 72, 70, 84, 30, 55, 86, 78, 51, 40, 27, 7, 5, 5, 4,
  ];
  const layers = ['mouth-shut', 'mouth-ajar', 'mouth-oo'] as const;
  const crop = `width:${100 / HEAD_CROP.w}%;left:${(-HEAD_CROP.x * 100) / HEAD_CROP.w}%;top:${(-HEAD_CROP.y * 400) / (3 * HEAD_CROP.w)}%`;
  let track: HTMLAudioElement;
  let button: HTMLButtonElement;
  let playing = $state(false);
  let failed = $state(false);
  let index = $state(0);
  let generation = 0;
  let frame = 0;
  const peak = $derived(peaks[index] ?? 0);
  const mouth = $derived(frameUrl(peak > 57 ? 'mouth-ajar' : peak > 28 ? 'mouth-oo' : 'mouth-shut'));
  const label = $derived(t(playing ? 'voice.sample_stop' : 'voice.sample_play'));

  function update() {
    if (!playing) return;
    index = Math.floor((track.currentTime / 4.2) * peaks.length);
    frame = requestAnimationFrame(update);
  }

  function finish() {
    generation++;
    cancelAnimationFrame(frame);
    playing = false;
    index = 0;
  }

  function stop() {
    finish();
    track?.pause();
    if (track && track.readyState > 0) track.currentTime = 0;
  }

  async function toggle() {
    if (playing) return stop();
    const attempt = ++generation;
    failed = false;
    playing = true;
    try {
      await track.play();
      if (attempt === generation) update();
    } catch {
      if (attempt === generation) {
        finish();
        failed = true;
      }
    }
  }

  // The sample never uses the current provider, voice queue or microphone.
  // Give other settings and the microphone test exclusive playback.
  $effect(() => { if (disabled) stop(); });
  onDestroy(stop);
</script>

<svelte:window
  onkeydown={(e) => { if (playing && e.key === 'Escape') stop(); }}
  onpointerdown={(e) => { if (playing && !button.contains(e.target as Node)) stop(); }}
/>
<svelte:document onvisibilitychange={() => { if (document.hidden && playing) stop(); }} />
<div class="voice-sample" class:playing>
  <audio bind:this={track} src={source} preload="auto" onended={finish}></audio>
  <div class="portrait" aria-hidden="true">
    <img src={frameUrl('joy')} alt="" style={crop} />
    {#if !prefersReducedMotion.current}
      {#each layers as layer}
        {@const url = frameUrl(layer)}
        <img src={url} alt="" style={crop} hidden={!playing || url !== mouth} />
      {/each}
    {/if}
  </div>
  <div class="recording">
    <div class="caption"><strong>{t('voice.sample_title')}</strong> <small>{t('voice.sample_local')}</small></div>
    <p>{t('voice.sample_transcript')}</p>
    <div class="controls">
      <button bind:this={button} type="button" {disabled} aria-label={label} title={label} onclick={toggle}>
        {#if playing}
          <svg aria-hidden="true" viewBox="0 0 20 20"><rect x="4" y="4" width="12" height="12" rx="2" /></svg>
        {:else}
          <svg aria-hidden="true" viewBox="0 0 20 20"><path d="M5 3.6c0-.95 1.06-1.52 1.85-1.02l10 6.4c.75.48.75 1.56 0 2.04l-10 6.4C6.06 17.92 5 17.35 5 16.4Z" /></svg>
        {/if}
      </button>
      <div class="wave" aria-hidden="true">
        {#each peaks as value, i (i)}
          <i class:heard={playing && i <= index} style:height={Math.max(3, value * .27) + 'px'}></i>
        {/each}
      </div>
      <time datetime="PT4.2S">0:0{playing ? Math.min(4, Math.floor(index * 4.2 / peaks.length)) : 4}</time>
    </div>
    {#if failed}<small role="alert">{t('voice.sample_error')}</small>{:else}<small>{t('voice.sample_note')}</small>{/if}
  </div>
</div>

<style>
  .voice-sample {
    display: flex;
    align-items: center;
    gap: 16px;
    padding: 15px 18px;
    margin: 0 0 14px;
    border-radius: 18px;
    border: 1px solid rgba(var(--v-rgb), .28);
    background: linear-gradient(120deg, rgba(var(--v-rgb), .12), rgba(var(--v-rgb), .025));
    container-type: inline-size;
  }
  .portrait {
    flex: 0 0 80px;
    aspect-ratio: 1;
    position: relative;
    overflow: hidden;
    border-radius: 50%;
    background: rgba(var(--v-rgb), .18);
    box-shadow: 0 0 0 4px rgba(var(--v-rgb), .09);
  }
  .playing .portrait { box-shadow: 0 0 0 4px rgba(var(--v-rgb), .31); }
  img { position: absolute; max-width: none; pointer-events: none; }
  img[hidden] { display: none; }
  .recording { min-width: 0; flex: 1; }
  .caption, .controls, .wave, button { display: flex; align-items: center; }
  .caption { flex-wrap: wrap; column-gap: 10px; row-gap: 2px; }
  strong { font-size: 15px; }
  small { display: block; font-size: 12px; color: var(--ink2); line-height: 1.4; }
  p { margin: 4px 0 0; font-size: 13px; line-height: 1.45; }
  .controls { gap: 12px; margin: 10px 0 8px; }
  button {
    flex: none;
    width: 36px;
    height: 36px;
    justify-content: center;
    border-radius: 50%;
    border: 0;
    background: var(--v);
    color: white;
    cursor: pointer;
  }
  button:hover { filter: brightness(1.09); }
  button:disabled { opacity: .5; cursor: default; }
  button:focus-visible { outline: 2px solid var(--ink-v); outline-offset: 3px; }
  svg { width: 19px; height: 19px; fill: currentColor; }
  time { font: 500 12px var(--mono); color: var(--ink2); }
  .wave { flex: 1; gap: 2px; height: 28px; }
  .wave i { flex: 1; border-radius: 3px; background: rgba(var(--v-rgb), .42); }
  .wave i.heard { background: var(--ink-v); }
  @container (max-width: 390px) {
    .portrait { flex-basis: 50px; align-self: flex-start; }
    .wave { gap: 1px; }
  }
  @container (max-width: 270px) {
    .portrait { display: none; }
  }
</style>
