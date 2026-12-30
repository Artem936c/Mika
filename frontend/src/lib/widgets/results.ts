import type { Feed } from '../widgetFeed';
import { widgetVisible, type WidgetState } from '../widget';
import type { Rule } from '../flows/starts';
import type { View as GameView } from '../games/game';
import type { Review } from '../papers/paper';
import type { TaskView } from '../task';

// These references live only in the main webview. Neither the reference nor
// the content it identifies is persisted, forwarded to a pin or used as consent.
type JobLink={kind:'job';job:number;run:string;seq:number};
type CommandLink={kind:'command';rule:number;id:number;revision:number};
export type ResultLink=JobLink | CommandLink
  | {kind:'game';task:number;view:object}
  | {kind:'report';desk:number;review:object;ticket:number|null}
  | {kind:'order';task:number;seq:number}
  | {kind:'selection';id:string};

export function activeRun(feed:Feed):WidgetState|null {
  if(feed.masked||!feed.ready)return null;
  const id=Math.max(0,...Object.keys(feed.runs).map(Number));
  return feed.runs[id]??null;
}

export function jobLink(feed:Feed):JobLink|null {
  const state=activeRun(feed);
  const job=state && feed.online && widgetVisible(state,feed.masked,false);
  return job&&job.mark ? {kind:'job',job:job.id,run:job.mark.run,seq:job.mark.seq} : null;
}

export const commandLink=(rule:Rule):CommandLink=>({kind:'command',rule:rule.id,
  id:rule.version.id,revision:rule.version.revision});
export const gameLink=(view:GameView|null):ResultLink|null=>view?{kind:'game',task:view.task,view}:null;
export const sheetLink=(desk:number|undefined,review:Review|null,ticket?:number):ResultLink|null=>
  desk&&review?{kind:'report',desk,review,ticket:ticket??null}:null;
export const orderLink=(view:TaskView|null):ResultLink|null=>
  view?.order?{kind:'order',task:view.order.task_id,seq:view.order.seq}:null;

export function selectConfirmedResult<T extends ResultLink>(
  expected:T|null,current:ResultLink|null,masked:boolean
):T|null {
  if(masked||!expected||!current||expected.kind!==current.kind)return null;
  // Compare the original snapshot by reference for a sheet or game. Reopening
  // even the same slot/file produces a new snapshot with different authority.
  switch(expected.kind){
    case 'job':return current.kind==='job'&&current.job===expected.job&&current.run===expected.run&&
      current.seq===expected.seq?expected:null;
    case 'report':return current.kind==='report'&&current.desk===expected.desk&&
      current.review===expected.review&&current.ticket===expected.ticket?expected:null;
    case 'game':return current.kind==='game'&&current.task===expected.task&&current.view===expected.view?expected:null;
    case 'order':return current.kind==='order'&&current.task===expected.task&&current.seq===expected.seq?expected:null;
    case 'command':return current.kind==='command'&&current.rule===expected.rule&&current.id===expected.id&&
      current.revision===expected.revision?expected:null;
    case 'selection':return current.kind==='selection'&&current.id===expected.id?expected:null;
  }
}
