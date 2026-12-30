// The release archive and a simulated recipient are separate operations.
// No external URL, script or file bytes are accepted from the WebView.
import { complete, type Language, type Log, type Plan } from './evidence';

type FileEvidence={name:string;bytes:number;sha256:string};
type Revision={parent:string;tree:string;commits:string[];version:string;files:string[]};
export type Edition={
  task_id:number;epoch:number;root:number;profile:number;language:Language;
  origin:'proposal'|'disk'|'commit';version:string;suite:string;files:FileEvidence[];
  source:{name:string;change:Revision}|null;
};
export type Recipient='first'|'second';
type Route={recipient:Recipient;branch:string;lose_reply:boolean};
type Review={target:'main'|'stable';title:string;body:string};
export type Intent=Route & ({kind:'push'}|({kind:'pull_request'} & Review));
type Action={address:string;source:string;change:Revision};
export type Operation=Action & ({kind:'push';destination:string;prior:string|null}|
  ({kind:'pull_request';project:string;base:string} & Review));
export type Offer={ticket:string;intent:Intent;operation:Operation};
export type RemoteReport={state:'accepted'|'declined'|'unknown'|'absent'|'conflict';operation:Operation};
export type BuildPlan={
  ticket:string;edition:Edition;tools:Plan['tools'];probes:Plan['probes'];commands:Plan['probes'];
  driver:string;expected:string;instructions:string;
};
export type ReleaseEvidence={
  ticket:string;edition:Edition;product:FileEvidence;archive:FileEvidence;
  runs:{library:Log;build:Log;smoke:Log;sha256:string}[];
  probes:Log[];expected:string;instructions:string;
};
export type PublishStatus={
  task_id:number;epoch:number;profile:number;current:Edition|null;issue:string|null;
  running:string|null;release:ReleaseEvidence|null;last:RemoteReport|null;pushes:number;requests:number;
};

const sha=(text:string)=>/^[0-9a-f]{64}$/.test(text);
const equal=(left:string[],right:string[])=>left.length===right.length && left.every((s,i)=>s===right[i]);
const revision=(a:Revision,b:Revision)=>a.version===b.version && a.tree===b.tree && a.parent===b.parent &&
  equal(a.commits,b.commits) && equal(a.files,b.files);
export function matchesEdition(a:Edition,b:Edition) {
  if(a.task_id!==b.task_id || a.epoch!==b.epoch || a.root!==b.root || a.profile!==b.profile ||
     a.language!==b.language || a.origin!==b.origin || a.version!==b.version || a.suite!==b.suite ||
     !sha(a.version) || !sha(a.suite) || a.files.length!==b.files.length ||
     !a.files.every((f,i)=>f.name===b.files[i].name && f.bytes===b.files[i].bytes && f.sha256===b.files[i].sha256)) return false;
  if(!a.source || !b.source) return a.source===b.source && a.origin!=='commit';
  return a.origin==='commit' && a.source.name===b.source.name && a.version===a.source.change.version &&
    revision(a.source.change,b.source.change);
}
function sameReview(a:Review,b:Review) {
  return a.target===b.target && a.title===b.title && a.body===b.body;
}
export function offerMatches(edition:Edition,requested:Intent,offer:Offer){
  const {ticket,operation:op,intent}=offer;
  const source=edition.source;
  if(!source || edition.origin!=='commit' || requested.recipient!==intent.recipient ||
      requested.branch!==intent.branch || intent.kind!==requested.kind || requested.lose_reply!==intent.lose_reply ||
      intent.kind!==op.kind || !ticket.startsWith(intent.kind+'_') || !/^[a-f0-9]{48}$/.test(ticket.slice(intent.kind.length+1)) ||
      op.address!=='local://mika/'+requested.recipient || !revision(source.change,op.change) ||
      edition.version!==op.change.version || !op.change.commits.length || !op.change.files.length) return false;
  if(op.kind==='push') return op.prior===null && op.destination===requested.branch && op.source===source.name;
  return intent.kind==='pull_request' && requested.kind==='pull_request' &&
    op.project==='mika/'+intent.recipient && op.source===intent.branch && op.base===op.change.parent &&
    sameReview(requested,intent) && sameReview(requested,op);
}
export function buildMatches(edition:Edition,packageInfo:ReleaseEvidence,plan?:BuildPlan){
  const {ticket,runs,product,archive,expected,instructions,probes}=packageInfo;
  if(!matchesEdition(edition,packageInfo.edition) || !sha(ticket) || edition.language!=='rust' ||
     (plan && (ticket!==plan.ticket || expected!==plan.expected || instructions!==plan.instructions ||
       !matchesEdition(edition,plan.edition))) ||
     !probes.length || probes.some(log=>!complete(log,0)) || !sha(archive.sha256) || !archive.name.endsWith('.zip') ||
     !sha(product.sha256) || !['bin/mika-esc','bin/mika-esc.exe'].includes(product.name) ||
     archive.bytes<=product.bytes || product.bytes<=0 || expected!=='mika-esc '+edition.version+' 600 -1' ||
     !instructions.includes(expected) || runs.length!==2 || runs[0].build.folder===runs[1].build.folder ||
     runs[0].sha256!==product.sha256) return false;
  return runs.every(({library,build,smoke,sha256})=>sha(sha256) &&
    [library,build,smoke].every((log,i)=>complete(log,0) && log.folder===build.folder && (!plan ||
      (equal(log.args,plan.commands[i].args) && (i===2 || log.program===plan.commands[i].executable)))) &&
    smoke.program.split(/[\\/]/).at(-1)===product.name.slice(4) &&
    smoke.transcript.stdout.trimEnd()===expected && !smoke.transcript.stderr);
}
