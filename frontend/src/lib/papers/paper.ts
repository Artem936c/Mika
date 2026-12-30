import {dateLocale,isMessageKey,t} from '../i18n';
export type Coverage={name:string;kind:string;bytes:number|null;version:string|null;parts:{label:string;units:number;skipped:string|null}[];skips:string[]};
export type Row={file:number;region:string;date:string;kopecks:number;source:string};
export type Review={template:number;period:string;rows:Row[];issues:{file:number;at:string;reason:string}[];totals:{kopecks:number;delta:number;formula:string;at:string}|null};
export type View={id:number;files:Coverage[];review:Review|null;replaced:Row[]};
export type Hit={file:number;piece:number;locator:string};
export type Quote=Hit&{text:string;before:boolean;after:boolean;partial:boolean};
export type Matches={items:Hit[];more:boolean;unavailable:[number,string][]};
export type Saved={name:string;bytes:number};
export function w(label:string,params?:Record<string,string|number>){
  const k='paper.'+label;
  if(isMessageKey(k))return t(k,params);
  const reason='review.'+label;
  return isMessageKey(reason)?t(reason,params):t('review.failed')
}
export function rubles(cents:number){
  const decimals=cents%100?2:0;
  return new Intl.NumberFormat(dateLocale(),{minimumFractionDigits:decimals,maximumFractionDigits:decimals}).format(cents/100)+' ₽'
}
export const monthLabel=(value:string)=>new Date(value+'-01T12:00:00').toLocaleDateString(dateLocale(),{month:'long',year:'numeric'});
export function currentMonth(){
  const date=new Date();
  return date.getFullYear()+'-'+String(date.getMonth()+1).padStart(2,'0')
}
