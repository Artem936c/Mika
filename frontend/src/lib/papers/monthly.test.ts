import {afterEach,describe,expect,it,vi} from 'vitest';
import {invoke} from '@tauri-apps/api/core';
import {Session} from './session.svelte';
import type {View} from './paper';

vi.mock('@tauri-apps/api/core',()=>({invoke:vi.fn()}));
const stub=vi.mocked(invoke);
const version={id:41,revision:2};
const path={check:'s1',report:'s2',ask:'s5',present:'s4',save:'s3',month:'p1',documents:{
  files:'p2',period:'p1',folder:'p3',roles:['template','regions','destination'],
  outputs:['xlsx','docx','pptx','pdf'],columns:{region:'A4',date:'B4',amount:'C4'},
  checks:['revisions','period','unique_regions','layout','totals','readback']
}};
const run={name:'Month',period:'2026-03',path,version};
const pick=(id:number):View=>({id,files:['template','north','center'].map(name=>({
  name:name+'.xlsx',version:'a'+id,kind:'xlsx',bytes:3140,parts:[],skips:[]
})),review:null,replaced:[]});

afterEach(()=>stub.mockReset());

describe('an explicit monthly run',()=>{
 it('restarts from the new picker, without a folder, quote, previous result or old template slot',async()=>{
  const s=new Session();
  stub.mockResolvedValueOnce({desk:pick(31),run}).mockResolvedValueOnce(true)
    .mockResolvedValueOnce({desk:pick(32),run:{...run,period:'2026-04'}});
  expect(await s.launch(version,'2026-03')).toBe(true);
  s.template=1;
  s.query='last';
  s.receipt={folder:'private',reused:false,kopecks:1,delta:1};
  s.quote={file:0,piece:0,locator:'A4',text:'private',before:false,after:false,partial:false};
  expect(await s.launch(version,'2026-04')).toBe(false);
  await s.end(true);
  expect(await s.launch(version,'2026-04')).toBe(true);
  expect(s.view?.id).toBe(32);
  expect(s.template).toBe(-1);
  expect(s.result).toBeNull();
  expect(s.quote).toBeNull();
  expect(s.receipt).toBeNull();
  expect(s.month).toBe('2026-04');
  expect(s.command?.version).toEqual(version);
  const [first,second]=[stub.mock.calls[0][1],stub.mock.calls[2][1]] as {token:number;id:number;request:unknown}[];
  expect(second.token).not.toBe(first.token);
  expect(second.id).toBe(0);
  expect(second.request).toEqual({action:'begin_command',version,period:'2026-04'});
 });
 it.each([
  {desk:pick(12),run:{...run,period:'2026-04'}},
  {desk:pick(12),run:{...run,version:{...version,revision:1}}},
  {desk:pick(12),run:{...run,path:{...path,documents:{...path.documents,checks:[]}}}},
  {desk:{...pick(12),files:[]},run},
  {desk:{...pick(12),review:{period:'2026-03'}},run}
 ])('expires a stale response before revealing any files',async unexpected=>{
  const s=new Session();
  stub.mockResolvedValueOnce(unexpected).mockResolvedValueOnce(true);
  expect(await s.launch(version,run.period)).toBe(false);
  expect(s.command).toBeNull();
  expect(s.view).toBeNull();
  expect(s.error).toBe('stale');
  expect(stub.mock.calls[1][1]).toMatchObject({request:{action:'end'}});
 });
 it('discards the response when a picker returns after a stop',async()=>{
  const s=new Session();
  let reply=(_:unknown)=>{};
  stub.mockImplementationOnce(()=>new Promise(r=>{reply=r})).mockResolvedValueOnce(true);
  const task=s.launch(version,run.period);
  await s.end();
  reply({desk:pick(31),run});
  expect(await task).toBe(false);
  expect(s.view).toBeNull();
  expect(s.command).toBeNull();
 });
});
