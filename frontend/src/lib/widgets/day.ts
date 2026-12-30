import { dateLocale, t } from '../i18n';
import type {Snapshot} from './catalog';

export type Section='today'|'todos'|'time'|'notes';
export const sections:readonly Section[]=['today','todos','time','notes'];
export function isSection(s:string):s is Section{return sections.some(k=>k===s);}
export type Sound='quiet'|'bell'|'voice';
export interface Meeting {
  key:string; start:number; end:number; title:string;location:string; conflict:boolean; all_day:boolean;linkable:boolean
}
export type TaskEntry={
  id:number|null;text:string;due:string|null;minutes:number|null;owner:'me'|'mika'|'other';after:number|null;run:string|null
};
export type Todo=TaskEntry&{id:number;done:boolean;available:boolean;verified:boolean};
export type SignalEntry=
  |{type:'timer';title:string;seconds:number;sound:Sound}
  |{type:'alarm';title:string;when:string;repeat:string;sound:Sound}
  |{type:'before';event:string;lead:number;sound:Sound};
export type Signal={
  id:number;title:string;due:number;mode:'timer'|'alarm'|'before'|'offer';repeat:string;
  paused:number|null;event:string|null;lead:number|null;sound:Sound;
};
export type Adjustment={type:'pause'|'resume'|'skip'|'cancel'}|{type:'extend';seconds:number}|{type:'sound';value:Sound};
export interface NoteEntry{id:number|null;title:string;body:string;event:string|null}
export type Note=NoteEntry&{
  id:number;quote:string|null;version:string|null;source:string|null;latest:string|null;revision:string|null
};
export type Notice={id:number;at:number;kind:'offer'|'alarm'|'missed';lines:string[]};
export interface DayView{
  daily:boolean;writing:boolean;now:number;until:string|null;buffer:number;calendar:'fresh'|'stale'|'disconnected';
  gaps:{from:number;to:number}[];fit:number[];meetings:Meeting[];tasks:Todo[];notes:Note[];
  checks:{run:string;job:number;title:string;passed:boolean}[];signals:Signal[];notices:Notice[];
}
export type DayAction={type:'read'}|{type:'task';entry:TaskEntry}|{type:'toggle';id:number;done:boolean}
  |{type:'signal';entry:SignalEntry}|{type:'adjust';id:number;seen:Pick<Signal,'paused'|'due'|'sound'>;edit:Adjustment}
  |{type:'note';entry:NoteEntry;selection:string|null}|{type:'compare';id:number;selection:string}
  |{type:'note_task'|'dismiss';id:number};

export const clockAt=(s:number)=>new Date(s*1000).toLocaleTimeString(dateLocale(),{hour:'2-digit',minute:'2-digit'});
export const dateAt=(s:number)=>new Date(s*1000).toLocaleDateString(dateLocale(),{day:'numeric',month:'short'});
const two=(n:number)=>String(n).padStart(2,'0');
export function countdown(r:Signal,now:number) {
  const n=Math.max(0,Math.floor(r.paused??(r.due-now)));
  return (n>=3600?Math.floor(n/3600)+':':'')+two(Math.floor((n%3600)/60))+':'+two(n%60);
}
export function dayReading(v:DayView,now:number):Record<Section,Snapshot>{
  const disabled:Snapshot={status:'unlinked'};
  const empty:Snapshot={status:'empty'};
  const active=v.tasks.filter(e=>!e.done&&e.available&&e.owner==='me');
  const next=v.meetings.find(m=>m.key===v.until);
  const first=v.signals[0];
  const item=v.notes[0];
  const timer=first?.mode==='timer';
  const privateTime=new Date(now*1000);
  return {
    today:!v.daily||v.calendar==='disconnected'?disabled:v.calendar==='stale'?{status:'offline'}:
      next?{status:'live',headline:clockAt(next.start)+' · '+next.title,
        lines:active.filter(e=>v.fit.includes(e.id)).map(e=>e.text)}:empty,
    todos:!v.daily?disabled:active.length?{status:'live',headline:active[0].text,lines:active.slice(1).map(e=>e.text)}:empty,
    time:!v.daily?disabled:first?{status:'live',
        headline:timer?countdown(first,now):clockAt(first.due),
        lines:[first.title,...(first.paused!=null?[t('plan.paused')]:[])]}:
      {status:'live',headline:clockAt(now),lines:[privateTime.toLocaleDateString(dateLocale(),{weekday:'long',day:'numeric',month:'long'})]},
    notes:!v.writing?disabled:item?{status:'live',headline:item.title,lines:v.notes.slice(1,4).map(e=>e.title)}:empty,
  };
}
