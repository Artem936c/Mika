import {compareFiles,compareFixture} from './paper-compare';
import {monthlyPath} from './paper-monthly';
import {bundleFixture} from './paper-bundle';
import {wordFixture} from './paper-word';
import {scanFiles,scanFixture} from './paper-scan';
import {pdfFiles,pdfFixture} from './paper-pdf';
import {importFixture} from './paper-import';
import {legacyFiles,legacyFixture} from './paper-legacy';
import type {View,Row} from '../lib/papers/paper';

export function paperFixture(){
  const compare=new URLSearchParams(location.search).has('paper-compare')?compareFixture():null;
  const legacy=new URLSearchParams(location.search).has('paper-legacy')?legacyFixture():null;
  const journal=new URLSearchParams(location.search).has('receipts');
  let matched=false,checks=0;
  const editing=new URLSearchParams(location.search).has('paper-import');
  const word=new URLSearchParams(location.search).has('paper-word');
  const scan=new URLSearchParams(location.search).has('paper-scan')?scanFixture():null;
  const pdf=new URLSearchParams(location.search).has('paper-pdf')?pdfFixture():null;
  const demo=word?wordFixture():importFixture();
  const bundle=bundleFixture();
  let changed=false;
  if(new URLSearchParams(location.search).has('report-change')){
    window.addEventListener('mika:mock-new-source',()=>changed=true);
  }
  let token=0;
  let view:View={id:0,files:[],review:null,replaced:[]};
  let rows:Row[]=[];
  function assess(template:number,period:string){
    const issues=rows.filter(v=>!v.date.endsWith(period.slice(-2)+'.'+period.slice(0,4))).map(v=>({file:v.file,at:'Данные!B4',reason:'period'}));
    if(template!==0)issues.push({file:template,at:'',reason:'shape'});
    view.review={template,period,rows,issues,totals:issues.length?null:{kopecks:rows.reduce((a,r)=>a+r.kopecks,0),delta:rows[0].kopecks-rows[1].kopecks,formula:'SUM(C3:C5)',at:'C6'}};
    return structuredClone(view)
  }
  return (a:Record<string,unknown>)=>{
    const r=a.request as {action:string;template:number;month:string;file:number;query:string;address:string;piece:number};
    if(r.action==='history')return {
      messages:journal&&(a.request as {messages:boolean}).messages?1:0,
      rows:journal?[
        {id:37,at:1770475681000,version:{id:742,revision:3},current:true,extra:false,state:matched?'confirmed':'unknown'},
        {id:36,at:1770472851000,version:{id:742,revision:2},current:false,extra:false,state:'not_done'},
        {id:35,at:1770455501000,version:null,current:true,extra:true,state:'confirmed'}
      ]:[]
    };
    if(r.action==='verify_output')return matched=++checks>1;
    if(r.action==='start'||r.action==='begin_command'){
      token=Number(a.token);
      rows=[
        {region:'Север',file:3,source:'Север.xlsx',kopecks:12840000,date:'12.03.2026'},
        {region:'Центр',file:2,source:'Центр.xlsx',kopecks:8490000,date:'21.02.2026'},
        {region:'Юг',file:1,source:'Юг.xlsx',kopecks:7280000,date:'27.03.2026'}
      ];
      view={id:view.id+1,review:null,replaced:[],files:['Образец','Юг','Центр','Север'].map((name,i)=>({
        name:name+'.xlsx',version:'b3f7d32a891'+i,kind:'xlsx',bytes:6080,
        parts:[{label:i?'Данные':'Продажи',units:i?9:18,skipped:null}],skips:i?[]:['not_evaluated']
      }))};
      if(word)view.files=['Заметки.md','Черновик.docx'].map((name,i)=>({
        name,kind:i?'docx':'markdown',bytes:1100,version:'632bdec4'+i,skips:[],parts:[{label:name,units:i?8:3,skipped:null}]
      }));
      if(editing)view.files=['Заказы.csv','Решения.md'].map((name,i)=>({
        name,kind:i?'markdown':'csv',bytes:488,version:'ade321cf'+i,skips:[],parts:[{label:name,units:i?4:3,skipped:null}]
      }));
      if(compare)view.files=compareFiles;
      if(legacy)view.files=legacyFiles;
      if(scan)view.files=scanFiles;
      if(pdf)view.files=pdfFiles;
      if(pdf&&new URLSearchParams(location.search).has('paper-redact'))view.files=pdfFiles.map((file,i)=>i?file:{...file,name:'ORCHID947.pdf'});
      if(r.action==='begin_command'){
        const command=a.request as {period:string;version:{id:number;revision:number}};
        return {desk:structuredClone(view),run:{name:'Ежемесячный отчёт',period:command.period,version:command.version,
          path:monthlyPath}}
      }
      return structuredClone(view)
    }
    if(token!==a.token)throw 'stopped';
    if(['end','finish'].includes(r.action)){token=0;return true}
    if(r.action==='keep')return true;
    if(a.id!==view.id)throw 'stale';
    if(compare)return compare(r);
    if(legacy)return legacy(r);
    if(scan)return scan(r);
    if(pdf)return pdf(r);
    if(editing||word)return demo(r);
    const entries=rows.flatMap(v=>[v.region,v.date,String(v.kopecks/100)].map((text,i)=>({file:v.file,locator:'Данные!'+'ABC'[i]+'4',piece:i,text})));
    switch(r.action){
      case 'open_result':return true;
      case 'attest':if(changed)throw 'changed';return true;
      case 'refresh':{
        if(!changed||!view.review)throw 'stale';
        view.review.issues=[{file:2,at:'',reason:'revision'}];
        view.review.totals=null;
        view.review.rows=rows.filter(r=>r.file!==2);
        return structuredClone(view)
      }
      case 'inspect':return assess(r.template,r.month);
      case 'search':return {items:entries.filter(v=>v.text.toLowerCase().includes(r.query.toLowerCase())).map(({file,piece,locator})=>({file,piece,locator})),unavailable:[],more:false};
      case 'read':case 'cell':{
        const hit=entries.find(v=>v.file===r.file&&(r.action==='cell'?v.locator.endsWith(r.address):v.piece===r.piece));
        if(!hit)throw 'no_match';
        return {...hit,before:false,after:false,partial:false}
      }
      case 'replace':{
        if(!view.review||r.file!==2)throw 'wrong_region';
        view.replaced=[rows[1]];
        rows[1]={...rows[1],date:'21.03.2026',kopecks:9620000};
        view.id+=1;view.files[2].version='6b5fea62788d';
        return assess(view.review.template,view.review.period)
      }
      case 'stage_bundle':case 'correct_bundle':case 'commit_bundle':case 'discard':return bundle(r,view.review);
      case 'save_sheet':return {name:'Продажи.xlsx',bytes:7189};
    }
    throw 'invalid'
  }
}
