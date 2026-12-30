export interface VoicePreview {
  id: number;
  recipient: string;
  account: string;
  text: string;
  millis: number;
  url: string;
}

export function voicePreview(input: unknown): VoicePreview | null {
  if (!input || typeof input !== 'object') return null;
  const { id, recipient, account, text, millis, opus } = input as Record<string, unknown>;
  if (typeof id !== 'number' || !Number.isSafeInteger(id) || id <= 0 ||
      typeof recipient !== 'string' || !recipient.trim() ||
      typeof account !== 'string' || !account.trim() ||
      typeof text !== 'string' || !text.trim() ||
      typeof millis !== 'number' || !Number.isInteger(millis) || millis < 100 || millis > 120000 ||
      typeof opus !== 'string' || opus.length > 5592408 || opus.length % 4 ||
      !/^T2dnUwA[A-Za-z0-9+/]+=*$/.test(opus)) return null;
  return { id, recipient, account, text, millis, url: 'data:audio/ogg;base64,' + opus };
}

export function formatPlayback(ms: number): string {
  const seconds = Number.isFinite(ms) && ms > 0 ? Math.floor(ms / 1000) : 0;
  return Math.floor(seconds / 60) + ':' + String(seconds % 60).padStart(2, '0');
}
