import {afterEach,describe,it,expect,vi} from 'vitest';
import {invoke} from '@tauri-apps/api/core';
import {EditorSession, facts, type Snapshot, type Candidate} from './editor.svelte';
vi.mock('@tauri-apps/api/core',()=>({invoke:vi.fn()}));
const api=vi.mocked(invoke);
afterEach(()=>api.mockReset());
const rows:Candidate[]=[0,1].map(slot=>({slot,app:'word',release:'16.0.1.2',title:'Offer.docx',bounds:[slot*640,0,640,500],issue:null}));
const ready:Snapshot={
 revision:1,stage:'ready',place:{kind:'paragraph',paragraph:2},range:{start:17,end:31},before:'5 working days',
 after:null,current:null,prefix:'2.1 ',suffix:'.',modified:'yes',autosave:'unknown',rebased:false,
 undo:false,conflict:null,reason:null,focus_changed:false
};
const review:Snapshot={...ready,stage:'review',revision:2,after:'10 calendar days'};
async function setup(){
 const editor=new EditorSession();
 api.mockResolvedValueOnce(rows).mockResolvedValueOnce(ready);
 await editor.list();
 await editor.choose(1);
 return editor
}

describe('one explicitly chosen open editor',()=>{
 it('distinguishes equal window names without sending paths, handles or replacement strings on commit',async()=>{
   const editor=await setup();
   expect(editor.chosen?.slot).toBe(1);
   expect(api.mock.calls[1][1]).toMatchObject({request:{action:'choose',slot:1}});
   api.mockResolvedValueOnce(review).mockResolvedValueOnce({...review,revision:3,stage:'applied'});
   await editor.preview('10 calendar days');
   expect(editor.canInsert).toBe(false);
   await editor.insert();
   expect(api).toHaveBeenCalledTimes(3);
   editor.consent=true;
   await editor.insert();
   expect(api.mock.calls[3][1]).toEqual({token:expect.any(Number),request:{action:'step',revision:2,step:{kind:'insert',accept_autosave:true}}});
   expect(editor.snapshot?.stage).toBe('applied');
   expect(editor.consent).toBe(false);
   await editor.insert();
   expect(api).toHaveBeenCalledTimes(4)
 });
 it('rechecks a manual pause and asks for fresh autosave consent before any further change',async()=>{
   const editor=await setup();
   api.mockResolvedValueOnce(review).mockResolvedValueOnce({...review,revision:3,stage:'paused'})
    .mockResolvedValueOnce({...review,revision:4,rebased:true});
   await editor.preview('10 calendar days');
   editor.consent=true;
   await editor.insert();
   expect(editor.snapshot?.stage).toBe('paused');
   await editor.insert();
   expect(api).toHaveBeenCalledTimes(4);
   await editor.step({kind:'continue'});
   expect(editor.canInsert).toBe(false);
   expect(editor.snapshot?.rebased).toBe(true)
 });
 it('never retries an unverified operation and clears fragments on revocation',async()=>{
   const editor=await setup();
   api.mockResolvedValueOnce({...review,autosave:'no'}).mockResolvedValueOnce({...review,revision:3,stage:'unverified'})
      .mockRejectedValueOnce('stopped').mockResolvedValue(true);
   await editor.preview('10 calendar days');
   await editor.insert();
   expect(editor.snapshot?.stage).toBe('unverified');
   await editor.insert();
   expect(api).toHaveBeenCalledTimes(4);
   await editor.keep();
   expect(editor.snapshot).toBeNull();
   expect(editor.chosen).toBeNull();
   expect(editor.choices).toBeNull();
   expect(editor.error).toBe('stopped');
 });
 it('ignores a late readback from an ended review',async()=>{
   const editor=await setup();
   let complete:(result:Snapshot)=>void=()=>{};
   api.mockImplementationOnce(()=>new Promise(resolve=>complete=resolve)).mockResolvedValueOnce(true).mockResolvedValueOnce(rows);
   const old=editor.preview('10 calendar days');
   await editor.close();
   await editor.list();
   complete(review);
   await old;
   expect(editor.snapshot).toBeNull();
   expect(editor.chosen).toBeNull();
   expect(editor.choices).toEqual(rows)
 });
 it('saves a named native fragment even when applying the edit is unsafe',async()=>{
   const editor=await setup();
   api.mockResolvedValueOnce({...review,stage:'conflict',current:'3 days'}).mockResolvedValueOnce({name:'proof.txt',bytes:24});
   await editor.preview('10 calendar days');
   await editor.save('proposal');
   expect(api.mock.calls[3][1]).toMatchObject({request:{action:'save',revision:2,fragment:'proposal'}});
   expect(editor.saved?.name).toBe('proof.txt');
   expect(editor.canInsert).toBe(false);
 });
 it('does not start a file save while paused or pending readback',async()=>{
   for(const stage of ['paused','unverified'] as const) {
     const editor=await setup();
     api.mockResolvedValueOnce({...review,stage});
     await editor.preview('for review');
     api.mockClear();
     await editor.save('proposal');
     await editor.save('before');
     expect(api).not.toHaveBeenCalled()
   }
 });
 it('keeps separate signs, digit groups and calendar dates visible in a proposal',()=>{
   const diff=facts('96 200 ₽ on 15.02.2027 and −5%','98 200 ₽ on 2027-02-18 and 5%');
   expect(diff).toEqual([
     {kind:'numbers',before:'96 200 · −5%',after:'98 200 · 5%'},
     {kind:'dates',before:'15.02.2027',after:'2027-02-18'}
   ]);
   expect(facts('Pay 100 on 10/04/2026','Send 100 on 10/04/2026')).toEqual([])
 });
});
