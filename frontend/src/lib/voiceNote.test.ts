import { describe, it, expect } from 'vitest';
import { voicePreview, formatPlayback } from './voiceNote';

const sample = { id: 3, recipient: 'Алексей Новиков', account: '@owner', millis: 4200,
  text: 'Привет, я Мика и меня сильно прокачали', opus: 'T2dnUwACAAAAAAAAAAAA' };

describe('personal voice note', () => {
  it('keeps the local preview separate from a Telegram delivery', () => {
    const view = voicePreview({ ...sample, send: true, url: 'https://example.invalid' });
    expect(view?.url).toBe('data:audio/ogg;base64,' + sample.opus);
    expect(view?.recipient).toBe('Алексей Новиков');
    expect(view).not.toHaveProperty('send');
  });
  it('does not play anything fetched from a URL or malformed input', () => {
    for (const input of [null, 'sent', { ...sample, id: 0 }, { ...sample, text: null },
      { ...sample, millis: 300000 }, { ...sample, opus: 'https://example.invalid' },
      { ...sample, opus: 'T2dnUwA;data:image/png' }, { ...sample, account: '' }]) {
      expect(voicePreview(input)).toBeNull();
    }
    expect(formatPlayback(4200)).toBe('0:04');
    expect(formatPlayback(71500)).toBe('1:11');
    expect(formatPlayback(NaN)).toBe('0:00');
  });
});
