import type {Choice,Role,WordReview} from '../lib/papers/author';

export function wordFixture(){
  const passages=[
    {start:3,end:3,heading:'Выпуск',sample:'Собрать проект. Срок до 21.03.2026.'},
    {start:5,end:5,heading:'Выпуск',sample:'Проверить озвучку на встрече.'},
    {start:8,end:8,heading:'Личное',sample:'Принести зарядку.'}
  ];
  const names:Record<Role,string>={decision:'Решение',proposal:'Предложение',question:'Вопрос',information:'Справка'};
  const text='Собрать проект.';
  let pending=0;
  return (req:Record<string,unknown>)=>{
    const r=req as {action:string;title:string;choices:Choice[];patch:{index:number;before:string;after:string};ticket:number};
    switch(r.action){
      case 'text_guess':return {charset:'utf8',options:['utf8']};
      case 'text_view':return {charset:'utf8',markdown:true,protected:2,passages};
      case 'minutes':{
        const rows=r.choices.map(c=>[String(c.line),names[c.role],passages.find(p=>p.start===c.line)!.sample,c.line===3?'21.03.2026':'Не указан']);
        const doc:WordReview={ticket:1,outline:{
          kind:'minutes',heading:'Протокол встречи',lead:r.title,
          summary:'Всего записей — '+rows.length+'. Решений — '+rows.filter(r=>r[1]==='Решение').length+', предложений — '+rows.filter(r=>r[1]==='Предложение').length+'.',
          section:'Итоги обсуждения',rows:[['Строка','Статус','Запись','Срок'],...rows],
          detail_title:'Дальнейшие действия',detail:'Предложения требуют отдельного решения.',
          footnote:'Номера строк относятся к исходным заметкам встречи.'
        }};
        pending=doc.ticket;
        return doc
      }
      case 'word_sections':return [{index:2,text},{index:5,text}];
      case 'word_change':
        if(![2,5].includes(r.patch.index)||r.patch.before!==text)throw 'invalid_patch';
        pending=2;
        return {ticket:pending,before:r.patch.before,after:r.patch.after};
      case 'save_copy':if(pending===r.ticket&&pending){pending=0;return {name:'Отчёт.docx',bytes:12678}}throw 'missing';
      case 'discard':pending=0;return true;
    }
    throw 'invalid'
  }
}
