import {describe,it,expect,vi,afterEach} from 'vitest';
import {invoke} from '@tauri-apps/api/core';
import {Starts} from './starts.svelte';
import {decodeClock,displayClock,shortcut,sameVersion} from './starts';
vi.mock('@tauri-apps/api/core',()=>({invoke:vi.fn()}));
const ipc=vi.mocked(invoke);
const version={id:51,revision:3};
const rule={version,id:19,name:'Sum',phrase:'Add up',config:{enabled:true,shortcut:null,schedule:null,say:true,job:null,widget:true}};
const one={active:[rule],offers:[{id:37,rule,origin:'job',late:false,at:2}],conflicts:[]};
afterEach(()=>ipc.mockReset());
describe('trigger provenance',()=>{
 it('normalises time and the physical key, independent of keyboard layout',()=>{
  expect(displayClock(570)).toBe('09:30');
  expect(decodeClock('23:59')).toBe(1439);
  for(const s of ['tomorrow','9:5','24:01','12:60','12:00:00'])expect(decodeClock(s)).toBeNull();
  const chord={ctrlKey:true,altKey:true,shiftKey:false,metaKey:false,repeat:false,code:'KeyY'};
  expect(shortcut(chord)).toBe('Ctrl+Alt+KeyY');
  expect(shortcut({...chord,code:'ControlLeft'})).toBeNull();
  expect(shortcut({...chord,repeat:true})).toBeNull();
  expect(sameVersion(version,{id:51,revision:2})).toBe(false)
 });
 it('shows a single proposal on refresh without executing or granting anything',async()=>{
   const s=new Starts();
   ipc.mockResolvedValueOnce(one).mockResolvedValueOnce(one);
   await s.read();
   await s.read();
   expect(s.offers.length).toBe(1);
   expect(s.buttons.map(v=>v.id)).toEqual([19]);
   expect(ipc.mock.calls.every(([method,args])=>method==='flow_starts'&&(args as {request:{action:string}}).request.action==='list')).toBe(true);
   s.mask();
   expect(s.offers.length+s.buttons.length).toBe(0);
 });
 it('ignores stale notification data and cannot resolve a suggestion with just a command name',async()=>{
   let finish:(v:unknown)=>void=()=>{};
   const s=new Starts();
   ipc.mockImplementationOnce(()=>new Promise(r=>{finish=r}));
   const pending=s.read();
   s.mask();
   finish(one);
   await pending;
   expect(s.offers).toEqual([]);
   expect(await s.take(37)).toBeNull();
   expect(ipc.mock.calls.length).toBe(1);
 });
 it('a dismissed offer cannot launch a second time',async()=>{
   const s=new Starts();
   ipc.mockResolvedValueOnce(one).mockResolvedValueOnce(null);
   await s.read();
   await s.dismiss(37);
   expect(s.offers.length).toBe(0);
   expect(await s.take(37)).toBeNull();
   expect(ipc.mock.calls[1]).toEqual(['flow_starts',{request:{action:'resolve',offer:37,accept:false}}]);
   expect(ipc.mock.calls.length).toBe(2);
 });
})

it('does not remove a new offer when an earlier session answers late',async()=>{
  const s=new Starts();
  let finish:(v:unknown)=>void=()=>{};
  ipc.mockResolvedValueOnce(one).mockImplementationOnce(()=>new Promise(r=>{finish=r})).mockResolvedValueOnce(one);
  await s.read();
  const first=s.take(37);
  s.mask();
  await s.read();
  finish(null);
  await first;
  expect(s.offers.length).toBe(1);
});
it('two matches wait for the actual choice, then dispatch exactly once',async()=>{
  const s=new Starts();
  const other={...rule,id:20};
  const launch={ticket:8,origin:'voice',rule:other};
  ipc.mockResolvedValueOnce({matches:[rule,other],origin:'voice'}).mockResolvedValueOnce(launch);
  expect(await s.receive(4)).toBeNull();
  expect(s.choices.length).toBe(2);
  expect(await s.choose(5)).toBeNull();
  expect(ipc.mock.calls.length).toBe(1);
  expect(await s.choose(20)).toEqual(launch);
  expect(s.claim()).toEqual(launch);
  expect(s.claim()).toBeNull();
  expect(await s.choose(20)).toBeNull();
});
it('an explicit choice stops an older unreturned voice request from taking the sheet',async()=>{
  const s=new Starts();
  let finish:(v:unknown)=>void=()=>{};
  const launch={ticket:8,origin:'widget',rule};
  ipc.mockResolvedValueOnce(one).mockImplementationOnce(()=>new Promise(r=>{finish=r})).mockResolvedValueOnce(launch);
  await s.read();
  const first=s.receive(1);
  await s.widget(19);
  finish({matches:[rule,rule],origin:'voice'});
  await first;
  expect(s.choices).toEqual([]);
  s.mask();
  expect(s.claim()).toBeNull();
});
it('refuses a reply for a replaced widget version or a different trigger',async()=>{
  for(const reply of [
    {ticket:8,origin:'widget',rule:{...rule,version:{...version,revision:4}}},
    {ticket:8,origin:'widget',rule:{...rule,id:20}},
    {ticket:8,origin:'voice',rule},
  ]){
    const s=new Starts();
    ipc.mockResolvedValueOnce(one).mockResolvedValueOnce(reply);
    await s.read();
    expect(await s.widget(19)).toBeNull();
    expect(s.claim()).toBeNull();
    expect(s.message).toBe('stale');
  }
});
