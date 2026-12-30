import {afterEach,describe,expect,it,vi} from 'vitest';
import {invoke} from '@tauri-apps/api/core';
import type {View} from './paper';
import {Session} from './session.svelte';
import {reportCard} from './report';

vi.mock('@tauri-apps/api/core',()=>({invoke:vi.fn()}));
const call=vi.mocked(invoke);
const sample=():View=>({
 id:10,files:['Template.xlsx','A.xlsx','B.xlsx'].map(name=>({name,kind:'xlsx',bytes:821,version:'d4a5',parts:[],skips:[]})),
 review:{period:'2026-03',template:0,issues:[],rows:[
   {region:'A',date:'02.03.2026',source:'A.xlsx',file:1,kopecks:12340000},
   {region:'B',date:'18.03.2026',source:'B.xlsx',file:2,kopecks:340000}],
   totals:{at:'C5',formula:'SUM(C3:C4)',kopecks:12680000,delta:12000000}},
 replaced:[]
});
async function prepare(){
 const s=new Session();
 call.mockResolvedValueOnce(sample());
 await s.begin();
 s.tab='sheet';
 s.template=0;
 s.month='2026-03';
 return s
}
afterEach(()=>{call.mockReset();vi.useRealTimers()});

describe('shared, revocable report',()=>{
 it('clears an old sum when the selected workbook has changed and retains only one problem',async()=>{
   const s=await prepare();
   const next=sample();
   next.review!.issues=[{file:2,at:'B4',reason:'revision'}];
   next.review!.totals=null;
   call.mockResolvedValueOnce(true).mockRejectedValueOnce('changed').mockResolvedValueOnce(next);
   await s.verifyReport();
   expect(reportCard(s)?.headline?.replace(/\D/g,'')).toBe('126800');
   await s.verifyReport();
   expect(call.mock.calls[3][1]).toMatchObject({request:{action:'refresh'}});
   expect(s.result?.totals).toBeNull();
   expect(JSON.stringify(reportCard(s))).not.toContain('126');
   expect(reportCard(s)?.lines?.join(' ')).toContain('B4');
 });
 it('revokes a pending verification after stop and never reuses it for a new task',async()=>{
   const s=await prepare();
   let deliver:()=>void=()=>{};
   call.mockImplementationOnce(()=>new Promise(r=>{deliver=()=>r(true)})).mockResolvedValueOnce(true);
   const check=s.verifyReport();
   await s.end();
   deliver();
   await check;
   expect(s.view).toBeNull();
   expect(reportCard(s)).toBeNull()
 });
 it('hides stale or blocked totals and drops transient chat details on leaving the task',async()=>{
   vi.useFakeTimers();
   const s=await prepare();
   call.mockResolvedValueOnce(true);
   await s.verifyReport();
   const preview={ticket:5,deck:{correction:{from:'123',to:'234'}}};
   call.mockResolvedValueOnce(preview).mockResolvedValueOnce(true);
   await s.stageBundle(true);
   expect(reportCard(s)?.headline?.replace(/\D/g,'')).not.toBe('126800');
   await s.discard();
   s.pulse(Date.now()+9000);
   expect(reportCard(s)?.headline?.replace(/\D/g,'')).not.toBe('126800');
   s.tab='find';
   expect(reportCard(s)).toBeNull()
 });
 it('requests only a format and the ticket of the saved result',async()=>{
   const s=await prepare();
   call.mockResolvedValueOnce({ticket:7,deck:{correction:null}}).mockResolvedValueOnce({folder:'Checked'})
     .mockResolvedValueOnce(true).mockRejectedValueOnce('output_changed').mockResolvedValueOnce(true);
   await s.stageBundle(false);
   await s.openResult('xlsx');
   expect(call).toHaveBeenCalledTimes(2);
   await s.publish(false);
   await s.openResult('pdf');
   expect(call.mock.calls[3][1]).toMatchObject({request:{action:'open_result',ticket:7,kind:'pdf'}});
   expect(s.opened).toBe('pdf');
   await s.openResult('docx');
   expect(s.receipt).toBeNull();
   expect(s.bundle).toBeNull();
   expect(s.opened).toBeNull();
 });
 it('never leaves a hidden order running when the user closes during a read',async()=>{
   const s=await prepare();
   let done:()=>void=()=>{};
   call.mockImplementationOnce(()=>new Promise(r=>{done=()=>r(true)})).mockResolvedValueOnce(true);
   const check=s.verifyReport();
   await s.end(true);
   done();
   await check;
   expect(call.mock.calls.at(-1)?.[1]).toMatchObject({request:{action:'end'}});
   expect(reportCard(s)).toBeNull();
 });
 it('releases the order after five minutes away from the report',async()=>{
   vi.useFakeTimers();
   const s=await prepare();
   call.mockResolvedValue(true);
   s.leave();
   s.pulse(Date.now()+301_000);
   expect(s.view).toBeNull();
   expect(call.mock.calls.at(-1)?.[1]).toMatchObject({request:{action:'end'}})
 })
});
