import {it,expect,describe} from 'vitest';
import {age,signal,referenceReadings,formatMoney,type Reference} from './reference';
const city={label:'City A',id:17,timezone:'Europe/Paris'};
const item:Reference={
  forecast:{city,start:4200,local:'2026-06-30T20:00',received:3200,temperature:18,wind:0,precipitation:85},
  rates:{date:'2026-06-30',received:3210,quotes:{USD:{nominal:100,value:'8000'}}},
  cities:[{...city,label:'Hidden'}],enabled:true,alert:false,rates_failed:false,weather_failed:false,rubles:'329.87'
};
describe('reference cards',()=>{
  it('displays only a dated nominal, no search results or last amount',()=>{
    const r=referenceReadings(item,3270,'USD',true);
    expect(r.rates?.headline).toContain('100 USD');
    expect(r.rates?.lines?.join()).toContain('2026-06-30');
    expect(r.weather?.lines?.join()).toContain('20:00');
    expect(JSON.stringify(r)).not.toMatch(/Hidden|329/);
    expect(referenceReadings(item,3270,'AAA',true).rates?.status).toBe('empty');
    expect(formatMoney('2400.00').replace(/\D/g,'')).toBe('240000');
    expect(formatMoney('1234567890123456789.99').replace(/\D/g,'')).toBe('123456789012345678999');
  });
  it('blocks alarm without permission, on a stale clock and on missing precipitation',()=>{
    expect(signal(item,3270,true)).toBe(true);
    expect(signal(item,3270,false)).toBe(false);
    expect(signal(item,3800,true)).toBe(false);
    expect(signal(item,2960,true)).toBe(false);
    expect(signal({...item,enabled:false},3270,true)).toBe(false);
    expect(signal({...item,weather_failed:true},3270,true)).toBe(false);
    expect(signal({...item,forecast:{...item.forecast!,precipitation:null}},3270,true)).toBe(false);
    expect(age(3270,3200)).toBe(1);
    expect(age(3100,3200)).toBe(null);
  });
});
