import { test } from 'node:test';
import assert from 'node:assert/strict';
import { EditorSession, type Editor, type Live, type Request, discover } from './editor';
import { decodePair, frame, verifyFrame } from './wire';
import { FrameIndex } from './pause';

const identity = {
    product: 'vscode' as const, pid: 32, window: 'window-1',
    root: '/test/first', path: '/test/first/file.ts',
};
function desk() {
    const live: Live = {
        identity: { ...identity }, version: 2, dirty: false, trusted: true,
        selection: [3, 5],
        features: { reveal: true, edit: true, diagnostics: true, tests: false, debug: false },
    };
    let text = 'hi 🐱 now\nbye';
    const edits: unknown[] = [];
    const editor: Editor = {
        current: () => structuredClone(live),
        inspect: () => ({ text, diagnostics: [], tests: [] }),
        reveal: line => { edits.push(line); },
        replace: async (range, replacement) => {
            edits.push([range, replacement]);
            text = text.slice(0, range[0]) + replacement + text.slice(range[1]);
            live.version++;
            live.dirty = true;
            return true;
        },
        diskMatches: () => true,
    };
    const read: Request = {
        task: '1.2', root: identity.root, path: identity.path, disk: 'e'.repeat(64),
        action: 'read', deadline: Date.now() + 1000,
    };
    const replace: Request = {
        ...read, action: 'replace', expected: structuredClone(live), replacement: 'cat',
    };
    return { editor, live, read, replace, edits, session: new EditorSession(editor) };
}

test('unsaved selection is read verbatim, never replaced, even with matching version', async () => {
    const { session, live, read, replace, edits } = desk();
    live.dirty = true;
    const first = await session.handle(read);
    assert.equal(first.text, 'hi 🐱 now\nbye');
    assert.deepEqual(first.document?.selection, [3, 5]);
    const reply = await session.handle({ ...replace, expected: first.document });
    assert.equal(reply.error, 'restricted');
    assert.deepEqual(edits, []);
});

test('only this trusted task, window, folder, active document, selection and version may edit', async () => {
    for (const mutate of [
        (d: Live) => d.identity.window += '-other',
        (d: Live) => d.identity.pid++,
        (d: Live) => d.version++,
        (d: Live) => d.selection = [0, 2],
        (d: Live) => d.identity.root = '/test/second',
        (d: Live) => d.identity.path = '/test/second/file.ts',
        (d: Live) => d.trusted = false,
        (d: Live) => d.features.edit = false,
    ]) {
        const { session, live, read, replace, edits } = desk();
        assert.ok((await session.handle(read)).document);
        mutate(live);
        assert.ok((await session.handle(replace)).error);
        assert.deepEqual(edits, []);
    }
    const { session, read, replace, edits, live, editor } = desk();
    assert.ok((await session.handle(replace)).error);
    await session.handle(read);
    assert.ok((await session.handle({ ...replace, task: '2.2' })).error);
    assert.ok((await session.handle({ ...replace, deadline: 0 })).error);
    editor.diskMatches = () => false;
    assert.ok((await session.handle(replace)).error);
    live.trusted = false;
    assert.equal((await session.handle(read)).text, undefined);
    assert.deepEqual(edits, []);
});

test('single exact range, version advance and readback, no retry on lost or different result', async () => {
    const { session, read, replace, edits } = desk();
    await session.handle(read);
    const result = await session.handle(replace);
    assert.equal(result.document?.version, 3);
    assert.equal(result.text, 'hi cat now\nbye');
    assert.ok((await session.handle(replace)).error);
    assert.deepEqual(edits, [[[3, 5], 'cat']]);
    const second = desk();
    await second.session.handle(second.read);
    second.editor.replace = async () => true;
    assert.equal((await second.session.handle(second.replace)).error, 'unknown');
});

test('line reveal is bounded and never edits or silently switches files', async () => {
    const { session, read, replace, edits } = desk();
    await session.handle(read);
    const go = { ...replace, action: 'reveal' as const };
    for (const line of [0, 3, 2.1]) assert.ok((await session.handle({ ...go, line })).error);
    assert.ok((await session.handle({ ...go, line: 2 })).document);
    assert.deepEqual(edits, [2]);
});

test('test names are source hints only, with exact document lines', () => {
    assert.deepEqual(discover('typescript', "it('first', () => {})\n  test(\"two\", fn)"), [
        { name: 'first', line: 1 }, { name: 'two', line: 2 },
    ]);
    assert.deepEqual(discover('python', '  def test_hold(self):'), [{ name: 'test_hold', line: 1 }]);
    assert.deepEqual(discover('powershell', "It 'hold' { }"), [{ name: 'hold', line: 1 }]);
    assert.deepEqual(discover('text', "It 'hold' { }"), []);
});

test('loopback proof binds direction, sequence, both nonces and exact bytes', () => {
    const { port, key } = decodePair('32455-' + '01'.repeat(16));
    assert.equal(port, 32455);
    for (const code of ['65536-' + '01'.repeat(16), '1234-abcd', 'example.org:3254', '80-' + '01'.repeat(16)]) {
        assert.throws(() => decodePair(code));
    }
    const salt = Buffer.alloc(32, 3);
    const body = Buffer.from('{"hello":"mika.1"}');
    const block = frame(key, salt, 'I', 0, body);
    assert.deepEqual(verifyFrame(key, salt, 'I', 0, block), body);
    assert.throws(() => verifyFrame(key, salt, 'M', 0, block));
    assert.throws(() => verifyFrame(key, salt, 'I', 1, block));
    assert.throws(() => verifyFrame(key, Buffer.alloc(32, 1), 'I', 0, block));
    assert.throws(() => verifyFrame(key, salt, 'I', 0, block.subarray(0, 10)));
    block[6] ^= 1;
    assert.throws(() => verifyFrame(key, salt, 'I', 0, block));
});

test('a debug event is a passive hint only for the active source, frame, version and thread', () => {
    const target = { path: '/work/one/file.ts', version: 4, dirty: false, lines: 10 };
    const index = new FrameIndex(target.path);
    const response = (path = target.path, reference = 0) => ({
        type: 'response', command: 'stackTrace', request_seq: 37, success: true,
        body: { stackFrames: [{ id: 3, source: { path, sourceReference: reference }, line: 5 }] },
    });
    const stop = { type: 'event', event: 'stopped', body: { threadId: 12 } };
    const trace = { type: 'request', seq: 37, command: 'stackTrace', arguments: { threadId: 12 } };
    const position = () => index.position(12, 3, target);
    index.received(stop, target);
    index.received(response(), target);
    assert.equal(position(), undefined);
    index.sent(trace);
    index.received(response('/work/two/file.ts'), target);
    assert.equal(position(), undefined);
    index.sent(trace);
    index.received(response(target.path, 58), target);
    assert.equal(position(), undefined);
    index.sent(trace);
    index.received(response(), target);
    assert.equal(position()?.line, 5);
    assert.equal(index.position(13, 3, target), undefined);
    assert.equal(index.position(12, 4, target), undefined);
    assert.equal(index.position(12, 3, { ...target, dirty: true }), undefined);
    assert.equal(index.position(12, 3, { ...target, version: 7 }), undefined);
    index.sent(trace);
    index.received({ type: 'event', event: 'continued' }, target);
    index.received(stop, target);
    index.received(response(), target);
    assert.equal(position(), undefined);
});
