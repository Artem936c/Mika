import {afterEach,describe,it,expect,vi} from 'vitest';
import {invoke} from '@tauri-apps/api/core';
import {Session} from './session.svelte';
import type {View} from './paper';

vi.mock('@tauri-apps/api/core',()=>({invoke:vi.fn()}));
const stub=vi.mocked(invoke);
const blank=(id:number):View=>({id,files:[],review:null,replaced:[]});

afterEach(()=>stub.mockReset());

describe('lifetime of a document review',()=>{
 it('rejects a quote arriving after a closed task even if the window was reopened',async()=>{
   const session=new Session();
   let reply:(v:unknown)=>void=()=>{};
   stub.mockResolvedValueOnce(blank(1))
     .mockImplementationOnce(()=>new Promise(r=>{reply=r}))
     .mockResolvedValueOnce(true).mockResolvedValueOnce(blank(2));
   await session.begin();
   session.query='red';
   const pending=session.open(0,0);
   await session.end(true);
   await session.begin();
   reply({file:0,piece:0,text:'stale'});
   await pending;
   expect(session.view?.id).toEqual(2);
   expect(session.query).toBe('');
   expect(session.quote).toBeNull();
   expect(stub.mock.calls[2][1]).toMatchObject({request:{action:'end'}})
 });
 it('removes all displayed data if the window loses permission',async()=>{
   stub.mockResolvedValueOnce(blank(5)).mockRejectedValueOnce('stopped');
   const session=new Session();
   await session.begin();
   session.query='secret';
   await session.heartbeat();
   expect(session.view).toBeNull();
   expect(session.error).toBe('stopped');
   expect(session.query).toBe('')
 });
 it('releases the old draft before a different editor is shown',async()=>{
   const session=new Session();
   stub.mockResolvedValueOnce(blank(2)).mockResolvedValueOnce(true).mockResolvedValueOnce(true);
   await session.begin();
   await session.switchTab('csv');
   await session.switchTab('text');
   expect(session.tab).toBe('text');
   expect(stub.mock.calls[1][1]).toMatchObject({id:2,request:{action:'discard'}});
   await session.switchTab('find');
   expect(stub.mock.calls[2][1]).toMatchObject({id:2,request:{action:'discard'}})
 });
 it('does not restore an unrelated sheet after another file changed',async()=>{
   const session=new Session();
   stub.mockResolvedValueOnce(blank(2)).mockRejectedValueOnce('changed').mockResolvedValueOnce(true);
   await session.begin();
   session.view={...blank(2),review:{template:0,period:'2026-03',rows:[],issues:[],totals:null}};
   session.template=0;session.month='2026-03';
   await session.switchTab('csv');
   await session.run('save_copy',{ticket:9});
   expect(stub.mock.calls[2][1]).toMatchObject({request:{action:'end'}});
   expect(session.view).toBeNull();
   expect(session.error).toBe('changed')
 });
 it('invalidates the sum when a source changed before save',async()=>{
   const session=new Session();
   await (async()=>{
     stub.mockResolvedValueOnce(blank(7));
     await session.begin()
   })();
   const old={...blank(7),review:{template:0,period:'2026-03',rows:[],issues:[],totals:{at:'C6',delta:11,kopecks:12,formula:'SUM(C3:C5)'}}};
   const current={...old,review:{...old.review,totals:null,issues:[{file:2,reason:'revision',at:''}]}};
   session.month=old.review.period;session.template=0;session.view=old;
   stub.mockRejectedValueOnce('changed').mockResolvedValueOnce(current);
   await session.save();
   expect(session.result?.totals).toBeNull();
   expect(session.result?.issues[0].file).toBe(2);
   expect(session.saved).toBeNull();
   expect(stub.mock.calls[2][1]).toMatchObject({request:{action:'refresh'}});
 })
})

