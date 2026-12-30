import {describe,expect,it} from 'vitest';
import {phrases,rectangle,canVerify,controls,type Proposal} from './redact';
describe('review of information marked for removal',()=>{
  it('keeps leading zeroes and a complete phone number on one line',()=>{
    expect(phrases(' 017\r\n +7 (000) 123-45-67 \n\n 96 200 ')).toEqual(['017','+7 (000) 123-45-67','96 200']);
    expect(phrases('  ')).toEqual([]);
    expect(phrases('secret\nsecret')).toBeNull();
    expect(phrases('bad\u202evalue')).toBeNull();
    expect(phrases('a'.repeat(257))).toBeNull();
    expect(phrases('1\n2\n3\n4\n5\n6\n7\n8\n9')).toBeNull()
  });
  it('rounds manual rectangles outwards regardless of drag direction or zoom',()=>{
    const box={left:100,top:45,width:600,height:800};
    expect(rectangle([160.2,805.5],[401,207],box)).toEqual([100,202,402,749]);
    expect(rectangle([702,920],[70,0],box)).toEqual([0,0,1000,1000]);
    expect(rectangle([150,50],[150,60],box)).toBeNull();
    expect(rectangle([20,50],[28,90],box)).toBeNull();
    expect(rectangle([130,50],[204,96],{...box,width:0})).toBeNull()
  });
  it('requires every page and a manual region for an unlocated phrase',()=>{
    const one={width:600,height:800,field:true,text:false,image:true,uncertain:false,areas:[{x:60,y:72,w:80,h:30}]};
    const plan:Proposal={id:32,pages:[one,one],missing:[1]};
    expect(canVerify(plan,[true,true],[])).toBe(false);
    expect(canVerify(plan,[true,true],[{page:2,target:0,area:[20,40,140,58]}])).toBe(false);
    expect(canVerify(plan,[true,false],[{page:2,target:1,area:[20,40,140,58]}])).toBe(false);
    expect(canVerify(plan,[true,true],[{page:2,target:1,area:[20,40,140,58]}])).toBe(true);
    expect(canVerify(plan,[true,true],[{page:3,target:1,area:[20,40,140,58]}])).toBe(false);
    expect(canVerify(plan,[true,true],[{page:1,target:1,area:[20,40,1000,58]}])).toBe(false);
    expect(canVerify({...plan,missing:[]},[true,true],[])).toBe(true)
  });
  it('proposes only approved numeric values as checks for a handoff',()=>{
    const item={file:0,page:2,row:3,column:1,compact:null,value:'017'};
    expect(controls([item,{...item,value:'96 200',compact:'96200'},item,{...item,value:'contact'}])).toEqual(['017','96200'])
  })
});
