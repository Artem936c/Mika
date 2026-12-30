/** Run-specific status shared by the chat and the desktop. Wall time is
 * for display and liveness. Only the run identifier and sequence order data. */
import { isState, jobActive, newestJob, parseJob, parseMark, type Counts, type JobState, type JobView } from './bgjobs';

export type JournalKey = {id:number; run:string};
export type JobEvent =
  | {type:'snapshot'|'event';job:JobView;now:number}
  | {type:'expired'|'offline'|'gone';now:number};
export interface WidgetState {
  job: JobView | null;
  lastContact: number | null;
  resync:boolean;
  connection:'connected'|'offline'|'missing';
}
export type Status = JobState | 'unknown' | 'partial' | 'incomplete' | 'unavailable' | 'empty';

export function emptyWidget(): WidgetState {
  return {job:null,lastContact:null,resync:false,connection:'connected'};
}

export function jobTick(event:unknown, now:number):JobEvent|null {
  if (!event || typeof event!=='object' || !('type' in event) || event.type!=='bg_job_updated' || !('job' in event)) return null;
  const job = parseJob(event.job);
  return job ? {type:'event',job,now} : null;
}

export function reduceJob(current:WidgetState, incoming:JobEvent):WidgetState {
  const old = current.job;
  if (!('job' in incoming)) {
    if (incoming.type === 'expired' && (!old || !jobActive(old) ||
        current.lastContact === null || incoming.now - current.lastContact < 12000)) return current;
    const connection = incoming.type === 'gone' ? 'missing' : 'offline';
    if (current.connection === connection) return current;
    return {...current,connection};
  }
  const job = incoming.job;
  const same = old?.id === job.id;
  const snapshot = incoming.type === 'snapshot';
  if (old && job.id < old.id) return current;
  if (same && old?.mark) {
    if (!job.mark || job.mark.run !== old.mark.run || job.mark.seq < old.mark.seq) return current;
    if (job.mark.seq === old.mark.seq && !snapshot) return current;
    if (!jobActive(old) && !current.resync && job.state !== old.state) return current;
    if (job.mark.seq > old.mark.seq && newestJob(old,{[job.id]:job}) === old && !current.resync) return current;
  } else if (same && old && newestJob(old,{[job.id]:job}) === old && !snapshot) return current;

  const previous = same ? old?.mark?.seq ?? 0 : 0;
  const gap = !snapshot && !!job.mark &&
    ((same && current.resync) || job.mark.seq > previous + 1);
  return {
    job, lastContact:Math.max(current.lastContact ?? 0,incoming.now),
    connection:'connected', resync:gap
  };
}

export function widgetStatus(s:WidgetState):Status {
  if (s.connection === 'missing') return 'unavailable';
  if (s.resync || s.connection !== 'connected') return 'unknown';
  const job=s.job;
  if (!job) return 'empty';
  return pointStatus(job.state,job.mark?.counts);
}

export function pointStatus(state:JobState,counts?:Counts):JobState|'incomplete'|'partial' {
  if (state==='done' && counts) {
    if (counts.passed + counts.failed < counts.total) return 'incomplete';
    if (counts.failed) return counts.passed ? 'partial' : 'failed';
  }
  return state;
}

export function widgetVisible(s:WidgetState, masked:boolean, hidden:boolean):JobView|null {
  return !masked && !hidden && !s.resync && s.connection==='connected' ? s.job : null;
}

export function journalFor(s:WidgetState):JournalKey|null {
  const job = s.job;
  return job?.mark ? {id:job.id,run:job.mark.run} : null;
}

export type RunPoint = {seq:number; updated_ms:number; state:JobState; share:number; counts?:Counts};
export type Trail = JournalKey & {omitted:number;points:RunPoint[]};

export function readTrail(raw:unknown, key:JournalKey):Trail|null {
  if (!raw || typeof raw !== 'object') return null;
  const r=raw as Record<string,unknown>;
  if (r.id!==key.id || r.run!==key.run || !Array.isArray(r.points) || !r.points.length || r.points.length>256 ||
      typeof r.omitted!=='number' || !Number.isSafeInteger(r.omitted) || r.omitted<0) return null;
  const points:RunPoint[] = [];
  for(const value of r.points) {
    if (!value || typeof value!=='object') return null;
    const p=value as Record<string,unknown>;
    const mark=parseMark({...p, run:key.run});
    if (!mark || mark.seq !== r.omitted+points.length+1 || !isState(p.state) ||
        typeof p.share!=='number' || !Number.isInteger(p.share) || p.share<0 || p.share>100) return null;
    points.push({seq:mark.seq,updated_ms:mark.updated_ms,state:p.state,share:p.share,
      ...(mark.counts ? {counts:mark.counts} : {})});
  }
  return {id:key.id,run:key.run,omitted:r.omitted,points};
}
