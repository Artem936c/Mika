import {key,blank,type Flow,type Param,type Node,type Op,type Version} from './model';
import {commands,fromDemo,parsePhrase} from './create';
import type {Step} from './demo';
export {commands,fromDemo,parsePhrase,template} from './create';
export {trial,layout} from './trial';

type Origin={via:'manual'}|{via:'phrase';input:string}|{via:'demo';steps:Step[]}
 |{via:'template'|'copy'|'history';flow:Flow}|{via:'version';flow:Flow;version:Version};
type Snapshot={flow:Flow;unresolved:string[]};
export type Draft=Snapshot&{
  revision:number;version:Version|null;once:Record<string,string>;past:Snapshot[];future:Snapshot[];
  nextNode:number;nextParam:number;
};
type Change=
  |{edit:'title';name:string}|{edit:'phrase';phrase:string}|{edit:'first';to:string}
  |{edit:'no_search';value:boolean}|{edit:'replace';flow:Flow}|{edit:'resolved'}
  |{edit:'preset'|'once';id:string;value:string|null}
  |{edit:'param';param:Param}|{edit:'new';param:Omit<Param,'id'>}|{edit:'forget';id:string}
  |{edit:'op';id:string;op:Op}|{edit:'label';id:string;label:string}
  |{edit:'link';id:string;port:'next'|'fallback';to:string}
  |{edit:'remove';id:string}|{edit:'add';after?:string;op:Op}
  |{edit:'replaceDemo';steps:Step[];after?:string};

const clone=<T>(s:T):T=>JSON.parse(JSON.stringify(s));
const stable=(value:unknown)=>JSON.stringify(value,(_,v)=>
  v&&typeof v==='object'&&!Array.isArray(v)?Object.fromEntries(Object.keys(v).sort().map(k=>[k,v[k]])):v);
export const same=(a:unknown,b:unknown)=>stable(a)===stable(b);
const after=(ids:{id:string}[])=>1+Math.max(0,...ids.map(s=>Number(s.id.slice(1))||0));
const tail=(d:Draft):Snapshot=>({flow:d.flow,unresolved:d.unresolved});
export function begin(o:Origin):Draft{
  const {flow,unresolved}=o.via==='phrase'?parsePhrase(o.input):{
    flow:o.via==='manual'?blank():o.via==='demo'?fromDemo(o.steps):clone(o.flow),unresolved:[]
  };
  if(o.via==='copy'||o.via==='history')flow.phrase='';
  return {flow,unresolved,version:o.via==='version'?o.version:null,
    once:{},revision:0,past:[],future:[],nextNode:after(flow.nodes),nextParam:after(flow.params)};
}
function splice(f:Flow,afterId:string|undefined,items:Node[]){
  const index=afterId?f.nodes.findIndex(n=>n.id===afterId):f.nodes.length-1;
  if(index<0&&afterId)throw Error('stale');
  const prev=f.nodes[index];
  items[items.length-1].next=prev?.next||'end';
  if(prev)prev.next=items[0].id;
  else f.first=items[0].id;
  f.nodes.splice(index+1,0,...items);
}
export function applyEdit(d:Draft,revision:number,c:Change):Draft{
  if(d.revision!==revision)throw Error('stale');
  const result={...d,revision:d.revision+1,once:{...d.once}};
  if(c.edit==='once'){
    if(!d.flow.params.some(p=>p.id===c.id))throw Error('stale');
    if(c.value===null)delete result.once[c.id];else result.once[c.id]=c.value;
    return result;
  }
  const f=clone(d.flow);
  function find<T extends {id:string}>(list:T[],id:string){
    const found=list.find(n=>n.id===id);
    if(!found)throw Error('stale');
    return found;
  }
  switch(c.edit){
    case 'title':f.name=c.name;break;
    case 'phrase':f.phrase=c.phrase;break;
    case 'first':f.first=c.to;break;
    case 'no_search':f.no_search=c.value;break;
    case 'resolved':result.unresolved=[];break;
    case 'replace':
      Object.assign(f,clone(c.flow)); result.once={};result.unresolved=[];
      result.nextNode=Math.max(result.nextNode,after(f.nodes));
      result.nextParam=Math.max(result.nextParam,after(f.params));
      break;
    case 'preset':find(f.params,c.id).preset=c.value;delete result.once[c.id];break;
    case 'param':Object.assign(find(f.params,c.param.id),clone(c.param));delete result.once[c.param.id];break;
    case 'new':f.params.push({...c.param,id:'p'+result.nextParam++});break;
    case 'forget':find(f.params,c.id);f.params=f.params.filter(p=>p.id!==c.id);delete result.once[c.id];break;
    case 'op':find(f.nodes,c.id).op=clone(c.op);break;
    case 'label':find(f.nodes,c.id).label=c.label;break;
    case 'link':find(f.nodes,c.id)[c.port]=c.to;break;
    case 'add':splice(f,c.after,[{id:key(result.nextNode++),label:'',op:clone(c.op),next:'end',fallback:'stop'}]);break;
    case 'replaceDemo':{
      const demo=fromDemo(c.steps),ids=new Map<string,string>();
      for(const p of demo.params){
        const id='p'+result.nextParam++;
        ids.set(p.id,id);
        f.params.push({...p,id});
      }
      const nodes=demo.nodes.map(node=>{
        if(node.op.kind!=='element')throw Error('steps');
        const {window,value}=node.op;
        node.op.window=ids.get(window)!;
        node.op.value=value?ids.get(value)!:null;
        return {...node,id:key(result.nextNode++),next:key(result.nextNode)};
      });
      splice(f,c.after,nodes);break;
    }
    case 'remove':
      find(f.nodes,c.id);f.nodes=f.nodes.filter(n=>n.id!==c.id);
      if(f.first===c.id)f.first='';
      for(const n of f.nodes){if(n.next===c.id)n.next='';if(n.fallback===c.id)n.fallback='';}
  }
  if(f.nodes.length>20)throw Error('steps');
  if(f.params.length>8)throw Error('parameters');
  if(same(f,d.flow)&&result.unresolved===d.unresolved)return result;
  return {...result,flow:f,past:[...d.past.slice(-49),tail(d)],future:[]};
}
export function voiceEdit(d:Draft,text:string):Draft{
  const p=d.flow.params.filter(p=>p.kind==='month');
  if(p.length!==1)return d;
  const edit=commands(text,p[0].id);
  return edit?applyEdit(d,d.revision,edit):d;
}
export function undo(d:Draft):Draft{
  const last=d.past.at(-1);
  return !last?d:{...d,...last,once:{},revision:d.revision+1,past:d.past.slice(0,-1),future:[...d.future,tail(d)]};
}
export function redo(d:Draft):Draft{
  const next=d.future.at(-1);
  return !next?d:{...d,...next,once:{},revision:d.revision+1,future:d.future.slice(0,-1),past:[...d.past,tail(d)]};
}
export function compare(a:Flow,b:Flow){
  function diff<T extends {id:string}>(a:T[],b:T[]){
    return [...new Set([...a,...b].map(x=>x.id))].filter(id=>!same(a.find(x=>x.id===id),b.find(x=>x.id===id)));
  }
  return {params:diff(a.params,b.params),steps:diff(a.nodes,b.nodes),
    setup:a.name!==b.name||a.phrase!==b.phrase||a.no_search!==b.no_search||a.first!==b.first};
}
