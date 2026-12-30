import {invoke} from '@tauri-apps/api/core';
import {clean,valid,type Run,type Notes,type View,type Key,type Scene,type WindowChoice} from './game';

const blank=():Notes=>({goal:'',text:'',cue:null});
type Next=Run|'end';
const ask=(task:number,kind:string,values:object={})=>invoke<View>('game_task',{task,request:{kind,...values}});
const close=(task:number)=>{if(task)void ask(task,'end').catch(()=>{})};
const fault=(err:unknown)=>typeof err==='string'?err:'storage';

export class Session{
  active=$state<Run|null>(null);
  view=$state<View|null>(null);
  busy=$state(false);
  error=$state('');
  notice=$state('');
  draft=$state<Notes>(blank());
  leaving=$state<Next|null>(null);
  response=$state<'hint'|'recap'|null>(null);
  choices=$state<WindowChoice[]|null>(null);
  keys=$state<Key[]>([]);
  places=$state<Scene[]>([]);
  now=$state(Date.now());
  began=$state(Date.now());
  time=$derived(this.now-this.began);
  private epoch=0;
  private heartbeat=0;
  private asked=0;
  private until=$state(0);
  private evidenceUntil=$state(0);
  seconds=$derived(Math.min(45,Math.max(0,Math.ceil(((this.choices?this.until:this.evidenceUntil)-this.now)/1000))));
  private placeQuery=0;
  private begun=0;
  private checking=false;
  private menuQuery=0;
  dirty=$derived.by(()=>{
    const n=this.view?.saved?.notes??blank();
    return this.draft.text!==n.text||this.draft.goal!==n.goal||this.draft.cue!==n.cue;
  });
  hasNote=$derived(!!(this.draft.goal.trim()||this.draft.text.trim()||this.draft.cue));
  private reset(){
    this.busy=this.checking=false;
    this.response=this.leaving=this.active=this.view=this.choices=null;
    this.keys=[];this.places=[];this.draft=blank();this.error=this.notice='';
    this.now=this.began=Date.now();this.asked=this.heartbeat=this.until=this.evidenceUntil=0;
    this.placeQuery++;this.menuQuery++;
    return ++this.epoch;
  }
  hide(){
    const task=this.view?.task;
    this.reset();
    if(task)close(task);
  }
  async menu(){
    const query=++this.menuQuery;
    try{
      const v=await ask(0,'menu');
      if(query!==this.menuQuery)return;
      if(v.task&&!this.view&&!this.busy)close(v.task);
      this.keys=v.keys??[];
    }catch(e){if(query===this.menuQuery)this.failed(e)}
  }
  async locations(key:Key,chapter:number){
    const query=++this.placeQuery;
    this.places=[];
    if(!key.slot.trim()||!key.game.trim()||!key.profile.trim()||!Number.isInteger(chapter)||chapter<1||chapter>9999)return;
    try{
      const v=await ask(0,'places',{key,chapter});
      if(query===this.placeQuery)this.places=v.places??[];
    }catch(e){if(query===this.placeQuery)this.failed(e)}
  }
  private failed(e:unknown){
    const reason=fault(e);
    if(['stopped','blocked','disabled'].includes(reason))this.hide();
    else if(this.view){
      this.view.offer=this.view.hint=this.view.seen=this.view.evidence=null;
      this.evidenceUntil=0;
      this.response=null;this.choices=null;
    }
    this.error=reason;
  }
  async start(target:Next){
    if(this.busy)return;
    if(this.dirty){this.leaving=target;return}
    await this.go(target);
  }
  private async go(target:Next){
    if(target==='end'){this.hide();return}
    const next=clean(target);
    if(!valid(next)){this.error='invalid';return}
    const previous=this.view?.task??0;
    const epoch=this.reset();
    this.busy=true;this.begun=Date.now();
    try{
      const v=await ask(previous,'start',next);
      if(this.epoch!==epoch){close(v.task);return}
      this.active=next;this.view=v;
      this.draft={...(v.saved?.notes??blank())};
      this.heartbeat=Date.now();
    }catch(e){
      if(epoch===this.epoch){close(previous);this.failed(e)}
    }finally{if(epoch===this.epoch)this.busy=false}
  }
  async continueWith(choice:'discard'|'save'|'return'){
    const target=this.leaving;
    if(!target||this.busy)return;
    if(choice==='return'){this.leaving=null;return}
    if(choice==='save'&&!await this.save())return;
    if(this.leaving===target)await this.go(target);
  }
  async save(){
    if(!this.hasNote)return false;
    return this.act('save',{previous:this.view?.saved?.stamp??null,notes:{...this.draft}});
  }
  async act(kind:string,options:object={}):Promise<boolean>{
    if(this.busy||!this.view)return false;
    if((kind==='hint'||kind==='confirm')&&(this.choices||this.view.evidence?.ticket))return false;
    const task=this.view.task;
    const epoch=this.epoch;
    this.busy=true;this.begun=Date.now();this.asked++;this.checking=false;
    this.error=this.notice='';
    this.choices=null;
    const recap=kind==='recap';
    if(['windows','look','verify','clear'].includes(kind)||kind==='cancel'&&this.view.evidence?.ticket){
      this.view.seen=this.view.hint=this.view.offer=this.view.evidence=null;
      this.evidenceUntil=0;
      this.response=null;
    }
    try{
      const v=await ask(task,recap?'current':kind,options);
      if(epoch!==this.epoch)return false;
      if(v.task!==task)throw 'stopped';
      this.view=v; this.heartbeat=Date.now();
      if(v.windows){this.choices=v.windows;this.until=this.begun+45000}
      if(v.evidence&&(kind==='look'||kind==='verify'))this.evidenceUntil=this.begun+45000;
      if(!v.evidence)this.evidenceUntil=0;
      this.response=recap?'recap':v.hint?'hint':null;
      if(kind==='save'||kind==='forget'){
        this.draft={...(v.saved?.notes??blank())};
        this.notice=kind==='save'?'kept':'deleted';
      }else if(kind==='verify')this.notice='observed';
      return true;
    }catch(e){
      if(epoch===this.epoch)this.failed(kind==='verify'&&['unknown','stale'].includes(fault(e))?'changed':
        kind==='look'&&fault(e)==='unknown'?'noMark':kind==='look'&&fault(e)==='invalid'?'zone':e);
      return false;
    }
    finally{if(epoch===this.epoch)this.busy=false}
  }
  async prompt(token:number|null,what:'recap'|'hint'|'next'){
    if(!token||token!==this.view?.task||this.leaving||this.view.offer||this.choices||this.view.evidence?.ticket)return;
    if(what==='recap')await this.act('recap');
    else await this.act('hint',{depth:what==='next'?'next':'nudge'});
  }
  pulse(now:number){
    if(!this.active&&!this.busy)return;
    this.now=now;
    if(this.choices&&now>=this.until){this.choices=null;this.error='expired'}
    if(this.busy){
      if(now-this.begun>15000)this.failed('stopped');
      return;
    }
    if(!this.view)return;
    if(now<this.heartbeat||now-this.heartbeat>6000){this.failed('stopped');return}
    if(this.evidenceUntil&&now>=this.evidenceUntil){
      void this.act('clear');
      return;
    }
    if(this.checking||now-this.heartbeat<2000)return;
    const task=this.view.task;
    const epoch=this.epoch;
    const seq=++this.asked;
    this.checking=true;
    const current=()=>epoch===this.epoch&&seq===this.asked&&this.checking;
    ask(task,'current').then(v=>{
      if(!current())return;
      if(v.task!==task||v.saved?.stamp!==this.view?.saved?.stamp)throw 'stopped';
      this.view=v;
      if(!v.screen)this.choices=null;
      if(!v.evidence)this.evidenceUntil=0;
      if(!v.hint&&this.response==='hint')this.response=null;
      this.heartbeat=Date.now();
    }).catch(()=>{if(current())this.failed('stopped')}).finally(()=>{if(current())this.checking=false});
  }
}
export const games=new Session();
