import {t,type MessageKey} from '../i18n';
import type {Snapshot} from './catalog';

export type Provider='telegram'|'outlook';
export type Scope={slot:number;provider:Provider;account:string;label:string;group:boolean;
  state:'loading'|'ready'|'unavailable';sampled:number|null;partial:boolean};
export type Message={id:number;group:number;slot:number;at:number;author:string;subject:string;text:string;
  open:boolean;resolved:boolean;answered:boolean;outgoing:boolean;can_reply:boolean;
  reason:'question'|'deadline'|'addressed'|'promise'|'information';outcome:'accepted'|'sending'|'refused'|'unknown'|null};
export type Overview={revision:number;draft:{ticket:number;id:number;text:string}|null;links:[number,number][];rows:Message[];feeds:Scope[]};
export type Candidate={id:number;provider:Provider;account:string;title:string;group:boolean;children:boolean};
export type ErrorCode='input'|'changed'|'denied'|'unavailable'|'busy'|'expired'|'no_account'|'no_send'|'unknown'|'storage';
export type Choices={list:Candidate[];mail:string|null;partial:boolean;writable:boolean;error:ErrorCode|null;
  code:{value:string;seconds:number;send:boolean}|null};
export type Review={session:number;choices:Choices;view:Overview};
export type InboxRequest={action:'status'|'begin'|'end'|'refresh'|'discard'}|{action:'send';ticket:number}
  |{action:'browse';provider:Provider;parent?:number}|{action:'connect';application:string;send:boolean}
  |{action:'disconnect';provider:Provider}|{action:'select';id:number}|{action:'remove';slot:number}
  |{action:'link';left:number;right:number;together:boolean}|{action:'resolve';id:number;done:boolean}
  |{action:'draft';id:number;text:string};

export function groupRows(v:Overview|null,onlyOpen:boolean):Message[][]{
  if(!v)return [];
  const allowed=new Set(v.feeds.filter(s=>s.state==='ready').map(s=>s.slot));
  const groups=new Map<number,Message[]>();
  for(const row of v.rows){
    if(!allowed.has(row.slot))continue;
    const list=groups.get(row.group)??[];
    list.push(row);groups.set(row.group,list);
  }
  return [...groups.values()].filter(g=>!onlyOpen||g.some(r=>r.open));
}
export function freshRow(v:Overview|null,id:number|null){
  if(!v)return null;
  return v.rows.find(r=>r.id===id&&v.feeds.some(s=>s.state==='ready'&&s.slot===r.slot))??null;
}
export const provider=(p:Provider)=>p==='telegram'?'Telegram':'Outlook';
export const label=(suffix:string)=>t(('inb.'+suffix) as MessageKey);
export const fault=(code:unknown)=>label('error.'+(['input','denied','unavailable','busy','expired','no_account','no_send','unknown','storage'].includes(String(code))?String(code):'changed'));
export function compact(v:Overview):Snapshot{
  if(!v.feeds.length)return {status:'unlinked'};
  const bad=v.feeds.filter(s=>s.state==='unavailable').length;
  if(bad===v.feeds.length)return {status:'offline'};
  return {status:'live',headline:t('inb.count',{n:groupRows(v,true).length}),
    lines:[t('inb.sourcesCount',{n:v.feeds.length}),...(bad?[t('inb.missing',{n:bad})]:[])]};
}
