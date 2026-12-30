import type { Pause } from './pause';
import { isDeepStrictEqual } from 'node:util';

export type Live = {
    identity: { product: 'vscode'; pid: number; window: string; root: string; path: string };
    version: number;
    pause?: Pause;
    selection: [number, number];
    dirty: boolean;
    trusted: boolean;
    features: { reveal: boolean; edit: boolean; diagnostics: boolean; tests: boolean; debug: boolean };
};
export type Snapshot = {
    text: string;
    diagnostics: { line: number; error: boolean; message: string }[];
    tests: { line: number; name: string }[];
};
export interface Editor {
    current(): Live | undefined;
    inspect(): Snapshot;
    reveal(line: number): void;
    replace(selection: [number, number], replacement: string): Thenable<boolean>;
    diskMatches(hash: string): boolean;
}

export type Request = {
    task: string; root: string; path: string; disk: string; deadline: number;
    action: 'read' | 'ping' | 'reveal' | 'replace'; expected?: Live; line?: number; replacement?: string;
};
type Reply = Partial<Snapshot> & {
    task: string; document?: Live;
    error?: 'restricted' | 'wrong_editor' | 'expired' | 'changed' | 'unknown' | 'unsupported';
};

/** A source position is a hint. It is never evidence of execution or a pass. */
export function discover(language: string, text: string) {
    let pattern: RegExp;
    switch (language) {
        case 'javascript': case 'javascriptreact': case 'typescript': case 'typescriptreact':
            pattern = /^\s*(?:it|test)\s*\(\s*['"]([^'"]{1,120})['"]/; break;
        case 'python': pattern = /^\s*(?:async\s+)?def\s+(test_\w{1,115})\s*\(/; break;
        case 'powershell': pattern = /^\s*It\s+['"]([^'"]{1,120})['"]/i; break;
        default: return [];
    }
    const list: Snapshot['tests'] = [];
    let line = 0;
    for (const source of text.split(/\r\n?|\n/)) {
        ++line;
        const name = pattern.exec(source.slice(0, 512))?.[1];
        if (name) list.push({ name, line });
        if (list.length === 32) break;
    }
    return list;
}

export class EditorSession {
    private task?: string;
    private identity?: Live['identity'];
    private disk?: string;
    private last?: Live;
    constructor(private readonly editor: Editor) {}

    async handle(request: Request): Promise<Reply> {
        const { action, task, path, root, disk, deadline } = request;
        const stale = () => !Number.isSafeInteger(deadline) || Date.now() > deadline || deadline > Date.now() + 5000;
        if (stale()) return { task, error: 'expired' };
        const current = this.editor.current();
        if (!current?.trusted) return { task, error: 'restricted' };
        if (current.identity.root !== root || current.identity.path !== path ||
            (this.identity && !isDeepStrictEqual(this.identity, current.identity)) ||
            !/^\d+\.\d+$/.test(task) || (this.task && task !== this.task) ||
            !/^[0-9a-f]{64}$/.test(disk) || (this.disk && this.disk !== disk)) {
            return { task, error: 'wrong_editor' };
        }
        if (action === 'ping') return { task, document: current };
        if (!this.editor.diskMatches(disk)) return { task, error: 'changed' };
        if (action === 'read') {
            const snapshot = this.editor.inspect();
            if (Buffer.byteLength(snapshot.text) > 2 * 1024 * 1024) return { task, error: 'unsupported' };
            this.task = task;
            this.disk = disk;
            this.identity = current.identity;
            this.last = current;
            return { task, document: current, ...snapshot };
        }
        if (!this.last || !isDeepStrictEqual(current, this.last) || !isDeepStrictEqual(current, request.expected)) {
            return { task, error: 'changed' };
        }
        const { text } = this.editor.inspect();
        if (action === 'reveal') {
            const line = request.line ?? 0;
            if (!current.features.reveal || !Number.isSafeInteger(line) || line < 1 ||
                line > text.split(/\r\n?|\n/).length) return { task, error: 'unsupported' };
            if (stale()) return { task, error: 'expired' };
            this.editor.reveal(line);
            return { task, document: this.editor.current() };
        }
        if (action !== 'replace') return { task, error: 'unsupported' };
        const [start, end] = current.selection;
        if (current.dirty || !current.features.edit || start >= end || end > text.length ||
            typeof request.replacement !== 'string' || request.replacement.length > 8192 ||
            text.slice(start, end) === request.replacement) return { task, error: 'restricted' };
        const expected = text.slice(0, start) + request.replacement + text.slice(end);
        this.last = undefined;
        if (stale()) return { task, error: 'expired' };
        if (!await this.editor.replace(current.selection, request.replacement)) return { task, error: 'unknown' };
        const after = this.editor.current();
        if (!after?.trusted || !isDeepStrictEqual(after.identity, current.identity) ||
            after.version <= current.version) return { task, error: 'unknown' };
        const snapshot = this.editor.inspect();
        if (snapshot.text !== expected) return { task, error: 'unknown' };
        return { task, document: after, ...snapshot };
    }
}
