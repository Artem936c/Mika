import type {Action,Area,Move,Preview,ProfileSummary,Setting,WindowChoice} from '../lib/widgets/places';

export function demoPlaces(enabled:boolean){
  const profile:ProfileSummary={primary:'work',work:{volume:null,tips:true,initiative:'usual'},play:{volume:60,tips:false,initiative:'important'},quiet:false,available:true,names:enabled?['Разработка','Дизайн']:[],undo:false,workday:enabled?0:null};
  let ticket=0;
  const windows:WindowChoice[]=[
    {title:'Mika • Visual Studio Code',process:'code.exe',movable:true,frame:[-1536,20,1536,810]},
    {title:'Документация • Edge',process:'msedge.exe',movable:true,frame:[0,0,1020,1040]},
    {title:'*Идеи — Блокнот',process:'notepad.exe',movable:true,frame:[1070,100,770,780]},
    {title:'Список — Блокнот',process:'notepad.exe',movable:true,frame:[960,0,960,1040]}
  ];
  const frames:Area[]=[[0,0,1120,1040],[1120,0,800,580],[1120,580,800,460]];
  return {
    settings(a:Setting,quiet:boolean):ProfileSummary{
      if(a.action==='select')profile.primary=a.mode;
      if(a.action==='tune')profile[a.mode]=a.tuning;
      if(a.action==='remove')profile.names.splice(a.index,1);
      return {...profile,quiet,names:quiet?[]:[...profile.names],available:!quiet};
    },
    async request(a:Action,quiet:boolean):Promise<Preview|null>{
      if(quiet)throw 'blocked';
      if('ticket' in a && a.ticket!==ticket)throw 'changed';
      if(a.action==='save')profile.names.push(a.name);
      if(a.action==='move')profile.undo=true;
      if(!('ticket' in a)){
        const capture=a.action==='scan';
        const steps:Move[]=capture?[]:windows.slice(0,3).map((w,i)=>({
          candidate:i<2?i:null,status:i<2?'ready':'choose',screen:0,process:w.process,fallback:i===0,frame:frames[i]
        }));
        const screens:Preview['screens']=[{id:'main',full:[0,0,1920,1080],work:[0,0,1920,1040],scale:125}];
        if(capture)screens.push({id:'left',full:[-1536,0,1536,864],work:[-1536,0,1536,830],scale:100});
        return {ticket:++ticket,mode:profile.primary,windows,screens,steps};
      }
      return null;
    }
  };
}
