import type {Coverage} from '../lib/papers/paper';
import type {Box,Fragment,Language,Pages,ScanPage,ScanRow} from '../lib/papers/scan';

export const scanFiles:Coverage[]=[
  {name:'Накладная.pdf',kind:'pdf',bytes:61200,version:'3b11f47bd901',skips:['needs_review','unreadable'],
   parts:[{label:'1',units:1,skipped:null},{label:'2',units:1,skipped:'needs_review'},{label:'3',units:0,skipped:'unreadable'}]},
  {name:'Квитанция.tiff',kind:'image',bytes:11420,version:'61433a64e0ee',skips:['no_ocr'],parts:[{label:'1',units:0,skipped:'no_ocr'}]},
  {name:'Накладная.jpg',kind:'image',bytes:27311,version:'97231ad1e00d',skips:['needs_review'],parts:[{label:'1',units:1,skipped:'needs_review'}]}
];
type Query={op:string;file:number;review:number;page:number;at:[number,number]|null;turn:number;language:Language|null;proof:number;value:string;table:boolean};
function row(data:string[],i:number,invoice=false):ScanRow{
  const cells=data.map((text,c)=>{
    const x=[48,245,455,715][c],y=78+62*i,w=text.length*17,h=31;
    return {text,area:{x,y,w,h},original:invoice?{x:y,y:960-x-w,w:h,h:w}:{x,y,w,h},
      suggestion:invoice&&i===1&&c===3?'96 200':null,confirmed:null}
  });
  return {cells,shifted:false,invalid:false,repeated:false,header:i===0&&invoice,columns:[],
    check:invoice&&i===1?{quantity:'4',price:'24 050',expected:'96200',matches:null}:null}
}
function sample(file:number,review:number):Pages {
  const page=(number:number,rows:ScanRow[]):ScanPage=>({
    number,rows,width:960,height:440,turn:0,skew:0,text:rows.map(r=>r.cells.map(c=>c.text).join(' ')).join('\n'),
    language:'en',status:'read',layer:'verified'
  });
  const first=page(1,[row(['Order 017'],0)]);
  const second=page(2,[row(['Код','Кол-во','Цена','Сумма'],0,true),row(['017','4','24 050','96 2ОО'],1,true),row(['018','1','1 500','1 500'],2,true)]);
  second.language='ru';second.turn=90;second.width=440;second.height=960;second.layer='none';
  const third=page(3,[]);third.status='ocr_error';third.language=null;third.layer='none';
  if(file===1){
    first.status='no_language';first.language=null;first.layer='none';first.text='';first.rows=[];
    return {review,file,total:1,installed:[],pages:[first],signed:false,ready:false}
  }
  if(file===2){
    second.number=1;
    const moved=second.rows[1],unknown=second.rows[2];
    moved.cells[2].area.x+=120;
    moved.columns=[0,1,null,3];moved.shifted=true;moved.check=null;
    unknown.cells[2].text='?';unknown.invalid=true;
    return {review,file,total:1,installed:['ru','en'],pages:[second],signed:false,ready:false}
  }
  return {review,file,total:3,installed:['ru','en'],pages:[first,second,third],signed:false,ready:false}
}
function image(page:ScanPage,area?:Box):Fragment['image']{
  const canvas=document.createElement('canvas');
  canvas.width=960;canvas.height=440;
  const ctx=canvas.getContext('2d')!;
  ctx.fillStyle='#fbfaf6';ctx.fillRect(0,0,960,440);
  ctx.fillStyle='#263143';ctx.font='bold 20px sans-serif';ctx.fillText('№ 017    /    03.2026',48,40);
  for(const [i,r] of page.rows.entries()){
    ctx.fillStyle=i===0?'#e5e8f1':'#ececea';
    ctx.fillRect(28,54+i*62,900,i===0?58:1);
    ctx.fillStyle='#243147';ctx.font=i===0?'bold 25px sans-serif':'28px monospace';
    for(const c of r.cells)ctx.fillText(c.suggestion?'96 200':c.text,c.area.x,c.area.y+22);
  }
  if(!area)return {png:canvas.toDataURL().split(',')[1],width:960,height:440,mark:null};
  const crop=document.createElement('canvas');
  const x=Math.max(0,area.x-185),y=Math.max(0,area.y-59);
  crop.width=Math.min(960-x,area.w+370);crop.height=area.h+118;
  crop.getContext('2d')!.drawImage(canvas,-x,-y);
  return {png:crop.toDataURL().split(',')[1],width:crop.width,height:crop.height,mark:{...area,x:area.x-x,y:area.y-y}}
}

export function scanFixture(){
  let seq=0,proof=0,ticket=0,table=false;
  let active:Pages|undefined;
  let focus:[number,number,number]|undefined;
  return (request:unknown)=>{
    const r=request as {action:string;scan:Query;ticket:number};
    if(r.action==='discard'){active=focus=undefined;ticket=proof=0;return true}
    if(r.action==='save_copy'&&ticket&&r.ticket===ticket){
      ticket=0;
      return {name:table?'Копия.csv':'Копия.txt',bytes:122}
    }
    if(r.action!=='scan')throw 'invalid';
    const q=r.scan;
    if(q.op==='read'){
      active=sample(q.file,++seq);
      focus=undefined;ticket=proof=0;
      return structuredClone(active)
    }
    if(!active||q.review!==active.review)throw 'stale';
    const page=active.pages[q.page-1];
    if(q.op==='fragment'){
      focus=q.at?[q.page-1,...q.at]:undefined;
      const c=q.at?page.rows[q.at[0]].cells[q.at[1]]:undefined;
      return {image:image(page,c?.area),proof:c?(proof=++seq):null,reread:c?.suggestion?'96 200':null}
    }
    if(q.op==='accept'&&focus&&q.proof===proof){
      const [p,i,c]=focus;
      const line=active.pages[p].rows[i];
      line.cells[c].confirmed=q.value;
      if(line.check)line.check.matches=line.cells[3].confirmed?.replaceAll(' ','')==='96200';
      active.review=++seq;
      proof=ticket=0;focus=undefined
    }else if(q.op==='retry'){
      if(q.page===3&&q.language==='en'){
        page.status='read';page.language='en';page.rows=[row(['Checked'],0)];page.text='Checked'
      }
      page.turn=q.turn;active.review=++seq;
      proof=ticket=0;focus=undefined
    }else if(q.op==='export'&&active.ready){
      table=q.table;ticket=++seq;return ticket
    }else throw 'invalid';
    active.ready=active.pages[1]?.rows[1].check?.matches===true&&active.pages[2]?.status==='read';
    return structuredClone(active)
  }
}
