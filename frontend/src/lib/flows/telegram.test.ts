import {describe,it,expect} from 'vitest';
import {parsePhrase,template} from './create';
import {telegramPath} from '../../dev/flows';
import {request,receipt,parseInstruction} from './telegram';

const version={id:17,revision:4};
const name='Алексей Новиков', body='отправь это кому-нибудь';
const command='В Telegram полистай чаты без поиска, найди Алексея Новикова и отправь ему голосовое «Проверка»';

describe('the visual Telegram command',()=>{
  it('uses only an exact native preview and never accepts a different revision',()=>{
    const raw={version,contact:'Нину Орлову',phrase:'Буду в семь.'};
    expect(parseInstruction(raw,version)).toEqual(raw);
    for(const bad of [null,[],{}, {...raw,version:{...version,revision:2}},
      {...raw,contact:'Нину'}, {...raw,contact:'Нину Орлову или Марию Петрову'},
      {...raw,phrase:'  '}, {...raw,phrase:'x'.repeat(641)}, {...raw,phrase:'note\nnext'},
      {...raw,send:true}, {...raw,phrase:3}]){
      expect(parseInstruction(bad,version)).toBeNull();
    }
  });
  it('keeps addresses, text and original instructions out of the examples',()=>{
    for(const key of ['contact','voice','deliver'] as const){
      const flow=template(key);
      expect(flow.params.every(p=>p.preset==null)).toBe(true);
      expect(flow.no_search).toBe(true);
      const path=telegramPath(flow)!;
      expect(path.limit).toBe(12);
      expect(path.seconds).toBe(40);
      expect(!!path.voice).toBe(key!=='contact');
      expect(!!path.send).toBe(key==='deliver');
      expect(JSON.stringify(flow)).not.toContain('Новиков');
      flow.nodes.reverse();
      expect(telegramPath(flow)).toEqual(path);
      flow.params[0].preset='old';
      expect(telegramPath(flow)).toBeNull();
    }
  });
  it('treats a description as a blank template, not an owner instruction',()=>{
    for(const [text,kind] of [
      ['Подготовь голосовое в Telegram без поиска','voice'],
      ['Полистай чаты в Telegram и запиши голосовое','voice'],
      ['Prepare a voice message in Telegram without search','voice'],
      ['Полистай чаты и отправь голосовое без поиска','deliver'],
      ['Send a voice note in Telegram','deliver']
    ] as const){
      const parsed=parsePhrase(text);
      expect(parsed.unresolved).toEqual([]);
      expect(parsed.flow).toEqual(template(kind));
    }
    for(const text of ['Запиши голосовое «отправь»', 'Запиши голосовое и не отправляй', 'Prepare a voice note but do not send it']){
      expect(parsePhrase(text).flow).toEqual(template('voice'));
    }
    expect(parsePhrase('не отправь голосовое').flow.nodes).toHaveLength(0);
    const saved=parsePhrase(command);
    expect(saved.unresolved.length).toBeGreaterThan(0);
    expect(JSON.stringify(saved.flow)).not.toContain('Новиков');
    expect(JSON.stringify(saved.flow)).not.toContain('Проверка');
  });
  it('does not join old fields to a new owner instruction',()=>{
    const walk=telegramPath(template('contact'))!;
    const voice=telegramPath(template('voice'))!;
    const send=telegramPath(template('deliver'))!;
    expect(request(walk,name,body,command)).toEqual({kind:'find',contact:name});
    expect(request(voice,name,body,command)).toEqual({kind:'draft',contact:name,phrase:body});
    expect(request(send,name,body,command)).toEqual({kind:'instruction',original:command});
    expect(request(send,name,body,'')).toBeNull();
    expect(request(voice,name,' ',command)).toBeNull();
    expect(request(walk,'Алексей',body,command)).toBeNull();
  });
  it('accepts only evidence for this version and a draft from this run',()=>{
    const path=telegramPath(template('voice'))!;
    const ok={version,status:'draft',scrolls:3,note:'82',message:'Готово'};
    expect(receipt(ok,version,path)).toEqual(ok);
    for(const patch of [{note:null},{note:'0'},{note:'81.1'},{version:{id:17,revision:5}},
      {scrolls:-1},{scrolls:13},{status:'sent'},{status:'verified'},{status:'welcome'}]){
      expect(receipt({...ok,...patch},version,path)).toBeNull();
    }
    const delivery=telegramPath(template('deliver'))!;
    expect(receipt({...ok,status:'sent',note:null},version,delivery)?.status).toBe('sent');
    expect(receipt({...ok,status:'unknown',note:null},version,delivery)?.status).toBe('unknown');
    expect(receipt({...ok,status:'unbound'},version,delivery)?.note).toBe('82');
    expect(receipt({...ok,status:'unbound'},version,path)).toBeNull();
  });
});
