import { describe,expect,it } from 'vitest';
import { sampleRun } from '../../dev/code';
import { allowed, readyPreview, verifiedReceipt, type Instruction, type Catalog, type Preview, type Receipt } from './changes';

function example(){
    const run=structuredClone(sampleRun(91,77,'run','rust'));
    const ticket='3b'.repeat(32);
    const fragment={path:'src/escape.rs',line:16,added:run.diff!.added,removed:[]};
    const catalog:Catalog={task_id:91,epoch:1,profile:0,root:0,git:true,current_branch:'main',head:'3d'.repeat(20),owned:['mika/esc'],running:null,undo:null,last:null,
        fragments:[{...fragment,part:'fix',requires:null},{...fragment,part:'rename',requires:'fix'}]};
    const instruction:Instruction={profile:0,changes:['fix'],write:true,branch:null,create_branch:false,message:null};
    const version=run.tests[2].version;
    const preview:Preview={task_id:91,epoch:1,root:0,ticket,selection:instruction,branch:null,author:null,probes:[],tools:[],
        views:[{kind:'disk',path:fragment.path,base:'old',current:'original',proposal:'suggested',result:'merged',blocked:null,editor:false}],
        trees:[{kind:'disk',version,suite:run.suite,paths:[fragment.path],commands:[]}]};
    const receipt:Receipt={ticket,selection:instruction,written:[fragment.path],restored:false,branch:null,probes:run.probes,
        checked:[{kind:'disk',version,suite:run.suite,tests:run.tests.slice(2),extra:[]}]};
    return {run,catalog,instruction,preview,receipt};
}

describe('reviewed local changes',()=>{
    it('requires every selected dependency, explicit effects and an unambiguous branch',()=>{
        const {catalog,instruction}=example();
        expect(allowed(catalog,instruction)).toBe(true);
        const check=(part:Partial<Instruction>)=>allowed(catalog,{...instruction,...part});
        expect(check({changes:[]})).toBe(false);
        expect(check({changes:['fix','rename']})).toBe(true);
        expect(check({changes:['rename']})).toBe(false);
        expect(check({changes:['fix','fix']})).toBe(false);
        expect(check({changes:['fix','guide']})).toBe(false);
        expect(check({write:false})).toBe(false);
        expect(check({branch:'fix/esc'})).toBe(false);
        expect(check({branch:'../main',create_branch:true})).toBe(false);
        expect(check({branch:'main',create_branch:true})).toBe(false);
        expect(check({branch:'fix/esc',create_branch:true,message:'Fix boundary'})).toBe(true);
        expect(check({branch:'mika/esc',write:false,message:'Fix boundary'})).toBe(true);
        expect(check({branch:'mika/esc',create_branch:true})).toBe(false);
        expect(check({branch:'fix/esc',write:false,changes:[],create_branch:true})).toBe(true);
        catalog.git=false;
        expect(check({branch:'fix/esc',create_branch:true,message:'Fix boundary'})).toBe(false);
    });
    it('requires an exact locally reviewed instruction and rejects mixed evidence',()=>{
        const {run,catalog,instruction,preview,receipt}=example();
        expect(readyPreview(catalog,instruction,preview)).toBe(true);
        expect(verifiedReceipt(run,receipt,preview)).toBe(true);
        expect(readyPreview(catalog,{...instruction,write:false},preview)).toBe(false);
        expect(readyPreview(catalog,instruction,{...preview,epoch:2})).toBe(false);
        expect(readyPreview(catalog,instruction,{...preview,ticket:null})).toBe(false);
        expect(readyPreview(catalog,instruction,{...preview,trees:[]})).toBe(false);
        const blocked=structuredClone(preview);
        blocked.views[0].editor=true;
        expect(readyPreview(catalog,instruction,blocked)).toBe(false);
        const wrong=(mutate:(changed:Receipt)=>void)=>{
            const changed=structuredClone(receipt);
            mutate(changed);
            expect(verifiedReceipt(run,changed,preview)).toBe(false);
        };
        wrong(r=>r.ticket='another');
        wrong(r=>r.selection.message='unapproved');
        wrong(r=>r.written.push('unexpected'));
        wrong(r=>r.checked[0].kind='commit');
        wrong(r=>r.checked[0].version='another');
        wrong(r=>r.checked[0].suite='another');
        wrong(r=>r.checked[0].tests.pop());
        wrong(r=>r.checked[0].tests[1].cases[1].state='failed');
        wrong(r=>r.checked[0].tests[0].log[0].transcript.complete=false);
        wrong(r=>r.checked[0].tests[0].cases[0].id='different');
    });
});
