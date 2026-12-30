export type Mode='work'|'play';
export type Initiative='quiet'|'important'|'usual';
export type Tuning={volume:number|null;tips:boolean;initiative:Initiative};
export type ProfileSummary={
  primary: Mode; quiet:boolean; work:Tuning; play:Tuning;
  names:string[];workday:number|null;undo:boolean;available:boolean;
};
export type Area=[number,number,number,number];
export type Screen={id:string;full:Area;work:Area;scale:number};
export type WindowChoice={title:string;process:string;frame:Area;movable:boolean};
export type Move={
  screen:number;frame:Area;fallback:boolean;
  status:'ready'|'choose'|'launch'|'unavailable';candidate:number|null;process:string;
};
export type Preview={ticket:number;screens:Screen[];windows:WindowChoice[];steps:Move[];mode:Mode};
export type Pick={slot:number;candidate:number};
export type Review={action:'review';index:number;name:string}|{action:'previous'}|{action:'scan'};
export type Action=Review|{action:'move';ticket:number;choices:Pick[]}
 | {action:'save';ticket:number;name:string;mode:Mode;selected:number[]}
 | {action:'launch';ticket:number;slot:number}|{action:'focus';ticket:number;index:number}|{action:'close';ticket:number};
export type Setting={action:'read'}|{action:'remove';index:number;name:string}|{action:'select';mode:Mode}|{action:'tune';mode:Mode;tuning:Tuning};

export const initialPicks=(p:Preview)=>p.steps.map(s=>s.status==='ready'&&s.candidate!==null?String(s.candidate):'');
export function visiblePicks(p:Preview,values:string[]):Pick[]|null {
  if(values.length!==p.steps.length)return null;
  const out:Pick[]=[];
  const used=new Set<number>();
  for(const [slot,value] of values.entries()){
    if(value==='')continue;
    if(!/^\d+$/.test(value))return null;
    const candidate=Number(value);
    const w=p.windows[candidate];
    if(!w?.movable || w.process!==p.steps[slot].process||used.has(candidate))return null;
    used.add(candidate);
    out.push({slot,candidate});
  }
  return out;
}
export function bounds(screens:Screen[]):Area{
  if(!screens.length)return [0,0,1,1];
  const all=screens.map(s=>s.full);
  const x=Math.min(...all.map(s=>s[0]));
  const y=Math.min(...all.map(s=>s[1]));
  return [x,y,Math.max(1,...all.map(s=>s[0]+s[2]-x)),Math.max(1,...all.map(s=>s[1]+s[3]-y))];
}
export function box([x,y,w,h]:Area,[a,b,width,height]:Area){
  return {left:100*(x-a)/width,top:100*(y-b)/height,width:100*w/width,height:100*h/height};
}
export function projectScreens(screens:Screen[]){
  const b=bounds(screens);
  return screens.map(s=>box(s.full,b));
}
export function style(r:ReturnType<typeof box>){
  return 'left:'+r.left+'%;top:'+r.top+'%;width:'+r.width+'%;height:'+r.height+'%;';
}
