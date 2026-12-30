import { describe, expect, it } from 'vitest';
import { reduceChat } from './chat';
import { progress, reduceTask, type TaskView } from './task';

const task = (finished = false): unknown => ({
  type: 'task_updated',
  task: {
    title: 'Разобрать загрузки',
    steps: [
      { text: 'Список', status: 'done', note: '12 файлов' },
      { text: 'Перенос', status: 'active' },
      { text: 'Проверка', status: 'pending' },
    ],
    finished,
    ok: false,
  },
});

describe('reduceTask', () => {
  it('takes the whole task from task_updated', () => {
    const t = reduceTask(null, task()) as TaskView;
    expect(t.title).toBe('Разобрать загрузки');
    expect(t.steps[0].note).toBe('12 файлов');
    expect(t.steps[1].note).toBeUndefined();
    expect(progress(t)).toEqual({ done: 1, total: 3 });
  });

  it('skipped steps are not counted as done', () => {
    const t = reduceTask(null, {
      type: 'task_updated',
      task: { title: 't', steps: [{ text: 'a', status: 'done' }, { text: 'b', status: 'skipped' }], finished: true, ok: false },
    }) as TaskView;
    expect(progress(t)).toEqual({ done: 1, total: 2 });
  });

  it('ignores broken payloads', () => {
    const t = reduceTask(null, task());
    expect(reduceTask(t, { type: 'task_updated', task: { title: 'x', steps: [{ text: 'a', status: 'weird' }] } })).toBe(t);
    expect(reduceTask(t, null)).toBe(t);
  });

  it('a new message hides a finished task only', () => {
    const running = reduceTask(null, task());
    expect(reduceTask(running, { type: 'user_text', text: 'ещё' })).toBe(running);
    const done = reduceTask(null, task(true));
    expect(reduceTask(done, { type: 'user_text', text: 'ещё' })).toBeNull();
  });
});

describe('chat hides task tools', () => {
  it('task_plan and task_step make no chat rows', () => {
    let items = reduceChat([], { type: 'tool_started', id: 'p', name: 'task_plan', summary: 'Составить план' });
    items = reduceChat(items, { type: 'tool_finished', id: 'p', name: 'task_plan', ok: true, output: '', elapsed_ms: 1 });
    expect(items).toEqual([]);
    items = reduceChat(items, { type: 'tool_started', id: 'e', name: 'list_folder', summary: 'Посмотреть папку' });
    expect(items).toHaveLength(1);
  });
});

describe('permission-scoped work orders', () => {
  const update = (phase: string, seq: number, task_id = 7, epoch = 1) => ({
    type: 'order_updated',
    order: { task_id, epoch, seq, phase, title: 'Отчёт', step_id: 2, windows: 1, focus: false },
  });

  it('shows real execution separately from a plan filled by the assistant', () => {
    const waiting = reduceTask(null, update('waiting', 1));
    expect(waiting?.title).toBe('Отчёт');
    const plan = reduceTask(waiting, task(true));
    expect(plan?.finished).toBe(false);
    expect(plan?.steps.length).toBe(3);
    expect(plan?.order?.phase).toBe('waiting');
    const checked = reduceTask(plan, update('verified', 2));
    expect(checked?.order?.phase).toBe('verified');
    expect(checked?.order?.step_id).toBe(2);
    // Only one step in the fixture is complete. A final reply cannot close the others.
    const partial = reduceTask(checked, update('completed', 3));
    expect(partial?.finished).toBe(true);
    expect(partial?.ok).toBe(false);
    const done = reduceTask(checked, {
      type: 'task_updated',
      task: { title: 'Отчёт', steps: [{ text: 'Сверка', status: 'done' }], finished: true, ok: true },
    });
    expect(reduceTask(done, update('completed', 4))?.ok).toBe(true);
  });

  it('does not reopen a stopped task or attach its state to another turn', () => {
    const first = reduceTask(null, update('doing', 2));
    const stop = reduceTask(first, update('stopped', 3, 7, 2));
    expect(stop?.finished).toBe(true);
    expect(stop?.ok).toBe(false);
    expect(reduceTask(stop, update('doing', 2))).toBe(stop);
    expect(reduceTask(stop, update('doing', 4))).toBe(stop);
    const next = reduceTask(stop, update('thinking', 5, 8));
    expect(next?.order?.task_id).toBe(8);
    expect(next?.steps).toEqual([]);
    expect(reduceTask(next, update('doing', 6, 7))).toBe(next);
    expect(reduceTask(next, update('typo', 7, 8))).toBe(next);
  });
});
