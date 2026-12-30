import {invoke} from '@tauri-apps/api/core';
import {type WidgetKey,type Profile,isKey} from './catalog';
import {selectActive,type Field,type Book,type Design,type Entry,type Trial,type Rule} from './editor';
import type {MessageKey} from '../i18n';
type Signal={id:number;source:WidgetKey;scope:number;reaction:Rule['reaction'];code:MessageKey;fired:boolean;collapse:boolean};
type Start={key:WidgetKey;shown:Field[];trial:boolean};
type Change={action:'save';id:number|null;profile:Profile;design:Design}|{action:'remove'|'toggle';id:number};
export const testDesign=(request:object)=>invoke<Trial>('widget_design',{request});
export const dictate=(token:number,action:'start'|'finish'|'cancel')=>invoke<import('./editor').Edit|null>('widget_dictate',{token,action});

class Personal {
  book=$state.raw<Book|null>(null);
  start=$state.raw<Start|null>(null);
  signals=$state.raw<Partial<Record<WidgetKey,Signal>>>({});
  current=$state<Profile>('work');
  task=$state<number|null>(null);
  run=$state<number|null>(null);
  error=$state(false);
  private open=false;
  private seq=0;
  active(key:WidgetKey){
    if(!this.book||!this.open)return;
    return selectActive(this.book.library.entries,this.current,key);
  }
  edit(key:WidgetKey='region',shown:Field[]=[],trial=false){
    if(this.open)this.start={key,shown:[...shown],trial};
  }
  show(profile:Profile,show:boolean){
    if(this.open===show&&profile===this.current)return;
    this.open=show;this.current=profile;this.seq++;
    this.start=this.book=null;this.signals={};this.error=false;
    if(show)void this.read();
  }
  async read(){
    if(!this.open)return;
    const seq=++this.seq;
    try{
      const book=await invoke<Book>('personal_widgets',{request:{action:'list'}});
      if(seq!==this.seq)return;
      if(!book?.library)throw Error();
      this.book=book;this.error=false;
      return book;
    }catch{
      if(seq===this.seq)this.error=true;
    }
  }
  async change(revision:number,change:Change){
    if(!this.open)throw 'blocked';
    const seq=++this.seq;
    const book=await invoke<Book>('personal_widgets',{request:{revision,...change}});
    if(seq!==this.seq||!book?.library)throw 'conflict';
    this.book=book;
    const id=book.saved??change.id;
    this.signals=Object.fromEntries(Object.entries(this.signals).filter(([,s])=>s.id!==id));
    return book;
  }
  receive(s:Signal){
    if(!s||!isKey(s.source)||!this.open||this.active(s.source)?.id!==s.id||
      s.source==='region'&&s.scope!==this.task||!['region','load','runs'].includes(s.source))return;
    if(!['pw.alert.ready','pw.alert.error','pw.alert.above','pw.alert.changed','pw.alert.missing'].includes(s.code))return;
    this.signals={...this.signals,[s.source]:s};
  }
  signal(e:Entry|undefined){
    if(!e)return;
    const k=e.design.source,s=this.signals[k];
    if(s?.id!==e.id||k==='region'&&s.scope!==this.task||k==='runs'&&s.scope!==this.run)return;
    return s;
  }
  dismiss(k:WidgetKey){
    const next={...this.signals};delete next[k];this.signals=next;
  }
}
export const personal=new Personal();
