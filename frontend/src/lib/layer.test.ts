import { afterEach, describe, expect, it, vi } from 'vitest';
import { layerIn, layerOut } from './layer';

describe('island layers', () => {
  afterEach(() => vi.unstubAllGlobals());
  const element = {} as Element;

  it('shows a consent card immediately when motion is reduced', () => {
    vi.stubGlobal('matchMedia', (media: string) => ({ matches: media === '(prefers-reduced-motion: reduce)' }));
    for (const t of [layerIn(element), layerOut(element)]) {
      expect(t.duration).toBe(0);
      expect(t.delay ?? 0).toBe(0);
      expect(t.css).toBeUndefined();
    }
  });

  it('keeps the original transition for normal desktop settings', () => {
    vi.stubGlobal('matchMedia', () => ({ matches: false }));
    expect(layerIn(element).duration).toBe(400);
    expect(layerOut(element).duration).toBe(220);
  });
});
