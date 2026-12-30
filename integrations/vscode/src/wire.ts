import { createHmac, randomBytes, timingSafeEqual } from 'node:crypto';
import { Socket } from 'node:net';
import type { EditorSession, Request } from './editor';

const LIMIT = 4 * 1024 * 1024;
const MAC = 32;

export function decodePair(input: string) {
    const match = /^(\d{4,5})-([0-9a-f]{32})$/i.exec(input.trim());
    if (!match || Number(match[1]) > 65535 || Number(match[1]) < 1024) throw Error('Invalid pairing code');
    return { port: Number(match[1]), key: Buffer.from(match[2], 'hex') };
}

function number(value: number) {
    const data = Buffer.alloc(4);
    data.writeUInt32BE(value);
    return data;
}

function tag(key: Buffer, salt: Buffer, direction: 'I' | 'M', seq: number, body: Buffer) {
    return createHmac('sha256', key).update(direction).update(salt).update(number(seq)).update(body).digest();
}

export function frame(key: Buffer, salt: Buffer, direction: 'I' | 'M', seq: number, body: Buffer) {
    if (!body.length || body.length > LIMIT) throw Error('Frame size');
    return Buffer.concat([number(body.length), body, tag(key, salt, direction, seq, body)]);
}

export function verifyFrame(key: Buffer, salt: Buffer, direction: 'I' | 'M', seq: number, data: Buffer) {
    const n = data.readUInt32BE();
    if (!n || n > LIMIT || data.length !== n + 4 + MAC) throw Error('Frame size');
    const body = data.subarray(4, 4 + n);
    if (!timingSafeEqual(tag(key, salt, direction, seq, body), data.subarray(4 + n))) throw Error('Bad signature');
    return body;
}

class Pull {
    private tail: Buffer = Buffer.alloc(0);
    private readonly input: AsyncIterator<Buffer>;
    constructor(socket: Socket) { this.input = socket[Symbol.asyncIterator](); }

    async bytes(n: number) {
        const buf = Buffer.alloc(n);
        let offset = 0;
        while (offset < n) {
            if (!this.tail.length) {
                const chunk = await this.input.next();
                if (chunk.done) throw Error('Disconnected');
                this.tail = chunk.value;
            }
            const read = this.tail.copy(buf, offset, 0, n - offset);
            offset += read;
            this.tail = this.tail.subarray(read);
        }
        return buf;
    }
}

/** Only the manually paired Mika instance can request the pinned active document. */
export async function serve(socket: Socket, code: string, session: EditorSession, ready: () => void) {
    const { port, key } = decodePair(code);
    try {
        socket.setTimeout(8000, () => socket.destroy());
        const reader = new Pull(socket);
        socket.connect({ port, host: '127.0.0.1', family: 4 });
        const nonce = randomBytes(16);
        socket.write(nonce);
        const salt = Buffer.concat([nonce, await reader.bytes(16)]);
        socket.write(frame(key, salt, 'I', 0, Buffer.from('{"hello":"mika.1"}')));
        for (let seq = 1; !socket.destroyed; ++seq) {
            const size = await reader.bytes(4);
            const len = size.readUInt32BE();
            if (!len || len > LIMIT) throw Error('Frame size');
            const data = Buffer.concat([size, await reader.bytes(len + MAC)]);
            const body = verifyFrame(key, salt, 'M', seq, data);
            const request = JSON.parse(body.toString('utf8')) as Request;
            if (socket.destroyed) return;
            const reply = await session.handle(request);
            if (socket.destroyed) return;
            socket.write(frame(key, salt, 'I', seq, Buffer.from(JSON.stringify(reply))));
            if (seq === 1 && !reply.error) ready();
        }
    } finally {
        key.fill(0);
        socket.destroy();
    }
}
