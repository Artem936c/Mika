// Kinematics of the built-in 600 × 800 artwork. Coordinates are in the
// torso's frame. All layers use the very same wrist and sleeve pivots.
import type { Emotion } from '../avatar';
import type { GestureName } from './body';
import { isOnFigure, type TouchPart } from './touch';
import { clip, HAND, inwardReach, mix, smooth } from './figureRig';

export { clip, smooth } from './figureRig';

export type Side = -1 | 1;
export type Cue = Emotion | GestureName | 'show' | 'listen' | 'stop';
export interface FigureInput {
  cue?: Cue;
  elapsed: number;
  side?: Side;
  pitch?: number;
  reduced?: boolean;
  idle?: boolean;
  energy?: number;
  accent?: number;
}

export interface FigurePose {
  hips: number;
  roll: number;
  torso: number;
  rise: number;
  head: number;
  turn: number;
  nod: number;
  skew: number;
  hair: number;
  lu: number;
  ll: number;
  lw: number;
  lp: number;
  lf: number;
  lGrip: number;
  lReach: number;
  ru: number;
  rl: number;
  rw: number;
  rp: number;
  rf: number;
  rGrip: number;
  rReach: number;
}

export const R = Math.PI / 180,
  sin = Math.sin,
  cos = Math.cos;
export const pivots = [
  { x: 205, y: 330, cx: 191.8, cy: 440 },
  { x: 399, y: 331, cx: 412.4, cy: 443 },
];

