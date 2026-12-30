import {invoke} from '@tauri-apps/api/core';
import type {LoadView,Measurement} from './load';
import type {MessageKey} from '../i18n';

class Graph {
  view=$state.raw<LoadView|null>(null);
  active=$state(false);
  open=$state(false);
  changing=$state(false);
  error=$state<MessageKey|null>(null);
  private guard=0;
  private flight:Promise<void>|null=null;
  private stamp=0;
  private quiet=false;
  private send=(request:Measurement)=>invoke<LoadView>('load_widget',{request});

  show(visible:boolean,quiet:boolean) {
    if(this.active===visible&&this.quiet===quiet)return;
    if(quiet!==this.quiet)this.open=false;
    this.quiet=quiet;
    const was=this.active;
    this.active=visible;
    this.guard++;
    this.view=this.error=null;
    this.stamp=0;
    if(!visible&&was)void this.send({action:'clear'}).catch(()=>{});
    if(visible&&!this.flight)void this.refresh({action:'read'});
  }

  poll(available:boolean){
    if(available&&this.active&&!this.changing&&!this.flight&&Math.abs(Date.now()-this.stamp)>=2900)
      void this.refresh({action:'read'});
  }
  async watch(name:string){
    if(!this.active||this.changing||this.quiet)return;
    this.changing=true;
    const g=this.guard;
    try{
      await this.flight;
      if(g===this.guard)await this.refresh({action:'start',name});
    }finally{this.changing=false;}
  }
  private async refresh(request:Measurement){
    const g=this.guard;
    this.stamp=Date.now();
    const run=this.send(request).then(data=>{
      if(g!==this.guard)return;
      this.view=data;this.error=null;
    }).catch(e=>{
      if(g!==this.guard)return;
      if(String(e)!=='input')this.view=null;
      this.error=String(e)==='input'?'load.nameError':String(e)==='disabled'||String(e)==='blocked'?'load.blocked':'load.unavailable';
    });
    this.flight=run;
    await run;
    if(this.flight===run)this.flight=null;
  }
}
export const graph=new Graph();
