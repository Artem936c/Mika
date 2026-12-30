import * as vscode from 'vscode';
import { FrameIndex } from './pause';

/** No debugger is started, paused or queried. Listen only after pairing and
 * only for new local debug sessions in the corresponding workspace. */
export function observeStops(editor: vscode.TextEditor) {
    const doc = editor.document;
    const folder = vscode.workspace.getWorkspaceFolder(doc.uri);
    let disposed = false;
    const sessions = new Map<string, FrameIndex>();
    const source = () => ({ path: doc.uri.fsPath, version: doc.version, dirty: doc.isDirty, lines: doc.lineCount });
    const allowed = (session: vscode.DebugSession) => !disposed && !vscode.env.remoteName && folder && doc.uri.scheme === 'file' &&
        session.workspaceFolder === folder && vscode.workspace.isTrusted && !doc.isClosed &&
        vscode.window.activeTextEditor === editor;
    const factory: vscode.DebugAdapterTrackerFactory = {
        createDebugAdapterTracker(session) {
            if (!allowed(session) || sessions.size >= 8) return;
            const frames = new FrameIndex(doc.uri.fsPath);
            sessions.set(session.id, frames);
            const remove = () => { frames.clear(); sessions.delete(session.id); };
            return {
                onWillReceiveMessage: message => allowed(session) ? frames.sent(message) : remove(),
                onDidSendMessage: message => allowed(session) ? frames.received(message, source()) : remove(),
                onWillStopSession: remove, onError: remove, onExit: remove,
            };
        },
    };
    const listeners = ['node','pwa-node','python','debugpy','PowerShell','cppdbg','cppvsdbg','lldb']
        .map(type => vscode.debug.registerDebugAdapterTrackerFactory(type, factory));
    return {
        position() {
            const item = vscode.debug.activeStackItem;
            if (!item || !('frameId' in item) || !allowed(item.session) ||
                vscode.debug.activeDebugSession?.id !== item.session.id) return;
            return sessions.get(item.session.id)?.position(item.threadId, item.frameId, source());
        },
        dispose() {
            disposed = true;
            for (const listener of listeners) listener.dispose();
            for (const frames of sessions.values()) frames.clear();
            sessions.clear();
        },
    };
}
