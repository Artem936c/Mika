import type {Version} from './model';
export type Origin='voice'|'chat'|'widget'|'shortcut'|'clock'|'job';
export type EventKind='finished'|'failed';
export type When={days:number;minute:number};
export type Options={enabled:boolean;say:boolean;widget:boolean;shortcut:string|null;schedule:When|null;job:EventKind|null};
export type Rule={id:number;version:Version;config:Options;name:string;phrase:string};
export type Offer={id:number;rule:Rule;origin:'job'|'clock';job?:number|null;late:boolean;at:number};
export type List={active:Rule[];offers:Offer[];conflicts:number[]};
export type Launch={ticket:number;rule:Rule;origin:Origin};
export const sameVersion=(a:Version,b:Version)=>a.id===b.id&&a.revision===b.revision;
export const displayClock=(n:number)=>[Math.floor(n/60),n%60].map(v=>String(v).padStart(2,'0')).join(':');
export function decodeClock(s:string){
  if(!/^(?:[01]\d|2[0-3]):[0-5]\d$/.test(s))return null;
  const [h,m]=s.split(':').map(Number);
  return h*60+m;
}
export function shortcut(e:Pick<KeyboardEvent,'ctrlKey'|'altKey'|'shiftKey'|'metaKey'|'repeat'|'code'>){
  if(e.repeat||!e.code||/^(?:Control|Alt|Meta|Shift)(Left|Right)$/.test(e.code))return null;
  return [e.ctrlKey&&'Ctrl',e.altKey&&'Alt',e.shiftKey&&'Shift',e.metaKey&&'Win',e.code].filter(Boolean).join('+');
}
