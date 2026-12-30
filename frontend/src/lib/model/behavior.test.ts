import { describe, expect, it } from 'vitest';
import { EMOTION_ORDER } from '../avatar';
import { BODY_STATES, EMOTION_BODY, nextAutoPose, STATE_BODY } from './body';
import { MANNERS } from './manner';
import { REST_POSES, type RestPose } from './poses';
import { accentAt, speechAccents, BodyTrack, ClipGuard, desktopAim, poseForGuide, releaseWeight } from './behavior';
import { FigureMotion, armAt, sampleFigure } from './figure';
import { currentPhrase, onVoiceEvent } from './voice.svelte';

describe('no_clasp_in_automatic_states', () => {
  it('keeps the manual preset out of every character and any restored auto pool', () => {
    expect(REST_POSES.clasped.leftHand).toBeDefined();
    for (const { autoPoses } of Object.values(MANNERS)) {
      expect(autoPoses).not.toContain('clasped');
      expect(autoPoses).not.toContain('crossed');
      let rest: RestPose = 'clasped';
      for (let i = 0; i < 101; i++) {
        rest = nextAutoPose(rest, i / 101, autoPoses);
        expect(rest).not.toBe('clasped');
        expect(nextAutoPose(rest, i / 101)).not.toBe('clasped');
      }
    }
    expect(nextAutoPose('clasped', 0.3, ['clasped'])).toBe('relaxed');
  });

  it('has no two-handed clasp in any reaction and gives a long wait free wrists', () => {
    expect(EMOTION_ORDER).toHaveLength(10);
    for (const body of [...BODY_STATES.map((s) => STATE_BODY[s]), ...EMOTION_ORDER.map((e) => EMOTION_BODY[e])]) {
      expect([body.leftUpperArm, body.rightUpperArm]).not.toEqual([REST_POSES.clasped.leftUpperArm, REST_POSES.clasped.rightUpperArm]);
    }
    for (const body of [STATE_BODY.listening, STATE_BODY.confirm, EMOTION_BODY.shy, EMOTION_BODY.sad, EMOTION_BODY.worry]) {
      const bend = [body.leftLowerArm, body.rightLowerArm].map((a) => Math.abs(a![1]));
      expect(Math.min(...bend)).toBeLessThan(32);
      expect(bend[0]).not.toEqual(bend[1]);
    }
  });
});


describe('interrupted_cue_cannot_resume', () => {
  for (const phase of [240, 1200, 2100]) {
    it('keeps the last wrist when stopped at ' + phase + ' ms and refuses a replay', () => {
      const track = new BodyTrack();
      const motion = new FigureMotion();
      const start = { type: 'body_target', source: 'lesson', revision: 47, serial: 121, side: -1, pitch: -0.8 } as const;
      track.event(start, 0);
      track.event({ type: 'emotion_changed', emotion: 'joy', serial: 122 }, 60);
      expect(track.at(phase).cue).toBe('show');
      const pre = motion.step(track.at(phase), 'joy', phase / 1000, 0.04);
      const stop = { type: 'order_updated', order: { phase: 'paused' }, serial: 123 };
      track.event(stop, phase);
      const post = motion.step(track.at(phase), 'joy', phase / 1000, 0);
      expect(armAt(post, -1)).toEqual(armAt(pre, -1));
      track.event(start, phase + 70);
      track.event({ ...start, serial: 124 }, phase + 80);
      track.event({ type: 'emotion_changed', emotion: 'joy', serial: 125 }, phase + 100);
      expect(track.at(phase + 120).cue).toBe('stop');
      let tail = post;
      for (let i = 1; i <= 24; ++i) tail = motion.step(track.at(phase + i * 25), 'joy', 1, 0.025);
      expect(armAt(tail, -1).wy).toBeGreaterThan(565);
      expect(track.at(phase + 4000).cue).toBe('neutral');
      track.event({ ...start, revision: 48, serial: 126 }, phase + 4010);
      expect(track.at(phase + 4030).cue).toBe('show');
    });
  }

  it('cuts off a late or duplicated track with its original playback time', () => {
    const talk = { type: 'voice_phrase', text: 'Сейчас покажу!', levels: [80,100,50], frame_ms: 20, serial: 500 };
    onVoiceEvent(talk, 100);
    expect(currentPhrase()?.startedAt).toBe(100);
    onVoiceEvent(talk, 127);
    expect(currentPhrase()?.startedAt).toBe(100);
    onVoiceEvent({ type: 'user_text', text: 'Стоп', serial: 501 }, 149);
    onVoiceEvent(talk, 160);
    expect(currentPhrase()).toBeNull();
    onVoiceEvent({ ...talk, serial: 502, played_ms: 80 }, 201);
    expect(currentPhrase()).toBeNull();
    onVoiceEvent({ ...talk, serial: 503 }, 225);
    onVoiceEvent({ type: 'voice_quiet', serial: 499 }, 233);
    expect(currentPhrase()?.startedAt).toBe(225);
    onVoiceEvent({ type: 'state_changed', to: 'listening', serial: 504 }, 235);
    expect(currentPhrase()).toBeNull();
  });

  it('drops only the relevant hint when a person takes the next step', () => {
    const track = new BodyTrack();
    track.event({ type: 'body_target', source: 'grid', revision: 300, side: 1 }, 0);
    track.event({ type: 'body_target', source: 'lesson', revision: 1, side: -1 }, 400);
    track.event({ type: 'body_target', source: 'grid', revision: 300 }, 500);
    expect(track.at(500)).toMatchObject({ cue: 'show', side: -1, elapsed: 0.1 });
    track.event({ type: 'body_target', source: 'lesson', revision: 1 }, 560);
    expect(track.at(600).cue).toBe('stop');
  });
});

