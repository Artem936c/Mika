import { describe, expect, it } from 'vitest';
import { digitAt } from './figureRig';
import { armAt, FigureMotion, sampleFigure, type Arm, type Cue, type Side } from './figure';

const distance = (a: Arm, b: Arm) => Math.hypot(a.wx - b.wx, a.wy - b.wy);
const actions: [Cue, Side][] = [
  ['wave', 1], ['show', -1], ['think', -1], ['listen', -1],
  ['clap', 1], ['shrug', -1], ['peace', 1], ['dance', -1],
];

function interrupt(cue: Cue, side: Side, hz: number, at: number) {
  const motion = new FigureMotion();
  let last: Arm | undefined;
  let max = 0;
  const path: Arm[] = [];
  for (let frame = 0; frame <= (at + 0.8) * hz; frame++) {
    const t = frame / hz;
    const input = t <= at ? { cue, elapsed: t, side } : { cue: 'stop' as const, elapsed: t - at };
    const arm = armAt(motion.step(input, 'neutral', t, 1 / hz), side);
    if (t > at && last) max = Math.max(max, hz * distance(last, arm));
    if (t >= at && frame % (hz / 10) === 0) path.push(arm);
    last = arm;
  }
  return { max, path };
}

describe('articulation of the built-in arms', () => {
  for (const [cue, side] of actions) {
    it('brakes the wrist without resuming ' + cue, () => {
      for (const stop of [0.3, 1, 2.2]) {
        const traces = [30, 60, 120].map((hz) => interrupt(cue, side, hz, stop));
        for (const { max, path } of traces) {
          // 600 x 800 drawing units. A full 30 Hz step moves the wrist by
          // less than the width of the palm even on the fastest release.
          expect(max, cue).toBeLessThan(1140);
          const rest = path.at(-1)!;
          expect(rest.wy, cue).toBeGreaterThan(565);
          expect(rest.p, cue).toBeLessThan(0.04);
          expect(rest.f, cue).toBe(0);
        }
        const [slow, , fast] = traces;
        for (let i = 0; i < Math.min(slow.path.length, fast.path.length); i++) {
          expect(distance(slow.path[i], fast.path[i]), cue).toBeLessThan(12);
        }
      }
    });
  }

  it('samples the active cue after a long render stall and drops the former momentum', () => {
    const motion = new FigureMotion();
    for (let i = 0; i <= 30; i++) {
      motion.step({ cue: 'wave', elapsed: i / 30 }, 'neutral', i / 30, 1 / 30);
    }
    const after = motion.step({ cue: 'neutral', elapsed: 0 }, 'neutral', 8, 7);
    expect(after).toEqual(sampleFigure({ cue: 'neutral', elapsed: 0 }, 'neutral', 8));
    const next = motion.step({ cue: 'show', side: -1, elapsed: 1 }, 'neutral', 12, 4);
    expect(armAt(next, -1).f).toBe(3);
    expect(armAt(next, -1).grip).toBeCloseTo(1);
    expect(armAt(next, 1).p).toBe(0);
  });

  it('settles into three relaxed stances without a five-minute cycle of raised arms', () => {
    const holds = [0, 0, 0];
    let previous = -1, run = 0;
    for (let tick = 0; tick < 600; tick++) {
      const time = tick / 2;
      const frame = sampleFigure({ cue: 'neutral', elapsed: 0 }, 'neutral', time);
      const l = armAt(frame, -1), r = armAt(frame, 1);
      expect(Math.min(l.wy, r.wy)).toBeGreaterThan(565);
      expect([l.grip, r.grip]).toEqual([0, 0]);
      const stance = Math.abs(frame.hips) < 0.4 ? 1 : frame.hips < -3 ? 0 : frame.hips > 3 ? 2 : -1;
      if (stance === 0 || stance === 2) {
        expect(frame.skew * frame.roll).toBeLessThan(0);
        const free = stance === 2 ? l : r;
        expect(free.b).toBeGreaterThan(7);
      }
      run = stance === previous ? run + 1 : 1;
      if (stance >= 0) holds[stance] = Math.max(holds[stance], run);
      previous = stance;
    }
    expect(Math.min(...holds)).toBeGreaterThanOrEqual(8);
  });

  it('leads with the shoulder, follows with the elbow and opens fingers near the accent', () => {
    const wave = (elapsed: number) =>
      armAt(sampleFigure({ cue: 'wave', elapsed, idle: false }, 'neutral', elapsed), 1);
    const start = wave(0), mid = wave(0.31), top = wave(1);
    const shoulder = (mid.a - start.a) / (top.a - start.a);
    const wrist = (mid.w - start.w) / (top.w - start.w);
    expect(shoulder).toBeGreaterThan(mid.p + 0.04);
    expect(wrist).toBeLessThan(mid.p - 0.04);
    expect(mid.grip).toBeLessThan(mid.p);
    expect(top.grip).toBeCloseTo(1);
  });

  it('keeps paired gestures from moving in exact lockstep', () => {
    for (const cue of ['shrug', 'clap', 'dance'] as const) {
      const pose = sampleFigure({ cue, elapsed: 0.21, idle: false }, 'neutral', 0.21);
      const left = armAt(pose, -1), right = armAt(pose, 1);
      expect(Math.abs(left.p - right.p), cue).toBeGreaterThan(0.04);
      expect(Math.abs(left.a - right.a), cue).toBeGreaterThan(0.2);
      expect(Math.abs(left.w - right.w), cue).toBeGreaterThan(0.2);
    }
  });

  it('brings the palms together without crossing the wrists or fingertips on either arc', () => {
    for (const hz of [0, 30, 60, 120]) {
      const motion = new FigureMotion();
      const fps = hz || 120;
      let nearest = Infinity;
      let closestWrists = Infinity;
      for (let i = 0; i <= 2.6 * fps; i++) {
        const elapsed = i / fps, input = { cue: 'clap' as const, elapsed };
        const frame = hz
          ? motion.step(input, 'neutral', elapsed, 1 / fps)
          : sampleFigure(input, 'neutral', elapsed);
        const left = armAt(frame, -1), right = armAt(frame, 1);
        const edge = (arm: Arm) => {
          const a = (arm.b + arm.w - 14 * (1 - arm.grip)) * Math.PI / 180;
          let extent = Infinity;
          for (let finger = 0; finger < 5; finger++) {
            const { joints, width } = digitAt(arm.f, arm.grip, finger);
            for (const { x, y } of joints) {
              const pad = arm.wx + arm.s * (x * Math.cos(a) + y * Math.sin(a));
              extent = Math.min(extent, arm.s * (pad - 301) - width / 2);
            }
          }
          return extent;
        };
        nearest = Math.min(nearest, edge(right) + edge(left));
        closestWrists = Math.min(closestWrists, right.wx - left.wx);
      }
      expect(nearest, String(hz)).toBeGreaterThan(0);
      expect(nearest, String(hz)).toBeLessThan(3);
      expect(closestWrists, String(hz)).toBeGreaterThan(32);
    }
  });

  it('releases the former hand shape before replacing it, even for a late new cue', () => {
    const motion = new FigureMotion();
    let previous = armAt(motion.step({ cue: 'think', elapsed: 1 }, 'think', 1, 0), -1);
    expect(previous.f).toBe(4);
    for (let i = 1; i <= 60; i++) {
      const time = i / 60;
      const next = armAt(motion.step({ cue: 'show', side: -1, elapsed: 0.75 + time }, 'neutral', 1 + time, 1 / 60), -1);
      if (next.f !== previous.f) expect(previous.grip).toBeLessThan(0.04);
      expect(distance(previous, next)).toBeLessThan(25);
      previous = next;
    }
    expect(previous.f).toBe(3);
    expect(previous.grip).toBeGreaterThan(0.9);
  });
});
