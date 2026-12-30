// Test-only entry point for VS Code's --extensionTestsPath. Run with the
// dedicated temporary fixture created by host.cjs. No user workspace is used.
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { Socket } from 'node:net';
import { serve } from './wire';
import * as vscode from 'vscode';
import { observeStops } from './debugger';
import { bindEditor } from './extension';
import { EditorSession, type Request } from './editor';

async function debugFixture(root: string, runtimeExecutable: string) {
    const program = join(root, 'first', 'demo.js');
    const doc = await vscode.workspace.openTextDocument(program);
    const editor = await vscode.window.showTextDocument(doc);
    const observed = observeStops(editor);
    const adapter = bindEditor(editor, () => observed.position());
    assert.ok(adapter);
    const name = 'Mika fixture · debugger';
    const owns = (session: vscode.DebugSession | undefined) => {
        for (let active = session; active; active = active.parentSession) {
            if (active.configuration.program === program && active.workspaceFolder?.uri.fsPath === root) return true;
        }
        return false;
    };
    const waitLine = async (line: number) => {
        for (let i = 0; i < 400; ++i) {
            const current = adapter.current();
            if (current?.pause?.line === line) {
                assert.equal(current.features.edit, false);
                return current.pause.id;
            }
            await new Promise(resolve => setTimeout(resolve, 50));
        }
        assert.fail('No active location for the scripted fixture at line ' + line);
    };
    try {
        assert.ok(await vscode.debug.startDebugging(vscode.workspace.workspaceFolders?.[0], {
            name, type: 'node', request: 'launch', program, runtimeExecutable,
            console: 'internalConsole', stopOnEntry: true, sourceMaps: false,
            internalConsoleOptions: 'neverOpen', skipFiles: ['<node_internals>/**'],
        }));
        const first = await waitLine(1);
        // This explicit test action is never included in the shipped adapter.
        assert.ok(owns(vscode.debug.activeDebugSession));
        await vscode.commands.executeCommand('workbench.action.debug.stepOver');
        assert.notEqual(await waitLine(2), first);
        assert.equal(doc.isDirty, false);
        console.log('Mika editor host passed: live Node debug event, one real step and changed active frame');
    } finally {
        observed.dispose();
        const session = vscode.debug.activeDebugSession;
        if (session && owns(session)) await vscode.debug.stopDebugging(session);
    }
}

export async function run() {
    const root = process.env.MIKA_FIXTURE;
    assert.ok(root && root === vscode.workspace.workspaceFolders?.[0]?.uri.fsPath);

    if (process.env.MIKA_TEST_NODE) return debugFixture(root, process.env.MIKA_TEST_NODE);
    const exercise = process.env.MIKA_TEST_EXERCISE === 'true';
    const path = exercise ? join(root, 'gesture.mjs') : join(root, 'first', 'sample.ts');
    const disk = readFileSync(path);
    const doc = await vscode.workspace.openTextDocument(path);
    const editor = await vscode.window.showTextDocument(doc);
    const adapter = bindEditor(editor);
    if (process.env.MIKA_RESTRICTED === 'true') {
        assert.ok(!vscode.workspace.isTrusted);
        assert.equal(adapter, undefined);
        console.log('Mika editor host passed: no adapter for untrusted folder');
        return;
    }
    assert.ok(vscode.workspace.isTrusted);
    assert.ok(adapter);
    if (exercise) {
        assert.ok(process.env.MIKA_PAIR_CODE);
        assert.equal(createHash('sha256').update(disk).digest('hex'),
            'b3ec3de19b893d6a714cd34f846a8e5ba7181c21f2b282fb20c540f6dc95c2ac');
    }
    const selected = exercise ? new vscode.Selection(doc.positionAt(0), doc.positionAt(doc.getText().length))
        : new vscode.Selection(0, 6, 0, 10);
    editor.selection = selected;
    const diagnostics = vscode.languages.createDiagnosticCollection('test');
    diagnostics.set(doc.uri, [new vscode.Diagnostic(selected, 'local test error', vscode.DiagnosticSeverity.Error)]);
    const read: Request = {
        action: 'read', root: adapter.current()!.identity.root, path: adapter.current()!.identity.path,
        task: '7.1', disk: createHash('sha256').update(disk).digest('hex'), deadline: Date.now() + 4500,
    };
    const session = new EditorSession(adapter);
    if (exercise) {
        const handle = session.handle.bind(session);
        session.handle = async request => {
            const reply = await handle(request);
            if (request.action === 'replace') {
                console.log('Mika exercise edit result', reply.error ?? 'accepted', reply.document?.version,
                    reply.document?.dirty, reply.text === request.replacement);
            }
            return reply;
        };
    }
    const code = process.env.MIKA_PAIR_CODE;
    if (code) {
        let paired = false;
        await serve(new Socket(), code, session, () => { paired = true; }).catch(error => {
            if (error.message !== 'Disconnected') throw error;
        });
        assert.ok(paired);
        if (exercise) {
            assert.equal(createHash('sha256').update(doc.getText()).digest('hex'),
                '853a9c7cb2475a0c96bda1026a9836797162e5505fcc4a81cb5400a612c9e4b3');
        } else {
            assert.equal(doc.getText(), 'const seen = false;\n');
        }
        assert.ok(doc.isDirty);
        await vscode.commands.executeCommand('undo');
        assert.equal(doc.getText(), disk.toString('utf8'));
        assert.deepEqual(readFileSync(path), disk);
        diagnostics.dispose();
        console.log('Mika editor host passed: verified broker edit, undo, no disk write');
        return;
    }
    const before = await session.handle(read);
    assert.equal(before.text, 'const held = false;\n');
    assert.ok(before.document?.features.edit);
    assert.ok(before.diagnostics?.some(d => d.error && d.message === 'local test error' && d.line === 1));
    const reveal = await session.handle({ ...read, action: 'reveal', expected: before.document, line: 2 });
    assert.ok(reveal.document);
    assert.ok(editor.selection.isEqual(selected));
    const replace = { ...read, action: 'replace' as const, expected: before.document, replacement: 'seen' };
    const changed = await session.handle(replace);
    assert.equal(changed.text, 'const seen = false;\n');
    assert.ok(doc.isDirty);
    assert.equal((await session.handle(read)).text, changed.text);
    assert.ok((await session.handle(replace)).error);
    await vscode.commands.executeCommand('undo');
    assert.equal(doc.getText(), before.text);
    assert.ok((await session.handle(replace)).error);
    await vscode.window.showTextDocument(await vscode.workspace.openTextDocument(join(root, 'second', 'sample.ts')));
    assert.equal((await session.handle(read)).text, undefined);
    assert.deepEqual(readFileSync(path), disk);
    diagnostics.dispose();
    console.log('Mika editor host passed: diagnostics, exact edit, dirty read, undo, stale version, other file, untouched disk');
}
