import { describe, expect, it } from 'vitest';
import { resolveCell, cellArea, visibleGrid, screenPosition, validFrame, type Display } from './target_grid';

const left: Display = { id: 2, x: -1920, y: 0, w: 1920, h: 1080, scale: 1.5, generation: 11 };

describe('target_grid', () => {
  it('numbers scroll areas separately from button targets, without overlapping badges', () => {
    const a = { n: 1, x: -1650, y: 124, w: 520, h: 730 };
    const b = { ...a, n: 2, x: -1100 };
    const frame = { generation: 11, display: left, mode: 'scroll', tags: [a, b], point: null, path: [] };
    expect(validFrame(frame)).toBe(true);
    for (const patch of [{ tags: [] }, { path: [2] }, { point: { x: -1400, y: 300 } },
      { tags: [a, { ...b, x: -1234 }] }, { tags: [a, { ...b, n: 3 }] }, { tags: [{...a,n:2}] }]) {
      expect(validFrame({ ...frame, ...patch })).toBe(false);
    }
  });
  it('addresses 7 → 3 on a second screen at 150% with negative physical coordinates', () => {
    expect(cellArea(left, [7], 11)).toEqual({ x: -1920, y: 720, w: 640, h: 360 });
    expect(cellArea(left, [7, 3], 11)).toEqual({ x: -1494, y: 720, w: 214, h: 120 });
    expect(resolveCell(left, [7, 3], 11)).toEqual({ x: -1387, y: 780 });
    expect(screenPosition(left, { x: -1387, y: 780 })).toEqual({ x: 533, y: 780 });
    expect(resolveCell({ ...left, scale: 2 }, [7, 3], 11)).toEqual({ x: -1387, y: 780 });
  });

  it('invalidates an older selection and rejects invalid paths and empty subcells', () => {
    expect(resolveCell({ ...left, generation: 12 }, [7, 3], 11)).toBeNull();
    for (const path of [[], [0], [1.2], [-1], [10], [9, 0], [NaN], [1, 2, 3, 4, 5, 6, 7, 8, 9]]) {
      expect(resolveCell(left, path, 11)).toBeNull();
    }
    for (const patch of [{ w: -1 }, { h: 0 }, { x: Infinity }, { y: -1e16 }, { scale: 0 }, { id: 0 }, { w: 2 }]) {
      expect(resolveCell({ ...left, ...patch }, [5], 11)).toBeNull();
    }
  });

  it('partitions odd dimensions without gaps or overlap and maps both last pixels', () => {
    const display = { ...left, x: 407, y: -1441, w: 2557, h: 1441 };
    const cells = visibleGrid(display, [], 11);
    expect(cells).toHaveLength(9);
    expect(cells.reduce((sum, r) => sum + r.w * r.h, 0)).toBe(display.w * display.h);
    expect(cells[8].x + cells[8].w).toBe(display.x + display.w);
    expect(cells[8].y + cells[8].h).toBe(0);
    for (let i = 1; i <= 9; i++) {
      const area = cells[i - 1];
      expect(visibleGrid(display, [i], 11).reduce((sum, r) => sum + r.w * r.h, 0)).toBe(area.w * area.h);
    }
  });

  it('draws only well-formed host frames, with no user text in a numbered badge', () => {
    const frame = { display: left, generation: 11, mode: 'grid', path: [7], tags: [], point: null };
    expect(validFrame(frame)).toBe(true);
    expect(validFrame({ ...frame, generation: 12 })).toBe(false);
    expect(validFrame({ ...frame, path: [90] })).toBe(false);
    expect(validFrame({ ...frame, mode: 'point', point: { x: 10, y: 41 } })).toBe(false);
    const tag = { n: 1, x: -1900, y: 14, w: 53, h: 52 };
    expect(validFrame({ ...frame, mode: 'numbers', path: [], tags: [tag] })).toBe(true);
    expect(validFrame({ ...frame, mode: 'numbers', path: [], tags: [tag, tag] })).toBe(false);
    expect(validFrame({ ...frame, mode: 'numbers', path: [], tags: [{ ...tag, n: '<img>' }] })).toBe(false);
  });
});

describe('widget fragment picker', () => {
  const tag = { n: 1, x: -1650, y: 123, w: 540, h: 330 };
  const frame = { generation: 11, display: left, mode: 'fragment', tags: [tag], point: null, path: [] };
  it('accepts just a single visible crop viewport, including negative monitor origins', () => {
    expect(validFrame(frame)).toBe(true);
    expect(validFrame({ ...frame, tags: [tag,{ ...tag, n: 2 }] })).toBe(false);
    expect(validFrame({ ...frame, tags: [{ ...tag, x: -1930 }] })).toBe(false);
    expect(validFrame({ ...frame, tags: [{ ...tag, n: 2 }] })).toBe(false);
    expect(validFrame({ ...frame, mode: 'fields', tags: [tag, { ...tag, n: 2 }] })).toBe(true);
  });
});

import { fieldDrag, fieldCell } from './target_grid';

it('selects a box in either direction without extending the selected surface', () => {
  const viewport = { x:-1600, y:-120, w:900, h:450 };
  expect(fieldDrag(viewport, [.5,.4],[.25,.1])).toEqual([.25,.1,.5,.4]);
  expect(fieldDrag(viewport, [.2,.1],[.2,.1])).toBeNull();
  expect(fieldDrag(viewport, [0,0],[1,1])).toBeNull();
  expect(fieldDrag(viewport, [.03,.1],[.93,.7])).toEqual([.03,.1,.93,.7]);
  expect(fieldDrag(viewport, [NaN,0],[.1,.1])).toBeNull();
  expect(fieldDrag(viewport, [0,0],[2,.05])).toBeNull();
  expect(fieldCell(viewport,[5])).toEqual([1/3,1/3,2/3,2/3]);
  expect(fieldCell(viewport,[5,1])).toEqual([1/3,1/3,4/9,4/9]);
  expect(fieldCell(viewport,[])).toBeNull();
  expect(fieldCell(viewport,[5,10])).toBeNull();
});
