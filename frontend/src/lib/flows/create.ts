import {candidate} from '../../locales/flow-language';
export {commands} from '../../locales/flow-language';
import {t,type MessageKey} from '../i18n';
import type {Step} from './demo';
import {blank,def,linear,type Flow,type Param,type Op,type Kind} from './model';

export const templates=['report','shorten','contact','voice','deliver','build','sum'] as const;
export type Template=typeof templates[number];
export const word=(k:string)=>t(('scheme.'+k) as MessageKey);
const pin=(kind:Kind,i:number,preset:string|null=null)=>def(kind,'p'+i,word('kind.'+kind),preset);
export function template(id:Template):Flow{
  const name=word('example.'+id);
  if(id==='report'){
    const f=linear(name,[pin('month',1,'3'),pin('files',2),pin('folder',3)],[
      {kind:'check',input:'p2',test:'available'},
      {kind:'do',job:'report',args:['p2','p1']},
      {kind:'do',job:'save',args:['p3']},
      {kind:'do',job:'present',args:[]},
      {kind:'ask',input:'p2'}
    ]);
    f.nodes[0].fallback='s5';f.nodes[3].next='end';f.nodes[4].next='s2';
    return f;
  }
  if(id==='contact'||id==='voice'||id==='deliver'){
    const params=[pin('window',1)];
    const ops:Op[]=[{kind:'repeat',job:'scroll',input:'p1',until:'found',seconds:40,limit:12}];
    if(id!=='contact'){
      params.push(pin('chat',2),pin('text',3));
      ops.push({kind:'do',job:'draft_voice',args:['p2','p3']});
    }
    if(id==='deliver')ops.push({kind:'do',job:'send',args:['p2']});
    ops.push({kind:'do',job:'present',args:[]});
    const f=linear(name,params,ops);
    f.no_search=true;
    return f;
  }
  if(id==='shorten')return linear(name,[pin('selection',1)],[
    {kind:'do',job:'shorten',args:['p1']},{kind:'do',job:'apply',args:['p1']}
  ]);
  if(id==='sum')return linear(name,[pin('list',1)],[
    {kind:'do',job:'sum',args:['p1']},{kind:'do',job:'present',args:[]}
  ]);
  return linear(name,[pin('build',1)],[
    {kind:'wait',input:'p1',signal:'build',seconds:90},
    {kind:'do',job:'check_build',args:['p1']},{kind:'do',job:'read_log',args:['p1']},
    {kind:'do',job:'present',args:[]}
  ]);
}
export function fromDemo(steps:Step[]):Flow{
  if(!steps.length||steps.length>20)throw Error('steps');
  const params:Param[]=[],windows=new Map<number,string>();
  const add=(kind:Kind,name:string)=>{
    if(params.length>=8)throw Error('parameters');
    const id='p'+(params.length+1);
    params.push(def(kind,id,name));
    return id;
  };
  const ops=steps.map((step,i):Op=>{
    if(!windows.has(step.slot))windows.set(step.slot,add('window',word('kind.window')+' '+step.slot));
    const value=step.action==='fill'||step.target==='month'?
      add(step.target==='month'?'month':'text',word('kind.'+(step.target==='month'?'month':'text'))+' '+(i+1)):null;
    return {kind:'element',window:windows.get(step.slot)!,value,step:{...step}};
  });
  return linear(word('shown'),params,ops);
}
export function parsePhrase(input:string):{flow:Flow;unresolved:string[]}{
  const {id,forbid,month,place,unresolved}=candidate(input);
  const flow=id?template(id):blank();
  flow.no_search||=forbid;
  if(id==='report')flow.params[0].preset=month;
  if(place)unresolved.push(word('verifyPlace'));
  return {flow,unresolved};
}
