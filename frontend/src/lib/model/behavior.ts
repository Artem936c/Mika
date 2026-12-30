// A cue is a brief reaction, not a new resting position. One timeline per
// window, sampled by either renderer. Times are on performance.now()'s clock.
import { isEmotion, type Emotion } from '../avatar';
import { isAssistantState, type AssistantState } from '../island';
import { beats, FREE_ARMS, GESTURE_NAMES } from './body';
import { clip, smooth, type Cue, type Side } from './figure';
import { mirror, mix, type RigPose } from './rig';

export type BodyCue = {
  cue: Cue;
  elapsed: number;
  side: Side;
  pitch: number;
  gaze: [number, number] | null;
};

export type Signal = {
  type?: string;
  to?: unknown;
  name?: unknown;
  emotion?: unknown;
  order?: { phase?: string };
  kind?: string;
  serial?: number;
  sent_ms?: number;
  source?: 'lesson' | 'grid' | 'guide';
  revision?: number;
  side?: number;
  pitch?: number;
};

/** Preserve the age of a gesture if the webview was busy or minimized. */
export function eventTime(e: Signal, now: number) {
  return e.sent_ms ? now - Math.max(0, Date.now() - e.sent_ms) : now;
}

export class EventOrder {
  private last = -1;
  accept({ serial }: Signal) {
    // Hand-authored gestures, the scene editor and local touch have no bus ID.
    if (serial === undefined) return true;
    if (!Number.isSafeInteger(serial) || serial <= this.last) return false;
    this.last = serial;
    return true;
  }
}

export function interrupts(e: Signal) {
  return e.type === 'user_text' || (e.type === 'state_changed' && e.to === 'listening') ||
    (e.type === 'order_updated' && (e.order?.phase === 'paused' || e.order?.phase === 'stopped')) ||
    (e.type === 'remark' && e.kind === 'stop') || e.type === 'motion_reset';
}

const duration = (cue: Cue) => {
  switch (cue) {
    case 'neutral': return 0;
    case 'stop': return 450;
    case 'show': return 2550;
    case 'listen': case 'think': return 3200;
    case 'joy': case 'peace': case 'wave': return 2800;
    default: return 2020;
  }
};

export class BodyTrack {
  private readonly order = new EventOrder();
  private started = -Infinity;
  private cue: Cue = 'neutral';
  private side: Side = 1;
  private pitch = 0;
  private state: AssistantState = 'idle';
  private emotion: Emotion = 'neutral';
  private lastListen = -Infinity;
  private target?: Signal['source'];
  private revision = { grid: -1, lesson: -1, guide: -1 };
  cuts = 0;
  stateAt = -Infinity;

  play(cue: Cue, at: number) {
    this.cue = cue;
    this.started = at;
    this.side = 1;
    this.pitch = 0;
  }

  discardMotion(now: number) {
    this.cuts++;
    this.stateAt = -Infinity;
    this.play('stop', now);
  }

  interrupt(now: number) {
    this.target = undefined;
    this.discardMotion(now);
  }

  event(e: Signal, now: number) {
    if (!e || !this.order.accept(e)) return false;
    const at = eventTime(e, now);
    if (e.type === 'state_changed' && e.to === this.state) return false;
    if (interrupts(e) || (e.type === 'state_changed' && e.to === 'awaiting_confirm')) this.interrupt(at);
    if (e.type === 'state_changed' && isAssistantState(e.to)) {
      this.state = e.to;
      this.stateAt = at;
      if (e.to === 'listening') {
        if (at - this.lastListen > 18000) this.play('listen', at);
        this.lastListen = at;
      } else if (this.at(now).cue !== 'show') {
        if (e.to === 'thinking') this.play('think', at);
        else if (this.cue === 'think' || this.cue === 'listen') this.play('stop', at);
      }
    }
    if (e.type === 'tool_started') this.stateAt = at;
    if (e.type === 'emotion_changed' && isEmotion(e.emotion) && this.emotion !== e.emotion) {
      this.emotion = e.emotion;
      const active = this.at(now).cue;
      if (this.state !== 'awaiting_confirm' && !['show', 'listen', 'stop'].includes(active) && (isEmotion(active) || e.emotion !== 'neutral')) {
        this.play(e.emotion, at);
      }
    }
    if (e.type === 'avatar_gesture' && typeof e.name === 'string') {
      if (this.state === 'awaiting_confirm') return false;
      this.play(GESTURE_NAMES.find((n) => n === e.name) ?? (e.name === 'show' ? 'show' : 'nod'), at);
    }
    if (e.type === 'body_target') {
      const { source, revision, side } = e;
      if (!source || !Object.hasOwn(this.revision, source) || revision === undefined ||
          !Number.isSafeInteger(revision) || revision < this.revision[source]) return false;
      if (this.state === 'awaiting_confirm') {
        this.revision[source] = revision;
        return false;
      }
      if (side !== -1 && side !== 1) {
        if (this.target === source) this.interrupt(at);
      } else if (revision > this.revision[source]) {
        this.interrupt(at);
        this.play('show', at);
        this.target = source;
        this.side = side;
        this.pitch = Number.isFinite(e.pitch) ? clip(e.pitch!, -1, 1) : 0;
      } else if (this.target === source) {
        // Never repeat the greeting on resize. A new side needs a fresh look.
        if (side !== this.side) this.interrupt(at);
        else if (Number.isFinite(e.pitch)) this.pitch = clip(e.pitch!, -1, 1);
      }
      this.revision[source] = revision;
    }
    return true;
  }

