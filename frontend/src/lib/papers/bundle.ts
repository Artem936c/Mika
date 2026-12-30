import type {Outline} from './author';

export type Kind='xlsx'|'docx'|'pptx'|'pdf';
export type Bundle={
  ticket:number;
  folder:string;
  documents:{name:string;kind:Kind;bytes:number}[];
  kopecks:number;
  delta:number;
  templates:string[];
  outline:Outline;
  deck:{
    theme:string;cover:string;comparison:string;rows:string[][];notes:[string,string];
    correction:{from:string;to:string}|null
  }
};
export type Receipt=Pick<Bundle,'folder'|'kopecks'|'delta'>&{reused:boolean};
