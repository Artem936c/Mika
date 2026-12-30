<script lang="ts">
  import { prefersReducedMotion } from 'svelte/motion';
  import BuiltinFigure from './model/BuiltinFigure.svelte';
  import { hitFigure } from './model/figurePaint';
  import { fade } from 'svelte/transition';
  import {
    BLINK,
    HEAD_CROP,
    MOUTH_STEP_MS,
    blinkPause,
    canBlink,
    canGesture,
    frameUrl,
    gesturePause,
    idleGesture,
    isEmotion,
    nextMouth,
    type AvatarView,
    type Emotion,
    type EyeLayer,
    type Gesture,
    type MouthLayer,
  } from './avatar';
  import ModelView from './model/ModelView.svelte';
  import Portrait from './model/Portrait.svelte';
  import { pickShow, stillName } from './model/show';
  import { model } from './model/state.svelte';
  import { bodyTrack, locate, react } from './model/live.svelte';
  import type { TouchPart } from './model/touch';
  import { mouthNow, voice } from './model/voice.svelte';

  let {
    track = bodyTrack,
    view = 'full',
    emotion = 'neutral',
    talking = false,
    size,
    onpoke,
  }: {
    track?: typeof bodyTrack;
    view?: AvatarView;
    emotion?: Emotion;
    /** Moves the lips. */
    talking?: boolean;
    /** Round chip of this diameter, px. Without it the avatar fills its parent's width. */
    size?: number;
    /** A click on her, with the part of a living model it hit; without it she is not clickable. */
    /** The face the click brought, when the program tells it: her body follows it. */
    onpoke?: (part: TouchPart | null) => Promise<unknown> | void;
  } = $props();

  // The built-in pictures, a picture of the chosen model, or the model itself.
  const show = $derived(
    pickShow(view, {
      modelId: model.id,
      hasStills: model.stills.has(stillName(emotion, false)),
      failed: model.failed !== '',
    }),
  );

  /** Clicks on her so far: the living model hops on each. */
  let pokes = $state(0);

  let blinkEyes = $state<EyeLayer | null>(null);
  let gesture = $state<Gesture | null>(null);
  let mouth = $state<MouthLayer | null>(null);

  // A blink wins over a glance; lips while talking win over a quiet smile.
  const eyes = $derived(blinkEyes ?? gesture?.eyes ?? null);
  const shownMouth = $derived(talking ? mouth : (gesture?.mouth ?? null));

  const still = $derived(prefersReducedMotion.current || !model.look.motion_percent || !model.windowShown);

  // Blinking: a short run of eye layers, then a random pause.
  $effect(() => {
    if (still || !canBlink(emotion)) {
      blinkEyes = null;
      return;
    }
    let timer: ReturnType<typeof setTimeout>;
    const blink = (step: number) => {
      const [layer, ms] = BLINK[step];
      blinkEyes = layer;
      timer = step + 1 < BLINK.length ? setTimeout(() => blink(step + 1), ms) : setTimeout(() => blink(0), blinkPause(Math.random()));
    };
    timer = setTimeout(() => blink(0), blinkPause(Math.random()));
    return () => clearTimeout(timer);
  });

  // Idle life: now and then she glances aside or smiles with her mouth closed.
  $effect(() => {
    if (still || !model.look.idle_actions || !canGesture(emotion) || talking) {
      gesture = null;
      return;
    }
    let timer: ReturnType<typeof setTimeout>;
    const next = () => {
      gesture = idleGesture(Math.random());
      timer = setTimeout(() => {
        gesture = null;
        timer = setTimeout(next, gesturePause(Math.random()));
      }, gesture.ms);
    };
    timer = setTimeout(next, gesturePause(Math.random()));
    return () => clearTimeout(timer);
  });

  // Lips while she talks.
  $effect(() => {
    if (still || !talking) {
      mouth = null;
      return;
    }
    const face = emotion;
    const timer = setInterval(() => {
      // While the voice sounds the mouth shuts in its pauses.
      const sound = voice.playing ? mouthNow(performance.now()) : null;
      mouth = sound && sound.open < 0.25 ? null : nextMouth(face, mouth, Math.random());
    }, MOUTH_STEP_MS);
    return () => clearInterval(timer);
  });

  function poke(e: MouseEvent) {
    if (!onpoke) return;
    const hit = hitFigure(e.currentTarget as HTMLElement, e.clientX, e.clientY);
    if (hit === null) return;
    e.stopPropagation();
    const part = hit ?? (show === 'live' ? locate(e.clientX, e.clientY) : null);
    const when = bodyTrack.cuts;
    const asked = onpoke(part);
    if (!part) {
      pokes += 1;
      return;
    }
    // Her body answers the face the click brought (decision 0055).
    Promise.resolve(asked)
      .then((face) => { if (when === bodyTrack.cuts) react(part, isEmotion(face) ? face : undefined); })
      .catch(() => { if (when === bodyTrack.cuts) react(part); });
  }

  // In the head chip the frame is enlarged and shifted so the face fills the circle.
  const figStyle = $derived(
    view === 'head'
      ? `width:${100 / HEAD_CROP.w}%;left:${(-HEAD_CROP.x / HEAD_CROP.w) * 100}%;top:${(-HEAD_CROP.y / HEAD_CROP.w) * (4 / 3) * 100}%`
      : '',
  );
</script>

<!-- svelte-ignore a11y_click_events_have_key_events -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<span
  class="avatar"
  class:chip={size !== undefined}
  class:head={view === 'head'}
  class:talking
  class:pokable={onpoke !== undefined}
  style:width={size !== undefined ? `${size}px` : undefined}
  style:height={size !== undefined ? `${size}px` : undefined}
  onclick={poke}
>
  {#if show === 'live'}
    <ModelView {track} {emotion} {talking} {pokes} />
  {:else if show === 'portrait'}
    <Portrait {emotion} talking={!still && talking} />
  {:else if view === 'full'}
    <BuiltinFigure {track} {emotion} {eyes} mouth={shownMouth} />
  {:else}
    <span class="fig" style={figStyle}>
      <span class="mv">
        {#key emotion}
          <img class="frame" src={frameUrl(emotion)} alt="" draggable="false" transition:fade={{ duration: !still && size === undefined ? 220 : 0 }} />
        {/key}
        {#if eyes}<img class="layer" src={frameUrl(eyes)} alt="" draggable="false" />{/if}
        {#if shownMouth}<img class="layer" src={frameUrl(shownMouth)} alt="" draggable="false" />{/if}
      </span>
    </span>
  {/if}
</span>

<style>
  .avatar {
    display: block;
    position: relative;
  }
  .pokable {
    cursor: pointer;
  }
  .fig {
    display: block;
    position: relative;
    width: 100%;
    aspect-ratio: 3 / 4;
  }
  .mv {
    position: absolute;
    inset: 0;
    transform-origin: 50% 100%;
  }
  .head .fig {
    position: absolute;
  }
  .avatar:not(.head) {
    aspect-ratio: 3 / 4;
  }
  img {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    user-select: none;
    pointer-events: none;
  }
  .chip {
    flex: none;
    border-radius: 50%;
    overflow: hidden;
    background: radial-gradient(circle at 50% 30%, var(--halo-a), var(--halo-b));
    box-shadow: 0 0 0 1.5px rgba(255, 255, 255, 0.14);
  }
</style>
