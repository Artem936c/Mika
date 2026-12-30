import type {MonthlyPath} from '../lib/papers/monthly';
export const monthlyPath:MonthlyPath={
 month:'p1',check:'s1',ask:'s5',report:'s2',save:'s3',present:'s4',
 documents:{
   files:'p2',period:'p1',folder:'p3',roles:['template','regions','destination'],
   outputs:['xlsx','docx','pptx','pdf'],columns:{region:'A4',date:'B4',amount:'C4'},
   checks:['revisions','period','unique_regions','layout','totals','readback']
 }
};
