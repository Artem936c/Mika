import {describe,it,expect} from 'vitest';
import {countdown, dayReading, type DayView, type Signal} from './day';
const tea:Signal={id:1,title:'Tea',due:3000,paused:null,mode:'timer',repeat:'none',event:null,lead:null,sound:'bell'};
const v:DayView={
  now:2700,daily:true,writing:true,calendar:'fresh',until:'r',buffer:5,
  tasks:[
    {id:1,text:'Report',done:false,after:2,owner:'me',minutes:10,run:null,verified:false,due:null,available:false},
    {id:2,text:'Slides',done:false,after:null,owner:'me',minutes:5,run:null,verified:false,due:null,available:true},
    {id:3,text:'Audio',done:false,after:null,owner:'mika',minutes:null,run:null,verified:false,due:null,available:true},
  ],
  meetings:[{key:'r',title:'Review',location:'Offline',all_day:false,conflict:false,start:3600,end:4200,linkable:true}],
  signals:[tea],fit:[2],checks:[],gaps:[{from:2700,to:3300}],
  notes:[{id:1,title:'Excerpt',body:'comment',quote:'SECRET',version:'a1',latest:'SECRET2',revision:'b2',event:'r',source:'Writer'}],notices:[],
};
describe('Day projections',()=>{
  it('never keeps counting when paused, never goes negative',()=>{
    expect(countdown(tea,2700)).toBe('05:00');
    expect(countdown(tea,6000)).toBe('00:00');
    expect(countdown({...tea,paused:3680},3000)).toBe('1:01:20');
  });
  it('keeps source contents and blocked tasks out of desktop summaries',()=>{
    const day=JSON.stringify(dayReading(v,2700));
    expect(day).toContain('Slides');expect(day).toContain('Review');
    expect(day).not.toMatch(/SECRET|Report|Audio|comment/);
    expect(day).toContain('05:00');
    expect(dayReading({...v,writing:false},2700).notes.status).toBe('unlinked');
    expect(dayReading({...v,calendar:'stale'},2700).today.status).toBe('offline');
    expect(dayReading({...v,daily:false},2700).todos.status).toBe('unlinked');
  });
});
