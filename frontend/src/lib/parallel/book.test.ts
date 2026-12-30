import { describe,expect,it } from 'vitest';
import { reduceTask } from '../task';
import { blank, event, snapshot, active, parseOffer, routeMatches, incidents } from './book';
const order=(id:number,seq:number,phase='doing',epoch=1)=>({task_id:id,epoch,phase,seq,title:'Item '+id,step_id:2,windows:1,focus:false});
const push=(id:number,seq:number,phase='doing',epoch=1)=>({type:'order_updated',order:order(id,seq,phase,epoch)});
const plan=(id:number,epoch=1)=>({type:'task_updated',task:{owner:[id,epoch],title:'Your tests',steps:[{text:'private check',status:'active'}]}});
describe('separate foreground and background work',()=>{
  it('routes steps to the actual owner and does not attach a project plan to game guidance',()=>{
    const first=event(event(blank(),push(1,1)),push(2,2));
    let live=event(first,plan(1));
    expect(active(live)).toHaveLength(2);
    expect(live.byId[1]?.steps[0].text).toBe('private check');
    expect(live.byId[2]?.steps).toEqual([]);
    const current=reduceTask(null,push(2,2));
    expect(reduceTask(current,plan(1))).toBe(current);
    live=event(live,push(1,3,'paused',2));
    expect(event(live,plan(1))).toBe(live);
    expect(event(live,plan(2,88))).toBe(live);
    expect(event(live,{type:'task_updated',task:{...plan(2).task,owner:undefined}})).toBe(live);
    live=event(live,push(2,4,'stopped',2));
    expect(active(live).map(t=>t.order?.task_id)).toEqual([1]);
    expect(event(live,push(2,2))).toBe(live);
  });
  it('restores all active cards, retains newer events and never resurrects an ended task',()=>{
    let s=event(event(event(blank(),push(2,7)),push(3,8)),push(2,9,'stopped'));
    s=snapshot(s,{seq:6,orders:[order(1,4),order(2,5)]});
    expect(active(s).map(t=>t.order?.task_id)).toEqual([3,1]);
    expect(snapshot(s,{seq:5,orders:[]})).toBe(s);
    expect(snapshot(s,{seq:9,orders:[order(4,10)]})).toBe(s);
    expect(snapshot(s,{seq:9,orders:[order(4,1),order(4,1)]})).toBe(s);
    s=snapshot(s,{seq:10,orders:[order(3,8)]});
    expect(active(s).map(t=>t.title)).toEqual(['Item 3']);
    expect(event(s,push(2,9))).toBe(s);
    expect(event(s,push(3,1))).toBe(s);
    expect(snapshot(s,{seq:11,orders:[]}).byId).toEqual({});
  });
  it('rejects a changed identity, topic or sequence, including collisions between game and checks',()=>{
    const project={kind:'project',job:3,run:'ab-12-3',task:9,epoch:1};
    const batch={kind:'batch',job:4,run:'ab-12-4'};
    const game={kind:'game',task:3};
    const raw={ticket:7,choices:[project,batch],intent:'errors'};
    const offer=parseOffer(raw)!;
    expect(offer).toEqual(raw);
    expect(parseOffer({...raw,choices:[project,project]})).toBeNull();
    expect(parseOffer({...raw,choices:[game]})).toBeNull();
    expect(parseOffer({...raw,choices:[{...project,run:''}]})).toBeNull();
    expect(parseOffer({...raw,ticket:0})).toBeNull();
    expect(parseOffer({...raw,intent:'invalid'})).toBeNull();
    const change={target:project,intent:'errors'};
    expect(routeMatches(offer,0,change)).toBe(true);
    expect(routeMatches(offer,1,change)).toBe(false);
    expect(routeMatches(offer,0,{...change,intent:'end'})).toBe(false);
    for (const p of [game,{...project,task:10},{...project,job:4},{...project,epoch:2},{...project,run:'ab-12-4'}]){
      expect(routeMatches(offer,0,{...change,target:p})).toBe(false);
    }
  });
  it('counts new failures once, including a failed run without per-item counts',()=>{
    const data=[0,1,1,2,2].map((failed,i)=>({updated_ms:i,seq:i+1,share:20*i,state:'running' as const,counts:{failed,passed:0,total:8}}));
    expect(incidents(data).map(p=>p.seq)).toEqual([2,4]);
    expect(incidents([{seq:2,share:0,updated_ms:0,state:'failed'}])).toHaveLength(1);
    expect(incidents([])).toEqual([]);
  });
});
