// The original 0.6.3 expression, cropped above the collar, always stays on
// top of a free-standing body. Never fall back to the old crossed-arm frame.
import {
  EMOTION_ORDER,
  EYE_LAYERS,
  MOUTH_LAYERS,
  frameUrl,
  type Emotion,
  type EyeLayer,
  type MouthLayer,
} from '../avatar';
import { armAt, clip, figureHit, pivots, R, smooth, type Arm, type FigurePose } from './figure';
import { isOnFigure, type TouchPart } from './touch';
import { drawTurn } from './palm';
import idle from '../../assets/avatar/idle.png';
import gestures from '../../assets/avatar/gestures.png';

type G = CanvasRenderingContext2D;
export const restImage = idle;
const images: Record<string, HTMLImageElement> = {};
const masks = new Map<string, Path2D>();
let loaded: Promise<void> | undefined;

export function loadFigure(): Promise<void> {
  if (loaded) return loaded;
  const urls: Record<string, string> = { idle, gestures };
  for (const layer of [...EMOTION_ORDER, ...EYE_LAYERS, ...MOUTH_LAYERS]) urls[layer] = frameUrl(layer);
  loaded = Promise.all(
    Object.entries(urls).map(async ([key, url]) => {
      const img = new Image();
      img.src = url;
      await img.decode();
      images[key] = img;
    }),
  )
    .then(() => {})
    .catch((err) => {
      loaded = undefined;
      throw err;
    });
  return loaded;
}

const piece = (key: string) => {
  if (!masks.has(key)) masks.set(key, new Path2D(key));
  return masks.get(key)!;
};
function transform(g: G, x: number, y: number, angle: number, fn: () => void) {
  g.save();
  g.translate(x, y);
  g.rotate(angle * R);
  g.translate(-x, -y);
  fn();
  g.restore();
}
function layer(g: G, img: string, outline: string | null, width = 600, height = 800, dx = 0, dy = 0) {
  const source = images[img];
  if (!source) return;
  g.save();
  if (outline) g.clip(piece(outline));
  g.drawImage(source, dx, dy, width, height);
  g.restore();
}
const artScale = 600 / 1086;
// Use original artwork for the hair, skirt and face.
const tails = [
  'M0 0H177L202 61L206 99L192 173L196 200L184 290L158 372L148 396L139 439L124 517L127 610L142 677L126 697L136 742L151 776H0Z',
  'M600 0H425L401 61L400 100L414 168L412 201L423 294L446 371L457 399L473 457L483 549L470 647L459 681L472 699L455 757L451 776H600Z',
];
const skull =
  'M180 10H424L403 71Q414 119 409 164Q428 210 386 234L355 253Q314 280 303 280Q267 269 237 242L203 222L185 177L198 133L197 75Z';
const skirt =
  'M200 541Q301 516 401 541L424 591L446 643L458 679L471 708L458 734L431 757L432 800H166L167 756L126 715L129 696L143 673L182 586Z';
const shirt =
  'M276 270L303 281L331 269L339 294L399 294L403 346L389 372Q402 399 387 449L381 490L397 524L376 549L232 552L207 527L222 490L216 446Q203 400 223 371L207 302L254 294Z';
const sleeves = [
  'M328 575L391 545Q420 621 408 675Q368 725 395 807Q353 815 291 800L264 728L288 675Z',
  'M703 549L769 556L818 679L837 747L800 800Q741 821 697 814Q732 723 689 666Z',
];

