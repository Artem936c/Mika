import {dateLocale,t,type MessageKey} from '../i18n';
import type {Snapshot} from './catalog';
export type Place={id:number;label:string;timezone:string};
type Forecast={city:Place;local:string;start:number;received:number;temperature:number|null;wind:number|null;precipitation:number|null};
type Table={received:number;date:string;quotes:Record<string,{nominal:number;value:string}>};
export type Reference={
  enabled:boolean;weather_failed:boolean;rates_failed:boolean;alert:boolean;
  cities:Place[];forecast:Forecast|null;rates:Table|null;rubles:string|null
};
export type Request=
  |{action:'read'|'rates'|'disarm'|'forget'}
  |{action:'cities';name:string}
  |{action:'forecast';city:number;date:string;hour:number}
  |{action:'alert';city:number;start:number}
  |{action:'calculate';amount:string;code:string;months:number;date:string};
export const age=(now:number,at:number)=>now>=at&&at>0?Math.floor((now-at)/60):null;
export function when(now:number,at:number){
  const min=age(now,at);
  return min===null?t('live.stale'):min>=60?t('live.hours',{h:Math.floor(min/60)}):t('live.age',{min});
}
export function signal(v:Reference,now:number,connected:boolean){
  const f=v.forecast;
  return !!(f&&connected&&v.enabled&&!v.weather_failed&&f.received<=now&&f.received>0&&
    f.start-now>=600&&f.start-f.received<=11400&&(f.precipitation??0)>=50);
}
const decimal=()=>dateLocale().startsWith('ru')?',':'.';
export function formatMoney(raw:string){
  if(!/^\d+(\.\d+)?$/.test(raw))return '—';
  const [a,b]=raw.split('.');
  return BigInt(a).toLocaleString(dateLocale())+(b?decimal()+b:'');
}
export function reading(n:number|null,unit:string){
  return n===null?t('live.unknown'):n.toLocaleString(dateLocale(),{maximumFractionDigits:1})+unit;
}
export function quoteLine(v:Reference,code:string){
  const q=v.rates?.quotes[code];
  return q?q.nominal+' '+code+' = '+formatMoney(q.value)+' ₽':'';
}
export function weatherWarning(v:Reference,now:number,online:boolean):MessageKey|null {
  const f=v.forecast;
  if(!online)return 'live.off';
  if(!v.enabled)return 'live.disabled';
  if(f&&now>=f.start+3600)return 'live.oldHour';
  if(f&&(v.weather_failed||now<f.received||now-f.received>10800))return 'live.stale';
  return null;
}
export function rateWarning(v:Reference,now:number,online:boolean):MessageKey|null {
  const r=v.rates;
  if(!online)return 'live.off';
  if(!v.enabled)return 'live.disabled';
  if(r&&(v.rates_failed||now<r.received||now-r.received>86400||now-Date.parse(r.date)/1000>4*86400))return 'live.stale';
  return null;
}
export function referenceReadings(v:Reference,now:number,code:string,online:boolean) {
  const table:Partial<Record<'rates'|'weather',Snapshot>>={};
  const r=v.rates,f=v.forecast;
  if(r){
    const q=quoteLine(v,code),key=rateWarning(v,now,online);
    table.rates=q?{status:'live',headline:q,lines:[t('live.since',{date:r.date}),key?t(key):when(now,r.received),t('live.source')]}:{status:'empty'};
  }
  if(f){
    const key=weatherWarning(v,now,online);
    const lines=[f.local.replace('T',' · '),key?t(key):when(now,f.received),t('live.rain')+' · '+reading(f.precipitation,'%')];
    table.weather={status:'live',headline:reading(f.temperature,' °C')+' · '+f.city.label.split(',')[0],lines};
  }
  return table;
}
export function liveMessage(e:unknown):MessageKey {
  const labels:Record<string,MessageKey>={ambiguous_time:'live.dst',no_city:'live.noCity',no_hour:'live.noHour',
    offline:'live.noNetwork',disabled:'live.disabled',changed:'live.error',unknown_currency:'live.noRate',input:'live.input',
    range:'live.range',blocked:'live.error',stale:'live.stale'};
  return labels[String(e)]??'live.failure';
}
