import type {Coverage} from '../lib/papers/paper';
import {importTarget,type Check,type LegacyReport,type Source} from '../lib/papers/legacy';

export const legacyFiles:Coverage[]=[
  'Inventory.doc','Inventory.odt','March.xls','March.ods','Review.ppt','Review.odp',
  'Macros.xlsm','Hidden.xls','External.odt','Protected.ppt','Formula.ods'
].map((name,i)=>({name,kind:'needs_import',bytes:7600,version:'7fe2aa1af'+i,skips:['needs_import'],parts:[]}));

function image(copy:boolean){
  const node=document.createElement('canvas');
  node.width=300;node.height=170;
  const c=node.getContext('2d')!;
  c.fillStyle='#fff';c.fillRect(0,0,300,170);
  c.fillStyle='#493f71';c.font=copy?'bold 22px Georgia':'bold 23px Arial';
  c.fillText('March 2026',20,42);
  c.fillStyle='#f6f3ff';c.fillRect(20,68,260,42);
  c.fillStyle='#343048';c.font='16px Arial';c.fillText('Item 017',32,95);c.fillText('96 200',193,95);
  return node.toDataURL().split(',')[1]
}
const check=(kind:Check['kind'],status:Check['status'],before:number|null=null,after:number|null=null,at:string|null=null):Check=>
 ({kind,status,before,after,at});
export function legacyFixture(){
  let n=0,ticket=0,extension='';
  let available=true,changed=false;
  window.addEventListener('mika:legacy-missing',()=>available=false);
  window.addEventListener('mika:legacy-stale',()=>changed=true);
  return (r:{action:string;file:number;ticket?:number;pdf?:boolean})=>{
    if(r.action==='discard'){ticket=0;return true}
    if(r.action==='save_copy'){
      if(changed)throw 'changed';
      if(!ticket||ticket!==r.ticket)throw 'missing';
      ticket=0;
      return {name:'Inventory.'+extension,bytes:8500}
    }
    ticket=0;
    const name=legacyFiles[r.file]?.name??'';
    const source=name.split('.').at(-1) as Source;
    const modern=importTarget(name);
    if(!modern)throw 'import_macro';
    const pdf=available&&['odt','ods','odp'].includes(source);
    const native_sheet=modern==='xlsx';
    if(r.action==='legacy_status')return {source,modern,available,pdf,native_sheet};
    if(r.action!=='legacy_copy'||r.pdf&&!pdf||!available)throw 'invalid';
    const fault=['hidden','external','protected','formula'][r.file-7];
    if(fault)throw 'import_'+fault;
    const checks:Check[]=native_sheet?[
      check('sheets','match',2,2),check('cells','match',18,18),check('types','match',18,18),
      check('dates','match',2,2),check('formulas',r.pdf?'different':'match',3,r.pdf?0:3),
      check('results',source==='xls'?'unverified':'different',source==='xls'?0:3,3,'Items!E2'),
      check('styles','different'),check('fonts','unverified'),check('layout','unverified')
    ]:[
      check('pages','match',2,2),check('text','match',4,4),check('order','match',4,4),
      check('pictures','match',2,2),modern==='docx'?check('tables','match',1,1):check('slides','match',2,2),
      check('fonts',source==='doc'?'match':'different',1,1),check('layout',source==='doc'?'match':'different',2,2,'2')
    ];
    const discrepancy=checks.find(c=>c.kind==='results'||c.kind==='fonts'&&c.status==='different');
    if(discrepancy)discrepancy.sample=native_sheet?[source==='xls'?'':'9620','96200']:['Arial','Georgia'];
    checks.push(check('overflow','unverified'));
    const report:LegacyReport={
      extension:r.pdf?'pdf':modern,summary:checks.some(c=>c.status==='different')?'changed':'incomplete',checks,
      preview:native_sheet||r.pdf?null:{page:2,original:image(false),copy:image(source!=='doc')}
    };
    extension=report.extension;
    ticket=++n;
    return {ticket,report}
  }
}
