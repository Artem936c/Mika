import {it,expect} from 'vitest';
import {groupRows,compact,freshRow,type Overview,type Message} from './inbox';
const row=(id:number,group:number,open=true):Message=>({id,group,slot:id===11?2:1,at:100+id,author:'SECRET@hidden',subject:'PRIVATE',text:'REL-24?',
  reason:'question',outgoing:false,can_reply:true,open,resolved:false,answered:!open,outcome:null});
const v:Overview={revision:21,draft:{ticket:19,id:11,text:'REPLY'},links:[],feeds:[
  {slot:1,provider:'telegram',account:'owner',label:'SECRET',state:'ready',sampled:145,partial:false,group:false},
  {slot:2,provider:'outlook',account:'owner',label:'PRIVATE',state:'ready',sampled:144,partial:false,group:false}],
  rows:[row(12,12,false),row(11,10),row(10,10),row(9,9)]};
it('groups only verified pairs and keeps both originals openable',()=>{
  expect(groupRows(v,true).map(g=>g.map(r=>r.id))).toEqual([[11,10],[9]]);
  expect(groupRows(v,false)).toHaveLength(3);
  expect(groupRows({...v,feeds:[v.feeds[0]]},true).flat().map(r=>r.id)).toEqual([10,9]);
});
it('pins only counts, and clears every derivative when a source vanishes',()=>{
  expect(JSON.stringify(compact(v))).not.toMatch(/SECRET|PRIVATE|REPLY|REL-24|owner/);
  expect(freshRow(v,11)?.id).toBe(11);
  const current={...v,feeds:[v.feeds[0]]};
  expect(freshRow(current,11)).toBeNull();
  expect(freshRow({...v,feeds:[]},10)).toBeNull();
  expect(freshRow(null,10)).toBeNull();
});
