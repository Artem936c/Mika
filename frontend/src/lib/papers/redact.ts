import type {Box} from './scan';
import type {Area,Approved} from './pdf';

export type Summary={review:number;pages:number;hints:Hint[]};
export type Hint={page:number;kind:'field'|'text'|'image';field:string|null;value:string;retain:boolean};
export type Locations={width:number;height:number;text:boolean;image:boolean;field:boolean;uncertain:boolean;areas:Box[]};
export type Proposal={id:number;pages:Locations[];missing:number[]};
export type Extra={page:number;target:number;area:Area};
export type Checked={ticket:number;coverage:{pages:number;regions:number;kept:number;checks:string[]}};
export type Point=[number,number];

export function phrases(input:string):string[]|null{
  const values=input.split(/\r?\n/).map(line=>line.trim()).filter(Boolean);
  if(values.length>8||new Set(values).size!==values.length||values.some(s=>
    Array.from(s).length>256||/[\p{Cc}\u202a-\u202e\u2066-\u2069\ufffd]/u.test(s)||!/[\p{L}\p{N}]/u.test(s)
  ))return null;
  return values
}

export function controls(linked:Approved[]){
  const values=linked.map(v=>v.compact??v.value).filter(v=>/^\d[\d .,]*$/.test(v));
  return [...new Set(values)].slice(0,8)
}

// Use the displayed page, excluding the scroll container and surrounding
// padding. All edges round away from the selected pixels.
export function rectangle(a:Point,b:Point,box:{left:number;top:number;width:number;height:number}):Area|null{
  if(box.width<=0||box.height<=0||![...a,...b,box.left,box.top,box.width,box.height].every(Number.isFinite))return null;
  const clamp=(v:number)=>Math.max(0,Math.min(1000,v));
  const x=(v:number)=>clamp((v-box.left)*1000/box.width);
  const y=(v:number)=>clamp((v-box.top)*1000/box.height);
  if(x(a[0])===x(b[0])||y(a[1])===y(b[1]))return null;
  const left=Math.floor(x(Math.min(a[0],b[0]))),top=Math.floor(y(Math.min(a[1],b[1])));
  return [left,top,Math.ceil(x(Math.max(a[0],b[0])))-left,Math.ceil(y(Math.max(a[1],b[1])))-top]
}

export function canVerify(plan:Proposal,visited:boolean[],added:Extra[]){
  if(visited.length!==plan.pages.length||!visited.every(Boolean)||added.length>128)return false;
  if(!added.length&&!plan.pages.some(p=>p.areas.length))return false;
  if(added.some(({page,area:[x,y,w,h]})=>page<1||page>plan.pages.length||
      x<0||y<0||w<=0||h<=0||x+w>1000||y+h>1000))return false;
  return plan.missing.every(i=>added.some(a=>a.target===i))
}
