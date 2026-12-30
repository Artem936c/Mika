export const providers = {
  openai: 'https://api.openai.com/v1',
  anthropic: 'https://api.anthropic.com',
  ollama: 'http://localhost:11434/v1',
} as const;

export type ProviderKind = keyof typeof providers;
export interface ProviderSettings {
  kind: ProviderKind;
  base_url: string;
  model: string;
  has_key: boolean;
  reasoning_effort?: string | null;
}

export function address(kind: ProviderKind, value: string): string {
  return (value.trim() || providers[kind]).replace(/\/+$/, '');
}

/** Presentation only. Authorization and credential binding happen in Rust. */
export function localService(kind: ProviderKind, value: string): boolean {
  try {
    const url = new URL(address(kind, value));
    return ['http:', 'https:'].includes(url.protocol) && !url.username && !url.password &&
      (url.hostname === 'localhost' || url.hostname === '[::1]' || /^127\.\d+\.\d+\.\d+$/.test(url.hostname));
  } catch {
    return false;
  }
}

export function needsProvider(s: ProviderSettings): boolean {
  return !s.model?.trim() || (!s.has_key && s.kind !== 'ollama' && !localService(s.kind, s.base_url));
}
