import { t } from '../i18n';

const STAGES = ['waiting', 'running', 'paused', 'error', 'finished'] as const;
type Stage = typeof STAGES[number];
const UNITS = ['percent', 'seconds', 'minutes', 'clock', 'number', 'status'] as const;
type Unit = typeof UNITS[number];
export type Measurement = {kind:'status'; amount:Stage} | {kind:'seconds'|'percent'|'number'; amount:number};
export const fieldType=(v:Measurement):'percent'|'stage'|'number'|'time'=>v.kind==='status'?'stage':v.kind==='seconds'?'time':v.kind;
export type Indicator=ReturnType<typeof fieldType>;
export type FieldView =
  | {state:'numbers'; data:{display:number; generation:number; fields:Unit[]}}
  | {state:'drawing'; data:number}
  | {state:'reading'; data:Measurement}
  | {state:'combined'; data:{values:Measurement[];missing:Indicator[]}}
  | {state:'stopped'|'needs_field'};
export type WindowList = {available:boolean; pixels:boolean; windows:{token:number; process:string; title:string}[]};

function int(v: unknown, min: number, max = Number.MAX_SAFE_INTEGER): v is number {
  return typeof v === 'number' && Number.isSafeInteger(v) && v >= min && v <= max;
}

export function decodeField(raw: unknown): FieldView {
  const dead = {state:'stopped'} as const;
  if (!raw || typeof raw !== 'object' || !('state' in raw)) return dead;
  if (raw.state === 'needs_field') return {state:'needs_field'};
  if (!('data' in raw)) return dead;
  const d = raw.data;
  if (raw.state === 'drawing' && int(d,1)) return {state:'drawing', data:d};
  if (!d || typeof d !== 'object') return dead;
  if (raw.state === 'numbers' && 'display' in d && int(d.display,1,64) &&
      'fields' in d && Array.isArray(d.fields) && d.fields.length <= 99 && d.fields.every(f => UNITS.includes(f)) &&
      'generation' in d && int(d.generation,d.fields.length ? 1 : 0)) {
    return {state:'numbers', data:{display:d.display, generation:d.generation, fields:[...d.fields]}};
  }
  if (raw.state==='combined'&&'values' in d&&'missing' in d&&Array.isArray(d.values)&&Array.isArray(d.missing)){
    if(!d.values.length||d.values.length+d.missing.length>4)return dead;
    const values:Measurement[]=[];
    const missing:Indicator[]=[];
    const kinds=new Set<Indicator>();
    for(const value of d.values){
      const next=decodeField({state:'reading',data:value});
      if(next.state!=='reading'||kinds.has(fieldType(next.data)))return dead;
      values.push(next.data);
      kinds.add(fieldType(next.data));
    }
    for(const key of d.missing){
      if(!['percent','time','number','stage'].includes(key)||kinds.has(key))return dead;
      missing.push(key);
      kinds.add(key);
    }
    return {state:'combined',data:{values,missing}};
  }
  if (raw.state === 'reading' && 'kind' in d && 'amount' in d) {
    const {kind,amount} = d;
    if (kind === 'status' && STAGES.includes(amount as Stage)) return {state:'reading',data:{kind,amount:amount as Stage}};
    if ((kind === 'percent' || kind === 'number' || kind === 'seconds') && int(amount,0,kind === 'percent' ? 100 : 0xffffffff)) {
      return {state:'reading',data:{kind,amount}};
    }
  }
  return dead;
}

/** Old and masked replies must never repaint a replacement handle. */
export function acceptField(active:number|null, task:number, raw:unknown, masked = false): FieldView|null {
  if (active !== task) return null;
  return masked ? {state:'stopped'} : decodeField(raw);
}

export function readingText(v:Measurement):string {
  switch (v.kind) {
    case 'status': return t(`field.stage.${v.amount}`);
    case 'number': return '#' + v.amount;
    case 'percent': return v.amount + '%';
    case 'seconds': {
      const pad = (n:number) => String(n).padStart(2,'0');
      const h = Math.floor(v.amount / 3600);
      return (h ? h + ':' : '') + pad(Math.floor(v.amount / 60) % 60) + ':' + pad(v.amount % 60);
    }
  }
}