describe('idle_replay_has_no_stale_motion', () => {
  it('puts the eyes ahead of the near arm, respects height and lets it fall at the same time at all frame rates', () => {
    for (const hz of [30, 60, 120]) {
      for (const side of [-1, 1] as const) {
        const track = new BodyTrack();
        const point = { type: 'body_target', source: 'grid', revision: 1, side, pitch: -1 } as const;
        track.event(point, 0);
        const look = track.at(60);
        expect(look.gaze).toEqual([side * 38, 22]);
        expect(poseForGuide(look)).toBeNull();
        const next = track.at(930);
        expect(poseForGuide(next)?.[side > 0 ? 'leftUpperArm' : 'rightUpperArm']).toBeDefined();
        const atHeight = (pitch: number) => armAt(sampleFigure({ ...next, pitch }, 'neutral', 0.93), side).wy;
        expect(atHeight(1) - atHeight(-1)).toBeGreaterThan(48);
        for (let i = 1; i < hz * 3; ++i) track.at(i * 1000 / hz);
        expect(track.at(3000).cue).toBe('neutral');
        track.event(point, 3500);
        expect(track.at(3501).cue).toBe('neutral');
        track.event({ ...point, revision: 2 }, 4000);
        track.interrupt(4640);
        expect(track.at(600_000).cue).toBe('neutral');
      }
    }
  });

  it('cancels pending clip loads on detach, supersession and long stalls', () => {
    const clips = new ClipGuard();
    const first = clips.begin(3);
    const second = clips.begin(13);
    expect(first(200)).toBe(false);
    expect(second(200)).toBe(true);
    clips.cancel();
    expect(second(250)).toBe(false);
    expect(clips.begin(400)(40000)).toBe(false);
    expect(releaseWeight(0)).toBe(1);
    expect(releaseWeight(105)).toBeGreaterThan(0);
    expect(releaseWeight(360)).toBe(0);
  });

  it('does not confuse a quiet call with reduced motion or keep the thinking arm up', () => {
    const track = new BodyTrack();
    track.event({ type: 'state_changed', to: 'thinking' }, 10);
    expect(track.at(710).cue).toBe('think');
    expect(track.at(710, true).cue).toBe('neutral');
    expect(track.at(20000).cue).toBe('neutral');
    track.event({ type: 'state_changed', to: 'listening' }, 20020);
    expect(track.at(24500).cue).toBe('neutral');
    track.event({ type: 'state_changed', to: 'listening' }, 24510);
    expect(track.at(24600).cue).toBe('neutral');
    track.event({ type: 'state_changed', to: 'awaiting_confirm' }, 26500);
    expect(track.at(300000).cue).toBe('neutral');
  });
});

