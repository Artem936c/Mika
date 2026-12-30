import type {Key,Scene,Notes,View,Run,Saved,Probe} from '../lib/games/game';

export function gameFixture(){
  const entries=new Map<string,Run&Saved>();
  const owner=(k:Key)=>[k.game,k.profile,k.slot,k.practice].join('\x00').toLowerCase();
  const id=({key,scene}:Run)=>owner(key)+'\x00'+scene.chapter+'\x00'+scene.place.toLowerCase();
  const blank=(task:number):View=>({task,screen:false,keys:null,places:null,windows:null,saved:null,seen:null,hint:null,offer:null});
  let v=blank(0);
  let active:Run|null=null;
  let next=1;
  let token=0;
  const params=new URLSearchParams(location.search);
  const screen=!params.has('game-private');
  let changed=params.has('game-changed');
  return (a:Record<string,unknown>)=>{
    const r=a.request as Run&{kind:string;token:number;ticket:number;probe:Probe;depth:string;notes:Notes;previous:number;stamp:number;once:number;chapter:number};
    const rows=Array.from(entries.values());
    if(r.kind==='menu')return {...blank(v.task),keys:[...new Map(rows.map(row=>[owner(row.key),row.key])).values()]};
    if(r.kind==='places')return {...blank(0),places:rows.filter(row=>owner(row.key)===owner(r.key)&&row.scene.chapter===r.chapter).map(row=>row.scene)};
    if(a.task!==v.task)throw 'stopped';
    if(r.kind==='start'){
      active={key:r.key,scene:r.scene};
      const prior=entries.get(id(active));
      token=0;
      v={...blank(next++),screen:screen&&!r.key.practice,saved:prior?{stamp:prior.stamp,notes:prior.notes}:null,seen:r.key.practice&&!a.task?'reflection':null};
      return structuredClone(v);
    }
    if(!active)throw 'stopped';
    const clear=()=>{v.offer=v.seen=v.hint=v.evidence=null;token=0};
    switch(r.kind){
      case 'end':active=null;v=blank(0);break;
      case 'practice':clear();if(!active.key.practice)throw 'invalid';v.seen='reflection';break;
      case 'current':break;
      case 'clear':clear();break;
      case 'save':
        if((v.saved?.stamp??null)!==r.previous)throw 'stale';
        if(v.seen&&active.key.practice){v.hint=null;v.offer=null}else clear();
        v.saved={stamp:next++,notes:r.notes};
        entries.set(id(active),{...active,...v.saved});break;
      case 'forget':
        if(v.saved?.stamp!==r.stamp)throw 'stale';
        clear();v.saved=null;entries.delete(id(active));break;
      case 'windows':
        if(!v.screen)throw 'screen';
        clear();token=next++;
        return {...v,windows:[{token,process:'voyage.exe',title:'Voyage',width:1280,height:720}]};
      case 'look':
        if(!v.screen||!token||token!==r.token)throw 'window';
        clear();
        v.evidence={cue:r.probe.label?r.probe.zone:'ladder',probe:r.probe,ticket:next++,x:54,y:37};
        break;
      case 'verify':
        if(!v.screen||!r.ticket||v.evidence?.ticket!==r.ticket)throw 'stale';
        if(changed){changed=false;clear();throw 'unknown'}
        v.seen=v.evidence.cue;v.evidence.ticket=null;break;
      case 'cancel':if(v.evidence?.ticket)clear();v.offer=null;token=0;break;
      case 'hint':{
        if(v.evidence?.ticket)throw 'unknown';
        const cue=v.seen||v.saved?.notes.cue;
        if(!cue)throw 'unknown';
        if(r.depth==='next'){
          if(!v.hint)throw 'first';
          v.offer=next++;
        }else{
          v.offer=null;
          v.hint={cue,origin:v.seen?(active.key.practice?'practice':'screen'):'note',depth:'nudge'};
        }
        break;
      }
      case 'confirm':
        if(!r.once||v.offer!==r.once||!v.hint)throw 'stale';
        v.hint.depth='next';v.offer=null;break;
      default:throw 'invalid';
    }
    return JSON.parse(JSON.stringify(v));
  }
}
