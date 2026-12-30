// The service owns paths and proposed bytes. The WebView sends only numbered
// profile/part choices and the explicit local consequences the owner selected.
import { complete, type Log, type Plan, type Result, type Run } from './evidence';

export type Part='fix'|'rename'|'test'|'guide';
export type Instruction={
  profile:number; changes:Part[]; write:boolean;
  branch:string|null; create_branch:boolean; message:string|null;
};
type Fragment={part:Part;path:string;requires:Part|null;line:number;removed:string[];added:string[]};
type Branch={name:string;parent:string;tree:string;commit:string|null;index:string};
type Destination='disk'|'commit';
type FileView={
  kind:Destination;path:string;base:string;current:string;proposal:string;
  result:string|null;blocked:string|null;editor:boolean;
};
type Extra={kind:'client_after'|'regression_after';version:string;accepted:boolean;log:Log};
export type Receipt={
  ticket:string;selection:Instruction;written:string[];restored:boolean;branch:Branch|null;probes:Log[];
  checked:{kind:Destination;version:string;suite:string;tests:Result[];extra:Extra[]}[];
};
type Identity={task_id:number;epoch:number;root:number};
export type Catalog=Identity & {
  profile:number;fragments:Fragment[];git:boolean;current_branch:string|null;head:string|null;owned:string[];
  running:string|null;last:Receipt|null;undo:{ticket:string;paths:string[]}|null;
};
export type Preview=Identity & {
  ticket:string|null;selection:Instruction;views:FileView[];branch:Branch|null;author:string|null;
  tools:Plan['tools'];probes:Plan['probes'];
  trees:{kind:Destination;version:string;suite:string;paths:string[];commands:Plan['probes']}[];
};

export function missing(catalog:Catalog,selected:Part[]) {
  const all=catalog.fragments.filter(f=>selected.includes(f.part));
  return all.find(f=>f.requires && !selected.includes(f.requires))?.requires;
}
export function allowed(catalog:Catalog,request:Instruction){
  const {changes,write,branch,create_branch,message}=request;
  if(request.profile!==catalog.profile || catalog.running ||
     (write || message!==null)!==(changes.length>0) ||
     (!write && !create_branch && message===null) ||
     (create_branch || message!==null)!==(branch!==null) ||
     (message!==null && (!message || message.trim()!==message || [...message].length>160)) ||
     changes.length>4 || changes.some(c=>!catalog.fragments.some(f=>f.part===c)) ||
     changes.length!==new Set(changes).size || missing(catalog,changes)) return false;
  if(branch===null) return true;
  if(!catalog.git || !branch || branch.length>96 || branch.startsWith('-') ||
     branch.startsWith('refs/') || branch.includes('..') ||
     branch.toLowerCase()===catalog.current_branch?.toLowerCase() ||
     !branch.split('/').every(part=>/^[\w-][\w.-]*$/.test(part) &&
       !part.endsWith('.') && !part.toLowerCase().endsWith('.lock') && part.toLowerCase()!=='head')) return false;
  return create_branch ? !catalog.owned.includes(branch) : catalog.owned.includes(branch);
}

function exact<T>(a:T[],b:T[]) {
  return a.length===b.length && a.every((v,i)=>v===b[i]);
}
function same(a:Instruction,b:Instruction) {
  return a.profile===b.profile && a.write===b.write && a.branch===b.branch &&
    a.create_branch===b.create_branch && a.message===b.message && exact(a.changes,b.changes);
}
function destinations(request:Instruction) {
  return [request.write?'disk':null,request.message!==null?'commit':null].filter(Boolean);
}
function branchMatches(selection:Instruction,branch:Branch|null) {
  if(!selection.branch) return branch===null;
  return !!branch && selection.branch===branch.name && !!branch.parent && !!branch.tree && !!branch.index &&
    (selection.message!==null)===!!branch.commit;
}
export function readyPreview(catalog:Catalog,instruction:Instruction,preview:Preview) {
  if(!allowed(catalog,instruction) || !same(instruction,preview.selection) ||
    preview.task_id!==catalog.task_id || preview.epoch!==catalog.epoch || preview.root!==catalog.root ||
    !preview.ticket || !/^[0-9a-f]{64}$/.test(preview.ticket) || !branchMatches(instruction,preview.branch) ||
    (preview.branch && preview.branch.parent!==catalog.head) ||
    !!preview.author!==!!instruction.message || preview.views.some(v=>v.editor || v.blocked || v.result===null)) return false;
  const expected=destinations(instruction);
  const paths=new Set(catalog.fragments.filter(f=>instruction.changes.includes(f.part)).map(f=>f.path));
  return exact(preview.trees.map(t=>t.kind),expected) && preview.views.length===paths.size*expected.length &&
    preview.trees.every(t=>!!t.version && !!t.suite && t.paths.length>0 && [...paths].every(path=>
      preview.views.some(v=>v.kind===t.kind && v.path===path)));
}

function sameCommit(a:Branch|null,b:Branch|null) {
  if(!a || !b) return a===b;
  return a.name===b.name && a.commit===b.commit && a.parent===b.parent && a.index===b.index && a.tree===b.tree;
}

export function verifiedReceipt(run:Run,receipt:Receipt,preview?:Preview){
  const {selection,checked,branch,written,probes,ticket}=receipt;
  if(!/^[0-9a-f]{64}$/.test(ticket) || selection.profile!==run.profile || !branchMatches(selection,branch) ||
    !exact(checked.map(t=>t.kind),destinations(selection)) || !!written.length!==selection.write ||
    (checked.length>0 && run.language!=='sql' && !probes.length) || probes.some(log=>!complete(log,0))) return false;
  if(preview && (preview.ticket!==ticket || !same(selection,preview.selection) || !sameCommit(branch,preview.branch) ||
    !exact(preview.views.filter(v=>v.kind==='disk').map(v=>v.path),written) ||
    !exact(checked.map(c=>c.version),preview.trees.map(t=>t.version)) ||
    !exact(checked.map(c=>c.suite),preview.trees.map(t=>t.suite)))) return false;
  return checked.every(({version,suite,tests,extra})=>{
    if(!version || !suite || tests.length!==2) return false;
    const extras=run.contract ? ['client_after',...(selection.changes.includes('test')?['regression_after']:[])] : [];
    if(!exact(extra.map(p=>p.kind),extras) || extra.some(p=>p.version!==version || !p.accepted || !complete(p.log,0))) return false;
    return tests.every((result,i)=>{
      const samples=i===0 ? run.samples.slice(0,48):run.samples.slice(48);
      return result.phase===(i===0?'full':'audit') && result.report_complete && result.version===version &&
        result.suite===suite && result.exit===0 && result.filter===null && result.filtered===0 &&
        result.log.length>0 && result.log.every(log=>complete(log,0)) && result.cases.length===samples.length &&
        samples.length===(i===0?48:4) && samples.every(s=>result.cases.some(c=>c.id===s.id && c.state==='passed' &&
          (c.actual===s.expected || (run.language==='rust' && c.actual===null))));
    });
  });
}