describe('whole report only',()=>{
 it('uses the new ticket after a fix and never sends a path',async()=>{
   stub.mockResolvedValueOnce(blank(3))
       .mockResolvedValueOnce({ticket:5,deck:{correction:{from:'1',to:'2'}}})
       .mockResolvedValueOnce({ticket:6,deck:{correction:null}})
       .mockResolvedValueOnce({folder:'Mika',reused:false}).mockResolvedValueOnce(true);
   const s=new Session();
   await s.begin();
   await s.switchTab('sheet');
   await s.stageBundle(true);
   await s.publish(false);
   expect(stub).toHaveBeenCalledTimes(2);
   await s.fixBundle();
   await s.publish(false);
   await s.publish(false);
   expect(s.receipt?.folder).toEqual('Mika');
   expect(stub.mock.calls.slice(1).map(c=>(c[1] as {request:unknown}).request)).toEqual([
      {action:'stage_bundle',templates:true},
      {action:'correct_bundle',ticket:5},
      {action:'commit_bundle',ticket:6,another:false}
   ]);
   await s.switchTab('find');
   expect(s.bundle).toBeNull();
   expect(s.receipt).toBeNull();
   expect(stub.mock.calls[4][1]).toMatchObject({request:{action:'discard'}});
 });
 it('keeps a cancelled picker retryable and drops a changed template',async()=>{
   stub.mockResolvedValueOnce(blank(4)).mockResolvedValueOnce({ticket:5,deck:{correction:null}})
      .mockRejectedValueOnce('cancelled').mockRejectedValueOnce('selection_changed').mockResolvedValueOnce(true);
   const s=new Session();
   await s.begin();
   await s.stageBundle(false);
   await s.publish(false);
   expect(s.bundle?.ticket).toEqual(5);
   expect(s.error).toEqual('');
   await s.publish(false);
   expect(s.bundle).toBeNull();
   expect(s.error).toEqual('selection_changed');
   expect(s.view?.id).toBe(4);
   expect(stub.mock.calls[4][1]).toMatchObject({request:{action:'discard'}});
 });
});

describe('a scan review leaves no pending crop',()=>{
 it('discards the scan and its prepared file before switching back to search',async()=>{
   const s=new Session();
   stub.mockResolvedValueOnce(blank(7)).mockRejectedValueOnce('busy');
   await s.begin();
   await s.switchTab('scan');
   await s.switchTab('find');
   expect(s.tab).toBe('scan');
   expect(s.error).toBe('busy');
   stub.mockResolvedValueOnce(true);
   await s.switchTab('find');
   expect(s.tab).toBe('find');
   expect(stub.mock.calls[2][1]).toMatchObject({id:7,request:{action:'discard'}})
 });
 it('does not show a late fragment after a stop or another selection',async()=>{
   const s=new Session();
   let resolve:(result:unknown)=>void=()=>{};
   stub.mockResolvedValueOnce(blank(7)).mockImplementationOnce(()=>new Promise(r=>{resolve=r}))
       .mockResolvedValueOnce(true).mockResolvedValueOnce(blank(8));
   await s.begin();
   await s.switchTab('scan');
   const pending=s.run('scan',{scan:{op:'fragment',review:2,page:1,at:[1,2]}});
   await s.end();
   await s.begin();
   resolve({image:{png:'stale'},proof:6});
   expect(await pending).toBeUndefined();
   expect(s.view?.id).toBe(8);
   expect(s.tab).toBe('find')
 })
});

describe('reviewed scan values reach the PDF editor only after an explicit transfer',()=>{
  it('retains the scan review during transfer and releases it on leaving the editor',async()=>{
    const s=new Session();
    stub.mockResolvedValueOnce(blank(7)).mockResolvedValue(true);
    await s.begin();
    await s.switchTab('scan');
    s.transferScan(91);
    expect(s.tab).toBe('pdf');
    expect(s.scanReview).toBe(91);
    expect(stub).toHaveBeenCalledTimes(1);
    await s.switchTab('find');
    expect(stub.mock.calls[1][1]).toMatchObject({id:7,request:{action:'discard'}});
    expect(s.scanReview).toBeNull();
    await s.switchTab('scan');
    s.transferScan(92);
    await s.end();
    expect(s.scanReview).toBeNull();
  });
  it('does not attach a stale review in another task or a pending operation',async()=>{
    const s=new Session();
    stub.mockResolvedValueOnce(blank(8)).mockResolvedValue(true);
    await s.begin();
    s.transferScan(55);
    expect(s.tab).toBe('find');
    await s.switchTab('scan');
    s.busy=true;
    s.transferScan(55);
    expect(s.tab).toBe('scan');
    expect(s.scanReview).toBeNull();
  });
});

describe('a handoff from a pending PDF to a private removal review',()=>{
  it('drops source search history and spends the handoff only inside this task',async()=>{
    const s=new Session();
    stub.mockResolvedValueOnce(blank(7)).mockResolvedValue(true);
    await s.begin();
    s.removeFromPdf(91,['017']);
    expect(s.tab).toBe('find');
    await s.switchTab('scan');
    s.transferScan(3);
    s.query='private';
    s.removeFromPdf(91,['017','96200']);
    expect(s.tab).toBe('redact');
    expect(s.scanReview).toBeNull();
    expect(s.query).toBe('');
    expect(s.takeRemoval()).toEqual({ticket:91,keep:['017','96200']});
    expect(s.takeRemoval()).toBeNull();
    expect(stub).toHaveBeenCalledTimes(1);
    await s.switchTab('pdf');
    expect(stub.mock.calls[1][1]).toMatchObject({request:{action:'discard'}});
    s.removeFromPdf(92,[]);
    await s.end();
    expect(s.takeRemoval()).toBeNull()
  });
});
