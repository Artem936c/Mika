import type {Session} from './session.svelte';
import {sheetLink,selectConfirmedResult} from '../widgets/results';
import {monthLabel,rubles,w} from './paper';
import type {Snapshot} from '../widgets/catalog';

export function reportCard(s:Session):Snapshot|null{
 const r=s.result;
 if(!r||s.tab!=='sheet')return null;
 const issue=r.issues[0];
 const template=s.view?.files[r.template]?.name;
 const requested=(s.view?.files.length??1)-1;
 const ready=r.rows.filter(row=>!r.issues.some(i=>i.file===row.file)).length;
 const lines=[
   monthLabel(r.period)+(template?' · '+template:''),
   w('rowsReady',{ready,n:requested})
 ];
 if(issue){
   const file=s.view?.files[issue.file];
   return {status:'live',headline:w('need'),lines:[...lines,[file?.name,issue.at].filter(Boolean).join(' · '),w('err.'+issue.reason)]}
 }
 if(!s.fresh||!r.totals)return {status:'live',headline:w('rechecking'),lines};
 if(s.bundle?.deck.correction)return {status:'live',headline:w('bundleCover'),lines};
 if(s.bundle)lines.push(w('bundleReady'));
 if(s.receipt)lines.push(w('bundleSaved')+' · '+s.receipt.folder);
 else if(s.saved)lines.push(s.saved.name);
 return {status:'live',headline:rubles(r.totals.kopecks),lines}
}

export function issueCell(value:string){
  return /^(?:[^!]+!)?([ABC]4)$/.exec(value)?.[1]??null;
}

type Location={file:number;cell:string};
/** Validate the same review again before showing a source from any surface.
 * The native cell read checks the selected file independently of attest. */
export async function inspectReport(s:Session, visible:()=>boolean, at?:Location){
  const review=s.result;
  const link=()=>sheetLink(s.view?.id,s.result,s.bundle?.ticket);
  const before=link();
  const valid=()=>!!selectConfirmedResult(before,link(),!visible()||s.busy||s.tab!=='sheet');
  if(!review||!valid())return false;
  if(review.totals){
    if(at&&(at.cell!=='C4'||!review.rows.some(row=>row.file===at.file)))return false;
    await s.verifyReport();
    if(!valid()||!s.fresh)return false;
  }else if(at&&(at.file===review.template||!review.issues.some(
    issue=>issue.file===at.file&&issueCell(issue.at)===at.cell)))return false;
  if(!at)return valid();
  const previous=s.quote;
  await s.open(at.file,at.cell);
  return valid()&&(!review.totals||s.fresh)&&!!s.quote&&s.quote!==previous&&s.quote.file===at.file;
}
