import { invoke } from '@tauri-apps/api/core';
import { jobActive, parseJob, type JobView } from './bgjobs';
import { emptyWidget, jobTick, reduceJob, type WidgetState } from './widget';

export type Feed = {
  masked:boolean; online:boolean; ready:boolean;
  runs:Readonly<Record<number,WidgetState>>;
};

const initial=():Feed => ({masked:true,online:false,ready:false,runs:{}});
const POLL=4000;
const TIMEOUT=6500;

function decode(raw:unknown) {
  if (!raw || typeof raw!=='object' || !('quiet' in raw) || typeof raw.quiet!=='boolean' ||
      !('jobs' in raw) || !Array.isArray(raw.jobs)) return null;
  if (raw.quiet) return {quiet:true,jobs:[]};
  const jobs:JobView[]=[];
  const seen = new Set<number>();
  for (const row of raw.jobs) {
    const job=parseJob(row);
    if (!job || seen.has(job.id)) return null;
    jobs.push(job);
    seen.add(job.id);
  }
  return {quiet:false,jobs};
}

/** One feed per webview. Both consumers can disappear without cancelling work.
 * A snapshot requested before an event must never evict that new run. */
export class JobFeed {
  value:Feed=initial();
  private subscribers=new Set<(data:Feed)=>void>();
  private owners=0;
  private timer?:ReturnType<typeof setInterval>;
  private serial=0;
  private pending=0;
  private again=false;
  private request:()=>Promise<unknown>;
  private clock:()=>number;

  constructor(request:()=>Promise<unknown>, clock:()=>number=Date.now){
    this.request=request;
    this.clock=clock;
  }

  subscribe(fn:(data:Feed)=>void) {
    this.subscribers.add(fn);
    fn(this.value);
    return ()=>{this.subscribers.delete(fn)};
  }
  private publish(value:Feed) {
    this.value=value;
    for (const observe of this.subscribers) observe(value);
  }

  start(){
    if(++this.owners===1) {
      void this.refresh();
      this.timer=setInterval(()=>{
        const all=Object.values(this.value.runs);
        if (all.some(v=>v.job && jobActive(v.job) || v.resync) || !this.value.online) void this.refresh();
      },POLL);
    }
    let done=false;
    return ()=>{
      if(done) return;
      done=true;
      if(--this.owners) return;
      clearInterval(this.timer);
      this.pending=0;
      this.again=false;
      this.publish(initial());
    };
  }

  event(raw:unknown):boolean{
    const event=jobTick(raw,this.clock());
    if(!event || !('job' in event) || !this.owners) return false;
    if(this.value.masked){
      if(this.pending) this.again=true;
      return false;
    }
    const id=event.job.id;
    const before=this.value.runs[id] ?? emptyWidget();
    const next=reduceJob(before,event);
    if(next===before) return false;
    const runs={...this.value.runs,[id]:next};
    this.publish({...this.value,runs,online:true});
    if(next.resync || !jobActive(event.job) || Object.keys(runs).length>64) {
      if(this.pending) this.again=true;
      else void this.refresh();
    }
    return true;
  }

  async refresh(profile=false) {
    if(!this.owners || (this.pending && !profile)) return;
    if(profile){
      this.again=false;
      this.publish(initial());
    }
    const n=++this.serial;
    this.pending=n;
    const start=this.value.runs;
    let timeout:ReturnType<typeof setTimeout>|undefined;
    try{
      const raw=await Promise.race([this.request(),new Promise<never>((_,reject)=>{
        timeout=setTimeout(()=>reject(Error('job snapshot timeout')),TIMEOUT);
      })]);
      if(this.pending!==n) return;
      const snapshot=decode(raw);
      if(!snapshot) throw Error('invalid job snapshot');
      const runs:Record<number,WidgetState>={};
      const now=this.clock();
      if(!snapshot.quiet){
        for(const job of snapshot.jobs){
          runs[job.id]=reduceJob(this.value.runs[job.id] ?? emptyWidget(), {type:'snapshot',job,now});
        }
        for(const s of Object.values(this.value.runs)){
          const id=s.job?.id;
          if(!id || runs[id]) continue;
          if(s!==start[id]) runs[id]=s;
          else if(s.connection!=='missing' && s.job && jobActive(s.job)) runs[id]=reduceJob(s,{type:'gone',now});
        }
      }
      this.publish({masked:snapshot.quiet,ready:true,online:true,runs});
    }catch {
      if(this.pending!==n) return;
      const runs:Record<number,WidgetState>={};
      for(const s of Object.values(this.value.runs)) if(s.job) {
        runs[s.job.id]=jobActive(s.job) || s.resync ? reduceJob(s,{type:'offline',now:this.clock()}) : s;
      }
      this.publish({...this.value,runs,online:false});
    }finally{
      clearTimeout(timeout);
      if(this.pending===n){
        this.pending=0;
        if(this.again){this.again=false; void this.refresh();}
      }
    }
  }
}

export const jobFeed = new JobFeed(() => invoke('bg_jobs_snapshot'));
