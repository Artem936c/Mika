import { Keeper } from './keeper';
import { personal } from './editor.svelte';
import { placeDesign,type Entry,type Screen } from './editor';
import { invoke } from '@tauri-apps/api/core';
import type {ProfileSummary,Setting} from './places';
import { jobFeed } from '../widgetFeed';
import { t } from '../i18n';
import { encode, restore, update, defaults, projectWidget, definition, type Change, type WidgetKey, type Slot, type Profile, type Snapshot } from './catalog';
import type { IconName } from '../icons';
import type { MessageKey } from '../i18n';

export const links=[
  ['home','layout-dashboard'],['chat','message-circle'],['pc','mouse-pointer-click'],['orders','list-checks'],
  ['widgets','layout-grid'],['commands','workflow'],['docs','file-text'],['code','code-xml'],['games','gamepad-2'],
  ['persona','sparkles'],['notes','calendar-days'],['places','mon'],['settings','set']
] as const satisfies readonly [string,IconName][];
export type Page=typeof links[number][0];
export type Tab='persona'|'providers'|'permissions'|'tools'|'project'|'memory'|'extensions'|'voice'|'island'|'hotkeys'|'costs'|'journal'|'general';
export const pageTitle=(id:Page)=>id==='notes'?t('plan.planner'):id==='places'?t('board.places'):t(('home.'+id) as MessageKey);
const prefix='mika.desk.v1.';
function load(key:string) {
  try {return localStorage.getItem(prefix+key);}
  catch {return null;}
}
function save(key:string,value:string) {
  try {localStorage.setItem(prefix+key,value);}
  catch {desk.failure='board.saveError';}
}
const loadProfile=(p:Profile)=>restore(load(p),p);

class Desk {
  layouts=$state<Record<Profile,Slot[]>>({work:loadProfile('work'),play:loadProfile('play'),call:loadProfile('call')});
  primary=$state<'work'|'play'>(load('profile')==='play'?'play':'work');
  slim=$state(load('slim')==='1');
  moment=$state(Date.now());
  quiet=$state(false);
  known=$state(false);
  busy=$state(false);
  masked=$derived(!this.known || this.quiet || this.busy);
  current=$derived<Profile>(this.quiet?'call':this.primary);
  list=$derived(this.layouts[this.current]);
  visible=$derived(this.list.filter(o=>!o.hidden));
  readings=$state.raw<Partial<Record<WidgetKey,Snapshot>>>({});
  failure=$state<MessageKey|null>(null);
  focus=$state<WidgetKey|null>(null);
  fields=$state.raw<import("./field").Measurement[]>([]);
  install(entry:Entry,displays:Screen[]){
    const p=entry.profile,key=entry.design.source;
    const next=entry.active?placeDesign(this.layouts[p],entry.design,displays):
      update(this.layouts[p],{key,type:'patch',pinned:false});
    this.layouts[p]=next;save(p,encode(next));
    if(entry.active&&this.current===p)this.focus=key;
  }
  keepPin=$derived(!this.masked&&this.visible.some(p=>p.key==='region'&&p.pinned));
  fieldData=(values:import("./field").Measurement[],id:number|null)=>{
    this.fields=values;personal.task=id;if(id===null)personal.dismiss('region');
  };
  keeper=new Keeper(
    task=>invoke('widget_field',{task,request:{action:'sample'}}),
    task=>{void invoke('widget_field',{task,request:{action:'stop'}}).catch(()=>{});},
    (id,v)=>this.fieldData(v,id)
  );
  project(key:WidgetKey) {
    return projectWidget(definition(key),this.readings[key]??null,this.current,
      this.busy||!this.known||(!personal.book&&!this.quiet)||!this.visible.some(o=>o.key===key));
  }

  toggleRail(){
    this.slim=!this.slim;
    save('slim',this.slim?'1':'0');
  }

  profiles=$state.raw<ProfileSummary|null>(null);
  workday=$state(false);
  private revision=0;
  async profile(request:Setting={action:'read'}){
    const seq=++this.revision;
    const value=await invoke<ProfileSummary>('desk_profile',{request});
    if(seq===this.revision && value){
      this.profiles=value;
      this.primary=value.primary;
      save('profile',value.primary);
    }
    return value;
  }

  async select(p: Profile){
    if(this.busy || p===this.current) return;
    this.busy=true;
    this.failure=null;
    try{
      if((p==='call')!==this.quiet) {
        const ok=await invoke<boolean>('mic_preference',{action:p==='call'?'quiet':'resume'});
        if (!ok) throw Error('profile');
        await jobFeed.refresh(true);
        if(!jobFeed.value.ready || jobFeed.value.masked!==(p==='call')) throw Error('status');
        this.quiet=p==='call';
      }
      const state=await this.profile(p!=='call'&&p!==this.primary?{action:'select',mode:p}:{action:'read'});
      if(!state||state.quiet!==(p==='call'))throw Error('profile');
    }catch{this.failure='home.profileBusy';}
    finally {this.busy=false;}
  }

  place(c:Change|'reset'){
    const p=this.current;
    this.failure=null;
    const next=c==='reset'?defaults(p):update(this.list,c);
    this.layouts[p]=next;
    save(p,encode(next));
  }
}

export const desk=new Desk();
