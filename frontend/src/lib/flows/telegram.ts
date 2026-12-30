import {sameVersion} from './starts';
import type {Version} from './model';

export type TelegramPath={
  window:string;scroll:string;limit:number;seconds:number;
  voice:string|null;send:string|null;present:string;
};
type Find={kind:'find';contact:string};
type Draft={kind:'draft';contact:string;phrase:string};
type Instruction={kind:'instruction';original:string};
export type Input=Find|Draft|Instruction;

export function request(path:TelegramPath,contact:string,phrase:string,original:string):Input|null{
  // Never construct an instruction from a template or the other fields.
  // The native router alone checks explicit intent and the current recipient.
  if(path.send)return original.trim()&&Array.from(original).length<=1200?{kind:'instruction',original}:null;
  const name=contact.trim();
  if(name.split(/\s+/u).length!==2||Array.from(name).length>90)return null;
  if(!path.voice)return {kind:'find',contact:name};
  const text=phrase.trim();
  return text&&Array.from(text).length<=640?{kind:'draft',contact:name,phrase:text}:null;
}

export type InstructionPreview={version:Version;contact:string;phrase:string};
export function parseInstruction(value:unknown,version:Version):InstructionPreview|null{
  if(!value||typeof value!=='object'||Object.keys(value).sort().join()!=='contact,phrase,version')return null;
  const r=value as Partial<InstructionPreview>;
  if(!r.version||!sameVersion(r.version,version)||typeof r.contact!=='string'||typeof r.phrase!=='string')return null;
  if(!/^[\p{L}-]{2,40} [\p{L}-]{2,40}$/u.test(r.contact)
     ||!r.phrase.trim()||Array.from(r.phrase).length>640||/\p{Cc}/u.test(r.phrase))return null;
  return {version,contact:r.contact,phrase:r.phrase};
}

const statuses=['verified','draft','sent','missing','choose','recheck','unbound','conversion','voice',
  'refused','denied','occupied','unknown','changed','unavailable','limit','failed'] as const;
type Status=typeof statuses[number];
export type Receipt={version:Version;status:Status;scrolls:number;note:string|null;message:string};
export function receipt(value:unknown,version:Version,path:TelegramPath):Receipt|null{
  if(!value||typeof value!=='object')return null;
  const r=value as Receipt;
  if(!r.version||!sameVersion(r.version,version)||!statuses.includes(r.status)||
     typeof r.message!=='string'||!Number.isInteger(r.scrolls)||r.scrolls<0||r.scrolls>path.limit)return null;
  if((r.status==='verified'&&path.voice)||(r.status==='draft'&&(!path.voice||path.send))||
     (['sent','unbound','occupied','refused'].includes(r.status)&&!path.send))return null;
  if(r.status==='draft'||r.status==='unbound'){
    if(typeof r.note!=='string'||!/^[1-9]\d{0,19}$/u.test(r.note))return null;
  }else if(r.note!==null)return null;
  return r;
}
