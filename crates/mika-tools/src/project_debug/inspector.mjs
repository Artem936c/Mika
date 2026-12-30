// Invoked only by the isolated exercise runner. The worker inspects its own
// main thread without opening a TCP listener or attaching to another process.
import { createHash } from 'node:crypto';
import { once } from 'node:events';
import { existsSync, readFileSync, renameSync, writeFileSync } from 'node:fs';
import { Session } from 'node:inspector/promises';
import { setTimeout as delay } from 'node:timers/promises';
import { isMainThread, parentPort, Worker, workerData } from 'node:worker_threads';

const selected = 'b3ec3de19b893d6a714cd34f846a8e5ba7181c21f2b282fb20c540f6dc95c2ac';
const digest = data => createHash('sha256').update(data).digest('hex');
const requireProof = ok => { if (!ok) throw new Error('unverified'); };

async function exercise() {
  const bytes = readFileSync('gesture.mjs');
  requireProof(digest(bytes) === selected);
  // Import exactly the reviewed bytes, even if someone swaps the temporary
  // filename between reading and loading the module.
  const moduleUrl = 'data:text/javascript;base64,' + bytes.toString('base64');
  const { firstStop } = await import(moduleUrl);
  const worker = new Worker(new URL(import.meta.url), { workerData: moduleUrl });
  let result, completed = false;
  function runGesture() {
    const ms = firstStop('D0 D65 D120 U400');
    requireProof(Number.isInteger(ms));
    return ms;
  }
  worker.on('message', signal => {
    if (signal === 'ready' && result === undefined) result = runGesture();
    if (signal === 'done') completed = true;
  });
  const [exit] = await once(worker, 'exit');
  requireProof(exit === 0 && completed && result === 65);
  process.stdout.write('65\n');
}

function publish(name, value) {
  const tmp = name + '.tmp';
  writeFileSync(tmp, JSON.stringify(value), { flag: 'wx', mode: 0o600 });
  renameSync(tmp, name + '.json');
}

async function command() {
  const end = Date.now() + 75000;
  while (Date.now() < end) {
    if (existsSync('action')) {
      const step = readFileSync('action', 'utf8');
      requireProof(['over', 'into', 'out'].includes(step));
      return step;
    }
    await delay(25);
  }
  throw new Error('expired');
}

async function locals(session, frame, initialized = false) {
  const values = {};
  for (const scope of frame.scopeChain) {
    if (scope.type !== 'block' && scope.type !== 'local') continue;
    const { result } = await session.post('Runtime.getProperties', {
      objectId: scope.object.objectId, ownProperties: true, generatePreview: false,
    });
    for (const { name, value, get, set } of result) {
      if (!value || get || set || Object.hasOwn(values, name)) continue;
      if (name === 'held' && value.type === 'boolean') values.held = value.value;
      // Before the assignment V8 can still show the previous loop's slot.
      if (((initialized && name === 'ms') || name === 'previous') && Number.isSafeInteger(value.value)) {
        values[name] = value.value;
      }
      if (name === 'event' && ['D0', 'D65'].includes(value.value)) values.event = value.value;
    }
  }
  return values;
}

