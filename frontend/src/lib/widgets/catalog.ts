import { t, type MessageKey } from '../i18n';
import type { IconName } from '../icons';

export const catalog=[
  {key:'today', icon:'calendar-days', name:'board.today', description:'board.what.today', tone:'#bba0ff'},
  {key:'todos', icon:'circle-check', name:'board.todos', description:'board.what.todos', tone:'#64e8c2'},
  {key:'time', icon:'timer', name:'board.time', description:'board.what.time', tone:'#bba0ff'},
  {key:'notes', icon:'notebook-pen', name:'board.notes', description:'board.what.notes', tone:'#eabd82'},
  {key:'weather', icon:'cloud-sun', name:'board.weather', description:'board.what.weather', tone:'#89c6ff'},
  {key:'rates', icon:'wallet', name:'board.rates', description:'board.what.rates', tone:'#9bdcc7'},
  {key:'player', icon:'music', name:'board.player', description:'board.what.player', tone:'#f4accc'},
  {key:'inbox', icon:'inbox', name:'board.inbox', description:'board.what.inbox', tone:'#89c6ff'},
  {key:'load', icon:'cpu', name:'board.load', description:'board.what.load', tone:'#bba0ff'},
  {key:'places', icon:'layout-dashboard', name:'board.places', description:'board.what.places', tone:'#64e8c2'},
  {key:'quick', icon:'zap', name:'board.quick', description:'board.what.quick', tone:'#bba0ff'},
  {key:'region', icon:'scan', name:'board.region', description:'board.what.region', tone:'#eabd82'},
  {key:'orders', icon:'list-checks', name:'board.orders', description:'board.what.orders', tone:'#89c6ff'},
  {key:'runs', icon:'activity', name:'board.runs', description:'board.what.runs', tone:'#9bdcc7'},
  {key:'report', icon:'file-spreadsheet', name:'board.report', description:'board.what.report', tone:'#f4accc'},
  {key:'game', icon:'gamepad-2', name:'board.game', description:'board.what.game', tone:'#89c6ff'},
] as const satisfies ReadonlyArray<{key:string; icon: IconName; name:MessageKey; description:MessageKey; tone:string}>;

export type Definition=(typeof catalog)[number];
export type WidgetKey=Definition['key'];
export type Size='S'|'M'|'L';
export type Profile='work'|'play'|'call';
export const sizes:readonly Size[]=['S','M','L'];
export const profileNames:readonly Profile[]=['work','play','call'];
export const definition=(key:WidgetKey):Definition=>catalog.find(w=>w.key===key)!;
export const isKey=(key:unknown):key is WidgetKey=>catalog.some(w=>w.key===key);
export interface Rect {x:number; y:number; width:number; height:number}
export type Slot=Rect & {key:WidgetKey; size:Size; hidden:boolean; top:boolean; through:boolean; pinned:boolean};
const presets:Record<Size,[number,number]> = {S:[270,155], M:[356,225], L:[536,306]};

export function slot(key:WidgetKey, size:Size='M'):Slot {
  return {key, size, hidden:false,top:true,through:false,pinned:false,
    x:24,y:24,width:presets[size][0],height:presets[size][1]};
}

export function defaults(profile:Profile):Slot[] {
  const keys:Record<Profile,WidgetKey[]>={
    work:['todos','time','inbox'],play:['game','load','time'],call:['time','load']
  };
  return keys[profile].map(key=>slot(key));
}

const fit=(n:number,l:number,h:number)=>Math.max(l,Math.min(h,Math.round(n)));
const parse=(v:unknown,b:number,l:number,h:number):number=>typeof v==='number' && Number.isFinite(v)?fit(v,l,h):b;
function clean(raw:unknown):Slot|null {
  if(!raw || typeof raw!=='object') return null;
  const o=raw as Partial<Slot>;
  if(!isKey(o.key)) return null;
  const base=slot(o.key, o.size==='L'||o.size==='S'?o.size:'M');
  return {...base,hidden:o.hidden===true,top:o.top!==false,through:o.through===true,
    pinned:o.pinned===true && !o.hidden,
    x:parse(o.x,24,-99999,99999),y:parse(o.y,24,-99999,99999),
    width:parse(o.width,base.width,224,960),height:parse(o.height,base.height,144,900)};
}
function safe(rows:unknown[]):Slot[]{
  const out:Slot[]=[];
  for (const raw of rows.slice(0,64)){
    const entry=clean(raw);
    if (entry && !out.some(w=>w.key===entry.key)) out.push(entry);
  }
  return out;
}

