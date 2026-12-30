// The WebView keeps only an in-memory bookmark during navigation. It never
// saves a path, excerpt, editor buffer, approval ticket or test transcript.
import type {Language} from './evidence';

type Bookmark = {
  key:number; task:number; epoch:number; root:number; focus:number|null;
  mode:'files'|'edits'|'skips'|'checks'|'draft'; example:Language|null;
};
let active:Bookmark|null = null;
let current:{job:number;root:number;inspection?:number}|null = null;
let routed:number|null = null;
let pending:{job:number;errors:boolean}|null = null;
let page:((root:number)=>void)|undefined;
let filter:{job:number;change:(errors:boolean)=>void}|undefined;

function resetJob() {
  current=null;
  routed=null;
  pending=null;
}
export function rememberProject(value:Bookmark) {
  if (active?.key!==value.key || active.task!==value.task || active.epoch!==value.epoch) resetJob();
  active={...value};
}
export function forgetProject(key:number) {
  if (active?.key===key) {active=null;resetJob();}
}
export function forgetProjectJob(key:number) {
  if (active?.key===key) resetJob();
}
export function recordProjectJob(key:number, job:number, root:number, inspection?:number) {
  if (active?.key!==key) return;
  if (current?.job!==job) resetJob();
  current={job,root,inspection};
}
export function inspectionProfile(key:number,root?:number):number|null {
  return active?.key===key && (root===undefined || current?.root===root) ? current?.inspection??null : null;
}
export function isProjectJob(job:number):boolean {
  return !!active && current?.job===job;
}
function deliver() {
  if (filter && pending?.job===filter.job && isProjectJob(pending.job)) {
    const value=pending.errors;
    pending=null;
    filter.change(value);
  }
}
export function routeProjectJob(job:number,errorsOnly?:boolean):boolean {
  if (!current || !isProjectJob(job)) return false;
  routed=page ? null : job;
  pending=errorsOnly===undefined ? null : {job,errors:errorsOnly};
  page?.(current.root);
  deliver();
  return true;
}
export function watchProjectPage(change:(root:number)=>void) {
  page=change;
  return () => { if(page===change) page=undefined; };
}
export function watchProjectFilter(job:number,change:(errors:boolean)=>void) {
  filter={job,change};
  deliver();
  return () => { if(filter?.change===change) filter=undefined; };
}
export function pickProject():Bookmark|null {
  if (active && current && current.job===routed) {
    active={...active,mode:'checks',root:current.root,focus:null};
  }
  routed=null;
  return active && {...active};
}
