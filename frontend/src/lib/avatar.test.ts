import { sampleFigure } from './model/figure';
import { describe, expect, it } from 'vitest';
import {
  BLINK,
  EMOTION_ORDER,
  EYE_LAYERS,
  MOUTH_LAYERS,
  blinkPause,
  canGesture,
  gesturePause,
  idleGesture,
  canBlink,
  talkShapes,
  frameUrl,
  isEmotion,
  nextMouth,
  reduceEmotion,
} from './avatar';
import { isMessageKey } from './i18n';

describe('frames', () => {
  it('every emotion and layer has its own picture', () => {
    const urls = [...EMOTION_ORDER, ...EYE_LAYERS, ...MOUTH_LAYERS].map(frameUrl);
    for (const u of urls) expect(u).not.toBe('');
    expect(new Set(urls).size).toBe(urls.length);
  });
});

describe('idle life and motion', () => {
  it('idle gestures use existing layers and fit only the calm face', () => {
    for (let i = 0; i < 10; i++) {
      const g = idleGesture(i / 10);
      expect(g.ms).toBeGreaterThan(500);
      if (g.eyes) expect(frameUrl(g.eyes)).not.toBe('');
      if (g.mouth) expect(frameUrl(g.mouth)).not.toBe('');
    }
    expect(canGesture('neutral')).toBe(true);
    expect(canGesture('sad')).toBe(false);
    expect(gesturePause(0)).toBeGreaterThanOrEqual(4000);
    expect(gesturePause(0.999)).toBeLessThanOrEqual(10000);
  });

  it('every expression has a distinct pose anchored at the hips', () => {
    const poses = EMOTION_ORDER.map((e) => sampleFigure({ elapsed: 1, idle: false }, e, 0));
    expect(new Set(poses.map(p => JSON.stringify(p))).size).toBe(EMOTION_ORDER.length);
    for (const pose of poses) expect(pose.hips).toBe(0);
  });
});

describe('blink and lips', () => {
  it('blink closes the eyes and opens them again', () => {
    expect(BLINK.map(([l]) => l)).toContain('eyes-shut');
    expect(BLINK[BLINK.length - 1][0]).toBeNull();
    expect(canBlink('neutral')).toBe(true);
    expect(canBlink('joy')).toBe(false);
  });

  it('pause between blinks stays in a lively range', () => {
    expect(blinkPause(0)).toBeGreaterThanOrEqual(2000);
    expect(blinkPause(0.999)).toBeLessThanOrEqual(6000);
  });

  it('the mouth never keeps one shape twice in a row', () => {
    for (const e of EMOTION_ORDER) {
      let m = nextMouth(e, null, 0);
      for (let i = 0; i < 30; i++) {
        const n = nextMouth(e, m, (i * 0.37) % 1);
        expect(n, e).not.toBe(m);
        m = n;
      }
    }
    expect(nextMouth('neutral', 'mouth-oo', 0.9999)).not.toBe('mouth-oo');
  });

  it('every face talks with a mouth drawn for it', () => {
    expect(talkShapes('neutral')).toContain('mouth-oo');
    // A sad face talks with its own sad mouth, never the calm one.
    expect(talkShapes('sad')).toEqual([null, 'talk-sad']);
    for (const e of EMOTION_ORDER) for (const s of talkShapes(e)) if (s) expect(frameUrl(s), s).not.toBe('');
  });
});

describe('emotions', () => {
  it('ten slots, each with a name and a reason in the locale file', () => {
    expect(EMOTION_ORDER.length).toBe(10);
    for (const e of EMOTION_ORDER) {
      expect(isMessageKey(`emotion.${e}`), e).toBe(true);
      expect(isMessageKey(`emotion.why.${e}`), e).toBe(true);
    }
  });

  it('isEmotion rejects other values', () => {
    expect(isEmotion('joy')).toBe(true);
    expect(isEmotion('happy')).toBe(false);
    expect(isEmotion(null)).toBe(false);
  });

  it('only emotion_changed moves the emotion', () => {
    expect(reduceEmotion('neutral', { type: 'emotion_changed', emotion: 'worry' })).toBe('worry');
    expect(reduceEmotion('joy', { type: 'emotion_changed', emotion: 'nope' })).toBe('joy');
    expect(reduceEmotion('joy', { type: 'emotion_cue', emotion: 'sad' })).toBe('joy');
    expect(reduceEmotion('joy', null)).toBe('joy');
  });
});
