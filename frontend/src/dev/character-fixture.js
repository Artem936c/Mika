// Vite-only inspector. Reuses the original artwork, motion sampler, loader and
// guarded WebGL scene. The only substitute is a file, in place of native IPC.
import '@fontsource-variable/manrope';
import { clearMocks, mockIPC } from '@tauri-apps/api/mocks';
import { frameUrl } from '../lib/avatar';
import { BodyTrack } from '../lib/model/behavior';
import { FigureMotion } from '../lib/model/figure';
import { drawFigure, loadFigure } from '../lib/model/figurePaint';
import { MANNER_IDS, mannerOf } from '../lib/model/manner';
import ru from '../locales/ru.json';
import { mockProfile } from './mock';

const by = id => document.getElementById(id);
const canvas = by('paint');
const ctx = canvas.getContext('2d');
const sequence = [
  [0, 'Покой', {}],
  [410, 'Слушает', {type:'state_changed',to:'listening'}],
  [1580, 'Справа', {type:'body_target',source:'lesson',revision:1,side:1,pitch:-0.45}],
  [3150, 'Пауза', {type:'order_updated',order:{phase:'paused'}}],
  [3630, 'Слева', {type:'body_target',source:'lesson',revision:2,side:-1,pitch:0.5}],
  [6030, 'Ожидание', {type:'state_changed',to:'awaiting_confirm'}],
  [6570, 'Ответ', {type:'state_changed',to:'idle'}],
  [6620, 'Радость', {type:'emotion_changed',emotion:'joy'}],
  [6740, 'Повтор', {type:'emotion_changed',emotion:'joy'}],
  [8100, 'Покой', {type:'emotion_changed',emotion:'neutral'}],
];
for (const id of MANNER_IDS) by('persona').add(new Option(ru['persona.' + id] ?? 'Свой', id));
let scene, dispose, revision = 0;
let playing = false;
let previous, step, flow, motion, index, face, state, pose;
function begin() {
  index = 0;
  face = 'neutral';
  state = 'idle';
  step = 1000 / +by('fps').value;
  previous = -step;
  flow = new BodyTrack();
  motion = new FigureMotion();
  if (scene) {
    scene.interrupt(false);
    scene.seed = 0.5;
    scene.emo.clear();
    scene.body = {};
    scene.blinkAt = scene.jumpAt = scene.wanderAt = Infinity;
    for (const axis of [...Object.values(scene.turn), ...Object.values(scene.eyes)]) axis.x = axis.v = 0;
  }
}
function draw(time, reset=false) {
  time = Math.min(9000,Math.max(0,time));
  by('time').value = time;
  if (reset || previous === undefined || time < previous - 0.001) begin();
  const amount = +by('motion').value / 100;
  const persona = by('persona').value;
  const scale = +by('zoom').value;
  document.body.style.setProperty('--size', scale/100);
  by('zoom-label').value = scale + '%';
  by('motion-label').value = by('motion').value + '%';
  while (previous + step <= time + 0.001) {
    previous += step;
    while (index < sequence.length && sequence[index][0] <= previous) {
      const [at,, signal] = sequence[index++];
      flow.event(signal, at);
      if (signal.emotion) face = signal.emotion;
      if (signal.to) state = signal.to;
    }
    const cue = flow.at(previous, !amount);
    if (scene) {
      scene.set({ emotion:face, talking:false, windowShown:true, still:!amount, track:flow,
        idleActions:false, pose:'relaxed', amount, persona, state });
      scene.step(previous, step);
    } else {
      pose = motion.step({ ...cue, reduced:!amount, energy:amount*mannerOf(persona).sway },
        face, previous / 1000, step / 1000);
    }
  }
  const cue = flow.at(previous, !amount);
  document.body.dataset.cue = cue.cue;
  if (scene) {
    scene.renderer.render(scene.world, scene.camera);
    ctx.clearRect(0,0,canvas.width,canvas.height);
    ctx.drawImage(scene.canvas,0,0);
  } else {
    drawFigure(ctx, pose, {face, eyes:cue.gaze ? cue.side < 0 ? 'eyes-left' : 'eyes-right' : null, mouth:null});
  }
  if (by('original').dataset.face !== face) {
    by('original').src = frameUrl(face);
    by('original').dataset.face = face;
  }
  by('read').value = sequence[Math.max(0,index-1)][1] + ' · ' + Math.round(previous) + ' мс · ' + Math.round(previous/step) + ' кадр';
}
function stop() {
  playing = false;
  by('play').textContent = 'Смотреть';
}
function jump(ms) { stop(); draw(ms); }
by('time').oninput = () => jump(+by('time').value);
by('prev').onclick = () => jump(+by('time').value - step);
by('next').onclick = () => jump(+by('time').value + step);
by('play').onclick = () => {
  if (playing) return stop();
  const start = performance.now() - (+by('time').value >= 9000 ? 0 : +by('time').value);
  playing = true;
  by('play').textContent = 'Пауза';
  function tick(now) {
    if (!playing || document.hidden) return stop();
    draw(now - start);
    if (now - start >= 9000) stop();
    else requestAnimationFrame(tick);
  }
  requestAnimationFrame(tick);
};
for (const key of ['motion','zoom','persona','fps']) by(key).oninput = () => draw(+by('time').value, true);
for (const [when,name] of sequence) {
  const button = document.createElement('button');
  button.textContent = name;
  button.onclick = () => jump(when + step);
  document.querySelector('.events').appendChild(button);
}
function unload() {
  revision++;
  stop();
  dispose?.();
  scene = null;
  clearMocks();
  document.body.dataset.model = 'mika';
  by('name').textContent = 'Встроенная Мика';
  by('status').textContent = '';
}
by('builtin').onclick = () => {
  unload();
  by('model').value = '';
  draw(+by('time').value, true);
};
by('model').onchange = async () => {
  const file = by('model').files[0];
  if (!file) return;
  unload();
  const turn = revision;
  try {
    if (file.size > 200 * 1024 * 1024 || !file.name.toLowerCase().endsWith('.vrm')) throw Error('model');
    by('status').textContent = 'Загружаю модель…';
    const [api, data] = await Promise.all([import('../lib/model/scene'),file.arrayBuffer()]);
    if (turn !== revision) return;
    mockIPC(cmd => { if (cmd === 'avatar_model_bytes') return data; throw Error('No IPC'); });
    dispose = api.dropScene;
    const loaded = await api.sceneFor('inspector-' + turn, mockProfile(file.name));
    if (turn !== revision) return;
    scene = loaded;
    clearMocks();
    scene.renderer.setSize(canvas.width,canvas.height,false);
    scene.aim('full', canvas.width/canvas.height);
    document.body.dataset.model = 'vrm';
    by('name').textContent = file.name;
    by('status').textContent = '';
  } catch {
    if (turn !== revision) return;
    unload();
    by('status').textContent = 'Проверь файл VRM и поддержку WebGL.';
  }
  draw(+by('time').value, true);
};
document.addEventListener('visibilitychange',stop);
window.addEventListener('pagehide',unload);
await loadFigure();
draw(0,true);
document.body.dataset.ready = 'yes';
