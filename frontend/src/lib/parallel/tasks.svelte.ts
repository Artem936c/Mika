import {invoke} from '@tauri-apps/api/core';
import {jobFeed,type Feed} from '../widgetFeed';
import type {TaskView} from '../task';
import {jobActive} from '../bgjobs';
import {games} from '../games/session.svelte';
import {isProjectJob,routeProjectJob} from '../code/session';
import {blank,active,event,snapshot,parseOffer,routeMatches,type Offer,type Delivery,type Target} from './book';

type Page='games'|'code'|'orders';
type Notice='missing'|'changed'|'gameEnd'|'ending'|'errors'|'all'|'batchErrors'|'batchAll';
export class Tasks {
  book=$state.raw(blank());
  list=$derived(active(this.book));
  offer=$state.raw<Offer|null>(null);
  selected=$state.raw<Delivery|null>(null);
  batch=$state.raw<{job:number;run:string;errors:boolean}|null>(null);
  note=$state<Notice|null>(null);
  pending=$state(false);
  focusOrder=$state<number|null>(null);
  private maskEpoch=0;
  private version=0;
  private last=0;
  private timer?:ReturnType<typeof setTimeout>;
  private shown=false;

  count(feed:Feed,task:TaskView|null){
    if(feed.masked)return 0;
    const jobs=Object.values(feed.runs).filter(s=>s.job?.mark&&jobActive(s.job));
    const panel=task&&!task.order&&!task.finished;
    return this.list.length+jobs.length+Number(!!games.view)+Number(!!panel);
  }
  reset(){
    this.maskEpoch++;
    this.dismiss();
    this.book=blank();
    this.focusOrder=null;
    this.batch=null;
  }
  visible(on:boolean){
    if(this.shown===on)return;
    this.shown=on;
    if(!on)this.reset();
    else void this.read();
  }
  async read(){
    const epoch=this.maskEpoch;
    if(!this.shown)return;
    const raw=await invoke<unknown>('order_snapshot').catch(()=>null);
    if(epoch!==this.maskEpoch||!this.shown)return;
    if(raw)this.book=snapshot(this.book,raw);
  }
  update(raw:unknown){
    if(!this.shown)return;
    const old=this.book;
    this.book=event(old,raw);
    if(this.book!==old&&Object.keys(this.book.ended).length>=24)void this.read();
  }
  dismiss(){
    ++this.version;
    clearTimeout(this.timer);
    this.offer=null;this.selected=null;this.note=null;this.pending=false;
  }
  private show(note:Notice,d?:Delivery){
    this.note=note;
    this.selected=d??null;
    clearTimeout(this.timer);
    this.timer=setTimeout(()=>this.dismiss(),18000);
  }
  async receive(raw:unknown):Promise<Page|null>{
    const o=parseOffer(raw);
    if(!o||o.ticket<=this.last)return null;
    this.last=o.ticket;
    this.dismiss();
    if(!this.shown||jobFeed.value.masked)return null;
    if(!o.choices.length){this.show('missing');return null}
    this.offer=o;
    if(o.choices.length===1)return this.pick(0);
    this.timer=setTimeout(()=>{this.dismiss();this.show('changed')},90000);
    return null;
  }
  async pick(index:number):Promise<Page|null>{
    const o=this.offer, epoch=this.version;
    if(!o?.choices[index]||this.pending||!this.shown||jobFeed.value.masked)return null;
    this.pending=true;
    clearTimeout(this.timer);
    const d=await invoke<unknown>('task_route',{ticket:o.ticket,index}).catch(()=>null);
    if(this.version!==epoch||!this.shown||jobFeed.value.masked)return null;
    this.pending=false;this.offer=null;
    if(!routeMatches(o,index,d)){this.show('changed');return null}
    const target=d.target;
    if(target.kind==='game'){
      if(games.view?.task!==target.task||games.busy){this.show('changed');return null}
      if(d.intent==='open')return 'games';
      await games.start('end');
      if(games.leaving)return 'games';
      if(this.version===epoch)this.show('gameEnd');
      return null;
    }
    if(d.intent==='end'){
      this.show('ending');void jobFeed.refresh();return null;
    }
    const errors=d.intent==='errors';
    if(target.kind==='project'){
      if(!routeProjectJob(target.job,d.intent==='open'?undefined:errors)){this.show('changed');return null}
      if(d.intent==='open')return 'code';
      this.show(errors?'errors':'all',d);
    }else{
      this.batch={job:target.job,run:target.run,errors};
      this.show(errors?'batchErrors':'batchAll',d);
    }
    return null;
  }
  reveal(target:Target):Page|null{
    if(jobFeed.value.masked||!this.shown)return null;
    const intent=this.selected?.intent;
    this.dismiss();
    if(target.kind==='game')return games.view?.task===target.task?'games':null;
    if(target.kind==='batch'&&this.batch?.run===target.run&&this.batch.job===target.job)return 'orders';
    if(target.kind==='project'&&isProjectJob(target.job)&&routeProjectJob(target.job,intent==='errors'?true:intent==='all'?false:undefined))return 'code';
    this.show('changed');return null;
  }
}
export const assignments=new Tasks();
