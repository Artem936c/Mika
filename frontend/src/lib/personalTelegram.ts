const phases = ['missing', 'idle', 'starting', 'identifying', 'qr', 'password', 'checking', 'closing', 'ready', 'error'] as const;
export type Phase = (typeof phases)[number];

export type PersonalView = {
  phase: Phase;
  reason: string | null;
  remembered: boolean;
  account: string | null;
  qr: string | null;
};

export function canLink(id: string, key: string, saved: boolean): boolean {
  if (!id && !key) return saved;
  return /^[1-9]\d{0,9}$/.test(id) && Number(id) <= 2147483647 && /^[a-f0-9]{32}$/i.test(key);
}

export function telegramPhase(value: unknown): Phase {
  return phases.find(x => x === value) ?? 'error';
}

export function qrData(value: unknown): string | null {
  if (typeof value !== 'string' || value.length > 200000 || value.length % 4 ||
      !/^iVBORw0KGgo[A-Za-z0-9+/]+={0,2}$/.test(value)) return null;
  return 'data:image/png;base64,' + value;
}
