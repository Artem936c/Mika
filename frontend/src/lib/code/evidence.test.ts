import { describe, expect, it } from 'vitest';
import { canShow, counts, matches, sequence, type Result, type Run } from './evidence';
import { sampleRun } from '../../dev/code';

describe('local project reports', () => {
  it('requires an exact complete rerun, including the independent control', () => {
    const run = sampleRun(17, 220, 'test', 'rust');
    expect(canShow(run)).toBe('verified');
    const modify = (operation: (run: Run, test: Result) => void) => {
      const copy = structuredClone(run);
      operation(copy, copy.tests[2]);
      expect(canShow(copy)).not.toBe('verified');
    };
    modify((_, test) => { test.report_complete = false; });
    modify((_, test) => { test.cases[0].state = 'ignored'; });
    modify((_, test) => { test.cases[0].id = test.cases[1].id; });
    modify((_, test) => { test.exit = null; });
    modify((_, test) => { test.filtered = 1; });
    modify((_, test) => { test.log[0].transcript.tree_empty = false; });
    modify((r) => { r.tests[0].cases.find(c => c.id === 'hold_is_not_double')!.actual = 120; });
    modify((r) => { r.tests.pop(); });
    modify((r) => { r.probes[0].transcript.exit=1; });
    modify((r) => { r.probes=[]; });
    modify((_,test) => { test.log.unshift(structuredClone(test.log[0])); test.log[0].transcript.exit=1; });
    modify((r) => { r.language='javascript';r.tests[0].exit=0;r.tests[0].log[0].transcript.exit=0;r.tests[2].cases[0].actual=null; });
    modify((r) => { r.tests[1].suite = 'different'; });
    modify((r) => { r.tests[2].version = r.tests[0].version; });
  });
  it('never accepts an old job after an order, version or package changes', () => {
    const run = sampleRun(17, 220, 'test', 'rust');
    expect(matches(run, 17, 1, 'test', 220)).toBe(true);
    expect(matches(run, 18, 1, 'test', 220)).toBe(false);
    expect(matches(run, 17, 2, 'test', 220)).toBe(false);
    expect(matches(run, 17, 1, 'test', 221)).toBe(false);
    expect(matches(run, 17, 1, 'stale', 220)).toBe(false);
  });
  it('filters failures without changing the measured totals', () => {
    const run = sampleRun(17, 220, 'test', 'rust');
    expect(counts(run.tests[0])).toEqual({ passed: 47, failed: 1, total: 48, ignored: 0 });
    expect(sequence(run.tests[0], true).map(c => c.id)).toEqual(['hold_is_not_double']);
    expect(sequence(run.tests[2], true)).toEqual([]);
    expect(sequence(run.tests[2], false)).toHaveLength(48);
  });
});
