import {afterEach,describe,expect,it,vi} from 'vitest';
import {invoke} from '@tauri-apps/api/core';
import {Session} from './session.svelte';
import type {Coverage} from './paper';
import {eligible,others,result,type Difference} from './versions';
vi.mock('@tauri-apps/api/core',()=>({invoke:vi.fn()}));
const api=vi.mocked(invoke);
afterEach(()=>api.mockReset());
const source=(name:string,version:string|null='abc123'):Coverage=>({name,kind:name.split('.').at(-1)!,bytes:10,version,parts:[],skips:[]});
const files=[source('offer.docx'),source('offer.docx','b123'),source('book.xlsx'),source('draft.txt'),source('copy.TXT'),source('other.docx',null),source('x.md')];
const normal={bold:null,italic:null,underline:null,half_points:null};
const items:Difference[]=[
 {index:2,previous:'Agreement',kind:'text',before:'5 working days',after:'10 calendar days',numbers:{before:['5'],after:['10']},dates:null},
 {index:2,previous:'Agreement',kind:'style',words:'5 working days',before:normal,after:{...normal,bold:true}},
 {index:4,previous:'Payment',kind:'text',before:'96 200',after:'98 200',numbers:{before:['96 200'],after:['98 200']},dates:null},
];
describe('comparing two selected local versions',()=>{
 it('keeps duplicate names addressable by position and excludes incomplete pairs',()=>{
  expect(eligible(files)).toEqual([0,1,3,4]);
  expect(others(files,1)).toEqual([0]);
  expect(others(files,3)).toEqual([4]);
  expect(others(files,2)).toEqual([]);
  expect(eligible(files.slice(1,4))).toEqual([]);
 });
 it('accepts a term without changing the amount or its style',()=>{
  expect(result(items,[0]).map(x=>x.value)).toEqual(['10 calendar days',normal,'96 200']);
  expect(result(items,[1]).map(x=>x.value)).toEqual(['5 working days',{...normal,bold:true},'96 200']);
  expect(result(items,[1,0]).map(x=>x.accepted)).toEqual([true,true,false]);
 });
 it('sends only native choices and removes a stale review immediately',async()=>{
  const s=new Session();
  api.mockResolvedValueOnce({id:1,files,review:null,replaced:[]})
    .mockResolvedValueOnce({review:17,changes:{items}}).mockRejectedValueOnce('changed').mockResolvedValueOnce(true);
  await s.begin();
  await s.switchTab('compare');
  const review=await s.run<{review:number}>('compare',{base:0,other:1});
  await s.run('compare_copy',{review:review?.review,take:[0]});
  expect(api.mock.calls[2][1]).toMatchObject({id:1,request:{action:'compare_copy',review:17,take:[0]}});
  expect(s.view).toBeNull();
  expect(s.error).toBe('changed')
 });
});
