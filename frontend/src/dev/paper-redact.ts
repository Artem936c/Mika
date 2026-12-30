import type {Picture} from '../lib/papers/pdf';
import type {Checked,Extra,Locations,Proposal,Summary} from '../lib/papers/redact';

const token='ORCHID947';
type Query={op:string;review:number;page:number;plan:number;ticket:number;remove:string[];keep:string[];extra:Extra[];source:{kind:string;ticket:number}};
type Request={action:string;ticket:number;redact:Query;pdf:Query};
const first:Locations={width:540,height:720,field:true,text:true,image:false,uncertain:false,areas:[
  {x:204,y:234,w:143,h:29},{x:205,y:285,w:260,h:37}
]};
const second:Locations={width:540,height:720,field:false,text:false,image:true,uncertain:true,areas:[
  {x:45,y:233,w:175,h:32}
]};
function pageImage(page:number,final:boolean,manual:Extra[]):Picture{
  const surface=document.createElement('canvas');
  surface.width=810;surface.height=1080;
  const ctx=surface.getContext('2d')!;
  ctx.scale(1.5,1.5);
  ctx.fillStyle='#fff';ctx.fillRect(0,0,540,720);
  ctx.fillStyle='#2a2946';ctx.fillRect(0,0,540,106);
  ctx.fillStyle='#cdcfeb';ctx.font='bold 12px sans-serif';
  ctx.fillText('MIKA    /    03.2026',46,38);
  ctx.fillStyle='#fff';ctx.font='bold 24px sans-serif';
  ctx.fillText(page===1?'Order confirmation':'Appendix',46,77);
  ctx.fillStyle='#303148';
  if(page===1){
    for(const [i,[label,value]] of [['Code','017'],['Revenue','96200'],['Contact',token],['Other contact',token]].entries()){
      const top=153+i*51;
      ctx.font='17px sans-serif';
      ctx.fillText(label,48,top);
      if(i===3){ctx.strokeStyle='#9d9fb2';ctx.strokeRect(205,285,260,37)}
      ctx.font='bold 18px sans-serif';ctx.fillText(value,213,top)
    }
  }else{
    ctx.font='20px sans-serif';ctx.fillText('Receipt contact',50,211);ctx.fillText(token,50,255)
  }
  for(let n=0;n<6;n++){
    ctx.fillStyle='#ededf4';ctx.fillRect(46,386+n*25,435-n%3*47,7)
  }
  if(final){
    ctx.fillStyle='black';
    for(const {x,y,w,h} of (page===1?first:second).areas)ctx.fillRect(x,y,w,h);
    for(const {area:[x,y,w,h]} of manual.filter(v=>v.page===page))ctx.fillRect(x*.54,y*.72,w*.54,h*.72)
  }
  return {width:810,height:1080,png:surface.toDataURL().split(',')[1],mark:null}
}

export function removalFixture(){
  let pages=2,review=0,plan=0,checked=0,receipt=0,report=0;
  let unavailable=true;
  let manual:Extra[]=[];
  return (request:unknown,previous:number|undefined)=>{
    const r=request as Request;
    if(r.action==='discard'){
      review=plan=checked=receipt=report=0;return
    }
    if(r.action==='pdf'&&r.pdf.op==='page'&&checked&&r.pdf.ticket===checked)return pageImage(r.pdf.page,true,manual);
    if(r.action==='save_copy'&&checked&&r.ticket===checked){
      receipt=checked;checked=0;
      return {name:'Copy.pdf',bytes:52992}
    }
    if(r.action==='save_copy'&&report&&r.ticket===report){
      report=0;
      return {name:'Copy.json',bytes:237}
    }
    if(r.action!=='redact')return;
    const q=r.redact;
    if(q.op==='read'){
      if(q.source.kind==='draft'&&q.source.ticket!==previous)throw 'stale';
      pages=q.source.kind==='draft'?1:2;
      review=624;plan=checked=report=receipt=0;
      const result:Summary={review,pages,hints:[
        {page:1,kind:'field',field:'Contact',value:token,retain:false},
        {page:1,kind:'text',field:null,value:'017',retain:true},
        {page:1,kind:'text',field:null,value:'96200',retain:true}
      ]};
      if(pages===2)result.hints.push({page:2,kind:'image',field:null,value:token,retain:false});
      return result
    }
    if(q.op==='report'&&q.ticket===receipt){receipt=0;return report=862}
    if(q.op==='verify'&&plan&&q.plan===plan){
      if(unavailable){unavailable=false;throw 'redact_ocr'}
      checked=861;manual=q.extra;
      const result:Checked={ticket:checked,coverage:{pages,regions:pages+1+q.extra.length,kept:2,
        checks:['structure','history','fields','annotations','layers','metadata','attachments','extraction','pixels','rendering','ocr']}};
      return result
    }
    if(!review||q.review!==review)throw 'stale';
    if(q.op==='page')return pageImage(q.page,false,[]);
    if(q.op==='find'){
      const missing=q.remove.flatMap((v,i)=>v.toUpperCase()===token?[]:[i]);
      const data:Proposal={id:++plan,pages:[first,second].slice(0,pages),missing};
      return data
    }
    throw 'invalid'
  }
}
