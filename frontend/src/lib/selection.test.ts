import { describe, expect, it } from 'vitest';
import { PASTABLE, SELECTION_ACTIONS, selectionFrom } from './selection';
import ru from '../locales/ru.json';

describe('selection', () => {
  it('reads the shortcut payload and ignores others', () => {
    expect(selectionFrom({ action: 'selection', id: '23', text: 'hello', app: 'word.exe' })).toEqual({ id: '23', text: 'hello', app: 'word.exe' });
    expect(selectionFrom({ action: 'selection', text: 'hello', app: 'word.exe' })).toBeNull();
    expect(selectionFrom({ action: 'selection', id: '0', text: 'hello' })).toBeNull();
    expect(selectionFrom({ action: 'selection', text: '  ' })).toBeNull();
    expect(selectionFrom({ action: 'open_chat' })).toBeNull();
    expect(selectionFrom(null)).toBeNull();
  });

  it('has a label for every button and pastes only rewrites', () => {
    const strings = ru as Record<string, string>;
    for (const a of SELECTION_ACTIONS) expect(strings[`selection.${a}`]).toBeTruthy();
    expect(PASTABLE.has('explain')).toBe(false);
    expect(PASTABLE.has('translate')).toBe(true);
  });
});

import { difference } from './selection';

describe('selection comparison',()=>{
  it('does not split a pair of UTF-16 units and reproduces both texts even with repeated endings',()=>{
    for(const [old,now] of [['Привет! 👋 Работа','Привет! 🖐 Работа'],['aaaa','a'],['one','two'],['е́','е'],['x','x'],['сумма',''],['a 1 ₽','a 2 ₽']]){
      const d=difference(old,now);
      expect(d.begin+d.before+d.end).toBe(old);
      expect(d.begin+d.after+d.end).toBe(now);
      expect(d.to).toBe(Array.from(now).length);
      for(const t of [d.begin,d.before,d.after,d.end]){
        expect(t).not.toMatch(/^[\udc00-\udfff]|[\ud800-\udbff]$/);
      }
    }
  });
});
