import type {Fragment} from './scan';

export type Area=[number,number,number,number];
export type Pick={file:number;page:number;turn:number};
export type Mapping=Pick&{width:number;height:number;output:number};
export type Approved={file:number;page:number;row:number;column:number;value:string;compact:string|null};
export type Field={
  name:string;kind:'text'|'check'|'radio'|'choice';readonly:boolean;required:boolean;limit:number;
  options:{value:string;label:string}[];widgets:{page:number;area:Area}[];value:string;cell?:number
};
export type Picture=Fragment['image'];
export type Book={file:number;pages:Mapping[];fields:Field[];pictures:Picture[];cells:Approved[]};
export type Review={ticket:number;pages:Mapping[];fields:Field[];pictures:Picture[];linked:Approved[];overlays:Overlay[]};
export type Overlay={file:number;page:number;area:Area;size:number;value:string;cell?:number};
type Entry={file:number;field:number;value:string};
type Link={overlay:boolean;index:number;cell:number};

export function range(value:string,count:number):number[]|null{
  const numbers=new Set<number>();
  if(value.length>256||count<1||count>60)return null;
  for(const part of value.split(',')){
    const match=part.trim().match(/^([1-9]\d?)(?:\s*[-–]\s*([1-9]\d?))?$/);
    if(!match)return null;
    const a=Number(match[1]),b=Number(match[2]??a);
    if(a>b||b>count)return null;
    for(let n=a;n<=b;n++){
      if(numbers.has(n))return null;
      numbers.add(n)
    }
  }
  return [...numbers]
}

export function replaceRange(pages:Pick[],file:number,selected:number[]){
  const from=pages.findIndex(p=>p.file===file);
  const result=pages.filter(p=>p.file!==file);
  const insert=selected.map(page=>pages.find(p=>p.file===file&&p.page===page)??{file,page,turn:0});
  result.splice(from<0?result.length:from,0,...insert);
  return result
}

export function movePage(pages:Pick[],from:number,to:number){
  const ordered=[...pages];
  if(!pages[from]||!pages[to])return ordered;
  ordered.splice(to,0,...ordered.splice(from,1));
  return ordered
}

export function turnArea([x,y,w,h]:Area,turn:number):Area{
  switch(turn){
    case 90:return [1000-y-h,x,h,w];
    case 180:return [1000-x-w,1000-y-h,w,h];
    case 270:return [y,1000-x-w,h,w];
    default:return [x,y,w,h]
  }
}
export const needed=(f:Field)=>f.required&&(!f.value.trim()||(['check','radio'].includes(f.kind)&&f.value==='Off'));
export function unfilled(books:Record<number,Book>,pages:Pick[]){
  return pages.flatMap(({file,page},index)=>books[file]?.fields.some(f=>needed(f)&&f.widgets.some(w=>w.page===page))?[index]:[])
}

export function makePlan(books:Record<number,Book>,pages:Pick[],labels:Overlay[]){
  const entries:Entry[]=[],links:Link[]=[],overlays:Omit<Overlay,'cell'>[]=[];
  for(const source of Object.values(books)){
    source.fields.forEach((item,field)=>{
      if(!pages.some(p=>p.file===source.file&&item.widgets.some(w=>w.page===p.page)))return;
      if(item.cell!==undefined)links.push({overlay:false,index:entries.length,cell:item.cell});
      entries.push({file:source.file,field,value:item.value})
    });
  }
  for(const label of labels){
    const {file,page,area,size,value,cell}=label;
    if(!pages.some(p=>p.file===file&&p.page===page))continue;
    if(cell!==undefined)links.push({overlay:true,index:overlays.length,cell});
    overlays.push({file,page,area,size,value})
  }
  return {plan:{pages,entries,overlays},links}
}
