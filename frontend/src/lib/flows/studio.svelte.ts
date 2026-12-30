import {invoke} from '@tauri-apps/api/core';
import {tick} from 'svelte';
import {begin,applyEdit,undo,redo,same,trial,voiceEdit, type Draft} from './draft';
import {word} from './create';
import type {Launch} from './starts';
import {starts} from './starts.svelte';
import type {Flow,Head,Version,Issue,Op} from './model';
import {label} from './demo';
import {toolLabel} from '../chat';
import {t} from '../i18n';
export type Source={version_key:string;kind:'history'|'skill';name:string;source_no:number;captured_at:number|null;steps:{tool:string|null}[];state:string};

export const call=<T>(action:string,args:object={})=>invoke<T>('flow_library',{request:{action,...args}});
export const opTitle=(o:Op)=>o.kind==='do'?word('job.'+o.job):o.kind==='element'?label('target.'+o.step.target):
  o.kind==='legacy'?t(toolLabel(o.tool)):word('op.'+o.kind);
export const title=(f:Flow,id:string)=>{
  const n=f.nodes.find(n=>n.id===id);
  if(!n)return id==='end'||id==='stop'?word(id):word('select');
  if(n.label)return n.label;
  const o=n.op;
  if(o.kind==='check'||o.kind==='ask'||o.kind==='wait'||o.kind==='repeat'){
    const name=f.params.find(p=>p.id===o.input)?.name;
    if(o.kind==='ask')return name||word('select');
    if(o.kind==='repeat')return word('job.'+o.job)+' × '+o.limit;
    if(o.kind==='wait')return word('signal.'+o.signal);
    return [word('test.'+o.test),name].filter(Boolean).join(' · ');
  }
  return opTitle(o);
};
type Expansion={local:boolean;telegram?:import('./telegram').TelegramPath|null;selection?:import('../selection').SelectionPath|null;replay?:boolean;monthly?:import('../papers/session.svelte').MonthlyPath|null;cost:number;steps:{step:string;version:Version|null;address:string;effects:string[]}[]};
type Change=Parameters<typeof applyEdit>[2];
type Pane='run'|'edit'|'versions'|'trial'|'show';
class Studio{
  heads=$state.raw<Head[]>([]);
  sources=$state.raw<Source[]|null>(null);
  draft=$state.raw<Draft|null>(null);
  saved=$state.raw<Flow|null>(null);
  revision=$state.raw<Head[]>([]);
  expansion=$state.raw<Expansion|null>(null);
  previous=$state.raw<{flow:Flow;version:Version}|null>(null);
  pane=$state<Pane>('edit');
  active=$state('');
  error=$state('');
  nativeIssue=$state.raw<Issue|null>(null);
  showing=$state(false);
  busy=$state(false);
  graph=$state(true);
  tab=$state<'step'|'params'|'setup'>('step');
  dirty=$derived(!!this.draft&&(!this.saved||!same(this.saved,this.draft.flow)));
  plan=$derived(this.draft?trial(this.draft.flow):null);
  input=$state('');
  correction=$state('');
  mic=$state<'idle'|'live'|'wait'>('idle');
  opening:Launch|null=null;
  private token=0;
  private epoch=0;
  private stopMic(){
    if(this.mic!=='idle')void invoke('flow_dictate',{token:this.token,action:'cancel'}).catch(()=>{});
    this.mic='idle';this.token++;
  }
  cleanup(){
    this.opening=null;if(this.pane==='run')this.pane='edit';
    this.stopMic();
    this.sources=null;
    this.showing=false;
  }
  mask(){
    this.epoch++;this.busy=false;this.cleanup();
    this.input=this.correction=this.error='';
    this.expansion=this.previous=this.nativeIssue=null;
    // Keep the unsaved definition while hidden. Transient run values do
    // not survive switching profiles or a call.
    if(this.draft&&Object.keys(this.draft.once).length)this.draft={...this.draft,once:{}};
    this.revision=[];this.heads=[];this.pane='edit';
  }
  private async do<T>(work:()=>Promise<T>,done:(reply:T)=>void){
    if(this.busy)return;
    this.busy=true;this.error='';this.nativeIssue=null;
    const epoch=this.epoch;
    try{
      const answer=await work();
      if(epoch===this.epoch)done(answer);
    }catch(e){
      if(epoch!==this.epoch)return;
      if(e&&typeof e==='object'&&'reason' in e){
        this.nativeIssue=e as Issue;
        this.locate(this.nativeIssue);
      }else this.error=typeof e==='string'&&['format','blocked','stale'].includes(e)?e:'storage';
    }finally{if(epoch===this.epoch)this.busy=false;}
  }
  async speak(editing=false){
    if(this.mic==='wait'||this.busy)return;
    if(this.mic==='live'){
      this.mic='wait';
      try{await invoke('flow_dictate',{token:this.token,action:'finish'});}
      catch{this.stopMic();this.error='mic';}
      return;
    }
    this.error='';
    const token=this.token=Math.max(this.token+1,Date.now());
    const initial=editing?this.correction:this.input;
    const draft=this.draft;
    this.mic='live';
    try{
      const phrase=await invoke<string|null>('flow_dictate',{token,action:'start'});
      if(phrase&&token===this.token&&draft===this.draft&&(editing?this.correction:this.input)===initial){
        if(editing)this.correction=phrase.trim().slice(0,160);
        else this.input=phrase.trim().slice(0,480);
      }
    }catch{if(token===this.token)this.error='mic';}
    finally{if(token===this.token)this.mic='idle';}
  }
  refresh(){return this.do(()=>call<Head[]>('list'),r=>this.heads=r);}
  private top(){void tick().then(()=>document.querySelector<HTMLElement>('[data-scroll]')?.scrollTo(0,0));}
  private set(d:Draft|null){
    this.stopMic();this.error=this.input=this.correction='';this.active=d?.flow.first??'';
    this.draft=d;this.pane='edit';this.saved=d?.version?d.flow:null;this.sources=null;
    this.tab=this.active?'step':'setup';this.revision=[];this.previous=null;this.nativeIssue=null;this.expansion=null;
    this.top();
  }
  create(o:Parameters<typeof begin>[0]){
    try{this.set(begin(o));}catch(e){this.error=e instanceof Error?e.message:'format';}
  }
  library(){
    if(this.busy)return;
    this.set(null);void this.refresh();
  }
  select(id:string){
    this.tab='step';this.active=id;
  }
  locate(i:Issue){
    this.pane='edit';
    if(this.draft?.flow.nodes.some(n=>n.id===i.step))this.select(i.step);
    else this.tab=i.port==='parameter'||i.port==='input'?'params':'setup';
  }
  edit(change:Change){
    if(!this.draft||this.busy)return;
    this.error='';this.nativeIssue=null;
    const d=this.draft;
    try{
      this.draft=applyEdit(d,d.revision,change);
      if(change.edit==='add'||change.edit==='replaceDemo')this.select('s'+d.nextNode);
      if(change.edit==='remove')this.active=this.draft.flow.nodes[0]?.id??'';
    }catch(e){this.error=e instanceof Error?e.message:'format';}
  }
  history(direction:'undo'|'redo'){
    if(!this.draft||this.busy)return;
    this.draft=direction==='undo'?undo(this.draft):redo(this.draft);
    if(!this.draft.flow.nodes.some(n=>n.id===this.active))this.active=this.draft.flow.first;
    this.error='';this.nativeIssue=null;
  }
  adjust(){
    const d=this.draft;
    if(!d||this.busy)return;
    const updated=voiceEdit(d,this.correction);
    if(d===updated){this.error='voice';return;}
    this.draft=updated;this.tab='params';this.error=this.correction='';this.nativeIssue=null;
  }
  browse(){
    if(this.sources){this.sources=null;return;}
    return this.do(()=>invoke<Source[]>('preview_flow_sources'),rows=>{
      this.sources=rows.filter(r=>r.kind==='skill'||r.kind==='history').filter(r=>['linked','ready','changed'].includes(r.state));
    });
  }
  useSource(key:string){return this.do(()=>call<Flow>('source',{key}),flow=>this.create({via:'history',flow}));}
  launch(v:Launch){
    if(this.dirty||this.busy||this.pane==='run'||this.input.trim()||this.correction.trim()||this.mic!=='idle'){
      starts.message='occupied';return;
    }
    const version=v.rule.version;
    this.opening=v;
    return this.do(async()=>{
      const flow=await call<Flow>('read',{version});
      const expanded=await call<Expansion>('check',{flow,base:version});
      return {flow,expanded};
    },({flow,expanded})=>{
      if(this.opening!==v)return;
      if(this.dirty||this.input.trim()||this.correction.trim()){
        this.opening=null;starts.message='occupied';return;
      }
      this.create({via:'version',flow,version});
      if(!this.error){this.expansion=expanded;this.pane='run'}
    });
  }
  open(version:Version,copy=false){
    return this.do(()=>call<Flow>('read',{version}),flow=>{
      if(copy)this.create({via:'copy',flow:{...flow,name:(word('copied')+' · '+flow.name).slice(0,60)}});
      else this.create({via:'version',flow,version});
    });
  }
  remove(base:Version){return this.do(()=>call('delete',{base}),()=>this.heads=this.heads.filter(h=>h.version.id!==base.id));}
  save(copy=false){
    const d=this.draft;
    if(!d||d.unresolved.length||this.plan?.errors.length)return;
    const flow=copy?{...d.flow,phrase:''}:d.flow;
    return this.do(()=>call<Version>('save',{flow,base:copy?null:d.version}),version=>{
      this.saved=flow;
      this.draft={...d,flow,version};
      this.heads=[{version,name:flow.name,phrase:flow.phrase,count:flow.nodes.length,changed:Date.now()},
        ...this.heads.filter(h=>h.version.id!==version.id)];
    });
  }
  versions(){
    const v=this.draft?.version;
    if(v)return this.do(()=>call<Head[]>('history',{id:v.id}),heads=>{this.revision=heads;this.pane='versions';this.previous=null;this.top();});
  }
  compare(version:Version){
    return this.do(()=>call<Flow>('read',{version}),flow=>this.previous={flow,version});
  }
  restore(){
    const base=this.draft?.version,p=this.previous;
    if(base&&p&&!this.dirty)return this.do(()=>call<Version>('restore',{base,chosen:p.version}),version=>this.create({via:'version',flow:p.flow,version}));
  }
  run(){
    this.opening=null;
    const d=this.draft;
    if(!d?.version||this.dirty||this.plan?.errors.length||d.unresolved.length)return;
    return this.do(()=>call<Expansion>('check',{flow:d.flow,base:d.version}),expanded=>{
      this.expansion=expanded;this.pane='run';this.top();
    });
  }
  consume(){
    if(this.draft)this.draft={...this.draft,once:{}};
  }
  preview(){
    const d=this.draft;
    if(!d||this.plan?.errors.length||d.unresolved.length)return;
    return this.do(()=>call<Expansion>('check',{flow:d.flow,base:d.version}),expanded=>{this.expansion=expanded;this.pane='trial';this.top();});
  }
}
export const studio=new Studio();
