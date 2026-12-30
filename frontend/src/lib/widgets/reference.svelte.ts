import {invoke} from '@tauri-apps/api/core';
import {liveMessage,type Reference,type Request} from './reference';
import type {MessageKey} from '../i18n';

class Cards {
  value=$state.raw<Reference|null>(null);
  active=$state(false);
  online=$state(true);
  busy=$state(false);
  error=$state<MessageKey|null>(null);
  code=$state('USD');
  private seq=0;
  private last=0;

  show(active:boolean) {
    if(active===this.active)return;
    this.active=active;
    this.value=this.error=null;
    ++this.seq;
    this.busy=false;
    if(active)void this.ask({action:'read'});
  }

  changed(){
    this.online=navigator.onLine;
    if(this.active)void this.ask({action:'read'},true);
  }
  alarm(now:number){
    const v=this.value;
    if(!this.active||!v?.alert||!v.forecast||this.busy)return;
    if(now>=v.forecast.start-600||now<this.last||now-this.last>30){
      this.last=now;
      void this.ask({action:'read'});
    }
  }
  async ask(request:Request,interrupt=false) {
    if(!this.active||(this.busy&&!interrupt))return null;
    const rev=++this.seq;
    this.online=navigator.onLine;
    this.error=null;this.busy=true;
    const fetch=(request:Request)=>invoke<Reference>('reference_widget',{request,connected:this.online});
    try {
      const snapshot=await fetch(request);
      if(rev!==this.seq||!this.active||!snapshot)return null;
      if(snapshot.rates&&!snapshot.rates.quotes[this.code]){
        this.code=Object.keys(snapshot.rates.quotes)[0]??'USD';
      }
      this.value={...snapshot,rubles:null};
      return snapshot;
    }catch(e){
      if(rev!==this.seq)return null;
      this.error=liveMessage(e);
      const next=request.action==='read'?null:await fetch({action:'read'}).catch(()=>null);
      if(rev===this.seq)this.value=next;
      return null;
    }finally{if(rev===this.seq)this.busy=false;}
  }
}
export const reference=new Cards();
