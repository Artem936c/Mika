import {describe,expect,it} from 'vitest';
import {sampleRun} from '../../dev/code';
import { buildMatches, offerMatches, type Edition, type Intent, type Offer, type ReleaseEvidence } from './publish';

function example(){
  const run=sampleRun(71,3,'run','rust');
  const version='ad'.repeat(32);
  const source={name:'fix/esc',change:{tree:'31'.repeat(20),parent:'f4'.repeat(20),version,commits:['72'.repeat(20)],files:['src/escape.rs']}};
  const edition:Edition={task_id:71,epoch:1,root:0,profile:0,language:'rust',origin:'commit',version,suite:run.suite,files:[],source};
  const intent:Intent={kind:'push',recipient:'first',branch:'review/esc',lose_reply:true};
  const offer:Offer={ticket:'push_'+'a9'.repeat(24),intent,operation:{kind:'push',address:'local://mika/first',source:'fix/esc',destination:'review/esc',prior:null,change:source.change}};
  const expected='mika-esc '+version+' 600 -1';
  const title='Include 600 ms';
  const pr:Offer={ticket:'pull_request_'+'cd'.repeat(24),
    intent:{kind:'pull_request',recipient:'first',branch:'review/esc',target:'main',title,body:'Boundary test included',lose_reply:false},
    operation:{kind:'pull_request',project:'mika/first',address:'local://mika/first',source:'review/esc',target:'main',
      base:source.change.parent,title,body:'Boundary test included',change:source.change}};
  const attempts=['one','two'].map((folder,i)=>{
    const library=structuredClone(run.probes[0]);
    library.folder=folder;
    const build=structuredClone(library);
    const smoke=structuredClone(build);
    smoke.transcript.stdout=expected+'\n';
    smoke.program=folder+'/mika-esc';
    return {library,build,smoke,sha256:String(i+1).repeat(64)};
  });
  const release:ReleaseEvidence={ticket:'67'.repeat(32),edition,expected,runs:attempts,probes:run.probes,instructions:expected,
    product:{name:'bin/mika-esc',bytes:2048,sha256:attempts[0].sha256},
    archive:{name:'mika-esc.zip',bytes:8192,sha256:'bc'.repeat(32)}};
  return {edition,intent,offer,pr,release};
}

describe('local release evidence and recipient preview',()=>{
  it('shows only an exact push or PR and never promotes a push to PR consent',()=>{
    const {edition,intent,offer,pr}=example();
    expect(offerMatches(edition,intent,offer)).toBe(true);
    expect(offerMatches(edition,pr.intent,pr)).toBe(true);
    expect(offerMatches(edition,pr.intent,offer)).toBe(false);
    expect(offerMatches(edition,pr.intent,{...pr,ticket:offer.ticket})).toBe(false);
    if(pr.intent.kind!=='pull_request')throw Error();
    expect(offerMatches(edition,{...pr.intent,title:'New title'},pr)).toBe(false);
    expect(offerMatches(edition,{...pr.intent,body:'New body'},pr)).toBe(false);
    expect(offerMatches(edition,{...pr.intent,target:'stable'},pr)).toBe(false);
    expect(offerMatches(edition,{...intent,recipient:'second'},offer)).toBe(false);
    expect(offerMatches(edition,{...intent,branch:'other'},offer)).toBe(false);
    const wrong=structuredClone(offer);
    wrong.operation.change.files.push('unexpected');
    expect(offerMatches(edition,intent,wrong)).toBe(false);
    expect(offerMatches({...edition,source:null},intent,offer)).toBe(false);
  });
  it('requires an identified package and two independent matching smoke tests',()=>{
    const {edition,release}=example();
    expect(buildMatches(edition,release)).toBe(true);
    const wrong=(change:(s:ReleaseEvidence)=>void)=>{
      const copy=structuredClone(release);
      change(copy);
      expect(buildMatches(edition,copy)).toBe(false);
    };
    wrong(r=>r.edition.version='other');
    wrong(r=>r.edition.source!.change.tree='new tree');
    wrong(r=>r.runs[0].library.transcript.complete=false);
    wrong(r=>r.runs[1].smoke.transcript.stdout='old');
    wrong(r=>r.runs[1].smoke.transcript.redacted=true);
    wrong(r=>r.runs[1].build.folder=r.runs[0].build.folder);
    wrong(r=>r.runs.pop());
    wrong(r=>r.product.sha256=r.runs[1].sha256);
    wrong(r=>r.archive.bytes=0);
  });
});
