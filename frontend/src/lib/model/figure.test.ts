import { describe, expect, it } from 'vitest';
import { EMOTION_ORDER } from '../avatar';
import { pickShow } from './show';
import { GESTURE_NAMES } from './body';
import { FigureMotion, sampleFigure, armAt, figureHit, type FigurePose } from './figure';

describe('built-in Mika', () => {
  it('builtin_has_free_hands_and_safe_fallback', () => {
    for (const view of ['head', 'full'] as const) {
      expect(pickShow(view, { modelId: '', hasStills: false, failed: false })).toBe('pictures');
      expect(pickShow(view, { modelId: 'failed', hasStills: true, failed: true })).toBe('pictures');
    }
    for (const emotion of EMOTION_ORDER) {
      const quiet = sampleFigure({ cue: emotion, elapsed: 5 }, emotion, 0.8);
      const l = armAt(quiet, -1);
      const r = armAt(quiet, 1);
      expect(l.wy).toBeGreaterThan(565);
      expect(r.wy).toBeGreaterThan(565);
      expect(r.wx - l.wx).toBeGreaterThan(205);
      expect(figureHit(quiet, l.wx, l.wy, 255)).toBe('hand');
      expect(figureHit(quiet, r.wx, r.wy, 255)).toBe('hand');
      expect(figureHit(quiet, 218, 495, 0)).toBeNull();
      expect(figureHit(quiet, 299, 148, 255)).toBe('face');
    }
  });

  for (const side of [-1, 1] as const) {
    it('keeps the sleeve, elbow and wrist connected on side ' + side + ' even during interruption', () => {
      const motion = new FigureMotion();
      for (const cue of [...EMOTION_ORDER, ...GESTURE_NAMES, 'show', 'listen'] as const) {
        let last: FigurePose | undefined;
        let longestStep = 0;
        for (let i = 0; i < 110; i++) {
          const pose = motion.step({ cue: i < 45 ? cue : 'stop', side, elapsed: i / 36 }, 'neutral', i / 36, 1 / 36);
          for (const s of [-1, 1] as const) {
            const arm = armAt(pose, s);
            const forearm = Math.hypot(arm.ex - arm.wx, arm.ey - arm.wy);
            if (
              Math.abs(Math.hypot(arm.ex - arm.cx, arm.ey - arm.cy) - 54) > 0.01 ||
              !(forearm >= 88 && forearm <= 157)
            ) {
              throw new Error(`disconnected ${cue} on frame ${i}`);
            }
            if (last) {
              const prev = armAt(last, s);
              longestStep = Math.max(longestStep, Math.hypot(arm.wx - prev.wx, arm.wy - prev.wy));
            }
          }
          last = pose;
        }
        expect(longestStep, cue).toBeLessThan(85);
        expect(armAt(last!, side).wy).toBeGreaterThan(565);
      }
      const point = armAt(sampleFigure({ cue: 'show', elapsed: 1.1, side }, 'neutral', 1.1), side);
      expect(point.f).toBe(3);
      expect((point.wx - 301) * side).toBeGreaterThan(215);
    });
  }

  it('uses an actual wave and respects a motion preference even mid-gesture', () => {
    const motion = new FigureMotion();
    const pose = motion.step({ cue: 'wave', elapsed: 1 }, 'neutral', 1, 1 / 30);
    expect(armAt(pose, 1).wy).toBeLessThan(425);
    expect(armAt(pose, 1).f).toBe(1);
    const still = motion.step({ cue: 'wave', elapsed: 1, reduced: true }, 'neutral', 1, 1 / 30);
    expect(armAt(still, 1).wy).toBeGreaterThan(565);
    expect(motion.step({ cue: 'wave', elapsed: 2, reduced: true }, 'neutral', 2, 1 / 30)).toEqual(still);
  });
});
