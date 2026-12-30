import type { Report } from '../projectView';

export type Action = { kind: 'read' | 'import' | 'offer' } | { kind: 'reveal'; line: number }
  | { kind: 'apply'; proposal: string }
  | { kind: 'prepare_debug' }
  | { kind: 'start_debug' | 'stop_debug'; id: string }
  | { kind: 'step_debug'; id: string; step: 'over' | 'into' | 'out' };

export type Position = {
  frames: { name: string; source: 'driver' | 'gesture'; line: number }[];
  locals: { event: string | null; held: boolean | null; ms: number | null; previous: number | null };
};
export type DebugTrace = {
  id: string;
  phase: 'preparing' | 'ready' | 'starting' | 'paused' | 'stepping' | 'stopping' | 'done'
    | 'stopped' | 'unverified' | 'failed' | 'unknown';
  launch: null | {
    program: string; sha256: string; build: string; driver: string; module: string; job: number; bound: number;
  };
  pid: number | null;
  hit: Position | null;
  after: Position | null;
  direction: 'over' | 'into' | 'out' | null;
  removed: boolean;
  exit: number | null;
};
export type Proposal = { id: string; before: string; after: string; old_hash: string; new_hash: string };
type Configuration = { name: string; kind: string };
type Hint = { line: number; name: string };
export const products = {
  idea: 'IntelliJ IDEA', pycharm: 'PyCharm', webstorm: 'WebStorm',
  rider: 'Rider', clion: 'CLion', goland: 'GoLand', phpstorm: 'PhpStorm',
  rustrover: 'RustRover', datagrip: 'DataGrip',
};
export type EditorView = {
  document: {
    identity: {
      product: 'vscode' | 'visual_studio' | 'jetbrains'; window: string; pid: number; path: string; root: string;
      jetbrains?: {
        product: keyof typeof products; build: string; module: string | null;
        language: string; configuration: Configuration | null;
      };
      solution?: {
        solution: string; project: string; configuration: string; platform: string;
        project_configuration: string; project_platform: string; process: number | null;
      };
    };
    environment?: { indexing: boolean; symbols: boolean; modules: string[] };
    version: number; selection: [number, number]; dirty: boolean;
    features: { reveal: boolean; diagnostics: boolean; edit: boolean; tests: boolean; debug: boolean };
  };
  selected: string; truncated: boolean; line: number; line_count: number;
  diagnostics: { line: number; message: string; error: boolean }[];
  tests: Hint[];
  symbols?: Hint[];
  configurations?: Configuration[];
  paused_line?: number | null;
  dialect?: string | null;
  stack?: { pid: number; frames: Hint[] } | null;
  proposal: Proposal | null;
  debug_possible?: boolean;
  debug?: DebugTrace | null;
};
export function debugBusy(trace?: DebugTrace | null) {
  return !!trace && ['preparing', 'ready', 'starting', 'paused', 'stepping', 'stopping'].includes(trace.phase);
}

export function acceptsDebuggerAction(view: Pick<EditorView, 'debug_possible' | 'debug' | 'proposal'> | null | undefined,
  action: Action): boolean {
  const trace = view?.debug;
  switch (action.kind) {
    case 'prepare_debug':
      return !!view?.debug_possible && !view.proposal && !debugBusy(trace) && trace?.phase !== 'unknown';
    case 'import':
    case 'offer':
    case 'apply':
      return !debugBusy(trace) && trace?.phase !== 'unknown';
    case 'start_debug':
      return !!view?.debug_possible && trace?.id === action.id && trace.phase === 'ready' && !!trace.launch;
    case 'step_debug':
      return !!view?.debug_possible && trace?.id === action.id && trace.phase === 'paused' && !!trace.pid && !!trace.hit;
    case 'stop_debug':
      return trace?.id === action.id && debugBusy(trace) && trace.phase !== 'stopping';
    default:
      return true;
  }
}

export type Status = {
  phase: 'pairing' | 'active' | 'changed' | 'closed' | 'unknown';
  view: EditorView | null;
  reason: string | null;
};
export type State = {
  busy: boolean; code: string; status: Status | null; error: string; done: string;
};
type Invoke = (command: string, params: Record<string, unknown>) => Promise<unknown>;
const initial = (): State => ({ busy: false, code: '', status: null, error: '', done: '' });

/** A late poll, a response from another file, or a closed task cannot restore
 * an old code, selection, proposed change or project copy. */
export class EditorAccess {
  private id = '';
  private generation = 0;
  private polling = false;
  private state = initial();
  constructor(private readonly key: number, private readonly file: number, private readonly invoke: Invoke,
    private readonly update: (state: State) => void, private readonly report: (next: Report) => void) {}

  private show(change: Partial<State>) {
    this.state = { ...this.state, ...change };
    this.update(this.state);
  }
  private async live(generation: number) {
    if (generation !== this.generation) return false;
    if (!await this.invoke('project_is_open', { key: this.key })) throw 'revoked';
    return generation === this.generation;
  }
  private drop(id: string) {
    return this.invoke('ide_disconnect', { key: this.key, id }).catch(() => {});
  }
  async disconnect(error = '') {
    ++this.generation;
    const id = this.id;
    this.id = '';
    this.show({ ...initial(), error });
    if (id) await this.drop(id);
  }

  async connect() {
    if (this.state.busy || this.id) return;
    const turn = ++this.generation;
    this.show({ ...initial(), busy: true });
    try {
      const ticket = await this.invoke('ide_connect', { key: this.key, file: this.file }) as { code: string; id: string };
      if (this.generation !== turn) { await this.drop(ticket.id); return; }
      this.id = ticket.id;
      if (await this.live(turn)) {
        this.show({ busy: false, code: ticket.code, status: { phase: 'pairing', reason: null, view: null } });
      }
    } catch (error) {
      if (turn === this.generation) await this.disconnect(String(error));
    }
  }

  async poll() {
    if (!this.id || this.state.busy || this.polling) return;
    const turn = this.generation;
    this.polling = true;
    try {
      const status = await this.invoke('ide_status', { key: this.key, id: this.id }) as Status;
      if (!await this.live(turn)) return;
      if (status.phase === 'closed' || status.phase === 'unknown') {
        await this.disconnect(status.reason ?? status.phase);
      } else {
        this.show({
          status,
          code: status.phase === 'pairing' ? this.state.code : '',
          done: status.phase === 'active' ? this.state.done : '',
        });
      }
    } catch (error) {
      if (turn === this.generation) await this.disconnect(String(error));
    } finally { this.polling = false; }
  }

  async act(action: Action) {
    if (!this.id || this.state.busy || !acceptsDebuggerAction(this.state.status?.view, action)) return;
    const turn = ++this.generation;
    this.show({ busy: true, error: '', done: '' });
    try {
      const answer = await this.invoke('ide_action', { key: this.key, id: this.id, action }) as { status: Status; report: Report | null };
      if (!await this.live(turn)) return;
      if (answer.report) this.report(answer.report);
      this.show({ busy: false, status: answer.status, done: action.kind });
    } catch (error) {
      if (turn !== this.generation) return;
      const reason = String(error);
      if (action.kind === 'apply' || ['revoked', 'closed', 'wrong_editor', 'unknown'].includes(reason)) {
        await this.disconnect(reason);
      } else {
        this.show({ busy: false, error: reason, status: reason === 'changed' ?
          { phase: 'changed', reason: null, view: null } : this.state.status });
      }
    }
  }
}
