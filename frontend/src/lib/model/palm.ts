// Paint the same articulated hand used by arm contact and hit testing.
import { digitAt, palmAt } from './figureRig';

type Context = CanvasRenderingContext2D;
const line = '#87554e';
function shade(g: Context, l: number, r: number) {
  const fill = g.createLinearGradient(l, 0, r, 0);
  fill.addColorStop(0, '#facfc4');
  fill.addColorStop(0.42, '#ffebe4');
  fill.addColorStop(0.8, '#fde4dc');
  fill.addColorStop(1, '#f5beb4');
  return fill;
}

function finger(g: Context, shape: number, grip: number, i: number) {
  const { joints, width } = digitAt(shape, grip, i);
  // Round the two joints while tapering toward the nail. Let the root
  // line disappear into the palm instead of outlining a separate tube.
  const [knuckle, middle, outer, tip] = joints;
  const { x, y } = knuckle;
  const { x: u, y: v } = tip;
  const bones = [new Path2D(), new Path2D(), new Path2D()];
  const midX = (knuckle.x + middle.x) / 2, midY = (knuckle.y + middle.y) / 2;
  const endX = (middle.x + outer.x) / 2, endY = (middle.y + outer.y) / 2;
  bones[0].moveTo(x, y);
  bones[0].lineTo(midX, midY);
  bones[1].moveTo(midX, midY);
  bones[1].quadraticCurveTo(middle.x, middle.y, endX, endY);
  bones[2].moveTo(endX, endY);
  bones[2].quadraticCurveTo(outer.x, outer.y, tip.x, tip.y);
  const fill = shade(g, Math.min(x, u) - width / 2, Math.max(x, u) + width / 2);
  const stroke = g.createLinearGradient(x, y, u, v);
  stroke.addColorStop(0, 'rgba(147,80,65,0.10)');
  stroke.addColorStop(0.38, '#a4685d');
  stroke.addColorStop(1, line);
  for (const border of [true, false]) {
    g.strokeStyle = border ? stroke : fill;
    for (let i = 0; i < bones.length; i++) {
      g.lineWidth = width + (border ? 1.4 : 0) + (1 - i) * 0.9;
      g.stroke(bones[i]);
    }
  }
}

function turnPalm(g: Context, shape: number, grip: number) {
  const { phase, l, r, y, curl } = palmAt(shape, grip);
  const palm = new Path2D();
  palm.moveTo(-10.5, 1);
  palm.bezierCurveTo(-9, 19, l - 1, 23, l, y - 4);
  palm.bezierCurveTo(l, y + 6, r - 2, y + 8, r, y - 1);
  palm.bezierCurveTo(r + 2, 24, 10, 19, 10.5, 1);
  palm.closePath();

  g.lineWidth = 1.6;
  g.strokeStyle = line;
  g.stroke(palm);
  const draw = (i: number) => finger(g, shape, grip, i);
  if (!curl) draw(4);
  for (let i = 0; i < 4; i++) draw(i);
  g.fillStyle = shade(g, l, r);
  g.fill(palm);
  g.lineWidth = 1.2;
  g.strokeStyle = 'rgba(216,131,120,0.28)';
  g.beginPath();
  g.moveTo(l + 3, y - 3);
  g.bezierCurveTo(l + 7, y - 4, r - 14, y - 10, r - (curl ? 13 : 6), y - 9);
  if (phase > 0.03 && !curl) {
    g.moveTo(1, 20);
    g.quadraticCurveTo(3, 30, r - 4, 35);
  }
  g.stroke();
  if (curl) draw(4);

  // Same bracelet and pivot as the resting and raised drawings.
  g.rotate(-0.22 * (1 - phase));
  const band = new Path2D('M-14 -4Q-13 -8 -11 -7Q0 -4 11 -7Q14 -7 14 -4L14 4Q13 8 0 8Q-13 8 -14 4Z');
  const pink = g.createLinearGradient(-14, 0, 14, 0);
  pink.addColorStop(0, '#dd608f');
  pink.addColorStop(0.4, '#ff96c1');
  pink.addColorStop(1, '#f27dae');
  g.strokeStyle = '#79384a';
  g.lineWidth = 1.4;
  g.stroke(band);
  g.fillStyle = pink;
  g.fill(band);
}

// Compose the whole hand at once when its pose meets an atlas drawing.
// Fading the individual strokes would expose hidden knuckles underneath.
let stamp: HTMLCanvasElement | undefined;
export function drawTurn(g: Context, shape: number, grip: number, opacity: number) {
  if (opacity >= 1) {
    turnPalm(g, shape, grip);
    return;
  }
  if (!stamp) {
    stamp = document.createElement('canvas');
    stamp.width = 192;
    stamp.height = 248;
  }
  const ink = stamp.getContext('2d');
  if (!ink) return;
  ink.setTransform(2, 0, 0, 2, 96, 26);
  ink.clearRect(-48, -13, 96, 124);
  ink.lineJoin = ink.lineCap = 'round';
  turnPalm(ink, shape, grip);
  g.globalAlpha = opacity;
  g.drawImage(stamp, -48, -13, 96, 124);
}
