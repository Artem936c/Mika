import {parseOrder,reduceTask,type TaskView} from '../task';
import type {RunPoint} from '../widget';

type ById<T>=Readonly<Record<number,T>>;
export interface Book { seq:number; byId:ById<TaskView>; ended:ById<number> }
export const blank=():Book=>({seq:0,byId:{},ended:{}});
export const active=(s:Book)=>Object.values(s.byId).sort((a,b)=>(b.order?.task_id??0)-(a.order?.task_id??0));
const int=(n:unknown):n is number=>typeof n==='number'&&Number.isSafeInteger(n)&&n>0;
export function event(s:Book,raw:unknown):Book{
  if(!raw||typeof raw!=='object')return s;
  const e=raw as {type?:unknown;order?:unknown;task?:{owner?:unknown}};
  if(e.type==='task_updated'){
    const key=e.task?.owner;
    if(!Array.isArray(key)||key.length!==2||!int(key[0])||!int(key[1]))return s;
    const current=s.byId[key[0]];
    const view=current&&reduceTask(current,e);
    return view&&view!==current?{...s,byId:{...s.byId,[key[0]]:view}}:s;
  }
  if(e.type!=='order_updated')return s;
  const o=parseOrder(e.order);
  if(!o||o.seq<=s.seq||s.ended[o.task_id])return s;
  const old=s.byId[o.task_id]??null;
  const view=reduceTask(old,e);
  if(!view||view===old)return s;
  const byId={...s.byId};
  if(view.finished){
    delete byId[o.task_id];
    return {...s,byId,ended:{...s.ended,[o.task_id]:o.seq}};
  }
  byId[o.task_id]=view;
  return {...s,byId};
}
/** A snapshot carries a sequence read under the order lock. Newer live
 * events (including stops) win, even if they arrived before the reply. */
export function snapshot(s:Book,raw:unknown):Book {
  if(!raw||typeof raw!=='object')return s;
  const {seq,orders}=raw as {seq:number;orders:unknown};
  if(!Number.isSafeInteger(seq)||seq<s.seq||!Array.isArray(orders))return s;
  const seen=new Set<number>();
  const byId:Record<number,TaskView>={};
  for(const item of orders){
    const o=parseOrder(item);
    if(!o||o.seq>seq||seen.has(o.task_id)||['completed','failed','stopped'].includes(o.phase))return s;
    const id=o.task_id;
    seen.add(id);
    if(s.ended[id])continue;
    const old=s.byId[id]??null;
    const task=reduceTask(old,{type:'order_updated',order:o});
    if(task)byId[id]=task;
  }
  for(const t of Object.values(s.byId)){
    if(t.order&&t.order.seq>seq)byId[t.order.task_id]=t;
  }
  const ended=Object.fromEntries(Object.entries(s.ended).filter(([,end])=>end>seq));
  return {seq,byId,ended};
}
export type Intent='errors'|'all'|'open'|'end';
export type Target=
  | {kind:'project';job:number;run:string;task:number;epoch:number}
  | {kind:'batch';job:number;run:string}
  | {kind:'game';task:number};
export type Offer={ticket:number;intent:Intent;choices:Target[]};
export type Delivery={target:Target;intent:Intent};
function target(t:Target,intent:Intent){
  if(!t||typeof t!=='object')return false;
  if(t.kind==='game')return int(t.task)&&(intent==='open'||intent==='end');
  if(!int(t.job)||typeof t.run!=='string'||!/^[a-z0-9_-]{1,96}$/i.test(t.run))return false;
  return t.kind==='project'?int(t.task)&&int(t.epoch):t.kind==='batch'&&intent!=='end';
}
function same(a:Target,b:Target){
  if(a.kind==='game'||b.kind==='game')return a.kind==='game'&&b.kind==='game'&&a.task===b.task;
  if(a.job!==b.job||a.run!==b.run)return false;
  return a.kind==='project'?b.kind==='project'&&a.task===b.task&&a.epoch===b.epoch:b.kind==='batch';
}
export function parseOffer(raw:unknown):Offer|null{
  if(!raw||typeof raw!=='object')return null;
  const o=raw as Offer;
  if(!int(o.ticket)||!['errors','all','open','end'].includes(o.intent)||!Array.isArray(o.choices)||o.choices.length>64)return null;
  if(o.choices.some((t,i,a)=>!target(t,o.intent)||a.slice(0,i).some(p=>same(t,p))))return null;
  return o;
}
export function routeMatches(o:Offer,index:number,d:unknown):d is Delivery{
  if(!d||typeof d!=='object'||!o.choices[index])return false;
  const v=d as Delivery;
  return v.intent===o.intent&&target(v.target,v.intent)&&same(o.choices[index],v.target);
}
export function incidents(points:RunPoint[]){
  let failures=0;
  return points.filter(p=>{
    const count=p.counts?.failed??0;
    const fresh=count>failures;
    failures=Math.max(failures,count);
    return fresh||p.state==='failed'&&!failures;
  });
}
