import {invoke} from '@tauri-apps/api/core';
import type {Saved} from './paper';

type App='word'|'excel'|'powerpoint'|'notepad';
type State='yes'|'no'|'unknown';
type Place={kind:'paragraph';paragraph:number}|{kind:'cell';row:number;column:number}|
 {kind:'shape';slide:number;shape:number}|{kind:'line';line:number};
export type Candidate={slot:number;app:App;release:string|null;title:string;bounds:number[];issue:string|null};
export type Stage='ready'|'review'|'paused'|'conflict'|'applied'|'undone'|'unverified'|'detached';
export type Snapshot={
 revision:number;stage:Stage;place:Place;range:{start:number;end:number};
 before:string;after:string|null;current:string|null;prefix:string;suffix:string;
 modified:State;autosave:State;rebased:boolean;undo:boolean;conflict:string|null;reason:string|null;focus_changed:boolean
};
type Operation={kind:'shorten'|'continue'|'undo'|'verify'};
const transitions={shorten:['ready','review'],continue:['paused'],undo:['applied'],verify:['unverified']};

function figures(text:string){
  const pattern=/(?<date>\b(?:[0-9]{4}-[0-9]{2}-[0-9]{2}|[0-9]{1,2}[./-][0-9]{1,2}[./-][0-9]{4})\b)|[+−-]?[0-9]+(?:[ \u00a0\u202f][0-9]{3})*(?:[.,][0-9]+)?%?/g;
  const values={dates:[] as string[],numbers:[] as string[]};
  for(const m of text.matchAll(pattern))values[m.groups?.date?'dates':'numbers'].push(m[0]);
  return values
}
export function facts(before:string,after:string){
  const [a,b]=[figures(before),figures(after)];
  return (['numbers','dates'] as const).flatMap(kind=>{
    const before=a[kind].join(' · '),after=b[kind].join(' · ');
    return before===after?[]:[{kind,before:before||'—',after:after||'—'}]
  })
}

export class EditorSession {
  choices=$state.raw<Candidate[]|null>(null);
  chosen=$state.raw<Candidate|null>(null);
  snapshot=$state.raw<Snapshot|null>(null);
  saved=$state.raw<Saved|null>(null);
  error=$state('');
  busy=$state(false);
  consent=$state(false);
  canCopy=$derived(!!this.snapshot&&!['paused','unverified'].includes(this.snapshot.stage));
  canInsert=$derived(!this.busy&&this.snapshot?.stage==='review'&&!!this.snapshot.after&&
    (this.snapshot.autosave==='no'||this.consent));
  #token=0;
  #keeping=false;

  #send<T>(token:number,request:object){
    return invoke<T>('editor_task',{token,request})
  }
  #forget(){
    this.#token=0;
    this.choices=this.chosen=this.snapshot=this.saved=null;
    this.consent=this.busy=this.#keeping=false;
    this.error=''
  }
  async close(){
    const token=this.#token;
    this.#forget();
    if(token)await this.#send(token,{action:'end'}).catch(()=>{})
  }
  async keep(){
    const token=this.#token;
    if(!token||this.#keeping||(!this.choices&&!this.snapshot))return;
    this.#keeping=true;
    try{await this.#send(token,{action:'keep'})}
    catch{
      if(this.#token===token){
        void this.close();
        this.error='stopped'
      }
    }finally{if(token===this.#token)this.#keeping=false}
  }
  async #run<T>(request:object){
    const token=this.#token;
    if(!token||this.busy)return;
    this.busy=true;
    this.error='';
    this.saved=null;
    try {
      const reply=await this.#send<T>(token,request);
      if(token===this.#token)return reply
    }catch(e){
      if(token!==this.#token)return;
      const reason=String(e);
      if(['stale','stopped','timeout'].includes(reason))void this.close();
      if(reason!=='cancelled')this.error=reason
    }finally{if(token===this.#token)this.busy=false}
  }
  async list(){
    if(this.busy)return;
    const old=this.#token;
    this.#forget();
    const token=Date.now()*1024+crypto.getRandomValues(new Uint16Array(1))[0]%1024;
    this.#token=token;
    if(old){
      this.busy=true;
      await this.#send(old,{action:'end'}).catch(()=>{});
      if(this.#token!==token)return;
      this.busy=false
    }
    const choices=await this.#run<Candidate[]>({action:'list'});
    if(choices)this.choices=choices
  }
  async choose(slot:number){
    const target=this.choices?.find(v=>v.slot===slot);
    if(!target||target.issue||this.snapshot||this.busy)return;
    const snapshot=await this.#run<Snapshot>({action:'choose',slot});
    if(!snapshot)return;
    this.chosen=target;
    this.choices=null;
    this.snapshot=snapshot
  }
  async #act(step:Operation|{kind:'preview';after:string}|{kind:'insert';accept_autosave:boolean}){
    if(!this.snapshot||this.busy)return;
    this.consent=false;
    const next=await this.#run<Snapshot>({action:'step',revision:this.snapshot.revision,step});
    if(next)this.snapshot=next
  }
  preview(after:string){
    const s=this.snapshot;
    if(!s||s.undo||!['ready','review'].includes(s.stage)||!after.trim()||after===s.before||after.length>8000)return;
    return this.#act({kind:'preview',after})
  }
  insert(){
    if(!this.canInsert)return;
    return this.#act({kind:'insert',accept_autosave:this.consent})
  }
  step(step:Operation){
    if(!this.snapshot||!transitions[step.kind].includes(this.snapshot.stage)||
      (step.kind==='shorten'&&this.snapshot.undo))return;
    return this.#act(step)
  }
  async save(fragment:'before'|'proposal'){
    if(!this.canCopy||!this.snapshot||this.busy||(fragment==='proposal'&&!this.snapshot.after))return;
    this.consent=false;
    const saved=await this.#run<Saved>({action:'save',revision:this.snapshot.revision,fragment});
    if(saved)this.saved=saved
  }
}
