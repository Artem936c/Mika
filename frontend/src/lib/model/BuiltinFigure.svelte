<script lang="ts">
  import { onMount } from 'svelte';
  import { prefersReducedMotion } from 'svelte/motion';
  import type { Emotion, EyeLayer, MouthLayer } from '../avatar';
  import { FigureMotion } from './figure';
  import { drawFigure, loadFigure, restImage } from './figurePaint';
  import type { bodyTrack } from './live.svelte';
  import { accentAt } from './behavior';
  import { currentPhrase } from './voice.svelte';
  import { mannerOf } from './manner';
  import { model } from './state.svelte';

  let { track, emotion, eyes, mouth }: {
    track: typeof bodyTrack;
    emotion: Emotion;
    eyes: EyeLayer | null;
    mouth: MouthLayer | null;
  } = $props();

  let canvas: HTMLCanvasElement;
  let loaded = $state(false);
  let painted = $state(false);
  let visible = $state(true);
  let revision = $state(0);

  onMount(() => {
    let gone = false;
    const measure = () => {
      const scale = window.devicePixelRatio || 1;
      const rect = canvas.getBoundingClientRect();
      if (!rect.width || !rect.height) return;
      canvas.width = Math.round(rect.width * scale);
      canvas.height = Math.round(rect.height * scale);
      // Repaint the new backing store even if motion is disabled.
      revision += 1;
    };
    const observe = new ResizeObserver(measure);
    observe.observe(canvas);
    const visibility = () => (visible = !document.hidden);
    visibility();
    document.addEventListener('visibilitychange', visibility);
    window.addEventListener('resize', measure);
    loadFigure().then(() => {
      if (gone) return;
      measure();
      loaded = true;
    }).catch(() => { /* Keep the relaxed still. */ });
    return () => {
      gone = true;
      observe.disconnect();
      document.removeEventListener('visibilitychange', visibility);
      window.removeEventListener('resize', measure);
    };
  });

  const reduced = $derived(prefersReducedMotion.current || !model.look.motion_percent);
  let suspended = false;
  $effect(() => {
    const next = reduced || !model.windowShown || !visible;
    if (next !== suspended) track.discardMotion(performance.now());
    suspended = next;
  });
  $effect(() => {
    if (!loaded || !visible || !model.windowShown) return;
    const ctx = canvas.getContext('2d');
    if (!ctx) return;
    const still = reduced;
    const motion = new FigureMotion();
    let request = 0;
    let last = -Infinity;
    function paint(now: number) {
      if (!ctx) return;
      if (now - last >= 1000 / 30 - 1) {
        const cue = track.at(now, still);
        const amount = model.look.motion_percent / 100;
        const manner = mannerOf(model.look.persona);
        const sound = currentPhrase();
        const accent = sound ? accentAt(sound.accents, now - sound.startedAt) * manner.hands : 0;
        const look = cue.gaze ? cue.side < 0 ? 'eyes-left' : 'eyes-right' : eyes;
        const pose = motion.step(
          { ...cue, idle: model.look.idle_actions, reduced: still, accent: accent * amount, energy: manner.sway * amount },
          emotion, now / 1000, (now - last) / 1000,
        );
        try {
          drawFigure(ctx, pose, { face: emotion, eyes: still ? null : look, mouth: still ? null : mouth });
          painted = true;
        } catch {
          painted = false;
          return;
        }
        last = now;
      }
      if (!still) request = requestAnimationFrame(paint);
    }
    if (still) {
      // Track size changes even for a silent, motionless avatar.
      void revision;
      paint(performance.now());
    } else request = requestAnimationFrame(paint);
    return () => cancelAnimationFrame(request);
  });
</script>

{#if !painted}<img data-mika-rest class="rest" src={restImage} alt="" draggable="false" />{/if}
<canvas bind:this={canvas} data-mika-figure data-ready={painted ? 'yes' : 'no'} class:rendered={painted}></canvas>

<style>
  .rest, canvas {
    position: absolute;
    height: 100%;
    top: 0;
    user-select: none;
  }
  .rest { width: 100%; left: 0; }
  canvas {
    width: calc(100% * 824 / 600);
    left: calc(-100% * 111 / 600);
    visibility: hidden;
  }
  canvas.rendered { visibility: visible; }
</style>