  at(now: number, reduced = false): BodyCue {
    const age = Math.max(0, now - this.started);
    const cue = reduced || age >= duration(this.cue) ? 'neutral' : this.cue;
    return {
      cue, elapsed: cue === 'neutral' ? 0 : age / 1000, side: this.side, pitch: this.pitch,
      gaze: cue === 'show' && age < 2190 ? [38 * this.side, -22 * this.pitch] : null,
    };
  }
}

/** VRM faces the viewer. On screen right use her left palm. */
export function poseForGuide(c: BodyCue): RigPose | null {
  if (c.cue !== 'show' || c.elapsed < 0.16) return null;
  const t = c.elapsed;
  const arm: RigPose = {
    leftShoulder: [0, -4, 2],
    leftUpperArm: [-14, -9, -35 - c.pitch * 16],
    leftLowerArm: [-64, -54, 0],
    leftHand: [-12, -7, 12],
    leftThumbMetacarpal: [0, 23, -10],
  };
  const power = smooth((t - 0.16) / 0.5) * (1 - smooth((t - 1.67) / 0.72));
  return mix(FREE_ARMS, c.side === 1 ? arm : mirror(arm), power);
}

export function releaseWeight(elapsedMs: number) {
  return 1 - smooth(elapsedMs / 320);
}

export class ClipGuard {
  private revision = 0;
  cancel() { ++this.revision; }
  begin(now: number) {
    const ticket = ++this.revision;
    return (loaded: number) => ticket === this.revision && loaded - now < 3500;
  }
}

/** x and y are relative to the current 560 × 470 *physical* avatar window.
 * With per-monitor scaling, CSS screenX is not a common coordinate system.
 * If the button is behind the window, tuck Mika into its opposite corner. */
export function desktopAim(x: number, y: number, builtin: boolean) {
  if (!Number.isFinite(x) || !Number.isFinite(y)) return null;
  const inside = x > -0.03 && x < 1.03 && y > -0.03 && y < 1.03;
  const shelter = inside ? (x >= 0.5 ? -1 : 1) : 0;
  const center = shelter ? (shelter < 0 ? 0.14 : 0.86) : (builtin ? 363 : 346) / 560;
  const dy = y - (shelter ? 0.795 : 0.525);
  const dx = x - center;
  return {
    side: (dx < 0 ? -1 : 1) as Side,
    pitch: clip(dy / Math.max(0.2, Math.abs(dx) * 0.81), -1, 1),
    shelter,
  };
}

/** Pick occasional stresses instead of marking each syllable in a long read. */
export function speechAccents(levels: number[], frameMs: number): number[] {
  const out: number[] = [];
  for (const peak of beats(levels, frameMs)) {
    if (!out.length || peak - out[out.length - 1] >= 2300) out.push(peak);
  }
  return out;
}

export function accentAt(times: number[], elapsedMs: number): number {
  for (let i = times.length - 1; i >= 0; i--) {
    const age = elapsedMs - times[i];
    if (age >= 0) return age >= 500 ? 0 : (i % 2 ? -1 : 1) * Math.sin(Math.PI * age / 500);
  }
  return 0;
}
