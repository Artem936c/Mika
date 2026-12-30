// Mirrors the shape of a native trial in the browser fixture only.
import type {Flow,Version} from '../lib/flows/model';
import type {Fixture,Result,Visit} from '../lib/flows/sim.svelte';
import {consequences,isEnd} from '../lib/flows/trial';

export function traceFixture(flow:Flow,choices:Fixture[],read:(v:Version)=>Flow):Result{
  const view:Result={complete:false,visits:[],unseen:[],actions:0,other:[]};
  function follow(f:Flow,prefix:string):boolean{
    if(prefix.length>96)throw 'format';
    let id=f.first;
    const visited=new Set<string>();
    while(!isEnd(id)){
      if(visited.has(id)||view.visits.length>480)throw 'format';
      visited.add(id);
      const node=f.nodes.find(n=>n.id===id);
      if(!node)throw 'format';
      const op=node.op,address=prefix+id;
      const pick=choices.find(v=>v.address===address);
      const links=op.kind==='call'?[op.link]:op.kind==='parallel'?op.lanes:[];
      const group=!!links.length;
      const limit=op.kind==='repeat'?op.limit:1;
      const row:Visit={kind:['check','wait','repeat','ask'].includes(op.kind)?op.kind:'step',address,pass:pick?.pass??true,limit,count:1,group,effects:group?[]:consequences(op),to:'',explicit:!!pick};
      view.visits.push(row);
      if(group)row.pass=links.map((l,i)=>follow(read(l.version),address+'/'+(i+1)+'/')).every(Boolean);
      row.count=row.pass?pick?.attempt??1:limit;
      view.actions+=row.count;
      id=row.pass?node.next:node.fallback;
      row.to=isEnd(id)?id:prefix+id;
      const other=row.pass?node.fallback:node.next;
      if(id!==other)view.other.push({address,to:isEnd(other)?other:prefix+other});
    }
    for(const n of f.nodes)if(!visited.has(n.id))view.unseen.push(prefix+n.id);
    return id==='end';
  }
  view.complete=follow(flow,'');
  return view;
}
