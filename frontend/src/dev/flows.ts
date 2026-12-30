import {monthlyPath} from './paper-monthly';
// Browser-only fixture. Definitions last for the life of this tab.
import {linear,type Flow,type Head,type Version} from '../lib/flows/model';
import {traceFixture} from './flowTrial';
import {trial} from '../lib/flows/trial';
export function telegramPath(flow:Flow):import('../lib/flows/telegram').TelegramPath|null{
  if(!flow.no_search||flow.params.some(p=>p.preset!=null)||flow.nodes.some(n=>n.fallback!=='stop'))return null;
  const param=(id:string,kind:string)=>flow.params.some(p=>p.id===id&&p.kind===kind);
  const get=(id:string)=>flow.nodes.find(n=>n.id===id);
  const first=get(flow.first),op=first?.op;
  if(!first||op?.kind!=='repeat'||op.job!=='scroll'||op.until!=='found'||!param(op.input,'window'))return null;
  let next=get(first.next),voice:string|null=null,send:string|null=null;
  if(next?.op.kind==='do'&&next.op.job==='draft_voice'){
    const [person,body]=next.op.args;
    if(flow.params.length!==3||next.op.args.length!==2||!param(person,'chat')||!param(body,'text'))return null;
    voice=next.id;
    next=get(next.next);
    if(next?.op.kind==='do'&&next.op.job==='send'){
      if(next.op.args.length!==1||next.op.args[0]!==person)return null;
      send=next.id;
      next=get(next.next);
    }
  }else if(flow.params.length!==1)return null;
  if(next?.op.kind!=='do'||next.op.job!=='present'||next.op.args.length||next.next!=='end'||
     flow.nodes.length!==2+Number(!!voice)+Number(!!send))return null;
  return {scroll:first.id,voice,send,present:next.id,window:op.input,seconds:op.seconds,limit:op.limit};
}

export function selectionPath(flow:Flow){
  const [input]=flow.params,shorten=flow.nodes.find(n=>n.id===flow.first);
  if(flow.params.length!==1||input?.kind!=='selection'||input.preset!=null||!shorten||
     shorten.fallback!=='stop'||shorten.op.kind!=='do'||shorten.op.job!=='shorten'||
     shorten.op.args.length!==1||shorten.op.args[0]!==input.id)return null;
  const path={input:input.id,shorten:shorten.id};
  if(flow.nodes.length===1&&shorten.next==='end')return {...path,apply:null};
  const apply=flow.nodes.find(n=>n.id===shorten.next);
  return flow.nodes.length===2&&apply?.op.kind==='do'&&apply.op.job==='apply'&&apply.next==='end'&&
    apply.fallback==='stop'&&apply.op.args.length===1&&apply.op.args[0]===input.id?{...path,apply:apply.id}:null;
}
export function flowFixture(){
  const all=new Map<number,Flow[]>();
  const clone=<T>(v:T):T=>structuredClone(v);
  const read=({id,revision}:Version)=>{
    const flow=all.get(id)?.[revision-1];
    if(!flow)throw 'stale';
    return clone(flow);
  };
  let seq=0;
  return (a:unknown)=>{
    const {action,flow,version,base,chosen,id,key}=a as {action:string;flow:Flow;version:Version;base?:Version;chosen:Version;id:number;key:string};
    if(action==='reports'){
      return Array.from(all,([id,items])=>{
        const last=items[items.length-1];
        return last.nodes[1]?.op.kind==='do'&&last.nodes[1].op.job==='report'
          ?{version:{id,revision:items.length},name:last.name}:null;
      }).filter(Boolean);
    }
    if(action==='list'||action==='history'){
      const out:Head[]=[];
      for(const [k,v] of all){
        if(action==='history'&&id!==k)continue;
        v.forEach((s,i)=>{
          if(action==='history'||i===v.length-1)out.unshift({version:{id:k,revision:i+1},name:s.name,phrase:s.phrase,count:s.nodes.length,changed:Date.now()});
        });
      }
      return out;
    }
    if(action==='source')return linear('№ '+key.slice(-1),[],['open_app','get_time'].map((tool,i)=>({kind:'legacy',key,index:i+1,tool,args:[]})));
    if(action==='read')return read(version);
    if(action==='trial')return traceFixture(flow,(a as {fixtures:import('../lib/flows/sim.svelte').Fixture[]}).fixtures,read);
    if(action==='check')return {...trial(flow),selection:selectionPath(flow),telegram:telegramPath(flow),
      replay:flow.nodes.length>0&&flow.nodes.every(n=>n.op.kind==='element'&&n.op.step.target!=='unknown'),
      monthly:flow.nodes.length===5&&flow.nodes[1].op.kind==='do'&&flow.nodes[1].op.job==='report'
        ?monthlyPath:null,
      local:flow.nodes.every(n=>n.op.kind==='do'&&['sum','show','present'].includes(n.op.job))};
    if(base&&all.get(base.id)?.length!==base.revision)throw 'stale';
    if(action==='delete'&&base)return all.delete(base.id);
    if(action==='save'||action==='restore'){
      const k=base?.id??++seq;
      const list=all.get(k)??[];
      const value=action==='restore'?read(chosen):clone(flow);
      const error=trial(value).errors[0];if(error)throw error;
      list.push(value);all.set(k,list);
      return {id:k,revision:list.length};
    }
    throw 'format';
  };
}
