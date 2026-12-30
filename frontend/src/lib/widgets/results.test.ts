import { describe, expect, it } from 'vitest';
import { emptyWidget, reduceJob, type WidgetState } from '../widget';
import type { Feed } from '../widgetFeed';
import type { JobView } from '../bgjobs';
import { activeRun, jobLink, selectConfirmedResult, type ResultLink } from './results';
import { inspectReport, issueCell } from '../papers/report';
import type { Session } from '../papers/session.svelte';

const job=(id:number,seq:number,state:JobView['state']='running'):JobView=>({
  id,kind:'av_folder',title:'Private',state,share:state==='done'?100:45,live:false,
  mark:{run:'desk-'+id,seq,updated_ms:seq*1000}
});
function entry(id:number,seq:number,state?:JobView['state']){
  return reduceJob(emptyWidget(),{type:'snapshot',job:job(id,seq,state),now:seq*1000});
}
function feed(...entries:WidgetState[]):Feed{
  return {masked:false,online:true,ready:true,runs:Object.fromEntries(entries.map(s=>[s.job!.id,s]))};
}

describe('widgetResults',()=>{
  it('opens 185, ignores a late success for 184 and keeps the exact run on refresh',()=>{
    const current=entry(185,1);
    const f=feed(current,entry(184,7,'done'));
    expect(activeRun(f)).toBe(current);
    const link=jobLink(f);
    expect(link).toEqual({kind:'job',job:185,run:'desk-185',seq:1});
    expect(selectConfirmedResult(link,jobLink(f),false)).toEqual(link);
    expect(selectConfirmedResult(link,jobLink(feed(entry(185,2))),false)).toBeNull();
    expect(selectConfirmedResult(link,jobLink(feed(entry(186,1))),false)).toBeNull();
    expect(selectConfirmedResult(link,{kind:'job',job:185,run:'reused',seq:1},false)).toBeNull();
  });
  it('does not fall back to another success during a gap or disconnect',()=>{
    const old=entry(184,7,'done');
    const current=entry(185,1);
    const gap=reduceJob(current,{type:'event',job:job(185,3,'done'),now:3000});
    expect(jobLink(feed(old,gap))).toBeNull();
    expect(jobLink(feed(old,reduceJob(current,{type:'offline',now:3000})))).toBeNull();
    const fixed=reduceJob(gap,{type:'snapshot',job:job(185,3,'done'),now:3100});
    expect(jobLink(feed(old,fixed))?.job).toBe(185);
    expect(jobLink({...feed(old,current),masked:true})).toBeNull();
    expect(jobLink({...feed(old,current),ready:false})).toBeNull();
    expect(jobLink({...feed(old,current),online:false})).toBeNull();
  });
  it('does not reuse a selection, skill revision, slot or edited sheet',()=>{
    const sheet={};
    const invalidated:[ResultLink,ResultLink][]=[
      [{kind:'selection',id:'13'},{kind:'selection',id:'14'}],
      [{kind:'command',rule:5,id:3,revision:1},{kind:'command',rule:5,id:3,revision:2}],
      [{kind:'command',rule:5,id:3,revision:1},{kind:'command',rule:7,id:3,revision:1}],
      [{kind:'game',task:4,view:sheet},{kind:'game',task:5,view:sheet}],
      [{kind:'game',task:4,view:sheet},{kind:'game',task:4,view:{}}],
      [{kind:'report',desk:9,review:sheet,ticket:1},{kind:'report',desk:9,review:{},ticket:1}],
      [{kind:'report',desk:9,review:sheet,ticket:1},{kind:'report',desk:9,review:sheet,ticket:2}],
      [{kind:'order',task:12,seq:2},{kind:'order',task:12,seq:3}],
      [{kind:'order',task:12,seq:2},{kind:'game',task:12,view:sheet}]
    ];
    for(const [before,after] of invalidated){
      expect(selectConfirmedResult(before,{...before},false)).toEqual(before);
      expect(selectConfirmedResult(before,after,false)).toBeNull();
      expect(selectConfirmedResult(before,before,true)).toBeNull();
      expect(selectConfirmedResult(before,null,false)).toBeNull();
    }
  });
});


function reportSession(){
  return {
    view:{id:9},tab:'sheet',busy:false,fresh:true,quote:null,
    result:{rows:[{file:2},{file:4}],template:3,totals:{kopecks:29740000},issues:[]},
    verifyReport:async()=>{},
    async open(this:Session,file:number,address:string){
      this.quote={file,locator:'Данные!'+address} as Session['quote'];
    }
  } as unknown as Session;
}
describe('widgetReport',()=>{
  it('opens a validated source, refuses other files, accepts only a known cell for a correction',async()=>{
    const s=reportSession();
    expect(await inspectReport(s,()=>true,{file:2,cell:'C4'})).toBe(true);
    expect(s.quote?.file).toBe(2);
    expect(await inspectReport(s,()=>true,{file:6,cell:'C4'})).toBe(false);
    expect(await inspectReport(s,()=>true,{file:2,cell:'A4'})).toBe(false);
    expect(issueCell('Данные!B4')).toBe('B4');
    for(const name of ['B40','Данные!C4:B4','A1','foo!Z4','Данные!A4!C4'])expect(issueCell(name)).toBeNull();
  });
  it('rechecks before opening, suppressing changes and stop during the wait',async()=>{
    for(const replace of ['changed','stale','hidden','stopped']){
      const s=reportSession();
      let visible=true;
      s.verifyReport=async()=>{
        if(replace==='changed') s.view={...s.view!,id:10};
        if(replace==='stale')s.fresh=false;
        if(replace==='hidden')visible=false;
        if(replace==='stopped')s.view=null;
      };
      expect(await inspectReport(s,()=>visible,{file:2,cell:'C4'})).toBe(false);
      expect(s.quote).toBeNull();
    }
  });
  it('refuses an old quotation if fresh read was not completed',async()=>{
    const s=reportSession();
    s.quote={file:2,locator:'Данные!C4'} as Session['quote'];
    s.open=async()=>{};
    expect(await inspectReport(s,()=>true,{file:2,cell:'C4'})).toBe(false);
  });
});
