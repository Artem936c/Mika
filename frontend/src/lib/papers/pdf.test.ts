import {describe,it,expect} from 'vitest';
import {range,turnArea,makePlan,unfilled,replaceRange,movePage,type Pick,type Book,type Overlay} from './pdf';

const pick=(file:number,page:number,turn=0):Pick=>({file,page,turn});
const widget=(page:number)=>({page,area:[50,150,250,80] as [number,number,number,number]});
function source(file:number):Book{
  return {file,pages:[],pictures:[],cells:[],fields:[
    {name:'Code',kind:'text',readonly:false,required:true,limit:120,value:'017',options:[],widgets:[widget(1)],cell:0},
    {name:'Zone',kind:'radio',readonly:false,required:true,limit:120,value:'Off',options:[{value:'A',label:'Area'}],widgets:[widget(2)]}
  ]};
}

describe('a PDF selection is an ordered list of picked page numbers',()=>{
  it('expands explicit ranges in user order and rejects omitted or duplicate page numbers',()=>{
    expect(range('3, 1–2',3)).toEqual([3,1,2]);
    expect(range(' 2 - 4 ',4)).toEqual([2,3,4]);
    for(const bad of ['', '1,','-1','1-9','3,2-3','3-1','1.5','0','1e1','2 1','1-100000000']){
      expect(range(bad,4)).toBeNull();
    }
  });
  it('changes only one file range, preserving rotations and other file positions',()=>{
    const pages=[pick(0,1),pick(0,2,90),pick(1,1)];
    const selected=replaceRange(pages,0,[3,2]);
    expect(selected).toEqual([pick(0,3),pick(0,2,90),pick(1,1)]);
    expect(movePage(selected,2,1)).toEqual([pick(0,3),pick(1,1),pick(0,2,90)]);
    expect(pages[0]).toEqual(pick(0,1));
  });
  it('maps a widget box into its exact displayed orientation',()=>{
    const box:[number,number,number,number]=[70,112,95,230];
    expect(turnArea(box,90)).toEqual([658,70,230,95]);
    expect(turnArea(turnArea(box,270),90)).toEqual(box);
    expect(turnArea(turnArea(box,180),180)).toEqual(box);
  });
  it('leaves unresolved fields and source links attached to their page even during splits',()=>{
    const books={1:source(1)};
    const pages=[pick(2,3,90),pick(1,1),pick(1,2)];
    const overlays:Overlay[]=[{file:2,page:3,area:[15,120,240,60],size:14,value:'96200',cell:1}];
    expect(unfilled(books,pages)).toEqual([2]);
    expect(unfilled(books,pages.slice(0,2))).toEqual([]);
    const whole=makePlan(books,pages,overlays);
    expect(whole.plan.pages).toEqual(pages);
    expect(whole.plan.entries[0]).toEqual({file:1,field:0,value:'017'});
    expect(whole.links).toEqual([{overlay:false,index:0,cell:0},{overlay:true,index:0,cell:1}]);
    const one=makePlan(books,[pages[0]],overlays);
    expect(one.plan.entries).toEqual([]);
    expect(one.links).toEqual([{overlay:true,index:0,cell:1}]);
    expect(one.plan.overlays[0]).not.toHaveProperty('cell');
  });
});
