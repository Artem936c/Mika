import { describe, expect, it } from 'vitest';
import { reduceJob, emptyWidget, jobTick, journalFor, widgetVisible, widgetStatus, pointStatus, readTrail, type JobEvent } from './widget';
import { fromJobs, reduceChat } from './chat';
import { newestJob, parseJob, reduceJobsSeen, type JobState } from './bgjobs';

const run = (id:number, seq:number, state:JobState = 'running', passed = 47, failed = 0) => ({
  id,kind:'av_folder',title:'Собрать отчёт · скрытая папка',state,share:passed===48?100:97,live:false,
  note:'SECRET.mov',
  mark:{run:'app-9-'+id, seq, updated_ms:seq*1000, counts:{passed,failed,total:48}},
});
const tick = (id:number,seq:number,state:JobState = 'running',p=47,f=0):Extract<JobEvent,{job:unknown}> => ({
  type:'event',job:run(id,seq,state,p,f),now:seq*1000,
});

describe('widget', () => {
  it('never labels a journal entry as successful when the counts contradict it', () => {
    expect(pointStatus('done',{passed:47,failed:1,total:48})).toBe('partial');
    expect(pointStatus('done',{passed:47,failed:0,total:48})).toBe('incomplete');
    expect(pointStatus('done',{passed:0,failed:48,total:48})).toBe('failed');
    expect(pointStatus('done',{passed:48,failed:0,total:48})).toBe('done');
  });
  it('keeps the latest complete run, shows the exact journal and never jumps back to an older failure', () => {
    let s=reduceJob(emptyWidget(),tick(11,1));
    expect(s.job?.mark?.counts?.passed).toBe(47);
    expect(widgetStatus(s)).toBe('running');
    s=reduceJob(s,tick(12,1));
    s=reduceJob(s,tick(12,2,'done',48));
    expect(s.job?.mark?.counts?.passed).toBe(48);
    expect(widgetStatus(s)).toBe('done');
    expect(journalFor(s)).toEqual({id:12,run:'app-9-12'});
    expect(reduceJob(s,tick(11,8,'failed',47,1))).toBe(s);
    expect(reduceJob(s,tick(12,1,'failed',47,1))).toBe(s);
    expect(reduceJob(s,tick(12,3,'running'))).toBe(s);
    expect(reduceJob(s,{...tick(12,4),job:{...run(12,4),mark:{...run(12,4).mark,run:'other'}}})).toBe(s);
    const partial=reduceJob(s,tick(13,1,'done',47,1));
    expect(widgetStatus(partial)).toBe('partial');
    expect(widgetStatus(reduceJob(s,tick(13,1,'done',47,0)))).toBe('incomplete');
  });

  it('reconciles a gap with an authoritative snapshot and fails closed on a stale one', () => {
    const start=reduceJob(emptyWidget(),tick(1,1));
    const hole=reduceJob(start,tick(1,4,'done',48));
    expect(hole.resync).toBe(true);
    expect(widgetStatus(hole)).toBe('unknown');
    expect(reduceJob(hole,{type:'snapshot',job:run(1,2),now:7000})).toBe(hole);
    const final=reduceJob(hole,{type:'snapshot',job:run(1,4,'done',48),now:8000});
    expect(final.resync).toBe(false);
    expect(widgetStatus(final)).toBe('done');
    const offline=reduceJob(start,{type:'offline',now:8100});
    expect(offline.lastContact).toBe(1000);
    expect(widgetStatus(offline)).toBe('unknown');
    expect(journalFor(offline)).toEqual({id:1,run:'app-9-1'});
    expect(widgetStatus(reduceJob(offline,{type:'snapshot',job:run(1,1),now:9200}))).toBe('running');
    expect(widgetStatus(reduceJob(start,{type:'expired',now:16000}))).toBe('unknown');
    expect(widgetStatus(reduceJob(start,{type:'expired',now:2000}))).toBe('running');
    expect(widgetStatus(reduceJob(start,{type:'gone',now:8000}))).toBe('unavailable');
  });

  it('does not expose job content after hiding, switching profile, or losing contact', () => {
    const s=reduceJob(emptyWidget(),tick(1,1));
    expect(widgetVisible(s,false,true)).toBeNull();
    expect(widgetVisible(s,true,false)).toBeNull();
    expect(widgetVisible(s,false,false)?.title).toMatch(/отчёт/);
    expect(widgetVisible(reduceJob(s,{type:'offline',now:9200}),false,false)).toBeNull();
    expect(widgetStatus(s)).toBe('running');
    expect(journalFor(emptyWidget())).toBeNull();
  });

  it('uses the same ordering in a chat card, a reconnect snapshot, and the event cache', () => {
    const fresh=run(8,5,'done',48), old=run(8,4,'failed',47,1);
    const event={type:'bg_job_updated',job:old};
    const seen=reduceJobsSeen({}, { ...event,job:fresh});
    expect(reduceJobsSeen(seen,event)).toBe(seen);
    expect(newestJob(fresh,{8:old})).toBe(fresh);
    const items=fromJobs([fresh]);
    expect(reduceChat(items,event)).toEqual(items);
    expect(reduceChat(items,{...event,job:{...old,mark:{...old.mark,run:'previous'}}})).toEqual(items);
    expect(jobTick({type:'other',job:fresh},100)).toBeNull();
    expect(jobTick(event,120)).toEqual({type:'event',job:old,now:120});
    expect(parseJob({...fresh,mark:{...fresh.mark,seq:0}})).toBeNull();
    expect(parseJob({...fresh,mark:{...fresh.mark,counts:{passed:48,failed:1,total:48}}})).toBeNull();
    expect(parseJob({...fresh,mark:{...fresh.mark,run:'wrong/run'}})).toBeNull();
  });

  it('rejects another log, mixed attempts and unordered rows', () => {
    const key={id:8,run:'app-9-8'};
    const point=(seq:number)=>({seq,updated_ms:seq*1000,state:'running',share:55});
    const trail={...key,omitted:0,points:[point(1),point(2)]};
    expect(readTrail(trail,key)).toEqual(trail);
    for(const other of [{...key,id:7},{...key,run:'old'}]) expect(readTrail(trail,other)).toBeNull();
    expect(readTrail({...trail,points:[point(2),point(1)]},key)).toBeNull();
    expect(readTrail({...trail,points:[point(1),{...point(2),share:102}]},key)).toBeNull();
    expect(JSON.stringify(readTrail({...trail,title:'PRIVATE',points:[{...point(1),note:'PRIVATE'}]},key))).not.toContain('PRIVATE');
  });
});

