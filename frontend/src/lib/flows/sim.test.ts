import {it,expect,vi} from 'vitest';
import {Simulation,type Result,type Fixture,type Visit} from './sim.svelte';

const first:Visit={kind:'step',address:'s1',effects:['read'],pass:true,to:'s2',count:1,limit:1,group:false,explicit:false};
const good:Result={visits:[first],actions:1,other:[{address:'s1',to:'stop'}],unseen:['s3'],complete:true};
const blocked:Result={...good,visits:[{...first,pass:false,to:'stop',explicit:true}],complete:false};
it('a simulation only sends named outcomes, and never carries them into a fresh test',async()=>{
  const ask=vi.fn(async (_items:Fixture[])=>good).mockResolvedValueOnce(good).mockResolvedValueOnce(blocked);
  const s=new Simulation(ask);
  await s.load();
  expect(s.result?.complete).toBe(true);
  await s.pick(first,false,1);
  expect(s.result?.complete).toBe(false);
  expect(ask.mock.calls).toEqual([[[]],[[{address:'s1',pass:false,attempt:1}]]]);
  await s.reset();
  expect(ask.mock.calls[2]).toEqual([[]]);
});
it('an invalid repeat count or a branch aggregate cannot be injected',async()=>{
  const ask=vi.fn(async (_items:Fixture[])=>good);
  const s=new Simulation(ask);
  await s.load();
  await s.pick(first,true,100);
  await s.pick({...first,group:true},true,1);
  await s.pick({...first,address:'s99'},false,1);
  expect(ask.mock.calls.length).toBe(1);
});
it('a late reply cannot restore a prior trial or a hidden draft',async()=>{
  let reply:(x:Result)=>void=()=>{};
  const ask=vi.fn(async (_items:Fixture[])=>blocked).mockImplementationOnce(()=>new Promise(r=>{reply=r}));
  const s=new Simulation(ask);
  const wait=s.load();
  await s.reset();
  reply(good);
  await wait;
  expect(s.result).toEqual(blocked);
  const pending=s.load();
  s.close();
  await pending;
  expect(s.result).toBeNull();
  expect(s.busy).toBe(false);
});