export function sampleFigure(input: FigureInput, expression: Emotion, clock: number): FigurePose {
  const frozen = input.reduced === true;
  if (frozen || input.idle === false) clock = 0;
  const cue: Cue = frozen ? 'neutral' : (input.cue ?? expression);
  const t = frozen ? 0 : Math.max(0, input.elapsed),
    side = input.side ?? 1,
    pitch = clip(input.pitch ?? 0, -1, 1);
  const v = frozen || input.idle === false ? 0 : clip(input.energy ?? 1, 0.3, 1.5);
  const phase = (a: number, b: number, c: number, d: number) => smooth((t - a) / b) * (1 - smooth((t - c) / d));
  const wave = phase(0.08, 0.59, 1.91, 0.87);
  const lean = phase(0.07, 0.54, 1.68, 0.8);
  const reach = phase(0.16, 0.55, 1.68, 0.8);
  const lift = phase(0.11, 0.68, 2.18, 0.95);
  const idle = v * (0.65 * sin(clock * 0.68) + 0.35 * sin(clock * 1.07 + 0.42));
  const breathing = v * (0.82 * sin(clock * 1.25) + 0.18 * sin(clock * 2.1));
  // A long, easy shift of weight with room to settle in the middle or
  // on either leg. Breathing continues during the pauses.
  const balance = 0.7 * sin(clock * 0.116 - 0.67) + 0.3 * sin(clock * 0.21 + 0.35);
  const support = Math.sign(balance) * smooth((Math.abs(balance) - 0.2) / 0.48);
  const weight = v * (0.94 * support + 0.06 * sin(clock * 0.48));
  const aim = cue === 'show' ? side * lean : cue === 'think' ? -0.7 * lift : cue === 'shy' ? 0.25 : 0;
  const angles: Partial<Record<Cue, number>> = {
    think: -4.4,
    listen: -5.4,
    joy: 2.6,
    shy: 4.8,
    surprise: -1.4,
    sad: 3.3,
    angry: -2.2,
    worry: 3.8,
    wink: -4.8,
    sleepy: -5.3,
  };
  const tilt = angles[cue] ?? 0;
  const beat = phase(0, 0.35, 1.2, 0.66);
  const o: FigurePose = {
    lu: 0,
    ll: 0,
    lw: 0,
    lp: 0,
    lf: 0,
    lGrip: 0,
    lReach: 0,
    ru: 0,
    rl: 0,
    rw: 0,
    rp: 0,
    rf: 0,
    rGrip: 0,
    rReach: 0,
    hips: v ? 3.5 * weight : 0,
    roll: 0.53 * weight,
    torso: 2.6 * weight + aim * 4,
    rise: 1.65 * breathing + (cue === 'joy' ? 4 * phase(0, 0.28, 0.39, 0.38) : 0),
    head: tilt + 1.18 * idle + aim * 2.2,
    turn: aim * 2.3,
    nod: (cue === 'listen' ? 3 : cue === 'shy' ? 4 : cue === 'sleepy' ? 5 : 0) + breathing * 0.6,
    skew: aim * 0.88 - weight * 0.5 + (cue === 'listen' ? -1.05 : 0),
    hair: idle * 0.74 + v * 0.38 * sin(clock * 1.45 + 1.7),
  };
  if (cue === 'angry') {
    o.nod += 4 * beat;
    o.turn += 2.5 * beat * sin(t * 8);
  }
  if (cue === 'nod') o.nod += beat * (4 - 5 * cos(t * 9));
  if (cue === 'bow') {
    o.nod += beat * 12;
    o.rise -= beat * 9;
    o.turn += beat * 4;
  }
  if (cue === 'shake_head') {
    o.head += beat * 5 * sin(t * 9);
    o.turn += beat * 6 * sin(t * 9);
  }
  if (cue === 'shrug') o.rise += beat * 6;
  if (cue === 'dance' || cue === 'spin') {
    o.skew += beat * 4 * sin(t * 5);
    o.hips += beat * 13 * sin(t * 5);
    o.head -= beat * 5 * sin(t * 5);
  }
  for (const s of [-1, 1] as const) {
    const key = s < 0 ? 'l' : 'r',
      swing = v * (0.7 * sin(clock * 0.89 + 0.46 * s) + 0.3 * sin(clock * 0.61 + 1.7 * s));
    const free = clip(-s * weight);
    const relaxed = 3.7 + s * 1.3 + swing * 1.5 - s * weight * 1.7 - free * 0.8;
    let power = 0,
      a = 0,
      b = 0,
      w = 0,
      gesture: number = HAND.relaxed;
    if ((cue === 'joy' && s === 1) || (cue === 'wave' && s === side)) {
      power = wave;
      gesture = HAND.open;
      a = 18;
      b = 160 + 3.2 * sin(t * 7);
      w = 20 + v * 9 * sin(t * 9.8);
    } else if (cue === 'dance' || cue === 'spin' || cue === 'shrug') {
      // Her supporting arm answers just after the leading arm. The two
      // palms face slightly different directions, including at the apex.
      const lag = s < 0 ? 0.065 : 0;
      power = phase(lag, 0.36, 1.16 + lag, 0.66);
      gesture = HAND.edge;
      a = cue === 'shrug' ? 12 + s * 2 : 21 + 8 * sin(t * 6 + s);
      b = cue === 'shrug' ? 127 - s * 5 : 128 + 23 * sin(t * 6 + s);
      w = 5 + s * 2;
    } else if (cue === 'clap') {
      power = phase(s < 0 ? 0.035 : 0, 0.35, 1.2, s < 0 ? 0.64 : 0.59);
      gesture = HAND.clap;
      a = 4 + 0.8 * s;
      b = -132 + 7 * cos(t * 14) + 1.5 * s;
      w = -20 + 1.7 * s;
    } else if (cue === 'peace' && s === side) {
      power = wave;
      gesture = HAND.peace;
      a = 6;
      b = 166;
      w = 14;
    } else if (cue === 'show' && s === side) {
      power = reach;
      gesture = HAND.point;
      // In a horizontal reach her elbow comes forward so the full index
      // finger stays inside the desktop window, even on the right side.
      a = 6 + Math.max(-pitch, 0) ** 2 * 14;
      b = 105 - pitch * 43;
      w = -12;
    } else if (cue === 'worry' && s === -1) {
      power = lean;
      gesture = HAND.edge;
      a = 17;
      b = 122;
      w = 4;
    } else if (cue === 'think' && s === -1) {
      power = lift;
      gesture = HAND.fist;
      a = -7.5;
      b = -158;
      w = 5;
    } else if (cue === 'listen' && s === -1) {
      power = lift;
      gesture = HAND.edge;
      a = 20;
      b = 179;
      w = 2;
    } else if (cue === 'wink' && s === 1) {
      power = phase(0.03, 0.38, 0.9, 0.76);
      gesture = HAND.open;
      a = 15;
      b = 165;
      w = 16 + v * 7 * sin(t * 10);
    }
    // Shoulder leads the lift. On the way down it supports the arm until
    // after the wrist has relaxed. Both phases keep the same end points.
    const offset = 0.12 * sin(Math.PI * power);
    o[`${key}u`] = mix(relaxed, a, power + offset);
    const rest = 4.7 + s * 1.8 + 2.35 * swing - 2.25 * s * weight + free * 6.5;
    o[`${key}l`] = mix(rest, b, power);
    o[`${key}w`] = mix(-5 + s * 1.2 + 1.5 * swing, w, power - offset);
    if (cue === 'neutral' && !frozen && (input.accent ?? 0) * s > 0) {
      const mark = Math.min(Math.abs(input.accent!), 1.25);
      o[`${key}u`] += 2 * mark;
      o[`${key}l`] += 9 * mark;
      o[`${key}w`] += 2.7 * mark;
      o.nod += 1.6 * mark;
    }
    o[`${key}p`] = power;
    o[`${key}f`] = gesture;
    o[`${key}Grip`] = smooth((power - 0.22) / 0.68);
    o[`${key}Reach`] = gesture === HAND.fist ? 31 : gesture === HAND.edge ? 5 : gesture ? 6 : 0;
  }
  return o;
}

