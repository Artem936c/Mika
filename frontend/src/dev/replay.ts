/** Browser fixture with synthetic windows. No access to the native desktop. */
import type {Flow,Version} from '../lib/flows/model';
import {steps,type Session,type Decision,type Phase} from '../lib/flows/replay';

export function replayFixture(book:(a:unknown)=>unknown,en:boolean){
  let seq=40,slot:Session|null=null;
  const choices=[{token:131,title:en?'March report':'Отчёт за март',process:'Studio.exe'},
    {token:132,title:en?'Save a copy':'Сохранить копию',process:'Studio.exe'}];
  return (request:unknown)=>{
    const r=request as {action:string;version:Version;session:number;turn:number;decision:Decision};
    if(r.action==='list'){
      const flow=book({action:'read',version:r.version}) as Flow;
      slot={session:++seq,turn:1,choices,view:{phase:'ready',version:r.version,manual:0,verified:0,step:flow.first,total:steps(flow).length,checking:false,choices:[]}};
      return {session:seq,turn:1,choices,view:null};
    }
    if(!slot?.view||slot.session!==r.session)throw 'stopped';
    if(r.action==='close'){slot=null;return null}
    if(r.action==='check')return null;
    const receipt={attempt:17,source:'Report.xlsx',destination:'March.xlsx',bytes:6912,reused:false};
    if(r.action==='verify'){slot=null;return {...receipt,reused:true}}
    if(r.turn!==slot.turn)throw 'stale';
    const view=slot.view;
    const flow=book({action:'read',version:view.version}) as Flow;
    const path=steps(flow);
    const item=path[view.verified+view.manual];
    slot.turn++;
    function set(phase:Phase){
      view.can_copy=item?.op.step.action==='press';view.phase=phase;view.choices=phase==='choose'?
        [{number:1,region:[-1052,651,104,40],remember:true},{number:2,region:[-804,651,104,40],remember:true}]:[];
      return structuredClone(slot);
    }
    if(r.action==='begin')return set('ready');
    if(r.decision.kind==='next'){
      if(item.op.step.action==='fill')return set('occupied');
      if(item.op.step.action==='press')return set('anchor' in item.op?'manual':'choose');
    }
    if(r.decision.kind==='choose'){
      if(r.decision.remember){
        Object.assign(item.op,{anchor:Array(32).fill(r.decision.number)});
        view.version=book({action:'save',base:view.version,flow}) as Version;
      }
      return set('manual');
    }
    if(r.decision.kind==='prepare_copy'){view.copy=receipt;return set('review')}
    if(r.decision.kind==='discard_copy'){view.copy=null;return set('manual')}
    if(r.decision.kind==='publish'||r.decision.kind==='verify_copy'){
      view.saved={...receipt,reused:r.decision.kind==='verify_copy'};view.copy=null;
    }
    if(r.decision.kind==='manual_done')view.manual++;else view.verified++;
    view.step=path[view.verified+view.manual]?.id??null;
    return set(view.step?'ready':'done');
  };
}
