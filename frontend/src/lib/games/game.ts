import ru from '../../locales/ru.json';
import en from '../../locales/en.json';
import type {Snapshot} from '../widgets/catalog';
import {isMessageKey,t} from '../i18n';
export const cues=['reflection','glints','ladder','switch','bridge','door','map','beacon','footprints','rope','key','camp','journal','objective'] as const;
export type Cue=typeof cues[number];
export type Key={game:string;profile:string;slot:string;practice:boolean};
export type Scene={place:string;chapter:number};
export type Run={key:Key;scene:Scene};
export type Notes={goal:string;text:string;cue:Cue|null};
export type Saved={stamp:number;notes:Notes};
export type Hint={depth:'nudge'|'next';cue:Cue;origin:'note'|'screen'|'practice'};
export type WindowChoice={token:number;process:string;title:string;width:number;height:number};
export const zones=['objective','journal','map'] as const;
export type Zone=typeof zones[number];
export type Probe={zone:Zone;label:string;x:number;y:number;w:number;h:number};
export type Evidence={probe:Probe;cue:Cue;x:number;y:number;ticket:number|null};
export type View={
  task:number; screen:boolean; saved:Saved|null; seen:Cue|null; hint:Hint|null; offer:number|null;
  evidence?:Evidence|null; windows:WindowChoice[]|null; keys:Key[]|null; places:Scene[]|null;
};
export function g(label:string,params?:Record<string,string|number>){
  const k='game.'+label;
  return isMessageKey(k)?t(k,params):t('game.err.unknown')
}
export const practice=(slot:string):Run=>({key:{game:'Mika / Harbor',profile:'Solo',slot,practice:true},scene:{place:'Quiet Bay',chapter:2}});
export const gameName=(key:Key)=>key.practice?g('harbor'):key.game;
export const placeName=(run:Run)=>run.key.practice?g('bay'):run.scene.place;
export function preset(zone:Zone):Probe{
  const defaults={
    objective:{x:55,y:5,w:40,h:16},
    journal:{x:6,y:12,w:54,h:26},
    map:{x:25,y:25,w:50,h:38},
  };
  return {zone,label:'',...defaults[zone]};
}
// Both languages are recognised independently of the current UI locale.
const reserved=new Set([ru['game.reserved'],en['game.reserved']].join(' ').split(' '));
export function validProbe(p:Probe,win:WindowChoice){
  const {x,y,w,h,label}=p;
  if(![x,y,w,h].every(Number.isInteger)||x<0||y<0||w<10||h<5||w>80||h>75||
      x+w>100||y+h>100||w*h>5000)return false;
  const {width,height}=win;
  if(width<128||height<96||Math.max(width,height)>8192||width*height>36000000)return false;
  const a=Math.floor(width*w/100),b=Math.floor(height*h/100);
  if(a<32||b<16||Math.max(a,b)>4096||a*b>8000000)return false;
  if(!label)return true;
  const words=label.toLowerCase().split(' ');
  return [...label].length>=3&&[...label].length<=56&&words.length<=6&&
    /^[\p{L}\p{N} '’-]+$/u.test(label)&&(label.match(/\p{L}/gu)?.length??0)>=2&&
    !words.some(w=>!w||reserved.has(w));
}
export function sector(e:Evidence){
  const {x,y,w,h}=e.probe;
  const third=(n:number)=>Math.min(2,Math.floor(n*3/100));
  return g('sector.'+(third(x+e.x*w/100)+3*third(y+e.y*h/100)));
}
export function proof(e:Evidence){
  return [g(e.ticket===null?'twoFrames':'single'),g('zone.'+e.probe.zone),sector(e)].join(' · ');
}
export function landmark(v:View){
  return v.evidence?.ticket===null&&v.evidence.cue===v.seen&&v.screen&&v.evidence.probe.label||
    (v.seen?g('cue.'+v.seen):'');
}
export function line(h:Hint,ev?:Evidence|null){
  if(h.origin==='screen'&&ev?.ticket===null&&ev.cue===h.cue&&ev.probe.label)
    return g('mark.'+h.depth+'.'+ev.probe.zone,{label:ev.probe.label});
  return g(h.depth+'.'+(h.origin==='practice'?'practice':h.cue));
}
export function clean(run:Run):Run{
  const {key,scene}=run;
  return {key:{game:key.game.trim(),profile:key.profile.trim(),slot:key.slot.trim(),practice:key.practice},
    scene:{chapter:Number(scene.chapter),place:scene.place.trim()}};
}
export function valid({key,scene}:Run){
  return !!(key.game&&key.profile&&key.slot&&scene.place&&Number.isInteger(scene.chapter)&&scene.chapter>=1&&scene.chapter<=9999);
}
export function elapsed(ms:number){
  const s=Math.floor(Math.max(0,ms)/1000);
  return [Math.floor(s/3600),Math.floor(s/60)%60,s%60].map(n=>String(n).padStart(2,'0')).join(':');
}
type Summary={active:Run|null;view:View|null;time:number;response:'recap'|'hint'|null;error:string};
export function card(s:Summary):Snapshot|null{
  if(!s.active||!s.view)return null;
  const {key}=s.active;
  const {saved,offer,seen,evidence}=s.view;
  const pending=!!evidence?.ticket;
  const confirmed=s.view.screen&&evidence?.ticket===null&&seen===evidence.cue?evidence:null;
  const hint=s.view.hint?.origin==='screen'&&!confirmed?null:s.view.hint;
  const depth=g(offer?'confirm':hint?.depth==='next'?'deep':'gentle');
  const place=g('chapter',{n:s.active.scene.chapter})+' · '+placeName(s.active);
  const now=confirmed||key.practice?landmark(s.view):'';
  const body=s.error?g('err.'+s.error):pending?g('pending'):
    s.response==='recap'?now||saved?.notes.text||g('empty'):hint?line(hint,confirmed):now;
  const source=confirmed?proof(confirmed):hint?g('origin.'+hint.origin):'';
  const first=[elapsed(s.time),depth,source].filter(Boolean).join(' · ');
  const notes=saved?.notes;
  return {status:'live',headline:gameName(key)+' · '+g('slotN',{n:key.slot}),
    lines:[first,body,place,notes?.goal?g('goalValue',{goal:notes.goal}):'',notes?.text===body?'':notes?.text].filter((x):x is string=>!!x)};
}
