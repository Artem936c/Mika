import { expect, it, vi } from 'vitest';
import { BodyTrack } from './behavior';
import { currentPhrase, mouthNow, onVoiceEvent, startVoice, talkingNow, voice } from './voice.svelte';

const settings = vi.hoisted(() => ({
  read: vi.fn(),
  changed: () => {},
}));
vi.mock('@tauri-apps/api/core', () => ({ invoke: settings.read }));
vi.mock('@tauri-apps/api/event', () => ({
  listen: async (event: string, callback: (e: { payload: { action: string } }) => void) => {
    if (event === 'mika://ui') settings.changed = () => callback({ payload: { action: 'settings_changed' } });
  },
}));

it('stops lips and accents on a call without suppressing a silent guide or resuming old audio', async () => {
  let tick = 100;
  const time = vi.spyOn(performance, 'now').mockImplementation(() => tick);
  const refresh = async (on_call: boolean, speak_replies = true) => {
    settings.read.mockResolvedValueOnce({ on_call, speak_replies });
    settings.changed();
    await Promise.resolve();
  };
  const speak = (serial: number, played_ms = 0) => onVoiceEvent({
    type: 'voice_phrase', serial, played_ms, text: 'Покажу', levels: [220, 220, 220], frame_ms: 20,
  }, tick);
  try {
    settings.read.mockResolvedValueOnce({ on_call: false, speak_replies: true });
    await startVoice();
    speak(1);
    expect(currentPhrase()).not.toBeNull();
    expect(mouthNow(tick + 10)?.open).toBeGreaterThan(0);

    // An earlier slow settings result must not reopen a call in progress.
    let resolve!: (v: unknown) => void;
    settings.read.mockReturnValueOnce(new Promise((r) => (resolve = r)));
    settings.changed();
    tick = 151;
    await refresh(true, false);
    resolve({ on_call: false, speak_replies: true });
    await Promise.resolve();
    expect(currentPhrase()).toBeNull();
    expect(talkingNow(true)).toBe(false);
    expect(mouthNow(tick + 2)).toBeNull();
    expect(voice.speaks).toBe(false);
    speak(2);
    expect(currentPhrase()).toBeNull();

    const body = new BodyTrack();
    body.event({ type: 'body_target', source: 'lesson', side: 1, revision: 1 }, tick);
    expect(body.at(tick + 700).cue).toBe('show');
    expect(body.at(tick + 700, true).cue).toBe('neutral');

    tick = 210;
    await refresh(false);
    expect(currentPhrase()).toBeNull();
    tick = 225;
    speak(3, 30);
    expect(voice.playing).toBe(false);
    speak(4);
    expect(voice.playing).toBe(true);
  } finally {
    onVoiceEvent({ type: 'voice_quiet' });
    time.mockRestore();
  }
});