// The upper and lower curves are tangent to the same circle at the elbow.
function upperArm(g: G, t: Arm) {
  const { s, cx, cy, ex, ey, wx, wy } = t;
  const vector = (x: number, y: number) => {
    let n = Math.hypot(x, y) || 1;
    return [x / n, y / n];
  };
  const [ux, uy] = vector(ex - cx, ey - cy),
    [vx, vy] = vector(wx - ex, wy - ey);
  const angle = Math.acos(clip(ux * vx + uy * vy, -1, 1));
  const bend = smooth((angle - 0.28) / 0.9);
  const cut = 18.65,
    taper = 12.6,
    root = 21.1;
  const point = (x: number, y: number, u: number, v: number, w: number, d: number): [number, number] => [
    x + u * d + v * w,
    y + v * d - u * w,
  ];
  const q = (x: number, y: number) => x + ' ' + y + ' ';
  const upper = (w: number, d: number) => q(...point(cx, cy, ux, uy, w, d)),
    el = (w: number, d: number) => q(...point(ex, ey, ux, uy, w, d));
  const arm = (w: number, d: number) => q(...point(ex, ey, vx, vy, w, d)),
    hand = (w: number, d: number) => q(...point(wx, wy, vx, vy, w, d));
  const tone = '#74504b';
  const top =
    'M' +
    upper(-root, -12) +
    'Q' +
    upper(-20, 22) +
    el(-cut, 0) +
    'A' +
    cut +
    ' ' +
    cut +
    ' 0 0 0 ' +
    el(cut, 0) +
    'Q' +
    upper(21, 18) +
    upper(root, -12) +
    'Z';
  const bottom =
    'M' +
    arm(-cut, 0) +
    'C' +
    arm(-22, 31) +
    hand(-14, -39) +
    hand(-taper, 2) +
    'L' +
    hand(taper, 2) +
    'C' +
    hand(14, -30) +
    arm(23, 33) +
    arm(cut, 0) +
    'A' +
    cut +
    ' ' +
    cut +
    ' 0 0 0 ' +
    arm(-cut, 0) +
    'Z';
  function gradient(x: number, y: number, u: number, v: number, rad: number) {
    const z = g.createLinearGradient(x - rad * v, y + rad * u, x + rad * v, y - rad * u);
    z.addColorStop(0, '#f8d4c7');
    z.addColorStop(0.16, '#ffecde');
    z.addColorStop(0.72, '#fff6ee');
    z.addColorStop(0.94, '#fff0e4');
    z.addColorStop(1, '#ffddcf');
    return z;
  }
  // Two passes give the arm one continuous outline.
  const a = new Path2D(top),
    b = new Path2D(bottom);
  g.save();
  g.strokeStyle = tone;
  g.lineWidth = 2.52;
  g.stroke(a);
  g.stroke(b);
  g.fillStyle = gradient(cx, cy, ux, uy, root);
  g.fill(a);
  const shadow = g.createLinearGradient(cx, cy - 5, cx + 12 * ux, cy + uy * 12);
  shadow.addColorStop(0, 'rgba(203,99,97,.42)');
  shadow.addColorStop(1, 'rgba(250,171,157,0)');
  g.fillStyle = shadow;
  g.fill(a);
  g.restore();

  // Reuse both contours on the front pass. The two passes share the
  // exact elbow cap and tangent rather than reconstructing the joints.
  return () => {
    g.save();
    g.strokeStyle = tone;
    const border = new Path2D(
      'M' +
        arm(-cut, 0) +
        'C' +
        arm(-22, 31) +
        hand(-14, -39) +
        hand(-taper, 2) +
        'M' +
        hand(taper, 2) +
        'C' +
        hand(14, -30) +
        arm(23, 33) +
        arm(cut, 0),
    );
    g.lineWidth = 2.2;
    g.stroke(border);
    g.fillStyle = gradient(ex, ey, vx, vy, 24);
    g.fill(b);
    const shine = new Path2D(
      'M' +
        arm(-13, 15) +
        'C' +
        arm(-17, 46) +
        hand(-9, -46) +
        hand(-8, -12) +
        'C' +
        hand(-11, -56) +
        arm(-21, 38) +
        arm(-13, 15) +
        'Z',
    );
    g.fillStyle = 'rgba(255,255,255,.40)';
    g.fill(shine);
    if (bend > 0.05) {
      const edge = ux * vy - uy * vx > 0 ? 1 : -1;
      g.strokeStyle = 'rgba(178,96,83,' + 0.55 * bend + ')';
      g.lineWidth = 1.18;
      g.stroke(new Path2D('M' + arm(edge * cut, 6) + 'Q' + arm(edge * 17, 10) + arm(edge * 13, 14)));
    }
    g.restore();
  };
}
// The atlas shows the right palm as seen by the viewer. Mirror for the left one.
// Each angle has a complete palm and fingers.
// All rotations share the pivot inside the bracelet.
const gestureData = [
  null,
  [126, 25, 385, 524, 305, 513, 0.208],
  [803, 46, 275, 506, 965, 516, 0.211],
  [201, 662, 238, 527, 316, 1150, 0.208],
  [805, 784, 260, 405, 933, 1150, 0.218],
];
const looseLeft =
  'M225 1179L226 1159Q237 1144 269 1154L286 1163L289 1173L280 1192L277 1193Q280 1216 276 1239L268 1273L261 1311Q257 1324 249 1317Q243 1313 247 1282L248 1268L240 1295L239 1318L263 1344Q267 1352 261 1355L262 1360L256 1366L251 1370L241 1365L214 1332L204 1321L198 1276L211 1237L228 1197L231 1186Z';
