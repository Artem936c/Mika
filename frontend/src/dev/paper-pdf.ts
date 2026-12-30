import {removalFixture} from './paper-redact';
import {scanFixture} from './paper-scan';
import type {Coverage} from '../lib/papers/paper';
import type {Pages} from '../lib/papers/scan';
import {needed,type Approved,type Area,type Book,type Field,type Mapping,type Overlay,type Picture,type Pick,type Review} from '../lib/papers/pdf';

export const pdfFiles:Coverage[]=['Order.pdf','Schedule.pdf','Форма.pdf','Накладная.tiff'].map((name,i)=>({
  name,kind:i===3?'image':'pdf',bytes:15200+278*i,version:'24a818b8be0'+i,skips:[],
  parts:Array.from({length:[3,2,1,3][i]},(_,n)=>({label:String(n+1),units:1,skipped:null}))
}));
type Query={op:string;file:number;page:number;turn:number;ticket:number;review:number;
  plan:{pages:Pick[];entries:{file:number;field:number;value:string}[];overlays:Overlay[]};links:{cell:number}[]};
const fields=():Field[]=>['Code','Revenue','Contact','Confirmed','Region','Stage'].map((name,i)=>{
  const kind=(['text','text','text','check','radio','choice'] as const)[i];
  const options=i===3?['Yes']:i===4?['North','West']:i===5?['open','review','closed']:[];
  const area:Area=[320,160+i*102,i===3?45:465,42];
  return {name,kind,options:options.map(value=>({value,label:value==='review'?'In review':value})),
    value:['','','','Off','West','open'][i],readonly:false,required:i<2,limit:80,widgets:[{page:1,area}]}
});
function mapping(p:Pick,i:number):Mapping{
  const [w,h]=p.file===0&&p.page===3?[600,320]:[560,720];
  return {...p,width:p.turn%180?h:w,height:p.turn%180?w:h,output:i+1}
}
function picture(p:Pick,items:Field[],labels:Overlay[],small:boolean):Picture{
  const page=mapping(p,0);
  const w=p.turn%180?page.height:page.width,h=p.turn%180?page.width:page.height;
  const canvas=document.createElement('canvas');
  const scale=small?0.25:1.4;
  canvas.width=Math.round(page.width*scale);canvas.height=Math.round(page.height*scale);
  const ctx=canvas.getContext('2d')!;
  ctx.scale(scale,scale);
  ctx.fillStyle='#fff';ctx.fillRect(0,0,page.width,page.height);
  ctx.save();
  ctx.translate(page.width/2,page.height/2);ctx.rotate(Math.PI*p.turn/180);ctx.translate(-w/2,-h/2);
  const form=p.file===0&&p.page===1;
  ctx.fillStyle='#252743';ctx.fillRect(0,0,w,form?84:134);
  ctx.fillStyle='#d6d7eb';ctx.font='bold 13px sans-serif';ctx.fillText('MIKA    /    03.2026',36,31);
  ctx.fillStyle='#fff';ctx.font='bold 27px sans-serif';
  ctx.fillText(form?'Order details':p.file===2?'Подтверждение суммы':'Appendix '+p.page,36,form?65:95);
  if(form){
    for(const item of items){
      const [x,y,a,b]=item.widgets[0].area.map((n,j)=>n*(j%2?h:w)/1000);
      ctx.fillStyle='#44475b';ctx.font='16px sans-serif';ctx.fillText(item.name,36,y+b*.7);
      ctx.strokeStyle='#a4a6bb';ctx.strokeRect(x,y,a,b);
      ctx.fillStyle='#22243e';ctx.font='bold 16px sans-serif';
      ctx.fillText(item.kind==='check'?(item.value==='Off'?'':'✓'):item.options.find(o=>o.value===item.value)?.label??item.value,x+7,y+b*.7)
    }
  }else if(p.file===2){
    for(const [i,name] of ['Документ','Выручка','Контакт'].entries()){
      const y=232+98*i;
      ctx.fillStyle='#565b81';ctx.font='14px sans-serif';ctx.fillText(name,45,y-10);
      ctx.fillStyle='#edeff9';ctx.fillRect(45,y,470,48)
    }
  }else{
    for(let i=0;i<5;i++){ctx.fillStyle='#edeef2';ctx.fillRect(42,170+i*26,(i%3?0.67:0.8)*w,8)}
  }
  ctx.restore();
  for(const o of labels.filter(o=>o.file===p.file&&o.page===p.page)){
    ctx.font=o.size+'px sans-serif';ctx.fillStyle='#252743';
    ctx.fillText(o.value,3+o.area[0]*page.width/1000,(o.area[1]+o.area[3]*.5)*page.height/1000+o.size*.4)
  }
  return {width:canvas.width,height:canvas.height,mark:null,png:canvas.toDataURL().split(',')[1]}
}

function confirmed(scan:Pages|undefined,review:number){
  const cells:Approved[]=[];
  if(!review||!scan||!scan.ready||scan.review!==review)return cells;
  for(const page of scan.pages){
    page.rows.forEach((row,r)=>row.cells.forEach((cell,c)=>{
      if(cell.confirmed){
        const value=cell.confirmed;
        cells.push({file:scan.file,page:page.number,row:r+1,column:c+1,value,compact:value.includes(' ')?value.replaceAll(' ',''):null})
      }
    }))
  }
  return cells
}

export function pdfFixture(){
  const scan=scanFixture();
  const removal=removalFixture();
  let last:Pages|undefined;
  let draft:Review|undefined;
  let seq=80;
  return (request:unknown)=>{
    const r=request as {action:string;pdf:Query;ticket:number};
    const answer=removal(request,draft?.ticket);
    if(r.action==='redact')draft=undefined;
    if(answer!==undefined)return answer;
    if(r.action==='discard'||r.action==='scan'){
      draft=undefined;
      if(r.action==='discard')last=undefined;
      const response=scan(request);
      if(typeof response==='object'&&'pages' in response)last=response;
      return response
    }
    if(r.action==='save_copy'&&draft?.ticket===r.ticket){
      draft=undefined;
      return {name:'Copy.pdf',bytes:218530}
    }
    if(r.action!=='pdf')throw 'invalid';
    const q=r.pdf;
    if(q.op==='page'){
      if(q.ticket!==draft?.ticket)throw 'stale';
      return picture(draft.pages[q.page-1],draft.fields,draft.overlays,false)
    }
    draft=undefined;
    if(q.op==='edit')return true;
    if(q.op==='original')return picture(q,fields(),[],false);
    const cells=confirmed(last,q.review);
    if(q.op==='read'){
      const pages=pdfFiles[q.file].parts.map((_,i)=>mapping({file:q.file,page:i+1,turn:0},i));
      const book:Book={file:q.file,pages,fields:q.file===0?fields():[],pictures:pages.map(p=>picture(p,fields(),[],true)),cells};
      return book
    }
    if(q.op!=='preview')throw 'invalid';
    const pages=q.plan.pages.map(mapping);
    const form=pages.findIndex(p=>p.file===0&&p.page===1);
    const items=form===-1?[]:fields();
    for(const e of q.plan.entries)items[e.field].value=e.value;
    for(const field of items){
      if(needed(field))throw 'pdf_required';
      if(field.value.length>24)throw 'pdf_overflow';
      field.widgets[0].page=form+1
    }
    draft={ticket:++seq,pages,fields:items,linked:q.links.map(l=>cells[l.cell]),overlays:q.plan.overlays,
      pictures:pages.map(p=>picture(p,items,q.plan.overlays,true))};
    return draft
  }
}
