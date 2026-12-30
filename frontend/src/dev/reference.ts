// Only used by mock.ts. Never available to a production WebView.
import type {Request,Reference} from '../lib/widgets/reference';

export function demoReferences(scenario:boolean){
  const data:Reference={enabled:scenario,alert:false,forecast:null,weather_failed:false,rates_failed:false,
    cities:[],rates:null,rubles:null};
  return ({request:r,connected}:{request:Request;connected:boolean})=>{
    const now=Math.floor(Date.now()/1000);
    let rubles:string|null=null;
    if(!connected){
      data.alert=false;
      data.rates_failed=!!data.rates;
      data.weather_failed=!!data.forecast;
      data.cities=[];
    }
    switch(r.action){
      case 'cities':
        data.cities=[
          {id:111,label:'Paris, Île-de-France, France',timezone:'Europe/Paris'},
          {id:112,label:'Paris, Texas, USA',timezone:'America/Chicago'}
        ];break;
      case 'forecast':{
        const city=data.cities.find(c=>c.id===r.city)??data.forecast?.city;
        if(!city)throw Error();
        data.forecast={city,start:now+3600,local:r.date+'T'+String(r.hour).padStart(2,'0')+':00',
          received:now,temperature:17.5,wind:3.5,precipitation:82};
        data.weather_failed=data.alert=false;break;
      }
      case 'alert':data.alert=true;break;
      case 'disarm':data.alert=false;break;
      case 'rates':data.rates={received:now,date:new Date().toISOString().slice(0,10),
        quotes:{USD:{nominal:1,value:'80'},CNY:{nominal:1,value:'11.5'},XXX:{nominal:100,value:'8000'}}};data.rates_failed=false;break;
      case 'calculate':{
        const q=data.rates?.quotes[r.code];
        if(!q)throw 'unknown_currency';
        if(!/^\d+([,.]\d{1,2})?$/.test(r.amount))throw 'input';
        rubles=(Number(r.amount.replace(',','.'))*r.months*Number(q.value)/q.nominal).toFixed(2);
        break;
      }
    }
    return structuredClone({...data,rubles});
  };
}
