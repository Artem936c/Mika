import {t,type MessageKey} from '../i18n';
const roles=['button','menu','tab','item','checkbox','edit','document'] as const;
const actions=['press','choose','toggle','fill'] as const;
const targets=['open','save','save_copy','export','check','next','folder','file_name','month','copy','paste','close','print','filter','apply','cancel','search','refresh','new','unknown'] as const;
const effects=['parameter','selection','state','dialog','output','ask'] as const;
const statuses=['waiting','watching','outside','paused','replaced','full','stopped'] as const;
export type Step={slot:number;role:typeof roles[number];action:typeof actions[number];target:typeof targets[number];effect:typeof effects[number]};
export type View={task:number;revision:number;active:number|null;repeat:number|null;status:typeof statuses[number];steps:Step[]};
export type WindowPick={token:number;title:string;process:string};
export const label=(key:string)=>t(('demo.'+key) as MessageKey);
const valid=(n:unknown,lo=1,hi=Number.MAX_SAFE_INTEGER):n is number=>typeof n==='number'&&Number.isSafeInteger(n)&&n>=lo&&n<=hi;
export function decode(v:unknown):View|null{
  if(!v||typeof v!=='object')return null;
  const {task,revision,active,repeat,status,steps}=v as View;
  if(!valid(task)||!valid(revision)||!statuses.includes(status)||!Array.isArray(steps)||steps.length>120||
     active!==null&&!valid(active,1,8)||repeat!==null&&!valid(repeat,0,steps.length-1))return null;
  const safe:Step[]=[];
  for(const step of steps){
    if(!step||!valid(step.slot,1,8)||!roles.includes(step.role)||!targets.includes(step.target)||
       !effects.includes(step.effect)||!actions.includes(step.action))return null;
    const {slot,role,target,effect,action}=step;
    safe.push({slot,role,target,effect,action});
  }
  return {task,revision,active,repeat,status,steps:safe};
}
export const hasSession=(v:View)=>v.status!=='stopped'&&v.status!=='replaced';
export const accept=(prev:View,next:View)=>prev.task===next.task&&prev.revision<=next.revision&&(hasSession(prev)||!hasSession(next));
export const unclear=(s:Step)=>s.target==='unknown'||s.effect==='ask';
export function planDemo(v:View,excluded:number[]){
  const steps=v.steps.filter((_,i)=>!excluded.includes(i)).map(s=>({...s}));
  return {steps,parameters:steps.flatMap((s,i)=>s.effect==='parameter'||s.target==='month'?[i]:[]),unclear:steps.flatMap((s,i)=>unclear(s)?[i]:[])};
}
