// Recognition lexicon for the local command editor. Both languages remain
// available whichever interface language is selected. No executable actions.
import type {Template} from '../lib/flows/create';
// The offline parser requires a Russian instruction even in the English interface.
export const introRu='Привет, я Мика и меня сильно прокачали';
export const exampleRu='В Telegram полистай чаты без поиска, найди Алексея Новикова и отправь ему голосовое «'+introRu+'»';
const months=[
  ['январь','января','январе','january'],['февраль','февраля','феврале','february'],
  ['март','марта','марте','march'],['апрель','апреля','апреле','april'],['май','мая','мае','may'],
  ['июнь','июня','июне','june'],['июль','июля','июле','july'],['август','августа','августе','august'],
  ['сентябрь','сентября','сентябре','september'],['октябрь','октября','октябре','october'],
  ['ноябрь','ноября','ноябре','november'],['декабрь','декабря','декабре','december']
];
const tokens=(text:string):string[]=>text.toLowerCase().replace(/ё/g,'е').match(/[\p{L}\p{N}]+/gu)??[];
const month=(s:string)=>months.findIndex(a=>a.includes(s))+1;
export function commands(request:string,id='p1'){
  const words=tokens(request);
  const n=month(words.at(-1)??'');
  if(!n)return null;
  const prefix=words.slice(0,-1).join(' ');
  if(['в этот раз','только сейчас','только в этот раз','на этот раз','this time','just this time'].includes(prefix))
    return {edit:'once' as const,id,value:String(n)};
  if(['впредь','по умолчанию','теперь всегда','from now on','by default'].includes(prefix))
    return {edit:'preset' as const,id,value:String(n)};
  return null;
}
const chatWords='полистай чаты чатах чате чат прокрути список найди контакт в telegram телеграм телеграме find contact chats chat in the scroll';
const voiceWords=chatWords+' и подготовь подготовить запиши записать голосовое сообщение черновик and a prepare record draft voice note message';
const vocabulary:Record<Template,string>={
  report:'подготовь подготовить сделай составь подготовка собери собрать отчет отчета отчеты месячный ежемесячный за по месяц когда если нет файла файлов не хватает спроси меня итог на втором экране покажи сохрани копию в папку prepare a make the monthly for report create if missing file files ask me show on second screen',
  shorten:'сократи сократить выделение выделенное выделенный текст shorten summarize selection selected text the',
  contact:chatWords,
  voice:voiceWords,
  deliver:voiceWords+' отправь отправить send',
  build:'дождись сборки проверь сборку тесты покажи журнал wait for the build check read log',
  sum:'сложи числа посчитай сумму add numbers sum the list'
};
export function candidate(input:string){
  const words=tokens(input);
  const line=words.join(' ');
  const forbid=/(без поиска|не используй поиск|не используя поиск|without search|no search)/u.test(line);
  const denied=/^(?:мика )?(?:не |никогда |отмени |отмена |do not |don t |never )/.test(line);
  const options:Template[]=[];
  if(words.some(w=>w.startsWith('отчет')||w==='report'))options.push('report');
  if(words.some(w=>['сократи','сократить','shorten','summarize'].includes(w)))options.push('shorten');
  const description=tokens(input.split(/[«“"]/u,1)[0]);
  const spoken=description.join(' ');
  if(description.includes('голосовое')||/(?:^| )voice (?:message|note)(?: |$)/u.test(spoken)){
    const direct=description.some(w=>['отправь','отправить','send'].includes(w))
      &&!/(?:^| )(?:не|никогда|never|don t|do not|without) (?:отправ|send)/u.test(spoken);
    options.push(direct?'deliver':'voice');
  }else if(words.some(w=>['чаты','чатах','чате','контакт','contact','chats'].includes(w)))options.push('contact');
  if(words.some(w=>w.startsWith('сборк')||w==='build'))options.push('build');
  if(words.some(w=>['сложи','сумму','add','sum'].includes(w)))options.push('sum');
  if(denied||options.length!==1)return {id:null,forbid,month:null,place:false,unresolved:input.trim()?[input.trim()]:[]};
  const id=options[0];
  const allowed=new Set(tokens(vocabulary[id]+' мика mika пожалуйста please'));
  const values=words.map(month).filter(Boolean);
  const rest=line.replace(/без поиска|не используй поиск|не используя поиск|without search|no search/gu,'');
  const unresolved=tokens(rest).filter(w=>!allowed.has(w)&&(id!=='report'||!month(w)||values.length!==1));
  const place=/\bsecond\b|втором|папку|папке/.test(line);
  return {id,forbid,place,month:values.length===1?String(values[0]):null,unresolved:[...new Set(unresolved)]};
}
