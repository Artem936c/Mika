/** Read-only geometry for the overlay. Windows owns the current revision,
 * hit testing, permissions and every click. All coordinates are physical. */
export type Point = { x: number; y: number };
export type Area = Point & { w: number; h: number };
export type Display = Area & { id: number; scale: number; generation: number };
export type TargetTag = Area & { n: number };
export type TargetFrame = {
  display: Display;
  generation: number;
  mode: 'grid' | 'point' | 'numbers' | 'scroll' | 'arrow' | 'fields' | 'fragment';
  path: number[];
  point: Point | null;
  tags: TargetTag[];
};

function pixel(n: number): boolean {
  return Number.isInteger(n) && n >= -2147483648 && n <= 2147483647;
}

function box(area: Area): boolean {
  return !!area && pixel(area.x) && pixel(area.y) && pixel(area.w) && pixel(area.h) &&
    area.w > 0 && area.h > 0 && pixel(area.x + area.w) && pixel(area.y + area.h);
}

function screenValid(d: Display, generation: number) {
  return box(d) && Number.isSafeInteger(d.id) && d.id > 0 && d.id <= 64 &&
    Number.isFinite(d.scale) && d.scale >= 0.5 && d.scale <= 8 &&
    generation === d.generation && Number.isSafeInteger(generation) && generation > 0;
}

export function cellArea(d: Display, path: number[], generation: number): Area | null {
  if (!screenValid(d, generation) || !Array.isArray(path) || path.length > 8) return null;
  let { x, y, w, h } = d;
  for (const n of path) {
    if (!Number.isInteger(n) || n < 1 || n > 9 || w < 3 || h < 3) return null;
    const col = (n - 1) % 3, row = Math.floor((n - 1) / 3);
    const dx = Math.floor(w * col / 3), dy = Math.floor(h * row / 3);
    x += dx;
    y += dy;
    w = Math.floor(w * (col + 1) / 3) - dx;
    h = Math.floor(h * (row + 1) / 3) - dy;
  }
  return { x, y, w, h };
}

export function resolveCell(d: Display, path: number[], generation: number): Point | null {
  const r = cellArea(d, path, generation);
  if (!r || !path.length) return null;
  return { x: r.x + Math.floor(r.w / 2), y: r.y + Math.floor(r.h / 2) };
}

export function visibleGrid(d: Display, path: number[], generation: number): TargetTag[] {
  const cells: TargetTag[] = [];
  for (let n = 1; n <= 9; n++) {
    const area = cellArea(d, [...path, n], generation);
    if (!area) return [];
    cells.push({ ...area, n });
  }
  return cells;
}

export function screenPosition(d: Display, p: Point): Point {
  return { x: p.x - d.x, y: p.y - d.y };
}

function inside(d: Display, p: Point | null) {
  return !!p && pixel(p.x) && pixel(p.y) && p.x >= d.x && p.y >= d.y &&
    p.x < d.x + d.w && p.y < d.y + d.h;
}

export function validFrame(raw: unknown): raw is TargetFrame {
  if (typeof raw !== 'object' || !raw) return false;
  const { display: d, generation, mode, point, path, tags } = raw as TargetFrame;
  if (!cellArea(d, path, generation) || !Array.isArray(tags) || tags.length > 99) return false;
  if (mode === 'grid') return !point && !tags.length && visibleGrid(d, path, generation).length === 9;
  if (mode === 'point') return inside(d, point) && !tags.length;
  if (mode !== 'numbers' && mode !== 'scroll' && mode !== 'arrow' && mode !== 'fields' && mode !== 'fragment') return false;
  if (mode === 'fragment' && (tags.length !== 1 || tags[0]?.n !== 1)) return false;
  const seen = new Set<number>();
  return !point && !path.length && !!tags.length && (mode !== 'arrow' || tags.length === 1) &&
    tags.every((tag, index) => {
      if (!box(tag) || !inside(d, tag) || tag.x + tag.w > d.x + d.w || tag.y + tag.h > d.y + d.h ||
        !Number.isInteger(tag.n) || tag.n < 1 || tag.n > 99 || seen.has(tag.n)) return false;
      if (mode === 'scroll' && (tag.n !== index + 1 || tags.slice(0, index).some(a =>
        tag.x < a.x + a.w && a.x < tag.x + tag.w && tag.y < a.y + a.h && a.y < tag.y + tag.h))) return false;
      seen.add(tag.n);
      return true;
    });
}

/** Fractional edges inside the displayed portion of one window. */
export type EdgePair = [number, number];
export type FieldBox = [number, number, number, number];

export function fieldDrag(view: Area, [x,y]: EdgePair, [endX,endY]: EdgePair): FieldBox | null {
  if (!box(view) || ![x,y,endX,endY].every(v => v >= 0 && v <= 1)) return null;
  const x0 = Math.min(x,endX), x1 = Math.max(x,endX);
  const y0 = Math.min(y,endY), y1 = Math.max(y,endY);
  const w = Math.floor(x1 * view.w) - Math.ceil(x0 * view.w);
  const h = Math.floor(y1 * view.h) - Math.ceil(y0 * view.h);
  if (w < 8 || h < 6 || w > 4096 || h > 4096 || (w === view.w && h === view.h)) return null;
  return [x0,y0,x1,y1];
}

export function fieldCell(view: Area, path: number[]): FieldBox | null {
  const r = cellArea({ ...view, id: 1, scale: 1, generation: 1 }, path, 1);
  if (!r || !path.length) return null;
  return fieldDrag(view, [(r.x-view.x)/view.w, (r.y-view.y)/view.h],
    [(r.x+r.w-view.x)/view.w, (r.y+r.h-view.y)/view.h]);
}
