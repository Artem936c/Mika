/** Text the user selected in another program and sent by the shortcut. */
export interface Selection {
  id: string;
  text: string;
  /** Program it came from: `winword.exe`. */
  app: string;
}

/** Buttons of the selection card, in order. */
export const SELECTION_ACTIONS = ['translate', 'fix', 'rephrase', 'shorter', 'explain'] as const;

/** Actions whose answer can replace the selection. */
export const PASTABLE: ReadonlySet<string> = new Set(['translate', 'fix', 'rephrase', 'shorter']);

/** The selection from a `mika://ui` payload, or null. */
export function selectionFrom(payload: unknown): Selection | null {
  const p = payload as { id?: unknown; action?: unknown; text?: unknown; app?: unknown } | null;
  if (p?.action !== 'selection' || typeof p.text !== 'string' || !p.text.trim()) return null;
  if (typeof p.id !== 'string' || !/^[1-9]\d{0,19}$/.test(p.id)) return null;
  return { id: p.id, text: p.text, app: typeof p.app === 'string' ? p.app : '' };
}

/** One bounded changed span. Never constructs HTML from text or allocates
 * a matrix proportional to the product of the fragment sizes. */
export function difference(source:string,answer:string) {
  const a=Array.from(source),b=Array.from(answer);
  let left=0,right=0;
  while(left<a.length&&left<b.length&&a[left]===b[left])left++;
  while(left+right<a.length&&left+right<b.length&&a.at(-right-1)===b.at(-right-1))right++;
  return {begin:a.slice(0,left).join(''),before:a.slice(left,a.length-right).join(''),
    after:b.slice(left,b.length-right).join(''),end:a.slice(a.length-right).join(''),from:a.length,to:b.length};
}

export type Transform='compact'|'bullets'|'unique';
export type Recipe={id:number;name:string;operation:Transform};
export type SelectionPath={input:string;shorten:string;apply:string|null};
export type Rewrite={text:string;preview_id:string|null;can_replace:boolean;local:boolean;facts_changed:boolean};
