import type {Bundle,Receipt} from '../lib/papers/bundle';
import type {Review} from '../lib/papers/paper';

export function bundleFixture(){
  let ticket=0,preview:Bundle|null=null;
  return (r:{action:string;templates?:boolean;ticket?:number;another?:boolean},book:Review|null):Bundle|Receipt|boolean=>{
    if(r.action==='discard'){preview=null;return true}
    if(!book?.totals)throw 'incomplete';
    const {kopecks,delta}=book.totals;
    const amount='297 400 ₽';
    if(r.action==='stage_bundle'){
      const correction=r.templates?{from:'297 040 ₽',to:amount}:null;
      const rows=[['Регион','Дата','Выручка','Источник'],
        ...book.rows.map(row=>[row.region,row.date,(row.kopecks/100).toLocaleString('ru-RU')+' ₽',`Файл ${row.file+1} · C4`]),
        ['Итого','',amount,'Продажи · C6']];
      const summary='Выручка региона «Север» на 32 200 ₽ выше, чем у региона «Центр».';
      const detail='Для региона «Центр» исключена запись от 21.02.2026 на сумму 84 900 ₽. Дата вне отчётного месяца.';
      preview={
        ticket:++ticket,folder:'Продажи 2026-03',kopecks,delta,
        templates:r.templates?['Обложка.pptx']:[],
        documents:[
          {kind:'xlsx',name:'Продажи.xlsx',bytes:7317},
          {kind:'docx',name:'Отчёт.docx',bytes:15140},
          {kind:'pptx',name:'Продажи.pptx',bytes:43130},
          {kind:'pdf',name:'Отчёт.pdf',bytes:747749}
        ],
        outline:{kind:'monthly',heading:'Продажи · март 2026',lead:'Выручка за март — '+amount,summary,section:'Продажи по регионам',rows,detail_title:'Что исключено',detail,footnote:'Проверены ячейки C4 выбранных файлов.'},
        deck:{theme:'Mika',notes:[summary,r.templates?'Авторская заметка':detail],rows,cover:correction?.from??amount,comparison:summary,correction}
      };
      return structuredClone(preview)
    }
    if(!preview||r.ticket!==preview.ticket)throw 'stale';
    if(r.action==='correct_bundle'){
      preview.ticket=++ticket;
      preview.deck.cover=amount;
      preview.deck.correction=null;
      return structuredClone(preview)
    }
    if(preview.deck.correction)throw 'cover';
    if(!r.another)throw 'bundle_conflict';
    return {folder:preview.folder+' (2)',reused:false,kopecks,delta}
  }
}
