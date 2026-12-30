import {afterEach,describe,it,expect,vi} from 'vitest';
import {invoke} from '@tauri-apps/api/core';
import {Session} from './session.svelte';
import {practice,card,elapsed} from './game';

vi.mock('@tauri-apps/api/core',()=>({invoke:vi.fn()}));
const stub=vi.mocked(invoke);
const view=(task:number)=>({task,screen:false,seen:null,hint:null,offer:null,saved:null,windows:null});
afterEach(()=>stub.mockReset());

describe('playthrough',()=>{
 it('keeps a draft on a switch until the user saves or discards it',async()=>{
  const session=new Session();
  stub.mockResolvedValueOnce(view(1)).mockResolvedValueOnce(view(2));
  await session.start(practice('1'));
  session.draft.text='remember the first';
  expect(session.dirty).toBe(true);
  await session.start(practice('2'));
  expect(stub.mock.calls.length).toBe(1);
  expect(session.leaving).toBeTruthy();
  expect(session.draft.text).toBe('remember the first');
  await session.continueWith('discard');
  expect(stub.mock.calls.length).toBe(2);
  expect(session.active?.key.slot).toBe('2');
  expect(session.draft.text).toBe('');
  expect(session.dirty).toBe(false);
  expect(JSON.stringify(card(session))).not.toContain('remember');
 });
 it('drops late replies on a call or after stop',async()=>{
  const session=new Session();
  let finish:(v:unknown)=>void=()=>{};
  stub.mockResolvedValueOnce(view(8)).mockImplementationOnce(()=>new Promise(r=>{finish=r})).mockResolvedValueOnce(view(0));
  await session.start(practice('1'));
  const pending=session.act('hint',{depth:'nudge'});
  session.hide();
  expect(session.active).toBeNull();
  finish({...view(8),hint:{cue:'map',depth:'nudge',origin:'note'}});
  await pending;
  expect(session.view).toBeNull();
  expect(card(session)).toBeNull();
 });
 it('never reuses a voice event or screen answer from another task',async()=>{
  const session=new Session();
  stub.mockResolvedValueOnce(view(7)).mockRejectedValueOnce('stopped').mockResolvedValueOnce(view(0));
  await session.start(practice('2'));
  await session.prompt(6,'hint');
  await session.prompt(null,'next');
  expect(stub.mock.calls.length).toBe(1);
  await session.prompt(7,'hint');
  expect(session.view).toBeNull();
  expect(session.active).toBeNull();
 });
 it('renders the timer in hours and minutes and projects only saved data',async()=>{
  const session=new Session();
  expect(elapsed(3603000)).toBe('01:00:03');
  stub.mockResolvedValueOnce({...view(1),saved:{stamp:5,notes:{text:'saved',cue:'door',goal:'shore'}}});
  await session.start(practice('1'));
  session.draft.text='not for widget';
  const data=JSON.stringify(card(session));
  expect(data).toContain('saved');
  expect(data).not.toContain('not for widget');
 });
})
