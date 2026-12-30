import {t,dateLocale,type MessageKey} from '../i18n';
import type {Snapshot} from './catalog';

export const measures=['cpu','memory','disk','gpu'] as const;
export type Measure=(typeof measures)[number];
export const colors:Record<Measure,string>={cpu:'#b7a2fa',memory:'#76dbbe',disk:'#ffbe77',gpu:'#7cbcff'};
export type Counters=Record<Measure,number|null>;
export type Stage='idle'|'before'|'during'|'unknown'|'after';
export type Sample={at:number;data:Counters;stage:Stage};
export type LoadView={history:Sample[];target:string|null;phase:Stage;began:number|null;ended:number|null;
  before:Counters;during:Counters;after:Counters};
export type Measurement={action:'read'|'clear'}|{action:'start';name:string};
export const metric=(key:Measure|Stage)=>t(('load.'+key) as MessageKey);
export const valid=(x:unknown):x is number=>typeof x==='number'&&Number.isFinite(x)&&x>=0&&x<=100;
export const pct=(x:unknown)=>valid(x)?x.toLocaleString(dateLocale(),{maximumFractionDigits:1})+'%':'—';
export const moment=(ts:number)=>new Date(ts*1000).toLocaleTimeString(dateLocale(),{hour:'2-digit',minute:'2-digit',second:'2-digit',hourCycle:'h23'});

export const fresh=(at:number,now:number)=>now>=at&&now-at<=12;
export function statsCard(v:LoadView,now:number):Snapshot{
  const row=v.history.at(-1);
  if(!row||!fresh(row.at,now))return {status:'offline'};
  const label=(m:Measure)=>metric(m)+' '+pct(row.data[m]);
  return {status:'live',headline:label('cpu')+' · '+label('memory'),lines:[label('disk')+' · '+label('gpu'),moment(row.at)]};
}
/** Never join a line across missing readings or a system suspend. */
export function segments(rows:Sample[],key:Measure){
  const groups:string[]=[];
  let line='',last=0;
  const first=rows[0]?.at??0;
  const span=Math.max(1,(rows.at(-1)?.at??0)-first);
  const flush=()=>{if(line)groups.push(line);line='';};
  for(const s of rows){
    const v=s.data[key];
    if(!valid(v)||s.at-last>8)flush();
    if(!valid(v))continue;
    const x=rows.length===1?100:100*(s.at-first)/span;
    line+=(line?' L':'M')+x.toFixed(2)+' '+(100-v).toFixed(2);
    last=s.at;
  }
  flush();
  return groups;
}
export function comparison(view:LoadView){
  let biggest:{key:Measure;delta:number}|null=null;
  for(const key of measures){
    const a=view.before[key],b=view.during[key];
    if(!valid(a)||!valid(b))continue;
    const delta=Math.round((b-a)*10)/10;
    if(delta>=10&&(!biggest||delta>biggest.delta))biggest={key,delta};
  }
  return biggest;
}
