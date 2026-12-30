import type {WindowPick} from './demo';
import type {Flow,Version} from './model';
export type Option={number:number;region:number[];remember:boolean};
export type Phase='ready'|'missing'|'choose'|'occupied'|'manual'|'review'|'uncertain'|'paused'|'done';
export type Decision={kind:'choose';number:number;remember:boolean}|{kind:'next'|'resume'|'manual_done'|'verify_copy'|'prepare_copy'|'publish'|'discard_copy'|'verify'|'retry'|'replace'};
export type Receipt={attempt:number;source:string;destination:string;bytes:number;reused:boolean};
export type View={verify_only?:boolean;can_copy?:boolean;copy?:Receipt|null;saved?:Receipt|null;copy_error?:string|null;phase:Phase;version:Version;step:string|null;verified:number;manual:number;total:number;checking:boolean;choices:Option[]};
export type Session={session:number;turn:number;choices:WindowPick[];view:View|null};
export const steps=(f:Flow)=>{
  const seen=new Set<string>(),ordered=[];
  let id=f.first;
  while(!seen.has(id)){
    const node=f.nodes.find(n=>n.id===id);
    if(!node||node.op.kind!=='element')break;
    seen.add(id);ordered.push({id,op:node.op});id=node.next;
  }
  return ordered;
};
export function prepare(flow:Flow,choices:WindowPick[],entries:Record<string,string>){
  const windows:Record<string,number>={},inputs:Record<string,string>={};
  const used=new Set<number>();
  for(const {kind,id} of flow.params){
    const v=entries[id];
    if(!v||!v.trim())return null;
    if(kind==='window'){
      const target=choices.find(w=>String(w.token)===v);
      if(!target||used.has(target.token))return null;
      windows[id]=target.token;used.add(target.token);
    }else if(kind==='month'&&/^(?:[1-9]|1[0-2])$/.test(v)||kind==='text'&&v.length<=256)inputs[id]=v;
    else return null;
  }
  for(const {id,op} of steps(flow)){
    if(op.step.action==='toggle'){
      if(!['on','off'].includes(entries[id]))return null;
      inputs[id]=entries[id];
    }
  }
  return {windows,inputs};
}
// Only layout hints. No point in the diagram is ever sent to a provider.
export function positions(choices:Option[]){
  const points=choices.map(({number,region:[x,y,w,h]})=>({number,x:x+w/2,y:y+h/2}));
  const axis=(k:'x'|'y')=>{
    const values=points.map(p=>p[k]);
    const low=Math.min(...values),high=Math.max(...values);
    return (n:number)=>high===low?50:14+72*(n-low)/(high-low);
  };
  const x=axis('x'),y=axis('y');
  return points.map(p=>({number:p.number,x:x(p.x),y:y(p.y)}));
}
export function decide(choices:Option[],number:number,remember:boolean):Decision|null{
  const pick=choices.find(c=>c.number===number);
  if(!pick||remember&&!pick.remember||choices.some(c=>c!==pick&&c.region.join()===pick.region.join()))return null;
  return {kind:'choose',number,remember};
}
