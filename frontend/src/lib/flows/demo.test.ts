import {describe,it,expect} from 'vitest';
import {decode,accept,planDemo,hasSession} from './demo';

const first={slot:1,role:'button',action:'press',target:'open',effect:'dialog'};
const edit={slot:2,role:'edit',action:'fill',target:'file_name',effect:'parameter'};
const unmarked={slot:1,role:'item',action:'choose',target:'unknown',effect:'selection'};
const record={task:20,revision:4,status:'watching',active:2,repeat:null,steps:[first,edit,unmarked]};
describe('passive demonstrations',()=>{
  it('only accepts known steps and drops any extra input from an event or an old picker',()=>{
    const v=decode({...record,title:'SECRET',steps:[first,{...edit,typed:'NEVER',handle:9},unmarked]});
    expect(v).toEqual(record);
    expect(decode({...record,steps:[{...edit,action:'paste and run'}]})).toBeNull();
    expect(decode({...record,steps:[{...first,slot:0}]})).toBeNull();
    expect(decode({...record,repeat:3})).toBeNull();
    expect(decode({...record,active:9})).toBeNull();
    expect(decode({...record,steps:Array(121).fill(first)})).toBeNull();
    expect(decode({...record,steps:[{...first,target:'save;open'}]})).toBeNull();
  });
  it('rejects a stale response, a replaced order and any revival after Esc',()=>{
    const old=decode(record)!;
    const next=decode({...record,status:'stopped',active:null})!;
    expect(hasSession(old)).toBe(true);
    expect(accept(old,next)).toBe(true);
    expect(accept(next,old)).toBe(false);
    expect(accept(old,{...old,revision:1})).toBe(false);
    expect(accept(old,{...old,task:21})).toBe(false);
  });
  it('isolates a correction and never stores window IDs, entered values or original positions in the outline',()=>{
    const v=decode(record)!;
    const p=planDemo(v,[0]);
    expect(p.steps.map(s=>s.slot)).toEqual([2,1]);
    expect(p.unclear).toEqual([1]);
    expect(p.parameters).toEqual([0]);
    expect(v.steps).toHaveLength(3);
    expect(JSON.stringify(p)).not.toMatch(/revision|task|handle|typed|value|SECRET/);
  });
});
