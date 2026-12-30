import { describe, expect, it, vi } from 'vitest';
import { acceptsDebuggerAction, debugBusy, EditorAccess, type DebugTrace, type State, type Status } from './session';

function pending<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>(complete => { resolve = complete; });
  return { promise, resolve };
}
const ready: Status = { phase: 'active', view: null, reason: null };
const waiting: Status = { phase: 'pairing', view: null, reason: null };
function harness() {
  let state!: State;
  const respond = vi.fn<(command: string, params?: object) => Promise<unknown>>(async command => {
    switch (command) {
      case 'ide_connect': return { id: 'session', code: 'one-time-code' };
      case 'ide_status': return ready;
      case 'project_is_open': return true;
      default: return null;
    }
  });
  const report = vi.fn();
  const access = new EditorAccess(42, 8, respond, next => { state = next; }, report);
  return { access, respond, report, state: () => state };
}

describe('local IDE panel', () => {
  it('never passes a path, code or editor text from the webview to the executor', async () => {
    const { access, respond, state } = harness();
    await access.connect();
    expect(respond).toHaveBeenCalledWith('ide_connect', { key: 42, file: 8 });
    expect(state().code).toBe('one-time-code');
    await access.poll();
    expect(state().code).toBe('');
    expect(state().status?.phase).toBe('active');
    await access.disconnect();
    expect(respond).toHaveBeenCalledWith('ide_disconnect', { key: 42, id: 'session' });
    expect(state().status).toBeNull();
  });

  it('disconnects a late invitation when the user changed file', async () => {
    const { access, respond, state } = harness();
    const invitation = pending<unknown>();
    respond.mockImplementationOnce(() => invitation.promise);
    const old = access.connect();
    await access.disconnect();
    invitation.resolve({ id: 'stale', code: 'do not reveal' });
    await old;
    expect(state().code).toBe('');
    expect(respond).toHaveBeenCalledWith('ide_disconnect', { key: 42, id: 'stale' });
  });

  it('ignores an older status after an action and never applies twice', async () => {
    const { access, respond, state } = harness();
    await access.connect();
    await access.poll();
    const poll = pending<unknown>();
    const action = pending<unknown>();
    respond.mockImplementationOnce(() => poll.promise).mockImplementationOnce(() => action.promise);
    const old = access.poll();
    const submit = access.act({ kind: 'apply', proposal: 'unique' });
    await access.act({ kind: 'apply', proposal: 'unique' });
    expect(respond.mock.calls.filter(([name]) => name === 'ide_action')).toHaveLength(1);
    action.resolve({ status: ready, report: null });
    await submit;
    poll.resolve(waiting);
    await old;
    expect(state().status?.phase).toBe('active');
  });

  it('clears editor data and rejects the incoming copy after revocation', async () => {
    const { access, respond, report, state } = harness();
    await access.connect();
    await access.poll();
    respond.mockResolvedValueOnce({ status: ready, report: { files: ['private'] } }).mockResolvedValueOnce(false);
    await access.act({ kind: 'import' });
    expect(report).not.toHaveBeenCalled();
    expect(state().status).toBeNull();
    expect(state().error).toBe('revoked');
  });
});

describe('debugger choices', () => {
  it('requires explicit start and ties each step to a current paused child', () => {
    const trace: DebugTrace = {
      id:'own', phase:'ready', pid:null, launch:null, hit:null, direction:null,
      after:null, removed:false, exit:null,
    };
    const view = {debug_possible:true,debug:trace,proposal:null};
    const start = {kind:'start_debug',id:'own'} as const;
    const step = {kind:'step_debug',id:'own',step:'into'} as const;
    expect(debugBusy(trace)).toBe(true);
    expect(acceptsDebuggerAction(view, step)).toBe(false);
    expect(acceptsDebuggerAction(view, start)).toBe(false);
    trace.launch = {program:'node',job:1,bound:7,build:'v24.0.0',sha256:'1',driver:'2',module:'3'};
    expect(acceptsDebuggerAction(view, start)).toBe(true);
    trace.phase='paused';
    expect(acceptsDebuggerAction(view, start)).toBe(false);
    expect(acceptsDebuggerAction(view, step)).toBe(false);
    trace.pid=345;
    trace.hit={frames:[{name:'firstStop',source:'gesture',line:7}],locals:{event:'D65',ms:null,held:true,previous:0}};
    expect(acceptsDebuggerAction(view, step)).toBe(true);
    expect(acceptsDebuggerAction(view, {...step,id:'other'})).toBe(false);
    trace.phase='stepping';
    expect(acceptsDebuggerAction(view, step)).toBe(false);
    expect(acceptsDebuggerAction(view, {kind:'stop_debug',id:'own'})).toBe(true);
    trace.phase='done';
    expect(debugBusy(trace)).toBe(false);
    expect(acceptsDebuggerAction(view, {kind:'stop_debug',id:'own'})).toBe(false);
    expect(acceptsDebuggerAction(view, {kind:'prepare_debug'})).toBe(true);
    expect(acceptsDebuggerAction({...view,debug_possible:false}, {kind:'prepare_debug'})).toBe(false);
    trace.phase='unknown';
    expect(acceptsDebuggerAction(view, {kind:'prepare_debug'})).toBe(false);
    expect(acceptsDebuggerAction(view, {kind:'offer'})).toBe(false);
  });
});
