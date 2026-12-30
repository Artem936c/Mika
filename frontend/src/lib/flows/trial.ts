import {jobs,signalKind,canSet,type Flow,type Kind,type Plan,type Node,type Port,type Op,type Job} from './model';
export const isEnd=(id:string)=>id==='end'||id==='stop';
export function layout(flow:Flow){
  const byId=new Map(flow.nodes.map(n=>[n.id,n]));
  const depth=new Map<string,number>([[flow.first,0]]);
  const open=new Set(flow.nodes.map(n=>n.id));
  const ordered:string[]=[];
  while(open.size){
    const n=[...open].find(id=>!flow.nodes.some(s=>open.has(s.id)&&(s.next===id||s.fallback===id)))??
      (open.has(flow.first)?flow.first:[...open][0]);
    open.delete(n);
    ordered.push(n);
    const node=byId.get(n)!;
    if(!node)continue;
    for(const id of [node.next,node.fallback])if(open.has(id))depth.set(id,Math.max(depth.get(id)??0,(depth.get(n)??0)+1));
  }
  const columns=new Map<number,number>();
  return ordered.map(id=>{
    const row=depth.get(id)??0,col=columns.get(row)??0;
    columns.set(row,col+1);
    return {id,row,col};
  });
}
const effectMap:Record<Job,string[]>={
  report:['read'],verify:['read'],save:['write'],present:['display'],
  shorten:['read'],apply:['input'],inspect:['read'],scroll:['read','input'],search:['read','input'],
  read:['read'],show:['display'],sum:[],check_build:['read'],read_log:['read'],
  draft_voice:['read'],send:['network','send']
};
export function consequences(o:Op){
  switch(o.kind){
    case 'do': case 'repeat':return effectMap[o.job];
    case 'element':return ['read','input',...(['save','export','save_copy'].includes(o.step.target)?['write']:[]),'unverified'];
    case 'ask':return ['question'];
    case 'check':case 'wait':return ['read'];
    case 'parallel':case 'call':case 'legacy':return ['unverified'];
  }
}
// Offline preview for incomplete edits. The native compiler independently
// checks all exits, exact version links, capabilities and actual bindings.
export function trial(f:Flow):Plan{
  const plan:Plan={errors:[],effects:[],cost:0,paths:[]};
  const err=(step:string,port:Port,reason:string)=>plan.errors.push({step,port,reason});
  const nodes=new Map(f.nodes.map(n=>[n.id,n]));
  const params=new Map(f.params.map(p=>[p.id,p]));
  if(!f.name.trim()||f.name.length>60)err('','flow','name');
  if(!nodes.has(f.first))err('','first','exit');
  if(nodes.size!==f.nodes.length||params.size!==f.params.length)err('','flow','duplicate');
  const names=new Set<string>();
  for(const p of f.params){
    const name=p.name.trim().toLowerCase();
    if(!name||name.length>30)err(p.id,'parameter','name');
    else if(names.has(name))err(p.id,'parameter','duplicate');
    names.add(name);
    if(p.preset!==null&&(!canSet(p.kind)||!p.preset.trim()||p.kind==='month'&&!/^(?:[1-9]|1[0-2])$/.test(p.preset)||
      p.kind==='switch'&&!['true','false'].includes(p.preset)||p.kind==='number'&&!/^-?[0-9]+$/.test(p.preset)))
      err(p.id,'parameter','preset');
  }
  for(const {op,id,next,fallback} of f.nodes){
    const need=(i:string,kind?:Kind)=>{
      const p=params.get(i);
      if(!p)err(id,'input','missing');
      else if(kind&&p.kind!==kind)err(id,'input','type');
    };
    if(!nodes.has(next)&&!isEnd(next))err(id,'next','exit');
    if(!nodes.has(fallback)&&!isEnd(fallback))err(id,'fallback','exit');
    if(op.kind==='do'){
      if(op.job==='search'&&f.no_search)err(id,'op','search');
      if(op.args.length!==jobs[op.job].length)err(id,'input','missing');
      jobs[op.job].forEach((k,i)=>need(op.args[i],k));
    }
    if(op.kind==='check'||op.kind==='ask')need(op.input);
    if(op.kind==='check'){
      const actual=params.get(op.input)?.kind;
      const types:Partial<Record<typeof op.test,Kind[]>>={not_empty:['text','list','files','selection'],enabled:['switch'],complete:['build'],found:['window'],matches:['file','build']};
      if(actual&&types[op.test]&&!types[op.test]!.includes(actual))err(id,'input','type');
    }
    if(op.kind==='wait')need(op.input,signalKind(op.signal));
    if(op.kind==='wait'||op.kind==='repeat'){
      if(!Number.isInteger(op.seconds)||op.seconds<1||op.seconds>600)err(id,'op','limit');
    }
    if(op.kind==='repeat'){
      need(op.input,op.job==='inspect'?'files':'window');
      if(!Number.isInteger(op.limit)||op.limit<1||op.limit>50)err(id,'op','limit');
    }
    if(op.kind==='element'){
      need(op.window,'window');
      if(op.value!==null)need(op.value,op.step.target==='month'?'month':'text');
      else if(op.step.action==='fill'||op.step.target==='month')err(id,'input','missing');
      if(op.step.target==='search'&&f.no_search)err(id,'op','search');
    }
    if(op.kind==='call'&&!op.link.version.id||op.kind==='parallel'&&(op.lanes.length<2||op.lanes.length>4||op.lanes.some(l=>!l.version.id)))err(id,'op','version');
    plan.effects.push({step:id,effects:consequences(op)});
  }
  const seen=new Set<string>(),stack=new Set<string>(),cost=new Map<string,number>();
  function walk(n:Node):number{
    if(seen.has(n.id))return cost.get(n.id)??0;
    stack.add(n.id);
    let longest=0;
    for(const port of ['next','fallback'] as const){
      const to=nodes.get(n[port]);
      if(!to)continue;
      if(stack.has(to.id))err(n.id,port,'cycle');
      else longest=Math.max(longest,walk(to));
    }
    stack.delete(n.id);seen.add(n.id);
    const total=longest+(n.op.kind==='repeat'?n.op.limit:1);
    cost.set(n.id,total);
    return total;
  }
  if(nodes.has(f.first))plan.cost=walk(nodes.get(f.first)!);
  for(const {id} of f.nodes)if(!seen.has(id))err(id,'op','unreachable');
  if(plan.cost>120)err('','flow','budget');
  if(!plan.errors.length){
    function path(id:string,trail:string[]){
      if(plan.paths.length>=64||trail.length>20)return;
      if(isEnd(id)){plan.paths.push([...trail,id]);return;}
      const n=nodes.get(id)!;
      path(n.next,[...trail,id]);
      if(n.next!==n.fallback)path(n.fallback,[...trail,id]);
    }
    path(f.first,[]);
  }
  return plan;
}