const looseRight =
  'M798 1165Q815 1149 847 1154L857 1157L863 1187L855 1191L878 1263L881 1280L868 1324L843 1351L824 1370Q807 1378 806 1354L813 1345L834 1321L834 1296L829 1277L828 1298Q829 1326 819 1321Q812 1321 811 1305L804 1257Q800 1223 810 1197L804 1192Z';
function hand(g: G, t: Arm) {
  const { s, wx, wy, handAngle, grip, f } = t;
  g.save();
  g.translate(wx, wy);
  g.rotate(-s * handAngle * R);
  g.scale(s, 1);
  // Use the source artwork at both ends and articulate fingers through
  // the turn. Only overlap drawings at the matching endpoint poses.
  const drawing = gestureData[f];
  const turn = drawing ? Math.min(grip, 1 - grip) : grip;
  const ink = f ? smooth((turn - 0.065) / 0.15) : 0;
  if (ink < 1) {
    g.save();
    g.globalAlpha = Math.min(1, (1 - ink) * 2);
    if (grip > 0.5 && drawing && images.gestures) {
      const [x, y, width, h, ox, oy, k] = drawing;
      g.scale(k, -k);
      g.drawImage(images.gestures, x, y, width, h, x - ox, y - oy, width, h);
    } else if (images.idle) {
      const right = s === 1,
        ox = right ? 829 : 256,
        oy = right ? 1174 : 1169;
      g.scale(0.46 * s, 0.46);
      g.translate(-ox, -oy);
      g.clip(piece(right ? looseRight : looseLeft));
      g.drawImage(images.idle, 0, 0);
    }
    g.restore();
  }
  if (ink > 0) drawTurn(g, f, grip, Math.min(1, ink * 2));
  g.restore();
}
function putSleeve(g: G, t: Arm) {
  const s = t.s,
    index = s === 1 ? 1 : 0,
    pivot = pivots[index];
  transform(g, pivot.x, pivot.y, -s * t.a, () => {
    g.save();
    g.scale(artScale, artScale);
    layer(g, 'idle', sleeves[index], 1086, 1448);
    g.restore();
  });
}

export type FaceLayers = { face: Emotion; eyes: EyeLayer | null; mouth: MouthLayer | null };
function faceLayer(g: G, opt: FaceLayers) {
  layer(g, opt.face, skull);
  if (opt.eyes && opt.face === 'neutral') layer(g, opt.eyes, null);
  if (opt.mouth) layer(g, opt.mouth, null);
}

export const WIDTH = 824,
  HEIGHT = 800;
