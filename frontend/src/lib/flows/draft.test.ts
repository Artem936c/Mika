import {describe,it,expect} from 'vitest';
import {applyEdit,begin,commands,parsePhrase,voiceEdit,same,compare,template,layout,fromDemo,undo,redo,trial, type Draft} from './draft';
import type {Step} from './demo';

const step:Step={slot:1,role:'button',action:'press',target:'export',effect:'output'};
describe('flow editor',()=>{
  it('five_entries_one_draft',()=>{
    const source=template('report');
    const drafts:Draft[]=[
      begin({via:'phrase',input:'Собери отчёт за март'}),
      begin({via:'demo',steps:[step]}),
      begin({via:'history',flow:source}),
      begin({via:'manual'}),
      begin({via:'template',flow:source})
    ];
    for(const d of drafts){
      const ready=same(d.flow, source)?d:applyEdit(d,d.revision,{edit:'replace',flow:source});
      const base=ready.revision;
      const april=voiceEdit(ready,'В этот раз апрель');
      expect(april.once.p1).toBe('4');
      expect(april.flow.params[0].preset).toBe('3');
      const saved=voiceEdit(april,'Впредь апрель');
      expect(saved.flow.params[0].preset).toBe('4');
      expect(saved.once.p1).toBeUndefined();
      expect(()=> applyEdit(saved,base,{edit:'title',name:'stale'})).toThrow();
      const n=saved.flow.nodes[0];
      const fixed=applyEdit(saved,saved.revision,{edit:'link',id:n.id,port:'fallback',to:'stop'});
      expect(fixed.flow.nodes[0].fallback).toBe('stop');
      expect(same(undo(fixed).flow,saved.flow)).toBe(true);
      expect(same(redo(undo(fixed)).flow,fixed.flow)).toBe(true);
      expect(compare(ready.flow,saved.flow).params).toEqual(['p1']);
      expect(compare(ready.flow,saved.flow).steps).toEqual([]);
      expect(same(undo(saved).flow,ready.flow)).toBe(true);
      const copy=begin({via:'copy',flow:saved.flow});
      expect(copy.version).toBeNull();
      expect(copy.once).toEqual({});
      expect(copy.flow).not.toBe(saved.flow);
    }
    expect(source.params[0].preset).toBe('3');
  });
  it('keeps missing, contradicted or unrecognised requests visible without inventing fields',()=>{
    expect(parsePhrase('Сделай месячный отчёт').flow.params[0].preset).toBeNull();
    expect(parsePhrase('Подготовь отчёт за март без поиска').flow.no_search).toBe(true);
    expect(parsePhrase('Prepare a report for April').flow.params[0].preset).toBe('4');
    expect(parsePhrase('Собери отчёт за март или за апрель').unresolved).not.toHaveLength(0);
    expect(parsePhrase('Собери отчёт, отправь его Ивану').unresolved).not.toHaveLength(0);
    expect(parsePhrase('Не создавай отчёт').flow.nodes).toHaveLength(0);
    expect(parsePhrase('Найди Иванова в чате без поиска').flow.no_search).toBe(true);
    expect(commands('впредь. «Апрель»')).toEqual({edit:'preset',id:'p1',value:'4'});
    expect(commands('она сказала впредь апрель')).toBeNull();
    expect(commands('не меняй на май')).toBeNull();
    const d=begin({via:'template',flow:template('shorten')});
    expect(voiceEdit(d,'Впредь июнь')).toBe(d);
  });
  it('a demonstrated action keeps its own target, slot and parameter without typed text',()=>{
    const second:Step={slot:2,role:'edit',action:'fill',target:'file_name',effect:'parameter'};
    const f=fromDemo([step,second,second]);
    expect(f.nodes).toHaveLength(3);
    expect(f.nodes[1].op).toMatchObject({kind:'element',step:second});
    expect(f.params.map(p=>p.kind)).toEqual(['window','window','text','text']);
    expect(f.nodes[1].op).not.toEqual(f.nodes[2].op);
    expect(()=>fromDemo(Array(21).fill(step))).toThrow();
    expect(()=>fromDemo([])).toThrow();
  });
  it('stable step ids, drawing stays finite in a broken draft, deletion does not silently skip a guard',()=>{
    const d=begin({via:'template',flow:template('report')});
    const [one,two]=d.flow.nodes;
    const added=applyEdit(d,0,{edit:'add',after:one.id,op:{kind:'ask',input:'p1'}});
    const middle=added.flow.nodes[1];
    expect(added.flow.nodes[0].next).toEqual(middle.id);
    expect(middle.next).toEqual(one.next);
    const broken=applyEdit(added,added.revision,{edit:'link',id:two.id,port:'next',to:one.id});
    expect(layout(broken.flow).length).toBe(broken.flow.nodes.length);
    expect(trial(broken.flow).errors.length).toBeGreaterThan(0);
    const removed=applyEdit(added,added.revision,{edit:'remove',id:middle.id});
    expect(removed.flow.nodes[0].next).toBe('');
    const again=applyEdit(removed,removed.revision,{edit:'add',after:one.id,op:middle.op});
    expect(again.flow.nodes[1].id).not.toBe(middle.id);
    expect(trial(d.flow).errors).toEqual([]);
    expect(trial(d.flow).paths.length).toBeGreaterThan(1);
  });
});


it('exports every example with both exits and every custom copy without any inherited trigger',()=>{
  for(const name of ['shorten','contact','voice','deliver','build','report','sum'] as const){
    const flow=template(name);
    expect(trial(flow).errors).toEqual([]);
    expect(trial(flow).paths.length).toBeGreaterThan(0);
    flow.phrase='Do it';
    const copy=begin({via:'copy',flow});
    expect(copy.flow.phrase).toBe('');
    expect(flow.phrase).toBe('Do it');
    expect(copy.flow.nodes).toEqual(flow.nodes);
  }
});
it('edits preserve unrelated bindings and a demonstrated sequence can be spliced between existing steps',()=>{
  const f=template('shorten');
  const d=begin({via:'template',flow:f});
  const first=d.flow.nodes[0];
  const input:Step={slot:2,role:'edit',action:'fill',target:'file_name',effect:'parameter'};
  const added=applyEdit(d,0,{edit:'replaceDemo',after:first.id,steps:[step,input]});
  expect(added.flow.nodes.map(n=>n.id)).toEqual(['s1','s3','s4','s2']);
  expect(added.flow.nodes[2].next).toEqual('s2');
  expect(added.flow.nodes[1].op).toMatchObject({window:'p2'});
  expect(added.flow.nodes[2].op).toMatchObject({window:'p3',value:'p4'});
  expect(trial(added.flow).errors).toEqual([]);
  expect(trial(undo(added).flow).errors).toEqual([]);
});
it('rejects a stale or incompatible test before native validation',()=>{
  const f=template('report');
  f.nodes[0].op={kind:'check',test:'enabled',input:'p2'};
  expect(trial(f).errors[0]).toMatchObject({step:'s1',reason:'type'});
});
