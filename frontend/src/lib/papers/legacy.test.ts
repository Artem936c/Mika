import {afterEach,describe,it,expect,vi} from 'vitest';
import {invoke} from '@tauri-apps/api/core';
import {Session} from './session.svelte';
import type {View} from './paper';
import {grouped,importTarget,type Check,type LegacyReport} from './legacy';

vi.mock('@tauri-apps/api/core',()=>({invoke:vi.fn()}));
const api=vi.mocked(invoke);
const view=(id:number):View=>({id,review:null,replaced:[],files:[
  {name:'march.ods',kind:'needs_import',bytes:48,version:'v1',skips:['needs_import'],parts:[]}
]});
afterEach(()=>api.mockReset());

describe('a checked import does not restore an old permission',()=>{
  it('offers an explicit conversion only on the selected source',async()=>{
    const s=new Session();
    api.mockResolvedValueOnce(view(7)).mockResolvedValueOnce(true);
    await s.begin();
    expect(s.tab).toBe('legacy');
    expect(api.mock.calls.length).toBe(1);
    await s.switchTab('find');
    expect(api.mock.calls[1][1]).toMatchObject({id:7,request:{action:'discard'}});
    expect(s.tab).toBe('find')
  });
  it('ignores stale offers when the user stopped and reopened',async()=>{
    const s=new Session();
    let resolve:(data:unknown)=>void=()=>{};
    api.mockResolvedValueOnce(view(3)).mockImplementationOnce(()=>new Promise(r=>resolve=r))
      .mockResolvedValueOnce(true).mockResolvedValueOnce(view(5));
    await s.begin();
    const copy=s.run('legacy_copy',{file:0,pdf:false});
    await s.end();
    await s.begin();
    resolve({ticket:123});
    expect(await copy).toBeUndefined();
    expect(s.view?.id).toBe(5);
    expect(api.mock.calls[2][1]).toMatchObject({id:3,request:{action:'end'}})
  });
  it('keeps differences and unchecked items visible even with a positive summary',()=>{
    const check=(kind:Check['kind'],status:Check['status']):Check=>({kind,status,before:2,after:2,at:null});
    const report:LegacyReport={extension:'xlsx',summary:'checked',preview:null,checks:[
      check('sheets','match'),check('layout','unverified'),check('results','different')
    ]};
    expect(grouped(report).summary).toBe('changed');
    expect(grouped(report).different.map(v=>v.kind)).toEqual(['results']);
    expect(grouped(report).unverified.map(v=>v.kind)).toEqual(['layout']);
    expect(grouped({...report,checks:[]}).summary).toBe('incomplete')
  });
  it('does not confuse macro-enabled files with ordinary input',()=>{
    for(const [from,to] of [['doc','docx'],['ODT','docx'],['xls','xlsx'],['ods','xlsx'],['ppt','pptx'],['odp','pptx']]){
      expect(importTarget('source.'+from)).toBe(to)
    }
    for(const ext of ['docm','pptm','xlsm','xlsx','zip'])expect(importTarget('source.'+ext)).toBeNull();
  });
});