async function inspect(session) {
  session.connectToMainThread();
  const modules = [], drivers = [];
  session.on('Debugger.scriptParsed', ({ params }) => {
    if (params.url === workerData) modules.push(params.scriptId);
    if (params.url === import.meta.url) drivers.push(params.scriptId);
  });
  await session.post('Debugger.enable');
  requireProof(modules.length === 1 && drivers.length === 1);
  const script = modules[0];
  const checksum = async scriptId => digest(
    (await session.post('Debugger.getScriptSource', { scriptId })).scriptSource);
  const driver = await checksum(drivers[0]);
  requireProof(await checksum(script) === selected && driver === digest(readFileSync(new URL(import.meta.url))));
  function frames(stack) {
    const output = [];
    for (const frame of stack) {
      const line = frame.location.lineNumber + 1;
      const name = frame.functionName;
      if (frame.location.scriptId === script && name === 'firstStop') {
        output.push({ source: 'gesture', name, line });
      } else if (frame.location.scriptId === drivers[0] && name === 'runGesture') {
        output.push({ source: 'driver', name, line });
      } else break;
    }
    requireProof(output.length > 0 && output.length <= 2);
    return output;
  }
  const { breakpointId, actualLocation } = await session.post('Debugger.setBreakpoint', {
    location: { scriptId: script, lineNumber: 6, columnNumber: 0 },
  });
  requireProof(breakpointId && actualLocation.scriptId === script && actualLocation.lineNumber === 6);
  const identity = {
    pid: process.pid, module: selected, driver, build: process.version,
    script, breakpoint: breakpointId, bound: actualLocation.lineNumber + 1,
  };
  async function stop(run) {
    const waiting = once(session, 'Debugger.paused');
    await run();
    const [{ params }] = await waiting;
    return params;
  }
  let paused = await stop(() => parentPort.postMessage('ready'));
  for (const event of ['D0', 'D65']) {
    const top = paused.callFrames[0];
    requireProof(paused.hitBreakpoints?.length === 1 && paused.hitBreakpoints[0] === breakpointId &&
      top.location.scriptId === script && top.location.lineNumber === 6 &&
      top.functionName === 'firstStop');
    const current = await locals(session, top);
    requireProof(current.event === event && current.held === true);
    if (event === 'D0') {
      paused = await stop(() => session.post('Debugger.resume'));
    } else {
      requireProof(current.previous === 0 && current.ms === undefined);
      publish('paused', { ...identity, frames: frames(paused.callFrames), locals: current });
    }
  }
  const step = await command();
  requireProof(await checksum(script) === selected);
  await session.post('Debugger.removeBreakpoint', { breakpointId });
  const method = { over: 'Debugger.stepOver', into: 'Debugger.stepInto', out: 'Debugger.stepOut' }[step];
  let returnGuard;
  if (step === 'out') {
    // Some versions of V8 run through the embedding callback on step-out.
    // Bound it at the first statement after the call in our own driver.
    const caller = paused.callFrames[1];
    requireProof(caller.location.scriptId === drivers[0] && caller.functionName === 'runGesture');
    const lineNumber = caller.location.lineNumber + 1;
    returnGuard = await session.post('Debugger.setBreakpoint', {
      location: { scriptId: drivers[0], lineNumber, columnNumber: 0 },
    });
    requireProof(returnGuard.actualLocation.scriptId === drivers[0] &&
      returnGuard.actualLocation.lineNumber === lineNumber && returnGuard.breakpointId);
  }
  const after = await stop(() => session.post(method));
  if (returnGuard) {
    requireProof(!after.hitBreakpoints?.length || (after.hitBreakpoints.length === 1 &&
      after.hitBreakpoints[0] === returnGuard.breakpointId));
    await session.post('Debugger.removeBreakpoint', { breakpointId: returnGuard.breakpointId });
  } else {
    requireProof(!after.hitBreakpoints?.length);
  }
  const stack = frames(after.callFrames);
  const values = step === 'out' ? {} : await locals(session, after.callFrames[0], true);
  if (step === 'out') {
    requireProof(stack[0].source === 'driver');
  } else {
    requireProof(stack[0].source === 'gesture' && stack[0].line === 8 &&
      values.ms === 65 && values.previous === 0 && values.held === true && values.event === 'D65');
  }
  publish('stepped', { ...identity, step, frames: stack, locals: values, removed: true });
  await session.post('Debugger.resume');
  parentPort.postMessage('done');
}

if (isMainThread) {
  await exercise().catch(() => { process.exitCode = 1; });
} else {
  // An inspector connection alone does not keep a worker's event loop alive.
  const deadline = setTimeout(() => process.exit(1), 80000);
  const session = new Session();
  try { await inspect(session); }
  catch { process.exitCode = 1; }
  finally { clearTimeout(deadline); session.disconnect(); }
}
