import { describe,it,expect } from 'vitest';
import { setLang } from '../locale.svelte';
import { t } from '../i18n';
import { catalog,projectWidget,defaults,update,restore,position,parseProjection,encode,slot,type WidgetKey } from './catalog';

describe('widgetBoard',()=>{
  it('offers each of 16 individually named widgets in both languages',()=>{
    expect(catalog).toHaveLength(16);
    expect(new Set(catalog.map(w=>w.key)).size).toBe(16);
    for(const language of ['ru','en'] as const) {
      setLang(language);
      const titles=catalog.map(w=>t(w.name));
      expect(new Set(titles).size).toBe(16);
      expect(titles.every(name=>name && !name.startsWith('board.'))).toBe(true);
    }
    setLang('ru');
  });
  it('stores layout only, with one instance per source, including after a hide/unhide',()=>{
    let list=update(defaults('work'),{type:'add',key:'runs'});
    list=update(list,{type:'move',key:'runs',to:0});
    list=update(list,{type:'patch',key:'runs',size:'L',pinned:true,through:true,top:true});
    list=update(list,{type:'patch',key:'runs',width:543,height:255,x:-890,y:220});
    list=update(list,{type:'hide',key:'runs'});
    expect(list[0]).toMatchObject({key:'runs',hidden:true,pinned:false});
    for(let n=0;n<3;n++) list=update(list,{type:'add',key:'runs'});
    expect(list.filter(w=>w.key==='runs')).toHaveLength(1);
    expect(list[0]).toMatchObject({key:'runs',hidden:false,through:true,width:543,height:255,x:-890});
    const saved=encode(list.map(w=>({...w,run:419, title:'SECRET', token:'secret'})));
    expect(saved).not.toMatch(/SECRET|secret|419/);
    expect(restore(saved,'work')).toEqual(list);
    expect(update(list,{type:'patch',key:'runs',size:'S'})[0].width).toBeLessThan(543);
    expect(defaults('play')).not.toEqual(defaults('work'));
    expect(restore('broken','work')).toEqual(defaults('work'));
    expect(restore(encode([]),'work')).toEqual([]);
  });
  it('rejects hostile keys and sizes, and does not copy private values into ARIA, titles or speech',()=>{
    const spec=catalog.find(x=>x.key==='inbox')!;
    const snap={status:'live',headline:'SECRET@mail',lines:['SECRET subject'],progress:1} as const;
    const card=projectWidget(spec,snap,'work');
    expect(card.lines[0]).toContain('SECRET');
    for(const item of [
      projectWidget(spec,snap,'call'),
      projectWidget(spec,snap,'play',true),
      projectWidget(spec,{...snap,status:'offline'},'work'),
      projectWidget(spec,null,'work')
    ]) {
      expect(JSON.stringify(item)).not.toMatch(/SECRET/);
      expect(item.status).not.toBe('live');
    }
    expect(projectWidget(spec,null,'work').status).toBe('unlinked');
    expect(parseProjection({...card,key:'__proto__'})).toBeNull();
    expect(parseProjection({...card,progress:NaN})).toBeNull();
    expect(parseProjection({...card,status:'masked'})).toBeNull();
    expect(parseProjection(card)).toEqual(card);
    const invalid=[{...slot('todos'),width:Infinity,height:-52},{...slot('todos'),key:'bad' as WidgetKey},{...slot('todos')}];
    expect(restore(encode(invalid),'work').length).toBe(1);
    expect(restore(encode(invalid),'work')[0].height).toBeGreaterThan(80);
  });
  it('snaps on negative monitors, clamps lost displays and honours taskbar work areas',()=>{
    const monitors=[{x:0,y:0,width:1520,height:850},{x:-1200,y:-120,width:1200,height:740}];
    const w={...slot('time'),x:-1193,y:-112,width:288,height:168};
    expect(position(w,monitors)).toMatchObject({x:-1200,y:-120,width:288,height:168});
    const after=position(w,monitors.slice(0,1));
    expect(after.x).toBeGreaterThanOrEqual(0);
    expect(after.y).toBeGreaterThanOrEqual(0);
    expect(position({...w,x:1510,y:844},monitors)).toMatchObject({x:1232,y:682});
    expect(position(w,[{x:10,y:-10,width:180,height:90}])).toEqual({x:10,y:-10,width:180,height:90});
  });
});
