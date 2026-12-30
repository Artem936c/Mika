export type Charset='utf8'|'windows1251'|'utf16_le';
export type Detection={charset:Charset;options:Charset[]};
export type Delimiter='comma'|'semicolon'|'pipe'|'tab';
export type Guess={encoding:Detection;options:Delimiter[]};
export type Schema={
  key:number|null;date:number|null;amount:number|null;
  unit:'rubles'|'thousands';duplicates:'review'|'keep'|'drop_identical';rounding:'exact'|'nearest'|'truncate'
};
export const emptySchema=():Schema=>({key:null,date:null,amount:null,unit:'rubles',duplicates:'review',rounding:'exact'});
export type LineSpan={start:number;end:number};
export function lines({start,end}:LineSpan){return start===end?String(start):start+'–'+end}
export type CsvRow=LineSpan&{raw:string[];active:number[];kopecks:number|null;date:string|null;
 duplicate:number|null;excluded:boolean;rounded:boolean;issues:string[]};
export type Table={ticket:number|null;sheet:{headers:string[];rows:CsvRow[];total:number|null;schema:Schema}};
export type TextView={charset:Charset;markdown:boolean;passages:(LineSpan&{sample:string;heading:string})[];protected:number};
export type Revision={ticket:number;before:string;after:string};
