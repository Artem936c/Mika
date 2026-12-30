import type {Bundle,Receipt,Kind} from './bundle';
import {invoke} from '@tauri-apps/api/core';
import {currentMonth, type View,type Quote,type Matches,type Saved} from './paper';

import type {Version} from '../flows/model';
import {canStart,type MonthlyRun} from './monthly';
export type {MonthlyPath} from './monthly';
export class Session {
  command=$state.raw<MonthlyRun|null>(null);
  view=$state.raw<View|null>(null);
  tab=$state<'find'|'sheet'|'csv'|'text'|'word'|'scan'|'pdf'|'redact'|'legacy'|'compare'>('find');
  scanReview=$state<number|null>(null);
  #removal:{ticket:number;keep:string[]}|null=null;
  busy=$state(false);
  query=$state('');
  matches=$state.raw<Matches|null>(null);
  quote=$state.raw<Quote|null>(null);
  bundle=$state.raw<Bundle|null>(null);
  opened=$state<Kind|null>(null);
  receipt=$state.raw<Receipt|null>(null);
  saved=$state.raw<Saved|null>(null);
  month=$state(currentMonth());
  template=$state(-1);
  error=$state('');
  result=$derived(this.view?.review?.template===this.template&&this.month===this.view?.review?.period?this.view?.review:null);
  #token=0;
  #heartbeat=false;
  #probe:Promise<void>|null=null;
  #away=0;
  #checked=0;
  #lastPoll=0;
  fresh=$state(false);
  explanation=$state(false);

