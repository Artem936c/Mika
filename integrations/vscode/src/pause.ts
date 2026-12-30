import { randomUUID } from 'node:crypto';

type Source = { path: string; version: number; dirty: boolean; lines: number };
export type Pause = { id: string; line: number };

function object(value: unknown): value is Record<string, unknown> {
    return !!value && typeof value === 'object' && !Array.isArray(value);
}

function index(value: unknown): value is number {
    return typeof value === 'number' && Number.isSafeInteger(value) && value >= 0;
}

/** Observe existing adapter traffic only. Keep no arguments, unrelated paths,
 * names or variables. This supplies a location hint, never authority to step. */
export class FrameIndex {
    private stop?: { thread: number; version: number; id: string };
    private readonly pending = new Set<number>();
    private readonly lines = new Map<number, number>();
    constructor(private readonly path: string) {}

    clear() {
        this.stop = undefined;
        this.pending.clear();
        this.lines.clear();
    }

    sent(value: unknown) {
        if (!this.stop || !object(value) || value.type !== 'request') return;
        if (value.command === 'stackTrace' && index(value.seq) && object(value.arguments) &&
            value.arguments.threadId === this.stop.thread && this.pending.size < 16) {
            this.pending.add(value.seq);
        } else if (['continue', 'stepIn', 'stepOut', 'next', 'restart', 'disconnect', 'terminate'].includes(
            typeof value.command === 'string' ? value.command : '')) {
            this.clear();
        }
    }

    received(value: unknown, source: Source) {
        if (!object(value) || source.dirty || source.path !== this.path) return this.clear();
        if (value.type === 'event') {
            switch (value.event) {
                case 'stopped':
                    this.clear();
                    if (object(value.body) && index(value.body.threadId)) {
                        this.stop = { id: randomUUID(), thread: value.body.threadId, version: source.version };
                    }
                    return;
                case 'continued': case 'exited': case 'terminated': case 'invalidated':
                    return this.clear();
            }
        }
        if (this.stop?.version !== source.version || value.type !== 'response' || value.command !== 'stackTrace' ||
            !index(value.request_seq) || !this.pending.delete(value.request_seq) || value.success !== true ||
            !object(value.body) || !Array.isArray(value.body.stackFrames)) return;
        for (const frame of value.body.stackFrames.slice(0, 64)) {
            if (!object(frame) || !index(frame.id)) continue;
            this.lines.delete(frame.id);
            const file = frame.source;
            if (!object(file) || file.path !== this.path || (file.sourceReference !== undefined && file.sourceReference !== 0) ||
                !index(frame.line) || frame.line < 1 || frame.line > source.lines || this.lines.size >= 64) continue;
            this.lines.set(frame.id, frame.line);
        }
    }

    position(threadId: number, frameId: number, source: Source): Pause | undefined {
        const line = this.lines.get(frameId);
        if (this.stop?.thread !== threadId || this.stop.version !== source.version || source.dirty ||
            source.path !== this.path || !line || line > source.lines) return;
        return { id: this.stop.id, line };
    }
}