export function armAt(o: FigurePose, s: Side) {
  const k = s === 1 ? 'r' : 'l',
    piv = pivots[s === 1 ? 1 : 0],
    b = o[`${k}l`],
    w = o[`${k}w`];
  const dx = piv.cx - piv.x, dy = piv.cy - piv.y;
  const p = clip(o[`${k}p`]),
    g = Math.round(o[`${k}f`]),
    grip = clip(o[`${k}Grip`]);
  const handAngle = b + w - 14 * (1 - grip);
  // Foreshorten the arm when it turns towards the viewer.
  const span = 125 + clip(o[`${k}Reach`], 0, 31) * smooth((p - 0.22) / 0.78);
  const lowScale = 1 - 0.29 * sin(Math.PI * p) ** 2;
  let angle = o[`${k}u`];
  // For a clap both forearms turn inward. Rotate the upper arm out
  // enough to bring the pads together without the hands crossing. Solve
  // at the actual damped angles so this also holds during a quick stop.
  const together = smooth(-b / 32) * smooth(-(s < 0 ? o.rl : o.ll) / 32);
  if (together > 0) {
    const hand = inwardReach(g, grip, handAngle * R);
    const extent = hand + 0.5 - span * lowScale * sin(b * R) - s * (piv.x - 301);
    const x = s * dx + 54 * sin(6 * R), y = dy + 54 * cos(6 * R);
    const minimum = (Math.asin(clip(extent / Math.hypot(x, y), -1, 1)) - Math.atan2(x, y)) / R;
    // Smooth the approach to contact over the last few degrees.
    const margin = minimum - angle;
    angle += together * (margin > 3 ? margin : Math.max(0, margin + 3) ** 2 / 12);
  }
  const A = -s * angle * R;
  const cx = piv.x + dx * cos(A) - dy * sin(A),
    cy = piv.y + dx * sin(A) + dy * cos(A);
  const upper = (angle + 6) * R,
    ex = cx + s * sin(upper) * 54,
    ey = cy + cos(upper) * 54;
  const wx = ex + s * span * lowScale * sin(b * R),
    wy = ey + span * lowScale * cos(b * R);
  return { s, a: angle, b, w, p, f: g, grip, handAngle, cx, cy, ex, ey, wx, wy, lowScale };
}

export type Arm = ReturnType<typeof armAt>;