/** Geometry and keys only. Data and authorisations never enter the layout. */
export const encode=(rows:readonly Slot[])=>JSON.stringify({version:1,rows:safe([...rows])});
export function restore(json:string|null,profile:Profile):Slot[] {
  try {
    const o=JSON.parse(json??'null');
    if (o?.version===1 && Array.isArray(o.rows)) return safe(o.rows);
  }catch { /* Ignore malformed or old layouts. */ }
  return defaults(profile);
}
export type Change={key:WidgetKey} & (
  {type:'add'|'hide'}|{type:'move';to:number}|
  ({type:'patch'} & Partial<Omit<Slot,'hidden'|'key'>>)
);
export function update(list:readonly Slot[], c:Change):Slot[]{
  const i=list.findIndex(v=>v.key===c.key);
  if (i===-1) return c.type==='add'?[...list,slot(c.key)]:[...list];
  const out=list.slice();
  if (c.type==='move'){
    out.splice(i,1);
    out.splice(fit(c.to,0,out.length),0,list[i]);
  } else if(c.type==='patch'){
    const base=c.size ? {...list[i], width:presets[c.size][0],height:presets[c.size][1]}:list[i];
    out[i]=clean({...base,...c})!;
  } else {
    out[i]=c.type==='hide'?{...list[i],hidden:true,pinned:false}:{...list[i],hidden:false};
  }
  return out;
}

export function position(rect:Rect,screens:readonly Rect[]):Rect {
  const overlap=(s:Rect)=>Math.max(0,Math.min(s.x+s.width,rect.x+rect.width)-Math.max(s.x,rect.x))*
      Math.max(0,Math.min(s.y+s.height,rect.y+rect.height)-Math.max(s.y,rect.y));
  const s=screens.reduce((a,b)=>overlap(b)>overlap(a)?b:a,screens[0]??rect);
  const width=Math.min(rect.width,s.width),height=Math.min(rect.height,s.height);
  const snap=(n:number,l:number,r:number)=>n<l+14?l:n>r-14?r:n;
  return {width,height,x:snap(rect.x,s.x,s.x+s.width-width),y:snap(rect.y,s.y,s.y+s.height-height)};
}

export type Snapshot={status:'live'|'empty'|'unlinked'|'offline';headline?:string;lines?:readonly string[];progress?:number};
export interface Projection {
  key:WidgetKey;status:Snapshot['status']|'masked';headline:string;lines:string[];progress?:number;
}
const limit=(s:string)=>s.trim().replace(/[\u0000-\u001f\u007f]/g,' ').slice(0,160);
export function projectWidget(spec:Definition,snapshot:Snapshot|null,profile:Profile,hidden=false):Projection {
  const status=hidden || (profile==='call' && spec.key!=='load')?
    'masked':snapshot?.status??'unlinked';
  if(status!=='live'||!snapshot) return {key:spec.key,status,headline:status==='live'?'':t('board.'+status as MessageKey),lines:[]};
  const out:Projection={key:spec.key,status,headline:limit(snapshot.headline??''),lines:(snapshot.lines??[]).slice(0,5).map(limit)};
  if(typeof snapshot.progress==='number' && Number.isFinite(snapshot.progress)) out.progress=fit(snapshot.progress,0,100);
  return out;
}

export function parseProjection(raw:unknown):Projection|null {
  if(!raw || typeof raw!=='object') return null;
  const o=raw as Partial<Projection>;
  if(!isKey(o.key)||typeof o.headline!=='string'||o.headline.length>160||!Array.isArray(o.lines)||
      o.lines.length>5||!o.lines.every(k=>typeof k==='string' && k.length<=160)) return null;
  if(o.status==='masked'||o.status==='empty'||o.status==='unlinked'||o.status==='offline'){
    if (o.lines.length || o.progress!==undefined) return null;
    return {key:o.key,status:o.status,headline:t('board.'+o.status as MessageKey),lines:[]};
  }
  if(o.status!=='live'|| (o.progress!==undefined && (!Number.isInteger(o.progress)||o.progress<0||o.progress>100))) return null;
  return projectWidget(definition(o.key),{status:'live',headline:o.headline,lines:o.lines,progress:o.progress},'work');
}
