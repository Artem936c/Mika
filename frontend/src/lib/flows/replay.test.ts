import {expect,it} from 'vitest';
import {prepare,positions,decide} from './replay';
import {fromDemo} from './create';
import type {WindowPick} from './demo';
const f=()=>fromDemo([
  {slot:1,role:'item',action:'choose',target:'month',effect:'selection'},
  {slot:2,role:'edit',action:'fill',target:'file_name',effect:'parameter'},
  {slot:2,role:'checkbox',action:'toggle',target:'filter',effect:'state'},
]);
const options:WindowPick[]=[{token:12,process:'a.exe',title:'А'},{token:14,process:'b.exe',title:'Б'}];
it('keeps only native tokens and explicit values, rejecting duplicate grants, stale choices and implicit toggles',()=>{
  const entries={p1:'12',p2:'3',p3:'14',p4:'Апрель.xlsx',s3:'off',stray:'secret'};
  expect(prepare(f(),options,entries)).toEqual({windows:{p1:12,p3:14},inputs:{p2:'3',p4:'Апрель.xlsx',s3:'off'}});
  for(const diff of [{p1:'14'},{p1:'13'},{s3:''},{s3:'maybe'},{p4:'  '},{p2:'0'},{p2:'March'},{p2:'04'}]){
    expect(prepare(f(),options,{...entries,...diff})).toBeNull();
  }
});
it('draws a relative diagram across negative coordinates without making them executable',()=>{
  const choices=[{region:[-1920,-44,40,62],number:1,remember:false},{region:[-200,-44,40,62],number:2,remember:true}];
  const [a,b]=positions(choices);
  expect(a.x).toBeLessThan(b.x);
  expect(a.y).toBe(b.y);
  expect(a.x).toBeGreaterThan(0); expect(b.x).toBeLessThan(100);
  expect(positions(choices.slice(0,1))[0].x).toBe(50);
  expect(decide(choices,1,true)).toBeNull();
  expect(decide(choices,2,false)).toEqual({kind:'choose',number:2,remember:false});
  expect(decide(choices,2,true)).toEqual({kind:'choose',number:2,remember:true});
  expect(decide(choices,3,true)).toBeNull();
});
