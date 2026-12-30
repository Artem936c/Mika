import type {Coverage} from '../lib/papers/paper';
import type {Comparison,Format} from '../lib/papers/versions';

export const compareFiles:Coverage[]=['Договор.docx','Договор.docx','Другая редакция.docx','Условия.txt','Условия от клиента.txt'].map((name,i)=>({
 name,kind:i<3?'docx':'txt',bytes:6704,version:'32fa0f9bc8f'+i,skips:[],parts:[{label:name,units:5,skipped:null}]
}));
const normal:Format={bold:null,italic:null,underline:null,half_points:null};
export function compareFixture(){
 let changed=false,review=0,ticket=0;
 let ext='';
 window.addEventListener('mika:compare-stale',()=>changed=true);
 return (r:{action:string;base?:number;other?:number;review?:number;ticket?:number;take?:number[]})=>{
   if(r.action==='discard'){ticket=0;return true}
   if(r.action==='compare'){
     if(r.other===2||r.base===2)throw 'compare_order';
     const word=Number(r.base)<3;
     ext=word?'docx':'txt';
     const response:Comparison={review:++review,extension:word?'docx':'txt',
       changes:{retained:word,compared:8,items:[
         {index:2,previous:'1.1 Передача объекта',kind:'text',before:'2.1 Срок — 5 рабочих дней, до 15.02.2027.',after:'2.1 Срок — 10 календарных дней, до 18.02.2027.',
          numbers:{before:['5'],after:['10']},dates:{before:['15.02.2027'],after:['18.02.2027']}},
         {index:2,previous:'1.1 Передача объекта',kind:'style',words:'2.1 Срок — 5 рабочих дней, до 15.02.2027.',before:normal,after:{...normal,bold:true,italic:true,half_points:24}},
         {index:4,previous:'3.1 Оплата по договору',kind:'text',before:'3.2 Сумма — 96 200 ₽.',after:'3.2 Сумма — 98 200 ₽.',
          numbers:{before:['96 200'],after:['98 200']},dates:null}
       ]}};
     if(!word)response.changes.items.splice(1,1);
     return response
   }
   if(r.action==='compare_copy'){
     if(review!==r.review||!r.take?.length)throw 'compare_choice';
     return {ticket:++ticket,taken:r.take}
   }
   if(r.action==='save_copy'){
     if(changed)throw 'changed';
     if(!ticket||ticket!==r.ticket)throw 'missing';
     ticket=0;
     return {name:'Для проверки.'+ext,bytes:6530}
   }
   throw 'invalid'
 }
}
