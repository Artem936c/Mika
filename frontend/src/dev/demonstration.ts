import type {View} from '../lib/flows/demo';

/** Local UI fixture. The real encoder only receives Windows UIA events. */
export function demoFixture(){
  let view:View|null=null,version=823;
  const choices=[
    {token:31,title:'Экспорт · декабрь',process:'studio.exe'},
    {token:32,title:'Сохранить как',process:'studio.exe'},
    {token:33,title:'Другой проект',process:'office.exe'}
  ];
  return (data:unknown)=>{
    const r=data as {action:string;change:{edit:string;index:number};task:number};
    if(r.action==='start'){
      view={task:++version,status:'outside',active:null,repeat:null,revision:6,steps:[
        {slot:1,role:'item',action:'choose',target:'month',effect:'selection'},
        {slot:1,role:'button',action:'press',target:'unknown',effect:'ask'},
        {slot:2,role:'edit',action:'fill',target:'file_name',effect:'parameter'},
        {slot:2,role:'button',action:'press',target:'save',effect:'output'}
      ]};
    }
    if(view&&r.task===view.task){
      if(r.action==='discard')view=null;
      else if(r.action==='end')view={...view,status:'stopped',active:null};
      else if(r.action==='update'){
        const {edit,index}=r.change;
        view={...view,revision:view.revision+1,status:edit==='resume'?'watching':'paused',active:edit==='resume'?1:null};
        if(edit==='repeat')view.steps[index]={slot:1,role:'button',action:'press',target:'export',effect:'output'};
        if(edit==='remove')view.steps.splice(index,1);
      }
    }
    return structuredClone({view,choices:r.action==='list'?choices:[]});
  };
}
