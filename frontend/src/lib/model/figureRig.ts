// Joint positions traced from the existing idle and gesture art in wrist
// coordinates. +Y points toward the fingertips, +X toward the outer edge.
// Four points per finger: knuckle, two hinges and the pad. A turn brings
// the palm through a narrower profile before the fingers fan out or curl.
// The first four raised poses follow the order of the original hand atlas.
export const HAND = { relaxed: 0, open: 1, edge: 2, point: 3, fist: 4, peace: 5, clap: 6 } as const;

export const clip = (v: number, lo = 0, hi = 1) => Math.max(lo, Math.min(hi, v)),
  smooth = (v: number) => ((v = clip(v)), v * v * (3 - 2 * v));
export const mix = (a: number, b: number, t: number) => a + (b - a) * t;

type Digit = [number, number, number, number, number, number, number, number];
type Hand = [Digit, Digit, Digit, Digit, Digit];
const relaxed: Hand = [
  [5, 40, 8, 54, 7, 66, -5, 81],
  [9, 40, 12, 54, 10, 67, -4, 87],
  [14, 42, 17, 54, 14, 68, 0, 85],
  [18, 42, 20, 53, 17, 66, 5, 81],
  [-5, 27, -5, 42, -3, 52, -2, 63],
];
const reach: Hand = [
  [11, 51, 12, 69, 13, 80, 13, 89],
  [-1, 53, -2, 72, -3, 83, -4, 95],
  [-11, 51, -15, 68, -18, 79, -20, 90],
  [-18, 46, -24, 58, -29, 67, -31, 74],
  [12, 28, 20, 37, 26, 50, 35, 57],
];
const edge: Hand = [
  [-10, 50, -17, 68, -22, 85, -25, 92],
  [-15, 48, -22, 67, -25, 82, -26, 89],
  [-18, 42, -22, 61, -22, 75, -21, 81],
  [-19, 37, -20, 54, -19, 61, -20, 69],
  [11, 28, 13, 41, 13, 58, 17, 69],
];
const point: Hand = [
  [6, 51, 6, 72, 5, 85, 4, 96],
  [-12, 47, -5, 62, 6, 54, 6, 45],
  [-14, 41, -10, 55, 1, 49, 1, 40],
  [-14, 36, -13, 46, -5, 43, -3, 37],
  [12, 27, 17, 45, 13, 53, 7, 57],
];
const fist: Hand = [
  [-7, 51, 2, 70, 11, 63, 10, 52],
  [-14, 46, -6, 65, 6, 56, 6, 46],
  [-17, 42, -11, 59, 1, 51, 1, 41],
  [-17, 36, -15, 49, -7, 45, -5, 39],
  [13, 28, 18, 47, 14, 55, 9, 59],
];

// The V sign extends only the index and middle finger. The folded
// fingers and opposing thumb keep the angles of the pointing hand.
const peace: Hand = [
  [7, 50, 10, 68, 14, 80, 17, 91],
  [-3, 51, -7, 70, -10, 85, -13, 95],
  point[2], point[3], [13, 29, 15, 42, 9, 48, 0, 51],
];
// Turn the side view inward for applause, with the thumb tucked in.
const applause: Hand = [
  [-4, 46, -9, 66, -15, 84, -20, 92],
  edge[1], edge[2], edge[3], [6, 26, 4, 39, 0, 50, -5, 61],
];
const grips = [relaxed, reach, edge, point, fist, peace, applause];

export function palmAt(shape: number, grip: number) {
  const phase = smooth((grip - 0.13) / 0.74);
  const curl = shape === HAND.point || shape === HAND.fist || shape === HAND.peace;
  const turn = Math.sin(Math.PI * phase);
  const profile = shape === HAND.edge || shape === HAND.clap;
  const l = mix(-9, profile ? -24 : -20, phase) + 5 * turn;
  const r = mix(22, shape === HAND.clap ? 8 : profile ? 10 : curl ? 19 : 17, phase) - 6 * turn;
  const y = mix(41, curl ? 37 : profile ? 44 : 51, phase);
  return { phase, l, r, y, curl };
}

export function digitAt(shape: number, grip: number, i: number) {
  const from = relaxed[i], to = grips[shape][i];
  const turn = smooth((grip - 0.13) / 0.74);
  const phase = smooth((grip - 0.1 - i * 0.014) / 0.74);
  const width = i === 4 ? 7.4 + 2.4 * turn : i === 3 ? 6.6 : 7.7;
  const straight = shape === HAND.fist ? 0 : shape === HAND.point ? 1 : shape === HAND.peace ? 2 : 4;
  const closed = i < 4 && i >= straight;
  const x = mix(from[0], to[0], phase), y = mix(from[1], to[1], phase);
  let u = x, v = y;
  // The outer hinges follow the knuckle. Interpolate bone vectors in
  // sequence so a curled tip stays attached as the palm rolls.
  const joints = [{ x, y }];
  for (let i = 2; i < 8; i += 2) {
    const flex = clip(phase - (i - 2) * phase * (1 - phase) * 0.07);
    u += mix(from[i] - from[i - 2], to[i] - to[i - 2], flex);
    v += mix(from[i + 1] - from[i - 1], to[i + 1] - to[i - 1], flex);
    joints.push({ x: u, y: v });
  }
  return { joints, width: width + (closed ? 3 * phase : 0) };
}

// Project all five fingers into the torso frame. The thumb can be
// closer to the other hand than the index, especially during rotation.
export function inwardReach(shape: number, grip: number, radians: number) {
  const c = Math.cos(radians), s = Math.sin(radians);
  const palm = palmAt(shape, grip);
  let extent = -(palm.r * c + palm.y * s);
  for (let i = 0; i < 5; i++) {
    const { joints, width } = digitAt(shape, grip, i);
    for (const joint of joints) {
      extent = Math.max(extent, width / 2 - (joint.x * c + joint.y * s));
    }
  }
  return extent;
}
