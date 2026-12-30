import { invoke } from '@tauri-apps/api/core';
import { isMessageKey, type MessageKey } from '../i18n';
import type {Section,DayAction,DayView} from './day';

function loadReserve(){
  try{
    const n=Number(localStorage.getItem('mika.plan.reserve')??5);
    return Number.isInteger(n)&&n>=0&&n<=120?n:5;
  }catch{return 5;}
}
class Planner{
  view=$state.raw<DayView|null>(null);
  section=$state<Section>('today');
  saving=$state(false);
  error=$state<MessageKey|null>(null);
  visible=$state(false);
  buffer=$state(loadReserve());
  until=$state<string|null>(null);
  now=$state(Math.floor(Date.now()/1000));
  private generation=0;
  private loading=false;
  private again=false;

  show(on:boolean){
    this.visible=on;
    if(!on){
      this.generation++;
      this.view=null;
      this.until=null;
      this.error=null;
      this.saving=false;
      this.again=false;
      this.loading=false;
    }else void this.refresh();
  }
  async refresh(){
    if(!this.visible)return;
    if(this.loading||this.saving){this.again=true;return;}
    this.loading=true;
    const n=++this.generation;
    try{
      const v=await this.query({type:'read'});
      if(n===this.generation&&this.visible)this.view=v;
    }catch{
      if(n===this.generation)this.view=null;
    }finally{
      if(n===this.generation){this.loading=false;this.flush();}
    }
  }
  private flush(){
    if(this.again){this.again=false;void this.refresh();}
  }
  private query(action:DayAction){
    return invoke<DayView>('day_widget',{action,until:this.until,buffer:this.buffer});
  }
  async change(action:DayAction){
    if(this.saving||!this.visible)return false;
    const n=++this.generation;
    this.loading=false;
    this.saving=true;
    this.error=null;
    try{
      const v=await this.query(action);
      if(n!==this.generation||!this.visible)return false;
      this.now=Math.floor(Date.now()/1000);
      this.view=v;
      return true;
    }catch(e){
      if(n===this.generation){
        const key='plan.error.'+String(e);
        this.error=isMessageKey(key)?key:'home.error';
        // A failed change may have lost a race with a timer tick.
        this.again=true;
      }
      return false;
    }finally{
      if(n===this.generation){this.saving=false;this.flush();}
    }
  }
  target(key:string|null){
    this.until=key;
    void this.refresh();
  }
  setBuffer(n:number){
    if(!Number.isFinite(n))return;
    this.buffer=Math.max(0,Math.min(120,Math.round(n)));
    try{localStorage.setItem('mika.plan.reserve',String(this.buffer));}catch{/* Keep it in this session. */}
    void this.refresh();
  }
}
export const planner=new Planner();