function response(key: keyof FigurePose, returning: { l: boolean; r: boolean }) {
  switch (key) {
    case 'hair': return 6;
    case 'head': return 11;
    case 'torso': case 'skew': return 9;
    case 'lGrip': case 'rGrip': return 18;
    case 'lu': case 'ru': return returning[key === 'lu' ? 'l' : 'r'] ? 9 : 16;
    case 'lw': case 'rw': return returning[key === 'lw' ? 'l' : 'r'] ? 9 : 11;
    case 'll': case 'lp': case 'lReach': return returning.l ? 7.1 : 14;
    case 'rl': case 'rp': case 'rReach': return returning.r ? 7.1 : 14;
    default: return 14;
  }
}

/** Critically damped joints preserve velocity across an interruption. */
export class FigureMotion {
  private pose?: FigurePose;
  private readonly velocity: Partial<FigurePose> = {};
  step(input: FigureInput, expression: Emotion, clock: number, delta: number): FigurePose {
    // Integrate a moving target at the middle of the visible frame.
    // Sampling its far end gives slow displays a lead on fast gestures.
    const mid = this.pose && !input.reduced && delta > 0 && delta < 0.65 ? Math.min(delta / 2, 0.04) : 0;
    const goal = sampleFigure(mid ? { ...input, elapsed: input.elapsed - mid } : input, expression, clock - mid);
    // A stall longer than the release has no visible frames to blend.
    // Resume at the current cue without carrying any old joint velocity.
    if (!this.pose || input.reduced || delta >= 0.65) {
      this.pose = goal;
      for (const k of Object.keys(goal) as (keyof FigurePose)[]) this.velocity[k] = 0;
      return goal;
    }
    if (delta <= 0) return this.pose;
    const dt = delta;
    const out = { ...this.pose };
    const returning = { l: goal.lp < out.lp, r: goal.rp < out.rp };
    for (const hand of ['l', 'r'] as const) {
      const shape = `${hand}f` as const, grip = `${hand}Grip` as const;
      // A fast change between two active cues must not switch a closed
      // fist to a pointing finger at full extension. Release at the wrist.
      if (goal[shape] !== out[shape] && out[grip] > 0.025) {
        goal[shape] = out[shape];
        goal[grip] = 0;
      }
    }
    for (const key of Object.keys(goal) as (keyof FigurePose)[]) {
      if (key === 'lf' || key === 'rf') {
        out[key] = goal[key];
        continue;
      }
      const value = key === 'hair' ? goal.hair - clip((this.velocity.head ?? 0) * 0.045, -1.8, 1.8) : goal[key];
      const rate = response(key, returning);
      const diff = out[key] - value,
        v = this.velocity[key] ?? 0,
        impulse = v + rate * diff,
        decay = Math.exp(-rate * dt);
      const next = value + (diff + impulse * dt) * decay;
      // Limit elbow angular velocity on large reversals, such as a point
      // arriving while the hand is already at the chin. No delay to stop.
      if ((key === 'll' || key === 'rl') && Math.abs(next - out[key]) > 430 * dt) {
        const speed = Math.sign(next - out[key]) * 430;
        out[key] += speed * dt;
        this.velocity[key] = speed;
      } else {
        out[key] = next;
        this.velocity[key] = (v - rate * impulse * dt) * decay;
      }
    }
    this.pose = out;
    return out;
  }
}

export function figureHit(
  pose: FigurePose, x: number, y: number, alpha: number,
  handPixel?: (arm: Arm, x: number, y: number) => boolean,
): TouchPart | null {
  if (!isOnFigure(alpha)) return null;
  const dx = x - pose.torso - 301,
    dy = y + pose.rise - 535,
    angle = -pose.skew * R;
  const px = 301 + dx * cos(angle) - dy * sin(angle),
    py = 535 + dx * sin(angle) + dy * cos(angle);
  for (const s of [-1, 1] as const) {
    const arm = armAt(pose, s);
    const angle = -s * arm.handAngle * R;
    const vx = px - arm.wx,
      vy = py - arm.wy;
    const along = -sin(angle) * vx + cos(angle) * vy;
    if (along < -20 || along > 108 || Math.abs(cos(angle) * vx + sin(angle) * vy) >= 47) continue;
    if (!handPixel || handPixel(arm, px, py)) return 'hand';
  }
  if (px > 174 && px < 431 && py < 285 + pose.nod) return py < 137 + pose.nod ? 'crown' : 'face';
  return 'other';
}
