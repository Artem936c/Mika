import {describe,it,expect} from 'vitest';
import {amend,changed,example,placeDesign,render,baseDesign,fieldType,trialLines,selectActive} from './editor';
import {decodeField} from './field';
import {slot} from './catalog';

describe('widgetEditor',()=>{
  it('converges across phrase, pointing and manual edits, independent of the order',()=>{
    const base=baseDesign('region','Экспорт');
    const phrase={fields:['percent'] as const};
    const shown={add:[fieldType({kind:'percent',amount:36})]};
    const manual={button:'none' as const};
    const apply=(patches:Parameters<typeof amend>[1][])=>patches.reduce((d,p)=>amend(d,p),base);
    const first=apply([phrase,shown,manual]);
    const last=apply([manual,shown,phrase]);
    expect(first).toEqual(last);
    expect(changed(base,first)).toEqual(['fields']);
    expect(first.rule).toEqual(base.rule);
    expect(first.fields).toEqual(['percent']);
    expect(example(first)).toEqual(example(last));
    expect(base.fields).toContain('stage');
    expect(JSON.stringify(first)).not.toContain('36');
  });
  it('decodes only bounded sibling values and never exposes a hidden one',()=>{
    const values=[{kind:'percent',amount:47},{kind:'status',amount:'error'}] as const;
    const good={state:'combined',data:{values,missing:['time']}};
    expect(decodeField(good)).toEqual(good);
    for(const data of [{values:[...values,values[0]],missing:[]},{values,missing:['percent']},{values,missing:['secret']},{values:[{kind:'status',amount:'run me'}],missing:[]}]){
      expect(decodeField({state:'combined',data})).toEqual({state:'stopped'});
    }
    const d=amend(baseDesign('region','Прибор'),{fields:['percent']});
    const view=render(d,{status:'live',headline:'SECRET'},values);
    expect(view).toEqual({status:'live',headline:'47%',lines:[],progress:47});
    expect(render(d,{status:'live',headline:'SECRET'},[values[1]])).toEqual({status:'offline'});
    expect(render(d,{status:'offline'},values)).toEqual({status:'offline'});
  });
  it('will not silently move a second-display pin to the first',()=>{
    const d={...baseDesign('region','Этап'),display:2,pinned:true};
    const screens=[{x:0,y:0,width:1920,height:1080,scale:1}];
    const home=[slot('time')];
    expect(placeDesign(home,d,screens).at(-1)?.pinned).toBe(false);
    screens.push({x:-2000,y:20,width:2000,height:1200,scale:1.5});
    const entries=placeDesign(home,d,screens);
    expect(entries.at(-1)).toMatchObject({x:-1964,y:56,pinned:true});
    expect(home.length).toBe(1);
    expect(placeDesign(entries,d,screens).length).toBe(2);
    const e={id:1,profile:'work' as const,design:d,active:true};
    expect(selectActive([e],'work','region')).toEqual(e);
    expect(selectActive([e],'call','region')).toBeUndefined();
    expect(selectActive([e,{...e,id:2}],'work','region')).toBeUndefined();
  });
  it('groups confirmations, duplicate errors and sustained periods without executing anything',()=>{
    expect(trialLines('error',{ready:[false,true,false,false],signals:[2],rows:4}).map(x=>x.n)).toEqual([0,0,1]);
    expect(trialLines('above',{ready:[],signals:[13],rows:16}).map(x=>x.n)).toEqual([0,1,0]);
    expect(trialLines('missing',{ready:[],signals:[2],rows:5}).map(x=>x.n)).toEqual([0,1,0]);
  });
});

import {Keeper} from './keeper';
it('a pinned reader survives route navigation, never a replacement task, stop, timeout or call',async()=>{
  const closed:number[]=[];
  let poll:(v:unknown)=>void=()=>{};
  const changes:number[]=[];
  const keep=new Keeper(async()=>new Promise(resolve=>{poll=resolve}),id=>closed.push(id),(_,v)=>changes.push(v.length));
  const pin={task:47,pixels:true,profile:'work' as const,last:100};
  keep.park(pin);
  const wait=keep.tick(2000,'work',true);
  expect(keep.take(2050,'work',true)).toEqual(pin);
  poll({state:'reading',data:{kind:'percent',amount:70}});
  await wait;
  expect(changes).toEqual([]);
  keep.park(pin);
  await keep.tick(2000,'call',true);
  expect(changes).toEqual([0]);
  expect(closed).toEqual([47]);
  keep.park({...pin,task:48});
  expect(keep.take(8000,'work',true)).toBeNull();
  expect(closed).toEqual([47,48]);
  keep.park({...pin,task:49});
  const ok=keep.tick(3000,'work',true);
  poll({state:'reading',data:{kind:'percent',amount:74}});
  await ok;
  expect(changes.at(-1)).toBe(1);
  await keep.tick(3100,'work',false);
  expect(closed).toEqual([47,48,49]);
});
