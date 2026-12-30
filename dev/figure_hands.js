// Playwright-only review of the built-in renderer. One plate at a time,
// using the same drawing functions as the desktop and no external model.
async () => {
  const { drawFigure, hitFigure, loadFigure, WIDTH, HEIGHT } = await import('/src/lib/model/figurePaint.ts');
  const { armAt, FigureMotion, R, sampleFigure } = await import('/src/lib/model/figure.ts');
  const { frameUrl } = await import('/src/lib/avatar.ts');
  await loadFigure();

  const root = document.createElement('div');
  root.id = 'hands-review';
  document.body.prepend(root);
  const host = root.attachShadow({ mode: 'open' });
  const plate = document.createElement('section');
  plate.id = 'hand-plate';
  host.append(plate);

  const sideOf = cue => ['listen', 'think', 'clap'].includes(cue) ? -1 : 1;
  const face = cue => ({face:cue === 'think' ? 'think' : 'neutral', eyes:null, mouth:null});
  const motion = (cue, side = sideOf(cue), pitch = 0, time = 1.2, stop = Infinity, fps = 60) => {
    const track = new FigureMotion();
    let frame;
    for (let i = 0; i <= Math.round(time * fps); i++) {
      const t = i / fps;
      frame = track.step({
        cue:t > stop ? 'stop' : cue, side, pitch, elapsed:t > stop ? t - stop : t,
      }, 'neutral', t, 1 / fps);
    }
    return { cue, side, frame };
  };

  // Seek an exact point on the rising arc to inspect the two sides of a
  // transition even if a playback frame happens to skip it.
  const at = (cue, power) => {
    const side = sideOf(cue);
    let lo = 0, hi = 0.85, frame;
    for (let i = 0; i < 19; i++) {
      const t = (lo + hi) / 2;
      frame = sampleFigure({cue, side, elapsed:t}, 'neutral', t);
      if (armAt(frame, side).p < power) lo = t;
      else hi = t;
    }
    return { cue, side, frame };
  };

  function pixel(o, x, y) {
    const a = o.skew * R, c = Math.cos(a), s = Math.sin(a);
    return {
      x: WIDTH / 2 + o.torso + c * (x - 301) - s * (y - 535),
      y: 535 - o.rise + s * (x - 301) + c * (y - 535),
    };
  }

  const gestures = ['wave', 'listen', 'show', 'think'];
  const labels = {
    wave:'Приветствие', show:'Цель', listen:'Слушает', think:'Размышление',
    shrug:'Пожимает плечами', clap:'Хлопок', dance:'Танец', peace:'Знак V',
  };
  const plans = {
    poses: [
      ['0.6.3'], ['Покой', motion('neutral')], ['Приветствие', motion('wave')],
      ['Цель слева', motion('show', -1, -0.45)], ['Цель справа', motion('show', 1, 0.65)],
      ...['think', 'listen', 'shrug', 'clap', 'dance'].map(cue => [labels[cue], motion(cue)]),
    ],
    stances: [
      ['0.6.3'],
      ['Без движения', { cue:'neutral', side:1, frame:sampleFigure({elapsed:0,reduced:true},'neutral',0) }],
      ['Ровно', motion('neutral',1,0,3)],
      ['Опора слева', motion('neutral',1,0,48)],
      ['Опора справа', motion('neutral',1,0,69)],
    ],
    elbows: gestures.flatMap(cue => [0.20,0.42,0.67,0.85,0.99].map(v => [labels[cue] + ' · ' + v, at(cue,v)])),
    wrists: gestures.flatMap(cue => [0.319,0.321,0.50,0.67,0.99].map(v => [labels[cue] + ' · ' + v, at(cue,v)])),
    close: gestures.flatMap(cue => [0.12,0.38,0.56,0.7,0.99].map(v =>
      [labels[cue] + ' · ' + Math.round(v * 100) + '%', at(cue,v)])),
    fingers: ['wave','show','peace'].flatMap(cue => [0.31,0.45,0.56,0.7,0.99].map(v =>
      [labels[cue] + ' · ' + Math.round(v * 100) + '%', at(cue,v)])),
    turns: gestures.flatMap(cue => [0.37,0.45,0.56,0.65,0.75].map(v => [labels[cue] + ' · ' + v, at(cue,v)])),
    clap: [0.2,0.4,0.6,0.8,0.99].map(v => ['Хлопок · ' + v, at('clap',v)]).concat(
      [0.32,0.47,0.55,0.77,1].map(t => ['Хлопок · ' + t + ' с', motion('clap', -1, 0, t)])),
    release: gestures.flatMap(cue => [0,67,133,267,600].map(delay =>
      [labels[cue] + ' · +' + delay + ' мс', motion(cue, sideOf(cue), 0, 1 + delay / 1000, 1, 30)])),
  };

  window.reviewHands = async name => {
    plate.replaceChildren();
    const full = name === 'poses' || name === 'stances', elbow = name === 'elbows', both = name === 'clap';
    const close = name === 'close' || name === 'fingers';
    const w = full ? 286 : close ? 262 : 250, h = full ? 274 : close ? 250 : 218;
    plate.style.cssText = 'display:grid;width:max-content;grid-template-columns:repeat(5,' + w +
      'px);gap:6px;padding:8px;background:#10111d;color:#f3edff;font:13px sans-serif';
    // Keep one high-DPI backing store for the actual drawFigure pass.
    // Each panel needs only its small visible region.
    const rendered = document.createElement('canvas');
    rendered.width = WIDTH * (close ? 2 : 1);
    rendered.height = HEIGHT * (close ? 2 : 1);
    for (const [title, record] of plans[name]) {
      const block = document.createElement('section'), panel = document.createElement('div');
      block.style.cssText = 'background:#252739;text-align:center;border-radius:7px;overflow:hidden';
      panel.style.cssText = 'position:relative;height:' + h + 'px;overflow:hidden';
      const caption = document.createElement('div');
      caption.style.cssText = 'padding:7px;background:#1c1f2f';
      caption.textContent = title;
      block.append(panel, caption);
      plate.append(block);
      if (!record) {
        const img = document.createElement('img');
        img.style.height = '100%';
        img.src = frameUrl('neutral');
        panel.append(img);
        await img.decode();
        continue;
      }
      const { frame, side, cue } = record;
      const arm = armAt(frame,side);
      const a = -side * arm.handAngle * R;
      const mid = elbow ? pixel(frame,arm.ex,arm.ey) : close
        ? pixel(frame,arm.wx - 42 * Math.sin(a),arm.wy + 42 * Math.cos(a)) : pixel(frame,arm.wx,arm.wy);
      const zoom = full ? h / HEIGHT : both ? 0.48 : elbow ? 1.35 : close ? 1.85 : 1;
      const canvas = document.createElement('canvas');
      canvas.width = w;
      canvas.height = h;
      const x = w / 2 - (full || both ? WIDTH / 2 : mid.x) * zoom;
      const y = full ? 0 : h / 2 - (both ? 450 : mid.y) * zoom;
      panel.append(canvas);
      drawFigure(rendered.getContext('2d'), frame, face(cue));
      const view = canvas.getContext('2d');
      view.imageSmoothingQuality = 'high';
      view.drawImage(rendered, x, y, WIDTH * zoom, HEIGHT * zoom);
    }
  };

  // Inspect actual canvas pixels. A mathematical joint may be connected
  // while the shirt is painted over the arm, leaving a floating hand.
  const canvas = document.createElement('canvas');
  canvas.width = WIDTH;
  canvas.height = HEIGHT;
  const g = canvas.getContext('2d', { willReadFrequently:true });
  const report = { frames:0, gaps:[], cuffs:[], maxChange:0, worst:'' };
  const skin = (r,g,b,a) => a > 210 && r > 185 && g > 148 && b > 130 && r - b >= 5 && r >= g + 1;
  const pink = (r,g,b,a) => a > 205 && r > 165 && g < 180 && b > 86 && r > b + 15;
  function examine(record) {
    const { cue, frame, side } = record;
    drawFigure(g, frame, face(cue));
    report.frames++;
    const arm = armAt(frame,side);
    const data = g.getImageData(0,0,WIDTH,HEIGHT).data;
    function matches(point, test, radius = 0) {
      const x = Math.round(point.x), y = Math.round(point.y);
      for (let j = y - radius; j <= y + radius; j++) {
        for (let i = x - radius; i <= x + radius; i++) {
          if (i < 0 || i >= WIDTH || j < 0 || j >= HEIGHT) continue;
          const k = (j * WIDTH + i) * 4;
          if (test(data[k],data[k+1],data[k+2],data[k+3])) return true;
        }
      }
      return false;
    }
    const label = cue + ' ' + arm.p.toFixed(3);
    for (let k = 1; k <= 10; k++) {
      const t = k / 11;
      const x = arm.ex + t * (arm.wx - arm.ex), y = arm.ey + t * (arm.wy - arm.ey);
      if (!matches(pixel(frame,x,y), skin, 2)) {
        report.gaps.push(label);
        break;
      }
    }
    const wrist = pixel(frame,arm.wx,arm.wy);
    if (!matches(wrist,pink,3)) report.cuffs.push(label);
    // Compare skin masks in the forearm coordinate system so motion of the
    // entire arm does not count as opening or closing a finger.
    const a = (frame.skew - side * (arm.b + arm.w)) * R;
    const c = Math.cos(a), s = Math.sin(a);
    // Sample fractional coverage in the moving wrist frame. Nearest
    // pixels alone flip back and forth on fine outlines and the neck.
    function covered(x, y) {
      if (x < 0 || x >= WIDTH || y < 0 || y >= HEIGHT) return 0;
      const k = 4 * (WIDTH * y + x);
      return Number(skin(data[k],data[k+1],data[k+2],data[k+3]));
    }
    function coverage(x, y) {
      const i = Math.floor(x), j = Math.floor(y), u = x - i, v = y - j;
      return (1-v) * ((1-u) * covered(i,j) + u * covered(i+1,j)) +
        v * ((1-u) * covered(i,j+1) + u * covered(i+1,j+1));
    }
    const mask = [];
    for (let y = 8; y < 108; y++) {
      for (let x = -44; x <= 44; x++) {
        mask.push(coverage(wrist.x+c*x-s*y,wrist.y+s*x+c*y));
      }
    }
    return mask;
  }
  for (const cue of [...gestures, 'clap']) {
    for (const p of [0.12,0.21,0.32,0.36,0.38,0.4,0.43,0.5,0.57,0.68,0.7,0.74,0.76,0.79,0.84,0.96]) {
      const a = examine(at(cue,p-0.001)), b = examine(at(cue,p+0.001));
      const change = a.reduce((sum,value,i) => sum + Math.abs(value - b[i]),0) / a.length;
      if (change > report.maxChange) {
        report.maxChange = change;
        report.worst = cue + ' ' + p;
      }
    }
    for (const t of [1,1.033,1.1,1.2,1.45,1.7]) examine(motion(cue,sideOf(cue),0,t,1,30));
  }
  // Make the interruption benchmark repeatable in the report. Units
  // are those of the 600 by 800 artwork per second at 30 Hz.
  report.release30 = {};
  for (const cue of [...gestures, 'clap']) {
    const track = new FigureMotion(), side = sideOf(cue);
    let last, peak = 0;
    for (let i = 0; i <= 66; i++) {
      const t = i / 30;
      const input = t <= 1 ? {cue, side, elapsed:t} : {cue:'stop', side, elapsed:t-1};
      const arm = armAt(track.step(input,'neutral',t,1 / 30),side);
      if (t > 1) peak = Math.max(peak, 30 * Math.hypot(arm.wx - last.wx, arm.wy - last.wy));
      last = arm;
    }
    report.release30[cue] = Math.round(peak);
  }

  // Count separated fingers beyond the thumb in the real rendered
  // figure. Both sides use the same joint system and mirrored artwork.
  report.fingers = {};
  for (const cue of ['wave', 'show', 'peace']) {
    report.fingers[cue] = [];
    for (const side of [-1, 1]) {
      const { frame } = motion(cue,side);
      drawFigure(g, frame, face(cue));
      const { wx, wy, handAngle } = armAt(frame,side);
      const c = Math.cos(handAngle * R), s = Math.sin(handAngle * R);
      const data = g.getImageData(0,0,WIDTH,HEIGHT).data;
      let count = 0, run = 0;
      for (let x = -43; x < 43; x++) {
        const pt = pixel(frame,wx+side*(x*c+73*s),wy+73*c-x*s);
        const k = 4 * (Math.round(pt.y)*WIDTH+Math.round(pt.x));
        run = skin(data[k],data[k+1],data[k+2],data[k+3]) ? run+1 : 0;
        if (run === 3) count++;
      }
      report.fingers[cue].push(count);
    }
  }
  // The face or hair may be visible inside the coarse wrist envelope.
  // A click there must not be interpreted as touching a finger.
  const probe = document.createElement('div');
  canvas.setAttribute('data-mika-figure','');
  canvas.dataset.ready = 'yes';
  canvas.style.cssText = 'position:absolute;left:-3000px;top:0;pointer-events:none';
  probe.append(canvas);
  host.append(probe);
  const under = (cue, x, y) => {
    const {frame, side} = motion(cue);
    drawFigure(g, frame, face(cue));
    const {wx, wy, handAngle} = armAt(frame,side);
    const c = Math.cos(handAngle * R), s = Math.sin(handAngle * R);
    const point = pixel(frame, wx + side*(x*c+y*s), wy+y*c-x*s);
    const rect = canvas.getBoundingClientRect();
    return hitFigure(probe, rect.left + point.x * rect.width / WIDTH, rect.top + point.y * rect.height / HEIGHT);
  };
  report.hits = {
    wrist:under('think',0,0), chin:under('think',0,99), cheek:under('think',0,110), tip:under('show',4,89),
    index:under('peace',15,84), gap:under('peace',0,84),
  };
  probe.remove();
  return report;
}
