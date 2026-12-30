import {invoke} from '@tauri-apps/api/core';
import {sameVersion,type Rule,type List,type Launch,type Origin} from './starts';

export const startCall=<T>(action:string,params:object={})=>invoke<T>('flow_starts',{request:{action,...params}});
export class Starts{
  launch=$state.raw<Launch|null>(null);
  claim(){
    const result=this.launch;
    this.launch=null;
    return result;
  }
  close(){
    this.voice=0;this.choices=[];this.message='';
  }
  active=$state<Rule[]>([]);
  conflicts=$state<number[]>([]);
  offers=$state<List['offers']>([]);
  choices=$state<Rule[]>([]);
  origin=$state<Origin>('voice');
  message=$state('');
  loading=$state(false);
  pending=$state(false);
  buttons=$derived(this.active.filter(v=>v.config.enabled&&v.config.widget));
  private seq=0;
  private epoch=0;
  private voice=0;
  async read(){
    const key=++this.seq;
    this.loading=true;
    try{
      const view=await startCall<List>('list');
      if(key!==this.seq)return;
      this.active=view.active;this.offers=view.offers;this.conflicts=view.conflicts;
    }catch{
      if(key===this.seq){this.offers=[];this.active=[];this.conflicts=[]}
    }finally{if(key===this.seq)this.loading=false}
  }
  mask(){
    this.launch=null;this.epoch++;this.seq++;this.voice=0;this.loading=this.pending=false;
    this.active=[];this.conflicts=[];this.offers=[];this.choices=[];this.message='';
  }
  private async selection(get:()=>Promise<Launch|null>){
    if(this.pending)return null;
    this.pending=true;this.message='';this.voice=0;
    const epoch=this.epoch;
    try{
      const data=await get();
      if(epoch!==this.epoch)return null;
      this.choices=[];this.voice=0;
      if(data)this.launch=data;
      return data;
    }catch(e){
      if(epoch===this.epoch)this.message=String(e);
      return null;
    }finally{if(epoch===this.epoch)this.pending=false}
  }
  private async resolve(offer:number,accept:boolean){
    if(!this.offers.some(v=>v.id===offer))return null;
    const epoch=this.epoch;
    return this.selection(async()=>{
      const v=await startCall<Launch|null>('resolve',{offer,accept});
      if(epoch!==this.epoch)return null;
      this.seq++;this.loading=false;
      this.offers=this.offers.filter(row=>row.id!==offer);
      return v;
    });
  }
  take(id:number){return this.resolve(id,true)}
  dismiss(id:number){return this.resolve(id,false)}
  widget(rule:number){
    const bound=this.buttons.find(r=>r.id===rule);
    if(!bound)return null;
    const version={...bound.version};
    return this.selection(async()=>{
      const launch=await startCall<Launch>('widget',{rule});
      if(launch?.origin!=='widget'||launch.rule?.id!==rule||!launch.rule.version||
        !sameVersion(launch.rule.version,version)||
        !this.buttons.some(r=>r.id===rule&&sameVersion(r.version,version)))throw 'stale';
      return launch;
    });
  }
  async receive(id:number){
    const epoch=this.epoch;
    if(this.pending)return null;
    this.voice=id;
    this.choices=[];this.message='';
    try{
      const result=await startCall<{matches:Rule[];origin:Origin}>('candidates',{id});
      if(epoch!==this.epoch||this.voice!==id)return null;
      this.origin=result.origin;
      this.choices=result.matches;
      if(!this.choices.length)this.message='missing';
      if(this.choices.length===1)return this.choose(this.choices[0].id);
    }catch(e){if(epoch===this.epoch&&this.voice===id)this.message=String(e)}
    return null;
  }
  choose(rule:number){
    if(!this.voice||!this.choices.some(v=>v.id===rule))return null;
    const id=this.voice;
    return this.selection(()=>startCall<Launch>('choose',{id,rule}));
  }
}
export const starts=new Starts();
