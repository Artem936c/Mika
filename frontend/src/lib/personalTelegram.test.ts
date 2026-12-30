import { expect, it } from 'vitest';
import { canLink, telegramPhase, qrData } from './personalTelegram';

it('resumes only saved credentials or a full owner application key', () => {
  for (const [id, hash, saved, allowed] of [
    ['', '', true, true], ['', '', false, false], ['123', 'a'.repeat(32), false, true],
    ['1e2', 'a'.repeat(32), false, false], ['0', 'a'.repeat(32), true, false],
    ['12', 's'.repeat(32), false, false], ['999999999999', 'a'.repeat(32), false, false],
    ['123', '', true, false],
  ] as const) expect(canLink(id, hash, saved)).toBe(allowed);
});

it('never accepts a raw login link, remote URL or password in an image source', () => {
  for (const source of [null, 1, 'tg://login?token=example', 'https://example.invalid',
    'data:image/png;base64,abcd', '<svg/>', 'iVBORw0KGgo;invalid']) {
    expect(qrData(source)).toBeNull();
  }
  expect(qrData('iVBORw0KGgoAAAANSUhEUg==')).toBe('data:image/png;base64,iVBORw0KGgoAAAANSUhEUg==');
  expect(telegramPhase('ready')).toBe('ready');
  expect(telegramPhase('login with arbitrary text')).toBe('error');
});
