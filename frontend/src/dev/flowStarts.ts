// Browser-only fixtures. No scheduler, desktop access or real shortcuts.
import type {Flow,Head,Version} from '../lib/flows/model';
import type {Options,Rule,Offer} from '../lib/flows/starts';

export function flowStartFixture(library:(a:unknown)=>unknown,events:boolean){
  const map=new Map<number,Rule>();
  let offers:Offer[]=[],next=0;
  function request(arg:unknown){
    const {action,version,config,rule,offer,accept,id}=arg as {
      action:string;version:Version;config:Options;rule:number;offer:number;accept:boolean;id:number
    };
    const heads=library({action:'list'}) as Head[];
    for(const [k,r] of map){
      if(!heads.some(h=>h.version.id===k&&h.version.revision===r.version.revision))map.delete(k);
    }
    const active=[...map.values()].filter(r=>r.config.enabled);
    offers=offers.filter(o=>active.includes(o.rule));
    if(action==='list')return {active,offers,conflicts:[]};
    if(action==='forget'){map.delete(version.id);return null}
    if(action==='get')return map.get(version.id)??null;
    if(action==='save'){
      const {name,phrase}=library({action:'read',version}) as Flow;
      const entry={name,phrase,id:++next,version,config:structuredClone(config)};
      if(entry.config.shortcut){
        entry.config.shortcut=entry.config.shortcut.replace('+Key','+');
        if(active.some(r=>r.version.id!==version.id&&r.config.shortcut===entry.config.shortcut))throw 'collision';
      }
      map.set(version.id,entry);
      if(events&&config.schedule&&config.enabled)offers.unshift({id:entry.id,rule:entry,origin:'clock',late:true,at:Date.now()-3600000});
      return entry;
    }
    if(action==='resolve'){
      const choice=offers.find(o=>o.id===offer);
      if(!choice)throw 'stale';
      offers=offers.filter(o=>o.id!==offer);
      return accept?{origin:choice.origin,ticket:0,rule:choice.rule}:null;
    }
    const origin=id===2?'chat':id===3?'shortcut':'voice';
    if(action==='candidates')return {matches:active.filter(r=>r.config.say),origin};
    if(action==='widget'||action==='choose'){
      const row=active.find(r=>r.id===rule);
      if(!row)throw 'stale';
      return {ticket:++next,rule:row,origin:action==='widget'?'widget':origin};
    }
    throw 'stale';
  }
  return request;
}
