import type {Version} from '../flows/model';
import type {View} from './paper';

export type Recipe={
 files:string;folder:string;period:string;
 roles:string[];checks:string[];outputs:string[];
 columns:{region:string;date:string;amount:string}
};
export type MonthlyPath=Record<'check'|'ask'|'report'|'save'|'present'|'month',string>&{documents:Recipe};
export type MonthlyRun={name:string;period:string;path:MonthlyPath;version:Version};
export type Offer=Pick<MonthlyRun,'name'|'version'>;

export function canStart({desk,run}:{desk:View;run:MonthlyRun},expected:Version,period:string){
 const doc=run.path.documents;
 return run.version.id===expected.id&&run.version.revision===expected.revision&&run.period===period
   &&doc?.period===run.path.month&&doc.files!==doc.folder
   &&doc.roles.join(',')==='template,regions,destination'
   &&doc.checks.join(',')==='revisions,period,unique_regions,layout,totals,readback'
   &&doc.outputs.join(',')==='xlsx,docx,pptx,pdf'
   &&doc.columns.region==='A4'&&doc.columns.date==='B4'&&doc.columns.amount==='C4'
   &&desk.id>0&&desk.review===null&&!desk.replaced.length
   &&desk.files.length>=3&&desk.files.length<=12&&desk.files.every(f=>f.kind==='xlsx')
}
