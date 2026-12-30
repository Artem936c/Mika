import {afterEach, describe, expect, it, vi} from 'vitest';
import {invoke} from '@tauri-apps/api/core';
import {setLang} from '../locale.svelte';
import {definition,projectWidget} from '../widgets/catalog';
import {Session} from './session.svelte';
import {card,g,line,preset,validProbe,sector,type Run,type Evidence,type Hint} from './game';

vi.mock('@tauri-apps/api/core',()=>({invoke:vi.fn()}));
const stub=vi.mocked(invoke);
const run:Run={key:{game:'Voyage',slot:'B',profile:'Local',practice:false},scene:{chapter:2,place:'Wharf'}};
const shot=(ticket:number|null):Evidence=>({ticket,cue:'objective',x:40,y:20,
  probe:{zone:'objective',label:'North Pier',x:64,y:6,w:30,h:14}});
const hint:Hint={origin:'screen',cue:'objective',depth:'nudge'};
const empty={task:7,screen:true,seen:null,evidence:null,hint:null,saved:null,offer:null};
const seen={...empty,seen:'objective',evidence:shot(null)};
const windows=[{token:81,process:'voyage.exe',title:'Never on the widget',width:1280,height:720}];
afterEach(()=>{stub.mockReset();setLang('ru')});

describe('local game observations',()=>{
  it('keeps bounded, recognisable areas and rejects ambiguous labels',()=>{
    for(const zone of ['objective','journal','map'] as const){
      const p=preset(zone);
      expect(validProbe(p,windows[0])).toBe(true);
      expect(validProbe({...p,label:'Дальний берег'},windows[0])).toBe(true);
      for(const label of ['North  Pier','a','Глава 2','Chapter 3','A\u2066point','X'.repeat(57)]){
        expect(validProbe({...p,label},windows[0])).toBe(false);
      }
      for(const shape of [{x:98},{w:0},{h:4},{x:0,y:0,w:80,h:75},{y:NaN}]){
        expect(validProbe({...p,...shape},windows[0])).toBe(false);
      }
      expect(validProbe(p,{...windows[0],width:1})).toBe(false);
    }
    expect(sector(shot(null))).toBe(g('sector.2'));
  });
  it('requires a second owner gesture and never turns a voice or widget nudge into confirmation',async()=>{
    const s=new Session();
    stub.mockResolvedValueOnce(empty).mockResolvedValueOnce({...empty,windows})
      .mockResolvedValueOnce({...empty,evidence:shot(42)}).mockResolvedValueOnce(seen)
      .mockResolvedValueOnce({...seen,hint});
    await s.start(run);
    await s.act('windows');
    await s.prompt(7,'hint');
    expect(stub).toHaveBeenCalledTimes(2);
    await s.act('look',{token:81,probe:shot(42).probe});
    await s.prompt(7,'next');
    expect(await s.act('hint',{depth:'nudge'})).toBe(false);
    expect(stub).toHaveBeenCalledTimes(3);
    const pending=JSON.stringify(card(s));
    expect(pending).not.toContain('North Pier');
    expect(pending).not.toContain('voyage.exe');
    expect(pending).toContain(g('pending'));
    expect(await s.act('verify',{ticket:42})).toBe(true);
    expect(stub).toHaveBeenLastCalledWith('game_task',{task:7,request:{kind:'verify',ticket:42}});
    await s.prompt(7,'hint');
    const view=projectWidget(definition('game'),card(s),'play');
    expect(view.lines.join(' ')).toContain('North Pier');
    expect(view.lines.join(' ')).toContain(g('twoFrames'));
    expect(view.lines.join(' ')).toContain(g('sector.2'));
    expect(JSON.stringify(projectWidget(definition('game'),card(s),'call'))).not.toContain('North Pier');
  });
  it('drops both confirmed and pending markers on privacy loss, mismatch and game switch',async()=>{
    const s=new Session();
    stub.mockResolvedValueOnce({...seen,hint})
      .mockResolvedValueOnce({...empty,screen:false})
      .mockResolvedValueOnce({...empty,evidence:shot(43)})
      .mockRejectedValueOnce('unknown')
      .mockResolvedValueOnce({...empty,task:8});
    await s.start(run);
    expect(JSON.stringify(card(s))).toContain('North Pier');
    s.pulse(Date.now()+2600);
    await Promise.resolve();
    expect(JSON.stringify(card(s))).not.toContain('North Pier');
    await s.act('look',{token:99,probe:shot(43).probe});
    expect(await s.act('verify',{ticket:43})).toBe(false);
    expect(s.view?.evidence).toBeFalsy();
    expect(s.error).toBe('changed');
    await s.start({...run,key:{...run.key,game:'Valley'}});
    expect(JSON.stringify(card(s))).not.toContain('North Pier');
    expect(s.view?.hint).toBeNull();
  });
  it('discards a late verification after stop and never projects a label to a different slot',async()=>{
    const s=new Session();
    let delayed:(value:unknown)=>void=()=>{};
    stub.mockResolvedValueOnce({...empty,evidence:shot(44)})
      .mockImplementationOnce(()=>new Promise(r=>{delayed=r})).mockResolvedValueOnce({task:0})
      .mockResolvedValueOnce({...empty,task:9});
    await s.start(run);
    const wait=s.act('verify',{ticket:44});
    s.hide();
    await s.start({...run,key:{...run.key,slot:'A'}});
    delayed({...seen,hint});
    expect(await wait).toBe(false);
    expect(JSON.stringify(card(s))).not.toContain('North Pier');
  });
  it('uses a single owner label in both languages only with matching confirmed screen evidence',()=>{
    for(const lang of ['ru','en'] as const){
      setLang(lang);
      for(const zone of ['objective','journal','map'] as const){
        const ev=shot(null);
        ev.cue=ev.probe.zone=zone;
        for(const depth of ['nudge','next'] as const){
          const h={...hint,cue:zone,depth};
          expect(line(h,ev).split('North Pier')).toHaveLength(2);
          expect(line(h,ev)).not.toContain('{');
          expect(line({...h,origin:'note'},ev)).not.toContain('North Pier');
          expect(line(h,{...ev,ticket:42})).not.toContain('North Pier');
          expect(line({...h,cue:'camp'},ev)).not.toContain('North Pier');
        }
      }
    }
  });
});

