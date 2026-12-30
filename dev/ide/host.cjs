'use strict';
// Copied only into a disposable test controller, outside the checked VSIX.
const assert = require('node:assert/strict');
const { readFileSync, realpathSync } = require('node:fs');
const { join, dirname } = require('node:path');
const { createHash } = require('node:crypto');
const vscode = require('vscode');

async function checkInstalled() {
    const params = require('./fixture.json');
    const base = dirname(__dirname);
    const folders = ['first', 'second'].map(name => join(base, name));
    assert.deepEqual(vscode.workspace.workspaceFolders.map(f => realpathSync(f.uri.fsPath)), folders);
    assert.equal(vscode.workspace.isTrusted, !params.restricted);
    const extension = vscode.extensions.getExtension(params.id);
    const commands = await vscode.commands.getCommands(true);
    if (params.restricted) {
        assert.ok(!extension?.isActive);
        assert.ok(!commands.includes('mika.pair'));
        await assert.rejects(vscode.commands.executeCommand('mika.disconnect'));
        console.log('MIKA_PACKAGE_OK restricted');
        return;
    }

    assert.ok(extension);
    assert.equal(realpathSync(extension.extensionPath), realpathSync(params.installed));
    await extension.activate();
    assert.ok(extension.isActive);
    const registered = await vscode.commands.getCommands(true);
    assert.ok(registered.includes('mika.pair') && registered.includes('mika.disconnect'));
    await vscode.commands.executeCommand('mika.disconnect');

    // Load both exports from the installed directory, never from the source tree.
    const { bindEditor } = require(join(extension.extensionPath, 'out', 'extension.js'));
    const { EditorSession } = require(join(extension.extensionPath, 'out', 'editor.js'));
    const files = folders.map(folder => join(folder, 'same.js'));
    const bytes = readFileSync(files[0]);
    const doc = await vscode.workspace.openTextDocument(files[0]);
    const editor = await vscode.window.showTextDocument(doc, { preview: false });
    const chosen = new vscode.Selection(1, 6, 1, 10);
    editor.selection = chosen;
    assert.equal(doc.getText(chosen), 'held');
    const port = bindEditor(editor);
    const session = new EditorSession(port);
    const request = (action, args = {}) => session.handle({
        task: '23.1', root: folders[0], path: files[0],
        disk: createHash('sha256').update(bytes).digest('hex'),
        deadline: Date.now() + 4400, action, ...args,
    });

    const read = await request('read');
    assert.equal(read.text, bytes.toString());
    const expected = read.document;
    assert.ok(expected.features.edit);
    assert.deepEqual(expected.selection, [doc.offsetAt(chosen.start), doc.offsetAt(chosen.end)]);
    assert.equal(read.tests[0].name, 'local');
    assert.equal(read.tests[0].line, 3);
    assert.equal((await request('read', { root: folders[1], path: files[1] })).error, 'wrong_editor');
    assert.ok((await request('reveal', { expected, line: 3 })).document);
    assert.equal(vscode.window.activeTextEditor, editor);
    assert.ok(editor.selection.isEqual(chosen));
    const edit = () => request('replace', { expected, replacement: 'seen' });
    editor.selection = new vscode.Selection(1, 7, 1, 10);
    assert.equal((await edit()).error, 'changed');
    editor.selection = chosen;
    const after = await edit();
    assert.equal(after.text, read.text.replace('held', 'seen'));
    assert.ok(after.document.dirty && doc.isDirty);
    assert.equal((await request('read')).text, after.text);
    assert.ok((await edit()).error);
    await vscode.commands.executeCommand('undo');
    assert.equal(doc.getText(), read.text);
    assert.ok(!doc.isDirty);
    assert.ok((await edit()).error);
    await vscode.workspace.getConfiguration('files').update('autoSave', 'afterDelay', vscode.ConfigurationTarget.Global);
    assert.equal(port.current().features.edit, false);
    const other = await vscode.workspace.openTextDocument(files[1]);
    await vscode.window.showTextDocument(other, { preview: false });
    assert.equal((await request('read')).text, undefined);
    assert.ok((await edit()).error);
    for (const file of files) assert.deepEqual(readFileSync(file), bytes);
    console.log('MIKA_PACKAGE_OK trusted');
}

exports.run = checkInstalled;
