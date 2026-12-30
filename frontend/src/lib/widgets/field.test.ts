import { describe, expect, it } from 'vitest';
import { acceptField, decodeField, readingText } from './field';

describe('personal indicator', () => {
  const data = { kind: 'percent', amount: 47 };
  it('drops old polls and removed sources including accessible controls', () => {
    const live = { state: 'reading', data };
    expect(acceptField(10,10,live)).toEqual(live);
    expect(acceptField(null,10,live)).toBeNull();
    expect(acceptField(11,10,live)).toBeNull();
    expect(acceptField(10,10,live,true)).toEqual({ state:'stopped' });
  });

  it('accepts only values of a closed type and no text, path or screen data', () => {
    for (const raw of [
      null, 0, { state: 'reading', data: { ...data, amount: 101 } },
      { state: 'numbers', data: {generation:1,display:1,fields:['path']} },
      { state: 'numbers', data: {generation:0,display:1,fields:['percent']} },
      { state: 'drawing', data: -1 },
      { state: 'reading', data: { kind: 'status', amount:'PRIVATE' } },
      { state: 'reading', data: { kind: 'number', amount:-1 } },
    ]) expect(decodeField(raw)).toEqual({state:'stopped'});
    const wire = decodeField({state:'reading', data:{ ...data, text:'PRIVATE' }, path:'PRIVATE'});
    expect(JSON.stringify(wire)).not.toContain('PRIVATE');
    expect(readingText({kind:'percent',amount:100})).toBe('100%');
    expect(readingText({kind:'seconds',amount:150})).toBe('02:30');
    expect(readingText({kind:'seconds',amount:7381})).toBe('2:03:01');
  });
});
