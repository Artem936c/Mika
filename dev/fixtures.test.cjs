// Контроль входных данных перед подключением к Rust. Реального ввода и внешних запросов здесь нет.
'use strict';
const test = require('node:test');
const assert = require('node:assert/strict');
const {readFileSync} = require('node:fs');
const {join}=require('node:path');
const cases = name=>JSON.parse(readFileSync(join(__dirname,'fixtures',name+'.json'),'utf8'));
const events=cases('escape'), orders=cases('orders'), chats=cases('telegram');
test('Стабильные и уникальные идентификаторы',()=>{
  for(const group of [events,orders,chats])assert.equal(group.length,new Set(group.map(c=>c.id)).size);
  assert.deepEqual([events.length,orders.length,chats.length],[48,15,8]);
});

// Эталон для подготовленных последовательностей. Сравниваем время первой остановки.
function firstStop(text) {
  let first=null,held=false;
  for(const v of text.match(/\S+/g) || []){
    assert.match(v,/^[DUdu]\d+$/);
    const ms=Number(v.slice(1));
    assert(Number.isSafeInteger(ms));
    if(v[0]==='U'){held=false;continue}
    if(v[0]!=='D'||held)continue;
    held=true;
    if(first!==null && ms>=first && ms-first<=600)return ms;
    first=ms;
  }
  return -1;
}
test('П02 · 48 входных последовательностей двойного Esc',()=>{
  for (const row of events) assert.equal(firstStop(row.events),row.expected,row.id);
});

// Упрощённая модель только для проверки ожидаемого исхода каждой записи.
// При интеграции те же последовательности подаются на настоящий WorkOrders и Control.
function replay(input){
  let task=null,epoch=0,reply=null,window=false,focus=false,changed=false,cloud=false,status='none';
  const out=[];
  for (const event of input) {
    const [kind,arg]=event.split(':');
    switch(kind) {
      case 'start': task=arg; epoch++;status='active';window=focus=changed=false;break;
      case 'finish':status='done';window=focus=false;epoch++;break;
      case 'end':case 'revoke':cloud=false;break;
      case 'allow':if(arg==='window')window=true;else if(arg==='focus')focus=true;else throw Error(event);break;
      case 'request':reply={task,epoch};break;
      case 'cloud':assert.equal(arg,'text');cloud=true;break;
      case 'changed':changed=true;break;
      case 'human':if(focus && status==='active'){status='paused';epoch++}break;
      case 'stop':status='stopped';epoch++;focus=window=false;break;
      case 'resume':if(status==='paused'){status='active';epoch++}break;
      case 'submit': {
        assert(['reply','current','focus','cloudText','cloudFrame'].includes(arg));
        const reason=status!=='active'? status :
          !window?'scope':changed?'target':
          arg==='reply'&&(reply?.task!==task||reply?.epoch!==epoch)?'stale':
          arg==='focus'&&!focus?'focus':
          arg==='cloudFrame'||(arg==='cloudText'&&!cloud)?'cloud':null;
        out.push(reason?'denied:'+reason:'admitted');
        break;
      }
      default:throw Error(event);
    }
  }
  return out;
}
test('П01, П03–П06 · по 15 сценариям проверяются все решения и число допущенных шагов',()=>{
  for(const c of orders){
    const got=replay(c.input);
    assert.deepEqual(got,c.decisions,c.id);
    assert.equal(got.filter(s=>s==='admitted').length,c.admitted,c.id);
  }
});
test('П07 · 8 сценариев видимой прокрутки без поиска',()=>{
  for(const c of chats){
    assert.match(c.request,/без поиска/);
    assert(c.visibleFirst.every(m=>m.name!==c.target));
    const matches=c.visibleNext.filter(m=>m.name===c.target);
    assert.equal(matches.length,new Set(matches.map(x=>x.localId)).size);
    const state=!matches.length?'missing':matches.length>1?'choose':c.opened!==c.target?'recheck':
      c.interruption?'stopped':!c.request.startsWith('Отправь ')?'draft':
      c.receipt==='single_voice'?'verified':'unknown';
    assert.equal(state,c.result,c.id);
    assert.equal(c.maxAttempts,['verified','unknown'].includes(state)?1:0,c.id);
  }
});
