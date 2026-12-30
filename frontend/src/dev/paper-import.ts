import {emptySchema,type Schema,type CsvRow,type Revision} from '../lib/papers/imports';

export function importFixture(){
  let serial=0, pending=0;
  const inputs=['Первый абзац.','Второй абзац.\nПодробности.'];
  return (req:Record<string,unknown>)=>{
    const r=req as {action:string;file:number;schema:Schema;start:number;replacement:string;ticket:number};
    if(r.action==='save_copy'){
      if(!pending||pending!==r.ticket)throw 'missing';
      pending=0;return {name:serial===1?'Заказы.xlsx':'Решения.md',bytes:2800}
    }
    pending=0;
    switch(r.action){
      case 'csv_guess':return {encoding:{charset:'utf8',options:['utf8','windows1251']},options:['semicolon']};
      case 'csv_sample':case 'csv_review':{
        const schema=r.schema??emptySchema();
        const drop=schema.duplicates==='drop_identical',blocked=schema.duplicates==='review';
        const raw=[['017','12.03.2026','1 234,56 ₽','Заказ "А"\nдве строки'],['018','21.03.2026','0,24','=cmd']];
        const rows:CsvRow[]=[0,1,1].map((k,i)=>({
          start:i?3+i:2,end:i+3,raw:raw[k],active:k?[3]:[],
          kopecks:schema.amount===2?(k?24:123456):null,date:schema.date===1?(k?'2026-03-21':'2026-03-12'):null,
          duplicate:i===2?4:null,excluded:i===2&&drop,rounded:false,issues:i===2&&blocked?['repeated']:[]
        }));
        if(!blocked&&r.action==='csv_review')pending=++serial;
        return {ticket:pending||null,sheet:{headers:['Код','Дата','Сумма','Название'],schema,rows,total:pending&&schema.amount===2?drop?123480:123504:null}}
      }
      case 'text_guess':return {charset:'utf8',options:['utf8']};
      case 'text_view':return {charset:'utf8',markdown:true,protected:10,passages:[3,13].map((start,i)=>({start,end:start+i,heading:'Результат',sample:inputs[i].split('\n')[0]}))};
      case 'text_content':return inputs[r.start===3?0:1];
      case 'text_change':{
        const out:Revision={ticket:++serial,before:inputs[r.start===3?0:1],after:r.replacement};
        pending=serial;return out
      }
      case 'discard':return true;
    }
    throw 'invalid'
  }
}
