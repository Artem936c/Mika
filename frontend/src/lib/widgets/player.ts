import {t} from '../i18n';
import type {Snapshot} from './catalog';

export type Player={app:string;artist:string;title:string;level:number|null;transport:boolean;playing:boolean;muted:boolean};
export type SessionView={ticket:number;players:Player[]};
export type Adjustment=
  | {action:'volume'|'call';percent:number}
  | {action:'transport';command:'next'|'previous'|'pause'|'play'};

export function choosePlayer(rows:Player[],chosen?:Player):number|null{
  if(!chosen)return rows.length===1?0:null;
  const found=rows.map((p,i)=>p.app===chosen.app&&p.artist===chosen.artist&&p.title===chosen.title?i:null).filter(i=>i!==null);
  return found.length===1?found[0]:null;
}
export function canAdjust(p:Player,level:number,call:boolean){
  return p.level!==null&&!p.muted&&Number.isInteger(level)&&level>=0&&level<=100&&level!==p.level&&(!call||level<p.level);
}
export function playingCard(rows:Player[]):Snapshot{
  if(!rows.length)return {status:'empty'};
  if(rows.length!==1)return {status:'live',headline:t('player.count',{n:rows.length}),lines:[t('player.choose')]};
  const p=rows[0];
  return {status:'live',headline:p.title||p.app,lines:[p.app,p.artist,p.playing?'':t('player.pause')].filter(Boolean)};
}
