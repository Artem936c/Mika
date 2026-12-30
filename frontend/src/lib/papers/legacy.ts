export type Source='doc'|'odt'|'ppt'|'odp'|'xls'|'ods';
export type Target='docx'|'xlsx'|'pptx';
export type Capabilities={source:Source;modern:Target;available:boolean;pdf:boolean;native_sheet:boolean};
export type Check={
  kind:'text'|'order'|'pages'|'slides'|'tables'|'footnotes'|'pictures'|'objects'|'fonts'|'layout'|'overflow'|
    'sheets'|'cells'|'types'|'dates'|'formulas'|'results'|'styles'|'readback';
  status:'match'|'different'|'unverified';
  before:number|null;after:number|null;at:string|null;sample?:[string,string]
};
export type LegacyReport={
  extension:Target|'pdf';
  summary:'checked'|'changed'|'incomplete';
  checks:Check[];
  preview:{page:number;original:string;copy:string}|null
};
export type ImportPreview={ticket:number;report:LegacyReport};

export function importTarget(filename:string):Target|null{
  const ext=filename.split('.').at(-1)?.toLowerCase();
  switch(ext){
    case 'doc':case 'odt':return 'docx';
    case 'xls':case 'ods':return 'xlsx';
    case 'ppt':case 'odp':return 'pptx';
    default:return null
  }
}
export function grouped(report:LegacyReport){
  const different=report.checks.filter(c=>c.status==='different');
  const unverified=report.checks.filter(c=>c.status==='unverified');
  const match=report.checks.filter(c=>c.status==='match');
  const summary:LegacyReport['summary']=different.length>0||report.summary==='changed'?'changed':
    unverified.length>0||!match.length||report.summary==='incomplete'?'incomplete':'checked';
  return {different,unverified,match,summary}
}
