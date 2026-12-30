// The running multi-step task, as the core sends it in `task_updated`. Pure functions.

export type StepStatus = 'pending' | 'active' | 'done' | 'failed' | 'skipped';

export interface TaskStep {
  text: string;
  status: StepStatus;
  note?: string;
}

const PHASES = ['thinking', 'waiting', 'doing', 'checking', 'verified', 'paused', 'completed', 'failed', 'stopped'] as const;
type Phase = typeof PHASES[number];

export interface OrderView {
  task_id: number;
  epoch: number;
  step_id: number;
  seq: number;
  title: string;
  phase: Phase;
  windows: number;
  focus: boolean;
}

export function parseOrder(value: unknown): OrderView | null {
  if (!value || typeof value !== 'object') return null;
  const o = value as OrderView;
  if (!PHASES.includes(o.phase) || typeof o.title !== 'string' || typeof o.focus !== 'boolean') return null;
  if (![o.task_id, o.epoch, o.seq, o.step_id, o.windows].every((n) => Number.isSafeInteger(n) && n >= 0)) return null;
  return o.task_id && o.epoch && o.seq ? o : null;
}

function updateOrder(current: TaskView | null, value: unknown): TaskView | null {
  const order = parseOrder(value);
  if (!order) return current;
  const old = current?.order;
  const same = old?.task_id === order.task_id;
  if (old && (order.task_id < old.task_id || order.seq <= old.seq ||
    (same && (order.epoch < old.epoch || current?.finished)))) return current;
  const steps = same && current ? current.steps : [];
  const finished = ['completed', 'failed', 'stopped'].includes(order.phase);
  const ok = order.phase === 'completed' && steps.every((s) => s.status === 'done' || s.status === 'skipped');
  return { order, title: steps.length && current ? current.title : order.title, steps, finished, ok };
}

export interface TaskView {
  order?: OrderView;
  title: string;
  steps: TaskStep[];
  finished: boolean;
  ok: boolean;
}

/** Tools that only move the task board: the panel shows them, the chat does not. */
export const TASK_TOOLS = ['task_plan', 'task_step'];

const STATUSES: StepStatus[] = ['pending', 'active', 'done', 'failed', 'skipped'];

function parseTask(v: unknown): TaskView | null {
  if (typeof v !== 'object' || v === null) return null;
  const t = v as Record<string, unknown>;
  if (typeof t.title !== 'string' || !Array.isArray(t.steps)) return null;
  const steps: TaskStep[] = [];
  for (const s of t.steps) {
    if (typeof s !== 'object' || s === null) return null;
    const step = s as Record<string, unknown>;
    if (typeof step.text !== 'string' || !STATUSES.includes(step.status as StepStatus)) return null;
    steps.push({
      text: step.text,
      status: step.status as StepStatus,
      note: typeof step.note === 'string' && step.note ? step.note : undefined,
    });
  }
  return { title: t.title, steps, finished: t.finished === true, ok: t.ok === true };
}

/**
 * The task after a bus event. A new user message hides a finished task;
 * an unfinished one stays until the core closes it.
 */
export function reduceTask(current: TaskView | null, event: unknown): TaskView | null {
  if (typeof event !== 'object' || event === null) return current;
  const e = event as { type?: unknown; task?: unknown; order?: unknown };
  if (e.type === 'order_updated') return updateOrder(current, e.order);
  if (e.type === 'task_updated') {
    const owner=(e.task as {owner?:unknown}|null)?.owner;
    if(owner!==undefined&&(!Array.isArray(owner)||owner.length!==2||!current?.order||
      owner[0]!==current.order.task_id||owner[1]!==current.order.epoch))return current;
    const plan = parseTask(e.task);
    if (!plan) return current;
    if (!current?.order) return plan;
    return current.finished ? current : { ...current, title: plan.title, steps: plan.steps };
  }
  if (e.type === 'user_text' && current?.finished) return null;
  return current;
}

/** Steps done, out of all. Skipped steps are not work done. */
export function progress(task: TaskView): { done: number; total: number } {
  const done = task.steps.filter((s) => s.status === 'done').length;
  return { done, total: task.steps.length };
}
