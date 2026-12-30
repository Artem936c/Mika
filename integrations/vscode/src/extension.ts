import * as vscode from 'vscode';
import { createHash, randomUUID } from 'node:crypto';
import { closeSync, fstatSync, lstatSync, openSync, readSync, realpathSync } from 'node:fs';
import { Socket } from 'node:net';
import { resolve } from 'node:path';
import { observeStops } from './debugger';
import type { Pause } from './pause';
import { EditorSession, discover, type Editor } from './editor';
import { decodePair, serve } from './wire';

const localPath = (path: string) => resolve(path).replace(/^[a-z]:/, drive => drive.toUpperCase());
const windowId = randomUUID();

function matches(path: string, hash: string) {
    try {
        const file = lstatSync(path, { bigint: true });
        if (!file.isFile() || file.nlink !== 1n || file.size > 2n * 1024n * 1024n ||
            localPath(realpathSync.native(path)) !== path) return false;
        const handle = openSync(path, 'r');
        try {
            const before = fstatSync(handle, { bigint: true });
            if (before.ino !== file.ino || before.dev !== file.dev || before.size !== file.size ||
                !before.isFile() || before.nlink !== 1n) return false;
            const data = Buffer.alloc(Number(before.size));
            const read = readSync(handle, data, 0, data.length, 0);
            return read === data.length && before.mtimeNs === fstatSync(handle, { bigint: true }).mtimeNs &&
                createHash('sha256').update(data).digest('hex') === hash;
        } finally { closeSync(handle); }
    } catch { return false; }
}

export function bindEditor(editor: vscode.TextEditor, paused?: () => Pause | undefined): Editor | undefined {
    const doc = editor.document;
    const folder = vscode.workspace.getWorkspaceFolder(doc.uri);
    if (!folder || folder.uri.scheme !== 'file' || doc.uri.scheme !== 'file' || doc.isUntitled ||
        doc.uri.authority || vscode.env.remoteName || !vscode.workspace.isTrusted) return;
    const root = localPath(folder.uri.fsPath);
    const path = localPath(doc.uri.fsPath);
    return {
        current() {
            if (!vscode.workspace.isTrusted || doc.isClosed || vscode.window.activeTextEditor !== editor ||
                editor.document !== doc || vscode.workspace.getWorkspaceFolder(doc.uri) !== folder ||
                editor.selections.length !== 1) return;
            const pause = paused?.();
            const selection = editor.selection;
            const manualSave = vscode.workspace.getConfiguration('files', doc.uri).get('autoSave') === 'off';
            return {
                identity: { product: 'vscode', window: windowId, pid: process.pid, root, path },
                version: doc.version,
                ...(pause ? { pause } : {}),
                dirty: doc.isDirty,
                trusted: true,
                selection: [doc.offsetAt(selection.start), doc.offsetAt(selection.end)],
                features: { reveal: true, edit: manualSave && !pause, diagnostics: true, tests: false, debug: false },
            };
        },
        inspect() {
            const text = doc.getText();
            return {
                text, tests: discover(doc.languageId, text),
                diagnostics: vscode.languages.getDiagnostics(doc.uri).slice(0, 32).map(d => ({
                    line: d.range.start.line + 1, error: d.severity === vscode.DiagnosticSeverity.Error,
                    message: d.message.slice(0, 512),
                })),
            };
        },
        reveal(line) {
            // Only scroll the already active editor. Keep focus, cursor and selection.
            editor.revealRange(doc.lineAt(line - 1).range, vscode.TextEditorRevealType.InCenterIfOutsideViewport);
        },
        replace([start, end], value) {
            const range = new vscode.Range(doc.positionAt(start), doc.positionAt(end));
            return editor.edit(builder => builder.replace(range, value), { undoStopBefore: true, undoStopAfter: true });
        },
        diskMatches: hash => matches(path, hash),
    };
}

export function activate(context: vscode.ExtensionContext) {
    let active: Socket | undefined;
    const badge = vscode.window.createStatusBarItem(vscode.StatusBarAlignment.Right);
    badge.command = 'mika.disconnect';
    badge.text = '$(plug) Mika';
    badge.tooltip = 'Disconnect this editor from Mika';
    const disconnect = () => { active?.destroy(); active = undefined; badge.hide(); };
    context.subscriptions.push(
        badge, { dispose: disconnect },
        vscode.commands.registerCommand('mika.disconnect', disconnect),
        vscode.commands.registerCommand('mika.pair', async () => {
            disconnect();
            const selected = vscode.window.activeTextEditor;
            let observations: ReturnType<typeof observeStops> | undefined;
            const target = selected && bindEditor(selected, () => observations?.position());
            if (!target?.current()) {
                void vscode.window.showWarningMessage('Open a local file with one selection in a trusted folder.');
                return;
            }
            const code = await vscode.window.showInputBox({
                password: true,
                title: 'Mika · Share this active editor for one project review',
                prompt: 'Use only the code displayed in your local Mika app. Closing or changing the editor ends access.',
                validateInput: value => {
                    try { decodePair(value); return undefined; }
                    catch { return 'Enter the pairing code from Mika.'; }
                },
            });
            if (!code || !target.current()) return;
            disconnect();
            const socket = new Socket();
            active = socket;
            const stop = vscode.window.onDidChangeActiveTextEditor(editor => {
                if (editor !== selected) socket.destroy();
            });
            const changed = vscode.workspace.onDidChangeWorkspaceFolders(() => socket.destroy());
            const closed = vscode.workspace.onDidCloseTextDocument(doc => {
                if (doc === selected?.document) socket.destroy();
            });
            void serve(socket, code, new EditorSession(target), () => {
                if (active === socket && selected) {
                    observations = observeStops(selected);
                    badge.show();
                }
            }).catch(() => {
                if (active === socket && !socket.destroyed) {
                    void vscode.window.showWarningMessage('Mika connection ended. Check the file and pair again.');
                }
            }).finally(() => {
                stop.dispose(); changed.dispose(); closed.dispose(); observations?.dispose();
                if (active === socket) disconnect();
            });
        }),
    );
}
