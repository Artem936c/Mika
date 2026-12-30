// Synthetic responses only. No real editor or document is accessed by the browser fixtures.
import type {Candidate,Snapshot} from '../lib/papers/editor.svelte';

type Request={action:string;slot:number;revision:number;step:{kind:string;after:string;accept_autosave:boolean};fragment:string};
const selections=[
  '2.1 Срок — 5 рабочих дней.',
  'На данный момент скидка 15 % не действует. Подробнее https://example.org/offer.',
  'Сверка назначена на 15.02.2027',
  'Итоги продаж',
  'Встреча во вторник'
];
const names=['Договор.docx','Договор.docx','Сводка.xlsx','План.pptx','Заметки.txt','Защищённый.docx'];
const apps:Candidate['app'][]=['word','word','excel','powerpoint','notepad','word'];
const choices:Candidate[]=apps.map((app,slot)=>({
  slot,app,title:names[slot],bounds:[slot%2?920:-560,80,910,730],
  release:app==='notepad'?'11.2408.18.0':'16.0.17726.20160',issue:slot===5?'protected':null
}));

export function editorFixture(){
  let token=0,sequence=0;
  let value:Snapshot|null=null;
  let intervention='';
  const enabled=new URLSearchParams(location.search).has('paper-editor');
  if(enabled)window.addEventListener('mika:editor',e=>intervention=(e as CustomEvent<string>).detail);
  return (args:Record<string,unknown>)=>{
    const r=args.request as Request;
    if(r.action==='list'){
      token=Number(args.token);
      sequence=0;
      intervention='';
      value=null;
      return enabled?choices:[]
    }
    if(!token||args.token!==token||intervention==='stop')throw 'stopped';
    if(r.action==='end'){token=0;value=null;return true}
    if(r.action==='keep')return true;
    if(r.action==='choose'){
      const slot=r.slot,app=apps[slot],before=selections[slot];
      if(!before)throw 'protected';
      value={
        revision:++sequence,stage:'ready',before,after:null,current:null,prefix:slot===1?'4.1 ':'',suffix:'',
        place:app==='word'?{kind:'paragraph',paragraph:slot?11:2}:app==='excel'?{kind:'cell',row:5,column:2}:
          app==='notepad'?{kind:'line',line:4}:{kind:'shape',slide:2,shape:4},
        range:{start:17,end:17+before.length},modified:'yes',autosave:app==='notepad'?'unknown':slot===1?'yes':'no',
        rebased:false,undo:false,reason:null,conflict:null,focus_changed:false
      };
      return structuredClone(value)
    }
    if(!value||r.revision!==value.revision)throw 'stale';
    if(r.action==='save'){
      if(r.fragment==='proposal'&&!value.after)throw 'invalid';
      return {name:'Фрагмент договора.txt',bytes:82}
    }
    if(r.action!=='step')throw 'invalid';
    const step=r.step;
    const current=value;
    const conflict=()=>{
      current.stage='conflict';
      current.current='2.1 Срок — 12 календарных дней.';
      current.conflict='overlap'
    };
    switch(step.kind){
      case 'shorten':case 'preview':
        if(current.place.kind==='cell'&&/^[=+\-@]/.test(step.after))throw 'invalid';
        current.after=step.kind==='shorten'?current.before.replace('На данный момент','Сейчас'):step.after;
        current.stage='review';
        break;
      case 'insert':
        if(current.stage!=='review'||!current.after)throw 'invalid';
        if(current.autosave!=='no'&&!step.accept_autosave)throw 'autosave';
        if(intervention==='input'||intervention==='overlap'){
          current.stage='paused';current.reason='manual'
        }else if(intervention==='lost')current.stage='unverified';
        else if(intervention==='close')current.stage='detached';
        else{
          current.focus_changed=intervention==='focus';
          current.stage=current.undo?'undone':'applied';
          current.range.end=current.range.start+current.after.length
        }
        break;
      case 'continue':
        if(current.stage!=='paused')throw 'invalid';
        current.reason=null;
        if(intervention==='overlap')conflict();
        else{current.rebased=true;current.stage='review'}
        break;
      case 'undo':{
        if(current.stage!=='applied'||!current.after)throw 'invalid';
        const old=current.before;
        current.before=current.after;
        current.after=old;
        current.focus_changed=false;
        current.undo=true;
        current.stage='review';
        if(intervention==='overlap')conflict();
        if(current.place.kind==='line'){current.stage='paused';current.reason='reselect'}
        break
      }
      case 'verify':
        if(current.stage!=='unverified')throw 'invalid';
        current.stage='applied';
        break;
      default:throw 'invalid';
    }
    if(current.stage!=='paused')intervention='';
    current.revision=++sequence;
    return structuredClone(current)
  }
}
