// Playwright-only simulated events. The actual matcher and stopping
// authority live in Rust, never in the window.
import {emit} from '@tauri-apps/api/event';
import type {Offer,Target} from '../lib/parallel/book';
import type {JobView} from '../lib/bgjobs';

export function simultaneous(english:boolean){
  let sequence=0,job=0,seq=2;
  let issued:Offer|null=null;
  const orders=[
    {task_id:12,epoch:1,seq:1,title:english?'Save a copy of the report':'Сохранить копию отчёта',phase:'doing',step_id:2,windows:2,focus:false},
    {task_id:14,epoch:1,seq:2,title:english?'Review the selected folder':'Проверить выбранную папку',phase:'checking',step_id:1,windows:1,focus:false}
  ];
  return {
    snapshot:()=>({seq,orders:structuredClone(orders)}),
    act(a:Record<string,unknown>){
      const index=orders.findIndex(o=>o.task_id===a.taskId&&o.epoch===a.epoch);
      const current=orders[index];
      if(!current||!['cancel','pause','resume'].includes(String(a.action)))return false;
      const order={...current,epoch:current.epoch+1,seq:++seq,phase:a.action==='cancel'?'stopped':a.action==='pause'?'paused':'checking'};
      if(order.phase==='stopped')orders.splice(index,1);
      else orders[index]=order;
      void emit('mika://event',{type:'order_updated',order});
      return true;
    },
    start(id:number):JobView{
      job=id;
      return {id:job,kind:'project_checks',title:'Rust · Esc',share:100,state:'running',live:false,
        mark:{run:'dev-'+job,seq:1,updated_ms:Date.now(),counts:{passed:47,failed:1,total:48}}};
    },
    prompt(raw:string){
      const scoped=raw==='В отчёт проекта только ошибки'||raw==='Only errors in the project report';
      if(!scoped&&raw!=='В отчёт только ошибки'&&raw!=='Only errors in the report')return false;
      const choices:Target[]=[];
      if(!scoped)choices.push({kind:'batch',job:21,run:'dev-21'});
      if(job)choices.push({kind:'project',job,run:'dev-'+job,task:17,epoch:1});
      issued={ticket:++sequence,intent:'errors',choices};
      void emit('mika://ui',{action:'task_offer',offer:issued});
      return true;
    },
    select(a:Record<string,unknown>){
      if(!issued||a.ticket!==issued.ticket)return null;
      const offer=issued;issued=null;
      const target=offer.choices[Number(a.index)];
      return target?{intent:offer.intent,target}:null;
    }
  };
}
