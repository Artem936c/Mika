/** Browser-only fixtures. The Windows bundle never loads this module. */
import type {DayAction,DayView} from '../lib/widgets/day';

export function dayFixture(active:boolean,en:boolean){
  const now=Math.floor(Date.now()/1000);
  const str=(ru:string,eng:string)=>en?eng:ru;
  const data:DayView={
    now,daily:true,writing:true,buffer:5,calendar:active?'fresh':'disconnected',until:active?'meeting':null,
    meetings:active?[
      {key:'meeting',title:str('Обзор проекта','Project review'),start:now+1500,end:now+3300,location:str('Переговорная «Луна»','Moon room'),all_day:false,conflict:false,linkable:true},
      {key:'sync',title:str('Планирование','Planning'),start:now+7200,end:now+8400,location:'Teams',all_day:false,conflict:true,linkable:true},
      {key:'read',title:str('Сверка сметы','Budget check'),start:now+7800,end:now+9900,location:'',all_day:false,conflict:true,linkable:true},
    ]:[],
    tasks:active?[
      {id:1,text:str('Собрать слайды','Prepare the slides'),minutes:12,due:null,done:false,owner:'me',after:null,available:true,run:null,verified:false},
      {id:2,text:str('Проверить отчёт','Review the report'),minutes:15,due:null,done:false,owner:'me',after:1,available:false,run:null,verified:false},
      {id:3,text:str('Сверить суммы в таблицах','Reconcile spreadsheets'),minutes:null,due:null,done:false,owner:'mika',after:null,available:false,run:'test',verified:false},
    ]:[],
    notes:active?[
      {id:1,title:str('Смета проекта','Project budget'),event:'meeting',body:str('Проверить итог перед обзором','Check amount before review'),
        quote:'23 500 ₽',version:'a18b40d25021',latest:'23 700 ₽',revision:'7cc843ef638',source:'Writer · '+str('Смета','Budget')},
      {id:2,title:str('Вопросы к встрече','Meeting questions'),event:'sync',body:'',quote:null,version:null,latest:null,revision:null,source:null},
    ]:[],
    signals:[],notices:[],checks:active?[{job:12,title:str('Тесты проекта','Project tests'),run:'test',passed:false}]:[],gaps:[],fit:[],
  };
  let next=4;
  return (action:DayAction,buffer:number)=>{
    if(!action)throw 'invalid';
    data.buffer=buffer;
    data.now=Math.floor(Date.now()/1000);
    const id='id' in action?action.id:null;
    switch(action.type){
      case 'read':break;
      case 'task':{
        const row={...action.entry,id:action.entry.id??next++,done:false,available:true,verified:false};
        data.tasks=data.tasks.filter(t=>t.id!==row.id).concat(row);
        break;
      }
      case 'note':{
        const saved=data.notes.find(q=>q.id===action.entry.id);
        if(saved)Object.assign(saved,action.entry);
        else data.notes.unshift({...action.entry,id:next++,quote:action.selection?'отрывок':null,
          version:'a85b3a96',source:'outlook.exe',latest:null,revision:null});
        break;
      }
      case 'note_task':{
        data.tasks.push({id:next++,text:data.notes.find(n=>n.id===id)!.title,available:true,owner:'me',done:false,
          after:null,due:null,minutes:null,verified:false,run:null});
        break;
      }
      case 'toggle':data.tasks.find(t=>t.id===id)!.done=action.done;break;
      case 'signal':{
        const s=action.entry;
        data.signals.push({mode:s.type,id:next++,title:s.type==='before'?data.meetings[0].title:s.title,
          due:s.type==='timer'?data.now+s.seconds:s.type==='before'?data.meetings[0].start-s.lead*60:new Date(s.when).getTime()/1000,
          repeat:s.type==='alarm'?s.repeat:'none',paused:null,sound:s.sound,
          event:s.type==='before'?s.event:null,lead:s.type==='before'?s.lead:null});
        break;
      }
      case 'adjust':{
        const s=data.signals.find(r=>r.id===id)!;
        const q=action.edit;
        if(q.type==='pause')s.paused=s.due-data.now;
        if(q.type==='resume'){s.due=data.now+s.paused!;s.paused=null;}
        if(q.type==='cancel')data.signals=data.signals.filter(r=>r.id!==id);
        if(q.type==='extend'){if(s.paused)s.paused+=q.seconds;else s.due+=q.seconds;}
        if(q.type==='sound')s.sound=q.value;
        if(q.type==='skip')s.due+=86400;
        break;
      }
    }
    for(const t of data.tasks)t.available=!t.done&&!t.run&&(!t.after||!!data.tasks.find(i=>i.id===t.after)?.done);
    data.gaps=active?[{from:now,to:now+1500-buffer*60}]:[];
    data.fit=data.tasks.filter(q=>q.available&&q.minutes&&q.minutes<=25-buffer).map(q=>q.id);
    return structuredClone(data);
  };
}