import { JobFeed } from './widgetFeed';
import { vi } from 'vitest';

describe('widget feed', () => {
  it('shows missing once then releases runs removed from the board', async () => {
    let jobs=[run(7,1)];
    const feed=new JobFeed(async()=>({quiet:false,jobs}));
    const stop=feed.start();
    await vi.waitFor(()=>expect(feed.value.runs[7]).toBeTruthy());
    jobs=[];
    await feed.refresh();
    expect(widgetStatus(feed.value.runs[7])).toBe('unavailable');
    await feed.refresh();
    expect(feed.value.runs).toEqual({});
    stop();
  });
  it('requests one fresh snapshot for a burst of gaps and discards delayed replies from the previous connection', async () => {
    const resolvers:((value:unknown)=>void)[] = [];
    const fn=vi.fn(()=>new Promise<unknown>(resolve=>resolvers.push(resolve)));
    const feed=new JobFeed(fn,()=>2000);
    const stop=feed.start();
    expect(fn).toHaveBeenCalledTimes(1);
    resolvers.shift()!({quiet:false,jobs:[run(1,1)]});
    await vi.waitFor(()=>expect(feed.value.runs[1]?.job?.mark?.seq).toBe(1));
    expect(feed.event({type:'bg_job_updated',job:run(1,3)})).toBe(true);
    expect(feed.event({type:'bg_job_updated',job:run(1,5,'done',48)})).toBe(true);
    expect(fn).toHaveBeenCalledTimes(2);
    expect(widgetStatus(feed.value.runs[1])).toBe('unknown');
    resolvers.shift()!({quiet:false,jobs:[run(1,4)]});
    await vi.waitFor(()=>expect(fn).toHaveBeenCalledTimes(3));
    resolvers.shift()!({quiet:false,jobs:[run(1,5,'done',48)]});
    await vi.waitFor(()=>expect(widgetStatus(feed.value.runs[1])).toBe('done'));
    expect(feed.event({type:'bg_job_updated',job:run(1,2,'failed')})).toBe(false);
    expect(widgetStatus(feed.value.runs[1])).toBe('done');
    feed.refresh();
    stop();
    resolvers.shift()!({quiet:false,jobs:[run(3,1)]});
    await Promise.resolve();
    expect(feed.value.runs).toEqual({});
  });
  it('makes lost contact visible, restores old jobs and erases sensitive values before a call', async () => {
    let problem=false, quiet=false;
    const feed=new JobFeed(async()=>{
      if (problem) throw Error('disconnected');
      return {quiet,jobs:[run(1,1)]};
    });
    const stop=feed.start();
    await vi.waitFor(()=>expect(feed.value.runs[1]).toBeTruthy());
    problem=true;
    await feed.refresh();
    expect(widgetStatus(feed.value.runs[1])).toBe('unknown');
    problem=false;
    await feed.refresh();
    expect(widgetStatus(feed.value.runs[1])).toBe('running');
    quiet=true;
    const loading=feed.refresh(true);
    expect(feed.value.masked).toBe(true);
    expect(JSON.stringify(feed.value)).not.toContain('SECRET');
    await loading;
    feed.event({type:'bg_job_updated',job:run(1,2)});
    expect(JSON.stringify(feed.value)).not.toContain('SECRET');
    expect(feed.value.masked).toBe(true);
    quiet=false;
    await feed.refresh(true);
    expect(feed.value.runs[1].job?.note).toBe('SECRET.mov');
    stop();
  });
});
