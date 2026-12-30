import {invoke} from '@tauri-apps/api/core';
import {choosePlayer,type Adjustment,type SessionView} from './player';
import type {MessageKey} from '../i18n';
import {jobFeed} from '../widgetFeed';

class Mixer {
  view=$state.raw<SessionView|null>(null);
  selected=$state<number|null>(null);
  row=$derived(this.selected===null?null:this.view?.players[this.selected]??null);
  open=$state(false);
  active=$state(false);
  level=$state(0);
  busy=$state(false);
  error=$state<MessageKey|null>(null);
  private pending=0;
  private generation=0;
  private last=0;
  private forCall=false;

  show(visible:boolean) {
    if(visible===this.active)return;
    this.active=visible;
    this.generation++;
    this.pending++;
    this.busy=false;
    this.view=this.selected=this.error=null;
    if(visible)void this.refresh();
  }
  choose(index:number|null){
    this.selected=index;
    const n=this.row?.level??0;
    this.level=this.forCall?Math.round(n*.3):n;
  }
  display(call:boolean){
    this.forCall=call;
    this.open=true;
    this.error=null;
    this.choose(choosePlayer(this.view?.players??[]));
    if(this.active)void this.refresh();
  }
  close(){this.open=false;this.error=null;this.forCall=false;this.selected=null;}
  poll(){
    if(this.active&&!this.busy&&!this.open&&Math.abs(Date.now()-this.last)>=12000)void this.refresh();
  }
  async refresh(){
    if(!this.active||this.busy)return;
    const seq=++this.pending;
    this.busy=true;
    this.last=Date.now();
    try{
      const v=await invoke<SessionView>('music_sessions');
      if(seq!==this.pending)return;
      const choice=choosePlayer(v.players,this.row??undefined);
      this.view=v;
      this.choose(choice);
      this.error=null;
    }catch(e){
      if(seq===this.pending){
        this.error=['blocked','disabled'].includes(String(e))?'player.blocked':'player.failure';
        this.view=null;
      }
    }finally{if(seq===this.pending)this.busy=false;}
  }

  async act(request:Adjustment){
    if(this.busy||!this.active||this.selected===null||!this.view)return;
    const epoch=this.generation;
    const slot=this.selected;
    const ticket=this.view.ticket;
    this.busy=true;
    this.error=null;
    let error:MessageKey|null=null;
    try{
      await invoke('music_action',{ticket,slot,request});
      if(request.action==='call'){
        this.close();
        await jobFeed.refresh(true);
      }
    }catch(e){
      error=String(e)==='blocked'?'player.blocked':request.action==='call'?'player.callFailure':'player.changed';
      if(request.action==='call')void jobFeed.refresh(true);
    }finally{
      if(epoch===this.generation){
        this.busy=false;
        await this.refresh();
        if(epoch===this.generation&&error)this.error=error;
      }
    }
  }
}
export const music=new Mixer();