  targetPeriod=$state('');
  async prompt(token:number|null,show:'open'|'period'|'status'|'evidence',period?:string){
    if((token??0)!==this.#token)return;
    if(show==='open'||show==='period'){
      if(!this.#token)this.targetPeriod=period??'';
      return 'docs' as const;
    }
    if(!this.result||this.tab!=='sheet')return 'docs' as const;
    await this.verifyReport();
    if(!token||token!==this.#token)return;
    this.explanation=show==='evidence'&&!!this.result?.totals&&this.fresh&&!this.bundle?.deck.correction;
    return 'chat' as const;
  }
  enter(){
    this.#away=0;
    this.explanation=false;
  }
  leave(){
    this.quote=this.matches=null;
    this.query='';
    if(this.tab!=='sheet'||!this.result||this.busy)void this.end();
    else this.#away=Date.now();
  }
  pulse(now:number){
    if(!this.#token)return;
    if(this.#away&&(now<this.#away||now-this.#away>300_000)){void this.end();return}
    if(now<this.#checked||now-this.#checked>5000)this.fresh=false;
    void this.heartbeat();
    if(this.tab==='sheet'&&this.result?.totals&&
        (now<this.#lastPoll||now-this.#lastPoll>=2200))void this.verifyReport();
  }
  #mark(){
    this.#lastPoll=this.#checked=Date.now();
    this.fresh=true;
  }
  async verifyReport(){
    if(this.#probe)return this.#probe;
    if(!this.#token||this.busy||this.tab!=='sheet'||!this.result?.totals)return;
    const token=this.#token;
    this.#lastPoll=Date.now();
    const probe=this.#verify(token);
    this.#probe=probe;
    try{await probe}finally{if(this.#probe===probe)this.#probe=null}
  }
  async #verify(token:number){
    try{
      const ok=await this.send<boolean>('attest',{ticket:this.bundle?.ticket??null});
      if(this.#token===token&&ok)this.#mark();
    }catch(e){
      if(this.#token!==token)return;
      this.fresh=false;
      this.explanation=false;
      const code=String(e);
      if(code==='busy')return;
      this.clearSearch();
      this.opened=this.bundle=this.receipt=this.saved=null;
      try{
        if(['selection_changed','output_changed'].includes(code)){
          await this.send('discard');
          if(this.#token===token)this.error=code;
          return;
        }
        if(code==='changed'||code==='revision'){
          const next=await this.send<View>('refresh');
          if(token!==this.#token)return;
          if(next.review?.issues.length){this.view=next;return}
        }
      }catch{/* Stop before showing an unverified result. */}
      if(token===this.#token){void this.end();this.error=code}
    }
  }

  send<T>(action:string,params:object={}){
    return invoke<T>('paper_task',{token:this.#token,id:this.view?.id??0,request:{action,...params}})
  }

  reset(){
    this.#token=0;
    this.command=null;
    this.scanReview=null;
    this.#removal=null;
    this.#probe=null;
    this.#lastPoll=this.#checked=this.#away=0;
    this.fresh=this.explanation=false;
    this.view=this.quote=this.saved=this.matches=this.opened=this.bundle=this.receipt=null;
    this.template=-1;
    this.targetPeriod='';
    this.month=currentMonth();
    this.query=this.error='';
    this.busy=false;
    this.tab='find'
  }
  async end(finish=false){
    if(!this.#token)return;
    const signal=this.send(finish&&!this.busy&&!this.#probe&&this.view?'finish':'end').catch(()=>{});
    this.reset();
    await signal
  }
  async heartbeat(){
    if(!this.#token||this.#heartbeat||!this.view)return;
    this.#heartbeat=true;
    const token=this.#token;
    try{await this.send('keep')}
    catch{if(this.#token===token){this.reset();this.error='stopped'}}
    finally{this.#heartbeat=false}
  }
  async run<T>(action:string,params:object={}){
    if(this.busy||!this.#token)return;
    const token=this.#token;
    this.error='';
    this.quote=null;
    this.busy=true;
    try{
      // Avoid a race between a user gesture and a background version check.
      const id=this.view?.id;
      const draft=this.bundle?.ticket;
      if(this.#probe){
        await this.#probe;
        if(token!==this.#token||this.view?.id!==id||draft!==this.bundle?.ticket)return;
      }
      const data=await this.send<T>(action,params);
      if(this.#token===token)return data;
    }catch(e){
      if(this.#token===token){
        const code=String(e);
        if(['selection_changed','output_changed'].includes(code)&&this.bundle){
          this.opened=this.bundle=this.receipt=null;
          try{await this.send('discard')}catch{if(this.#token===token)void this.end()}
          if(this.#token!==token)return;
        }
        if(['sheet','find'].includes(this.tab)&&this.result&&['changed','revision'].includes(code)){
          this.clearSearch();
          this.fresh=this.explanation=false;
          this.opened=this.bundle=this.receipt=this.saved=null;
          try{
            const recheck=await this.send<View>('refresh');
            if(this.#token===token&&recheck.review?.issues.length){
              this.view=recheck;
              this.tab='sheet';
              return;
            }
          }catch{/* Revoked task or changed template. */}
          if(this.#token!==token)return;
        }
        if(['stopped','stale','changed','revision'].includes(code))void this.end();
        if(action==='start'||action==='begin_command')this.reset();
        if(code!=='cancelled')this.error=code;
      }
    }finally{if(this.#token===token)this.busy=false}
  }
  async launch(version:Version,period:string){
    if(this.busy||this.#token)return false;
    this.#token=Date.now()*1024+crypto.getRandomValues(new Uint16Array(1))[0]%1024;
    const response=await this.run<{desk:View;run:MonthlyRun}>('begin_command',{version,period});
    if(!response)return false;
    if(!canStart(response,version,period)){
      await this.end();
      if(!this.#token)this.error='stale';
      return false;
    }
    this.command=response.run;
    this.month=response.run.period;
    this.targetPeriod='';
    this.view=response.desk;
    this.tab='sheet';
    return true
  }
  async begin(){
    if(this.busy||this.#token)return;
    this.#token=Date.now()*1024+crypto.getRandomValues(new Uint16Array(1))[0]%1024;
    const started=await this.run<View>('start');
    if(started){
      this.view=started;
      if(started.files.length&&started.files.every(f=>f.kind==='needs_import'))this.tab='legacy';
      if(this.targetPeriod&&started.files.length>=3&&started.files.every(f=>f.kind==='xlsx')){
        this.month=this.targetPeriod;
        this.tab='sheet';
      }
      this.targetPeriod='';
    }
  }
  transferScan(review:number){
    if(this.busy||this.command||this.tab!=='scan'||!this.view)return;
    this.error='';
    this.scanReview=review;
    this.tab='pdf'
  }
  removeFromPdf(ticket:number,keep:string[]){
    if(this.busy||this.command||this.tab!=='pdf'||!this.view)return;
    this.scanReview=null;
    this.clearSearch();
    this.query='';
    this.#removal={ticket,keep};
    this.tab='redact'
  }
  takeRemoval(){
    const pending=this.#removal;
    this.#removal=null;
    return pending
  }
  async switchTab(tab:Session['tab']){
    if(this.busy||this.command||tab===this.tab)return;
    if((this.bundle||['csv','text','word','scan','pdf','redact','legacy','compare'].includes(this.tab))&&!await this.discard())return;
    this.error='';
    this.quote=null;
    if(tab==='redact'){this.clearSearch();this.query=''}
    this.tab=tab;
  }
  clearSearch(){
    this.quote=null;
    this.matches=null;
    this.error=''
  }
  async search(){
    if(!this.query.trim())return;
    this.clearSearch();
    const matches=await this.run<Matches>('search',{query:this.query});
    if(matches)this.matches=matches
  }
  async open(file:number,address:string|number){
    const result=await (typeof address==='number'
      ?this.run<Quote>('read',{file,piece:address,query:this.query})
      :this.run<Quote>('cell',{file,address}));
    if(result)this.quote=result;
  }
  async discard(){
    if(!await this.run<boolean>('discard'))return false;
    this.scanReview=null;
    this.#removal=null;
    this.opened=this.bundle=this.receipt=null;
    return true;
  }
  async stageBundle(templates:boolean){
    if(this.bundle)return;
    const next=await this.run<Bundle>('stage_bundle',{templates});
    if(next){this.#mark();this.bundle=next;this.receipt=null}
  }
  async fixBundle(){
    if(!this.bundle?.deck.correction||this.receipt)return;
    const next=await this.run<Bundle>('correct_bundle',{ticket:this.bundle.ticket});
    if(next){this.#mark();this.bundle=next}
  }
  async openResult(kind:Kind){
    if(!this.receipt||!this.bundle||!this.fresh||this.busy)return;
    this.opened=null;
    if(await this.run<boolean>('open_result',{ticket:this.bundle.ticket,kind}))this.opened=kind;
  }
  async publish(another:boolean){
    if(!this.bundle||this.bundle.deck.correction||this.receipt)return;
    const next=await this.run<Receipt>('commit_bundle',{ticket:this.bundle.ticket,another});
    if(next){this.#mark();this.receipt=next}
  }
  async check(){
    const next=await this.run<View>('inspect',{month:this.month,template:this.template});
    if(next){
      this.#mark();this.view=next;this.opened=this.bundle=this.receipt=this.saved=null;
      if(this.command&&this.result?.totals)await this.stageBundle(false)
    }
  }
  async swap(file:number){
    const next=await this.run<View>('replace',{file});
    if(next){
      this.#mark();this.clearSearch();this.view=next;this.opened=this.bundle=this.receipt=this.saved=null;
      if(this.command&&this.result?.totals)await this.stageBundle(false)
    }
  }
  async save(){const next=await this.run<Saved>('save_sheet');if(next)this.saved=next}
}

export const papers=new Session();