describe('local proof deadlines',()=>{
  afterEach(()=>vi.useRealTimers());
  it('does not extend the 45 second lease for pulses or ask for another frame',async()=>{
    vi.useFakeTimers();
    const s=new Session();
    stub.mockResolvedValueOnce(empty).mockResolvedValueOnce({...empty,evidence:shot(44)})
      .mockResolvedValueOnce(seen).mockResolvedValue(seen);
    await s.start(run);
    await s.act('look',{token:81,probe:shot(44).probe});
    await s.act('verify',{ticket:44});
    expect(s.seconds).toBe(45);
    for(let i=0;i<22;i++){
      await vi.advanceTimersByTimeAsync(2000);
      s.pulse(Date.now());
      await vi.advanceTimersByTimeAsync(0);
    }
    expect(s.seconds).toBe(1);
    stub.mockResolvedValueOnce(empty);
    await vi.advanceTimersByTimeAsync(1000);
    s.pulse(Date.now());
    expect(JSON.stringify(card(s))).not.toContain('North Pier');
    expect(stub).toHaveBeenLastCalledWith('game_task',{task:7,request:{kind:'clear'}});
    const kinds=stub.mock.calls.map(c=>(c[1] as {request:{kind:string}}).request.kind);
    expect(kinds.filter(k=>['look','verify'].includes(k))).toEqual(['look','verify']);
  });
  it('withdraws the session when the local clock moves backwards',async()=>{
    const s=new Session();
    stub.mockResolvedValueOnce({...seen,hint}).mockResolvedValueOnce({task:0});
    await s.start(run);
    s.pulse(Date.now()-120000);
    expect(card(s)).toBeNull();
    expect(s.error).toBe('stopped');
  });
});
