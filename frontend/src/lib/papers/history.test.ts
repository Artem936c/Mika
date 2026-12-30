import {it,expect,afterEach,vi} from 'vitest';
import {invoke} from '@tauri-apps/api/core';
import {History} from './history.svelte';
vi.mock('@tauri-apps/api/core',()=>({invoke:vi.fn()}));
const ipc=vi.mocked(invoke);
const row={id:318,at:1770500152000,version:null,current:true,state:'unknown',extra:false};
const list={rows:[row],messages:0};
afterEach(()=>ipc.mockReset());

it('loading a summary never opens a folder, restores a grant, or writes',async()=>{
  ipc.mockResolvedValueOnce(list);
  const h=new History(false);
  await h.read();
  expect(h.rows[0].state).toBe('unknown');
  expect(h.checked).toBeNull();
  expect(ipc.mock.calls).toEqual([['paper_task',{token:0,id:0,request:{action:'history',messages:false}}]]);
});
it('manual verification is one attempt with no arbitrary path, stale picker cannot mark the next page',async()=>{
  let finish:(ok:boolean)=>void=()=>{};
  ipc.mockResolvedValueOnce(list).mockImplementationOnce(()=>new Promise(r=>{finish=r})).mockResolvedValueOnce(true);
  const h=new History(true);
  await h.read();
  const pending=h.check(318);
  await h.check(318);
  expect(ipc.mock.calls.length).toBe(2);
  expect(ipc.mock.calls[1][1]).toMatchObject({id:0,request:{action:'verify_output',attempt:318}});
  h.close();
  finish(true);
  await pending;
  expect(ipc.mock.calls[2][1]).toMatchObject({request:{action:'end'}});
  expect(h.rows).toEqual([]);
  expect(h.checked).toBeNull();
});
it('changed files never become an accepted result',async()=>{
  const h=new History(false);
  ipc.mockResolvedValueOnce(list).mockResolvedValueOnce(false).mockResolvedValueOnce(list);
  await h.read();
  await h.check(300);
  expect(ipc).toHaveBeenCalledTimes(1);
  await h.check(318);
  expect(h.checked).toEqual({id:318,same:false});
  expect(h.rows[0].state).toBe('unknown');
});