const LEFT = WIDTH / 2 - 301;
const poses = new WeakMap<HTMLCanvasElement, FigurePose>();
export function drawFigure(g: G, o: FigurePose, opt: FaceLayers) {
  const cv = g.canvas;
  g.setTransform(1, 0, 0, 1, 0, 0);
  g.clearRect(0, 0, cv.width, cv.height);
  const z = cv.width / WIDTH,
    h = cv.height / HEIGHT;
  g.setTransform(z, 0, 0, h, LEFT * z, 0);
  g.lineCap = 'round';
  g.lineJoin = 'round';
  g.imageSmoothingEnabled = true;
  g.imageSmoothingQuality = 'high';
  const arms = [armAt(o, -1), armAt(o, 1)];

  for (const s of [-1, 1]) {
    g.save();
    g.translate(o.torso * 0.8 + o.turn * 0.8 + o.head * 1.75, -o.rise + o.nod);
    transform(g, 301 + s * 103, 110, o.hair + s * o.roll * 0.35, () => layer(g, 'neutral', tails[s === 1 ? 1 : 0]));
    g.restore();
  }
  g.save();
  g.translate(o.hips, 0);
  transform(g, 301, 534, o.roll, () => layer(g, 'neutral', skirt));
  g.restore();
  g.save();
  g.translate(o.torso, -o.rise);
  transform(g, 301, 535, o.skew, () => {
    const forearms = arms.map((arm) => upperArm(g, arm));
    for (const arm of arms) putSleeve(g, arm);
    // Keep the background out of the neck without a second chin line.
    g.fillStyle = '#ffddce';
    g.fill(piece('M279 246H329V291L304 303L279 291Z'));
    layer(g, 'idle', shirt);
    g.save();
    g.translate(o.turn, o.nod);
    transform(g, 303, 269, o.head, () => faceLayer(g, opt));
    g.restore();
    // The whole forearm passes in front of the shirt, including when
    // the wrist goes across the torso on the way up or back down.
    for (const paint of forearms) paint();
    for (const arm of arms) hand(g, arm);
  });
  g.restore();
  poses.set(cv, o);
}

// The wrist envelope can overlap the chin or the hair between fingers.
// Repaint one candidate pixel of the hand alone before accepting a poke.
let probe: G | null = null;
function handPixel(arm: Arm, x: number, y: number) {
  if (!probe) {
    const mask = document.createElement('canvas');
    mask.width = mask.height = 1;
    probe = mask.getContext('2d', { willReadFrequently: true });
    if (!probe) return false;
    probe.lineCap = probe.lineJoin = 'round';
  }
  probe.resetTransform();
  probe.clearRect(0, 0, 1, 1);
  probe.translate(0.5 - x, 0.5 - y);
  hand(probe, arm);
  return isOnFigure(probe.getImageData(0, 0, 1, 1).data[3]);
}

let fallbackMask: CanvasRenderingContext2D | null = null;
function hitRest(img: HTMLImageElement, x: number, y: number): TouchPart | null {
  const r = img.getBoundingClientRect();
  if (!img.naturalWidth || x < r.left || y < r.top || x >= r.right || y >= r.bottom) return null;
  const u = Math.floor(((x - r.left) * 600) / r.width);
  const v = Math.floor(((y - r.top) * 800) / r.height);
  try {
    if (!fallbackMask) {
      const mask = document.createElement('canvas');
      mask.width = 600;
      mask.height = 800;
      const ctx = mask.getContext('2d', { willReadFrequently: true });
      if (!ctx) return null;
      ctx.drawImage(img, 0, 0, 600, 800);
      fallbackMask = ctx;
    }
    if (!isOnFigure(fallbackMask.getImageData(u, v, 1, 1).data[3])) return null;
    if (u >= 178 && u <= 425 && v < 277) return v < 136 ? 'crown' : 'face';
    if (v > 598 && v < 743 && (Math.abs(u - 136) < 30 || Math.abs(u - 460) < 30)) return 'hand';
    return 'other';
  } catch {
    return null;
  }
}

/** Undefined when there is no built-in renderer, null for a transparent pixel. */
export function hitFigure(host: HTMLElement, x: number, y: number): TouchPart | null | undefined {
  const cv = host.querySelector<HTMLCanvasElement>('canvas[data-mika-figure]');
  if (!cv) return undefined;
  const pose = poses.get(cv);
  if (!pose || cv.dataset.ready !== 'yes') {
    const rest = host.querySelector<HTMLImageElement>('img[data-mika-rest]');
    return rest ? hitRest(rest, x, y) : null;
  }
  const r = cv.getBoundingClientRect();
  if (x < r.left || y < r.top || x >= r.right || y >= r.bottom) return null;
  const u = (x - r.left) / r.width,
    v = (y - r.top) / r.height;
  try {
    const alpha =
      cv.getContext('2d')?.getImageData(Math.floor(u * cv.width), Math.floor(v * cv.height), 1, 1).data[3] ?? 0;
    return figureHit(pose, u * WIDTH - LEFT, v * HEIGHT, alpha, handPixel);
  } catch {
    return null;
  }
}
