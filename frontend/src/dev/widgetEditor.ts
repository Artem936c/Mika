// Only loaded by the development bridge. Browser fixtures exercise the
// real Svelte editor, without starting a task or interacting with a desktop.
import {amend,changed,type Design,type Edit,type Entry,type Field,type Trial} from '../lib/widgets/editor';

export function fakeBook(two:boolean){
  let revision=0;
  let entries:Entry[]=[];
  const displays=[{x:0,y:0,width:1920,height:1080,scale:1}];
  if(two)displays.push({x:-2048,y:20,width:2048,height:1152,scale:1.5});
  return (input:unknown)=>{
    const r=input as {action:string;id:number;revision:number}&Entry;
    let saved:number|null=null;
    if(r.action!=='list'){
      if(revision!==r.revision)throw 'conflict';
      const old=entries.find(e=>e.id===r.id);
      revision++;
      entries=entries.filter(e=>e.id!==r.id);
      if(r.action!=='remove'){
        const item=r.action==='toggle'&&old?{...old,active:!old.active}:
          {id:r.id??revision,profile:r.profile,design:r.design,active:true};
        saved=item.id;
        entries=entries.map(e=>item.active&&e.profile===item.profile&&e.design.source===item.design.source?{...e,active:false}:e);
        entries.push(item);
      }
    }
    return JSON.parse(JSON.stringify({library:{revision,entries},saved,displays}));
  };
}
export function fakeTrial(input:unknown):Trial{
  const r=input as {action:string;text:string;fields:Field[];base:Design;patch:Edit};
  let patch:Edit={};
  if(r.action==='update')patch=r.patch;
  if(r.action==='shown')patch.fields=r.fields;
  if(r.action==='phrase'){
    const s=r.text.trim().toLowerCase();
    if(['оставь только процент','keep only percent'].includes(s))patch.fields=['percent'];
    else if(['оставь процент и этап на втором мониторе','keep percent and stage on display two'].includes(s))
      patch={fields:['percent','stage'],display:2,pinned:true};
    else if(['выведи прогресс и предупреди только при ошибке','show progress and alert only on error'].includes(s)&&r.base.rule)
      patch={fields:['percent','stage'],rule:{...r.base.rule,when:'error',enabled:true,reaction:'speak'}};
    else throw 'unknown';
  }
  const design=amend(r.base,patch),rule=design.rule;
  return {draft:{design,changed:changed(r.base,design),copy:patch.copy??null},
    preview:!rule?null:{ready:[false,true,false,false],signals:rule.enabled?
      ({error:[2],ready:[1],changed:[1,2],above:[1],missing:[2]})[rule.when]:[],rows:rule.when==='missing'?5:4}};
}
