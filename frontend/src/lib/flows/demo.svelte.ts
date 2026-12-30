import {invoke} from '@tauri-apps/api/core';
import {accept,decode,hasSession,planDemo,type View,type WindowPick} from './demo';

type Reply={view:unknown;choices:WindowPick[]};
type Change={edit:'pause'|'resume'}|{edit:'remove'|'repeat';index:number};
type Request={action:'read'|'list'|'forget'}|{action:'start';tokens:number[]}|
  {action:'update';task:number;revision:number;change:Change}|{action:'end'|'discard';task:number};
class Demonstration{
  view=$state.raw<View|null>(null);
  choices=$state.raw<WindowPick[]|null>(null);
  selected=$state<number[]>([]);
  excluded=$state<number[]>([]);
  error=$state('');
  busy=$state(false);
  live=$derived(!!this.view&&hasSession(this.view));
  plan=$derived(this.view?planDemo(this.view,this.excluded):null);
  private epoch=0;
  private picker=0;
  private allowed=false;
  private reading=false;
  private timer:number|undefined;
  private request=(request:Request)=>invoke<Reply>('demonstration',{request});

  forget(){
    this.picker++;
    if(this.choices)void this.request({action:'forget'}).catch(()=>{});
    this.clear();
  }
  private clear(){
    window.clearTimeout(this.timer);this.choices=null;this.selected=[];
  }
  show(permitted:boolean){
    if(permitted===this.allowed)return;
    this.epoch++;this.allowed=permitted;
    this.busy=this.reading=false;
    this.view=null;this.excluded=[];this.error='';
    this.forget();
    if(this.allowed)void this.read();
  }
  async read(){
    if(!this.allowed||this.reading||this.busy)return;
    this.reading=true;
    const token=this.epoch;
    try{
      const reply=await this.request({action:'read'});
      if(token!==this.epoch)return;
      const next=decode(reply?.view);
      if(next&&(!this.view||accept(this.view,next)))this.view=next;
      else if(!next&&this.live)this.error='lost';
    }catch{if(token===this.epoch&&this.live)this.error='lost';}
    finally{if(token===this.epoch)this.reading=false;}
  }
  async change(request:Request){
    if(!this.allowed||this.busy)return;
    this.busy=true;this.error='';this.reading=false;
    const token=++this.epoch,picker=this.picker;
    if(request.action==='start')this.clear();
    try{
      const reply=await this.request(request);
      if(token!==this.epoch)return;
      if(request.action==='list'){
        if(picker!==this.picker){void this.request({action:'forget'}).catch(()=>{});return;}
        this.choices=reply.choices;this.selected=[];
        this.timer=window.setTimeout(()=>{this.forget();this.error='stale';},60_000);
      }
      const next=decode(reply?.view);
      if(request.action==='discard'){this.view=null;this.excluded=[];}
      else if(next&&(request.action==='start'||!this.view||accept(this.view,next))){
        if(request.action==='start')this.excluded=[];
        this.view=next;
      }
    }catch(e){
      if(token===this.epoch)this.error=['blocked','busy','stale'].includes(String(e))?String(e):'unavailable';
    }finally{if(token===this.epoch)this.busy=false;}
  }
  edit(change:Change){
    if(this.view)void this.change({action:'update',task:this.view.task,revision:this.view.revision,change});
  }
  toggle(index:number){
    this.excluded=this.excluded.includes(index)?this.excluded.filter(i=>i!==index):[...this.excluded,index];
  }
  pick(token:number){
    this.selected=this.selected.includes(token)?this.selected.filter(x=>x!==token):[...this.selected,token].slice(0,8);
  }
}
export const demonstration=new Demonstration();