describe('pointing without covering the control', () => {
  it('keeps direction on a negative-origin second display and avoids a covered button', () => {
    expect(desktopAim(-2.3, 0.6, true)).toMatchObject({ side: -1, shelter: 0 });
    expect(desktopAim(2.6, 0, false)).toMatchObject({ side: 1, shelter: 0 });
    expect(desktopAim(0.79, 0.6, true)).toMatchObject({ side: 1, shelter: -1 });
    expect(desktopAim(0.42, 0.6, true)).toMatchObject({ side: -1, shelter: 1 });
    expect(desktopAim(0.8, -1, true)?.pitch).toBeLessThan(0);
    expect(desktopAim(0.8, 3, true)?.pitch).toBeGreaterThan(0);
    expect(desktopAim(Infinity, 2, true)).toBeNull();
  });
});

it('fits the pointing fingertip inside the desktop window and points down at lower targets', () => {
  for (const side of [-1, 1] as const) {
    for (let p = -10; p <= 10; p++) {
      const pose = sampleFigure({ cue: 'show', elapsed: 1, side, pitch: p / 10 }, 'neutral', 1);
      const hand = armAt(pose, side);
      const angle = (hand.b + hand.w) * Math.PI / 180;
      const tip = hand.wx + side * 105 * Math.sin(angle) + pose.torso;
      expect(Math.abs(tip - 301)).toBeLessThan(386);
      if (Math.abs(p) > 3) expect(Math.cos(angle) * p).toBeGreaterThan(0);
    }
  }
});

it('uses sparse accents on actual audio and never catches up with missed peaks', () => {
  const levels = Array.from({ length: 600 }, (_, i) => (i % 8 === 0 ? 224 : 32));
  const accents = speechAccents(levels, 20);
  expect(accents.length).toBeGreaterThan(2);
  expect(accents.length).toBeLessThan(7);
  expect(speechAccents(Array(600).fill(12), 20)).toEqual([]);
  expect(accentAt(accents, accents[0] + 250)).toBeCloseTo(1);
  expect(accentAt(accents, accents[1] + 250)).toBeCloseTo(-1);
  expect(accentAt(accents, 25_000)).toBe(0);
  const first = sampleFigure({ cue: 'neutral', elapsed: 0.25, accent: 1 }, 'neutral', 1);
  const last = sampleFigure({ cue: 'neutral', elapsed: 0.25, accent: 0 }, 'neutral', 1);
  expect(first.rl).toBeGreaterThan(last.rl + 6);
  expect(first.ll).toBe(last.ll);
  const guide = { cue: 'show' as const, elapsed: 1 };
  expect(sampleFigure({ ...guide, accent: 1 }, 'neutral', 1)).toEqual(sampleFigure(guide, 'neutral', 1));
});

it('gives priority to a new confirmation and never turns a pending revision into a second cheer', () => {
  const flow = new BodyTrack();
  flow.event({ type: 'body_target', source: 'guide', revision: 9, side: 1 }, 0);
  flow.event({ type: 'state_changed', to: 'awaiting_confirm' }, 600);
  expect(flow.at(640).gaze).toBeNull();
  flow.event({ type: 'emotion_changed', emotion: 'joy' }, 690);
  expect(flow.at(750).cue).not.toBe('joy');
  flow.event({ type: 'state_changed', to: 'idle' }, 1000);
  flow.event({ type: 'emotion_changed', emotion: 'neutral' }, 1100);
  flow.event({ type: 'emotion_changed', emotion: 'joy' }, 1220);
  expect(flow.at(2040).cue).toBe('joy');
  flow.event({ type: 'emotion_changed', emotion: 'joy' }, 16000);
  expect(flow.at(16040).cue).toBe('neutral');
});

it('keeps wrists low for two-minute waits, then answers only one of ten quick calls with a headset gesture', () => {
  for (const state of ['listening','awaiting_confirm']) {
    for (const manner of Object.values(MANNERS)) {
      const flow = new BodyTrack();
      flow.event({ type: 'state_changed', to: state }, 0);
      for (let now = 4000; now <= 120000; now += 3000) {
        const pose = sampleFigure({ ...flow.at(now), energy: manner.sway }, 'neutral', now / 1000);
        for (const side of [-1, 1] as const) expect(armAt(pose,side).wy).toBeGreaterThan(565);
      }
      let gestures = 0;
      for (let i = 0; i < 10; ++i) {
        const at = 420000 + i * 1600;
        flow.event({ type: 'state_changed', to: 'idle' }, at);
        flow.event({ type: 'state_changed', to: 'listening' }, at + 10);
        if (flow.at(at + 390).cue === 'listen') gestures++;
      }
      expect(gestures).toBe(1);
    }
  }
});
