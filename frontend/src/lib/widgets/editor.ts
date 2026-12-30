import {t,type MessageKey} from '../i18n';
import {update,type Slot,type WidgetKey,type Profile,type Rect,type Size,type Snapshot} from './catalog';
import {readingText,fieldType,type Measurement} from './field';
import {measures,metric,pct,type Counters} from './load';
export {fieldType} from './field';

const fields=['percent','stage','time','number',...measures,'headline','details'] as const;
export type Field=typeof fields[number];
export const fieldsFor=(k:WidgetKey):readonly Field[]=>k==='region'?['percent','stage','time','number']:
  k==='load'?measures:k==='runs'?['headline','details','percent','stage']:['headline','details'];
export const formats=['card','line','gauge'] as const;
export const triggers=['ready','error','above','changed','missing'] as const;
export const reactions=['mark','hint','speak','offer'] as const;
export const buttons=['none','journal','source','trial'] as const;
export type When=typeof triggers[number];
export type Rule={enabled:boolean;when:When;metric:Field;above:number;reset:number;hold:number;reaction:typeof reactions[number]};
export type Design={source:WidgetKey;name:string;fields:readonly Field[];display:number;pinned:boolean;size:Size;format:typeof formats[number];
  rule:Rule|null;button:typeof buttons[number];collapse:boolean};
export type Entry={id:number;profile:Profile;design:Design;active:boolean};
export type Screen=Rect&{scale:number};
export type Book={library:{revision:number;entries:Entry[]};displays:Screen[];saved:number|null};
export type Edit=Partial<Omit<Design,'source'>> & {add?:Field[];remove?:Field[];copy?:Profile};
export type Preview={ready:boolean[];signals:number[];rows:number};
export type Trial={draft:{design:Design;copy:Profile|null;changed:string[]};preview:Preview|null};
export const hasMetric=(f:Field)=>!['headline','details','stage'].includes(f);
export const label=(key:string)=>t(('pw.'+key) as MessageKey);

export function baseDesign(source:WidgetKey,name:string):Design {
  const load=source==='load';
  const rule:Rule|null=load||source==='region'||source==='runs'?{
    enabled:false,when:load?'above':'error',metric:load?'cpu':'percent',above:90,reset:80,hold:load?120:0,reaction:'hint'
  }:null;
  return {source,name,fields:fieldsFor(source).slice(0,load?2:source==='region'?3:4),display:1,pinned:false,size:'M',format:'card',rule,button:'none',collapse:false};
}
export function amend(d:Design,patch:Edit):Design{
  const values=new Set([...(patch.fields??d.fields),...(patch.add??[])]);
  for(const f of patch.remove??[])values.delete(f);
  const choices=fieldsFor(d.source).filter(f=>values.has(f));
  return {source:d.source,name:patch.name??d.name,fields:choices,display:patch.display??d.display,pinned:patch.pinned??d.pinned,
    size:patch.size??d.size,format:patch.format??d.format,rule:patch.rule??d.rule,button:patch.button??d.button,
    collapse:patch.collapse??d.collapse};
}
export function changed(a:Design,b:Design){
  return (Object.keys(a) as (keyof Design)[]).filter(k=>k==='fields'?
    a.fields.length!==b.fields.length||a.fields.some(f=>!b.fields.includes(f)):
    JSON.stringify(a[k])!==JSON.stringify(b[k]));
}
export function selectActive(entries:readonly Entry[],profile:Profile,key:WidgetKey){
  const list=entries.filter(e=>e.active&&e.profile===profile&&e.design.source===key);
  return list.length===1?list[0]:undefined;
}
export function placeDesign(tiles:readonly Slot[],d:Design,screens:Screen[]){
  const s=screens[d.display-1],key=d.source;
  const location=s&&d.pinned?{x:s.x+Math.round(24*s.scale),y:s.y+Math.round(24*s.scale)}:{};
  return update(update(tiles,{type:'add',key}),{type:'patch',key,size:d.size,pinned:!!s&&d.pinned,...location});
}

/** Redact before composing a line, including optional numeric progress. */
export function render(d:Design,s:Snapshot,readings:readonly Measurement[]=[],data?:Counters):Snapshot{
  if(s.status!=='live')return {status:s.status};
  const rows:string[]=[];
  let progress:number|undefined;
  if(d.source==='region'){
    for(const v of readings){
      if(!d.fields.includes(fieldType(v)))continue;
      rows.push(readingText(v));
      if(v.kind==='percent')progress=v.amount;
    }
  }else if(d.source==='load'){
    for(const k of measures){
      if(!d.fields.includes(k)||!data)continue;
      rows.push(metric(k)+' '+pct(data[k]));
      if(typeof data[k]==='number')progress??=data[k];
    }
  }else{
    if(d.fields.includes('headline')&&s.headline)rows.push(s.headline);
    if(d.fields.includes('percent')&&s.progress!==undefined){rows.push(s.progress+'%');progress=s.progress;}
    const offset=d.source==='runs'?1:0;
    if(offset&&d.fields.includes('stage')&&s.lines?.[0])rows.push(s.lines[0]);
    if(d.fields.includes('details'))rows.push(...(s.lines??[]).slice(offset));
  }
  if(!rows.length)return {status:'offline'};
  if(d.format==='line')return {status:'live',headline:rows.join(' · '),lines:[]};
  return {status:'live',headline:rows[0],lines:rows.slice(1),progress};
}
export function example(d:Design){
  return render(d,{status:'live',headline:label('sample'),lines:[label('sampleStep'),label('sampleInfo')],progress:64},
    [{kind:'percent',amount:64},{kind:'status',amount:'running'},{kind:'seconds',amount:128},{kind:'number',amount:7}],
    {cpu:63.5,memory:58,disk:5,gpu:34});
}
export function trialLines(when:When,p:Preview){
  let names=['unconfirmed','verified','twice'];
  // Each sustained period has a start (or a single row when hold=0).
  // The final extra row is a duplicate delivery of the same error.
  let bounds=[1,p.rows/2,p.rows];
  if(when==='above'){names=['atLimit','sustained','resetLow'];bounds=[1,p.rows-2,p.rows];}
  if(when==='missing'){names=['beforeGap','gap','restored'];bounds=[2,4,5];}
  return names.map((key,i)=>({key,n:p.signals.filter(n=>n>=(bounds[i-1]??0)&&n<bounds[i]).length}));
}
