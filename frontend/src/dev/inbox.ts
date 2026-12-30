import type {InboxRequest,Candidate,Review,Scope,Message,Overview} from '../lib/widgets/inbox';
export function mockInbox(){
  let data:Review|null=null;
  const sources:Candidate[]=[
    {id:1,provider:'telegram',title:'Алексей Новиков · 421',account:'@artem',group:false,children:false},
    {id:3,provider:'telegram',title:'Команда Мики · 503',account:'@artem',group:true,children:false},
    {id:2,provider:'outlook',title:'Релиз',account:'artem@example.org',group:false,children:true}
  ];
  function rows():Message[]{
    const now=Math.floor(Date.now()/1000);
    const row=(id:number,slot:number,author:string,text:string,subject:string,at:number,open:boolean):Message=>({
      id,group:id,slot,author,subject,text,at:now-at,outgoing:false,can_reply:true,
      reason:open?'question':'information',open,resolved:false,answered:false,outcome:null});
    return [
      row(11,1,'@alex · 421','Когда будет готов REL-24?','',150,true),
      row(21,2,'alex@example.org','Когда будет готов REL-24?','REL-24',310,true),
      row(31,3,'@anya · 821','Успеем проверить REL-25 до пятницы?','',750,true),
      row(32,3,'@oleg · 415','Загрузил логи в задачу','',850,false)
    ];
  }
  const without=(v:Overview,slots:number[])=>{
    v.feeds=v.feeds.filter(f=>!slots.includes(f.slot));
    v.rows=v.rows.filter(r=>!slots.includes(r.slot));
    for(const r of v.rows)r.group=r.id;
    if(!v.rows.some(r=>r.id===v.draft?.id))v.draft=null;
    v.links=[];
  };
  return (q:InboxRequest,quiet:boolean)=>{
    if(quiet||q.action==='end'){data=null;return null;}
    if(q.action==='begin')data={session:9,view:{feeds:[],rows:[],revision:1,links:[],draft:null},
      choices:{list:[],partial:false,mail:null,code:null,writable:false,error:null}};
    if(!data)return null;
    const {view:v,choices:c}=data;
    const now=Math.floor(Date.now()/1000);
    const row=(id:number)=>v.rows.find(r=>r.id===id)!;
    const offer=()=>v.links=row(11)&&row(21)?[[11,21]]:[];
    switch(q.action){
      case 'connect':c.mail='artem@example.org';c.writable=q.send;break;
      case 'browse':c.list=sources.filter(s=>s.provider===q.provider&&!v.feeds.some(f=>f.slot===s.id));break;
      case 'select':{
        const s=c.list.find(s=>s.id===q.id)!;
        const f:Scope={slot:q.id,provider:s.provider,label:s.title,account:s.account,group:s.group,state:'ready',sampled:now,partial:false};
        v.feeds.push(f);c.list=c.list.filter(s=>s.id!==q.id);
        v.rows.push(...rows().filter(r=>r.slot===q.id));v.rows.sort((a,b)=>b.at-a.at);offer();
        break;
      }
      case 'link':{
        const a=row(q.left),b=row(q.right);
        if(q.together){a.group=b.group=Math.min(a.id,b.id);v.links=[]}
        else{a.group=a.id;b.group=b.id;offer();}
        break;
      }
      case 'resolve':{
        const r=row(q.id);r.resolved=q.done;r.open=!q.done&&r.reason!=='information';
        if(v.draft?.id===r.id)v.draft=null;
        break;
      }
      case 'draft':v.draft={id:q.id,ticket:++v.revision,text:q.text};break;
      case 'discard':v.draft=null;break;
      case 'remove':without(v,[q.slot]);break;
      case 'disconnect':without(v,v.feeds.filter(f=>f.provider===q.provider).map(f=>f.slot));
        if(q.provider==='outlook'){c.mail=null;c.writable=false;}
        c.list=c.list.filter(i=>i.provider!==q.provider);break;
      case 'send':if(v.draft){
        const r=row(v.draft.id);r.outcome='unknown';r.can_reply=false;v.draft=null;
      }break;
    }
    v.revision++;return structuredClone(data);
  };
}
