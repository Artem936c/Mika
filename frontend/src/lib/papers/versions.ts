import type {Coverage} from './paper';

export type Format={bold:boolean|null;italic:boolean|null;underline:boolean|null;half_points:number|null};
type Values={before:string[];after:string[]};
export type Difference={index:number;previous:string}&(
 |{kind:'text';before:string;after:string;numbers:Values|null;dates:Values|null}
 |{kind:'style';words:string;before:Format;after:Format});
export type Comparison={review:number;extension:'txt'|'docx';changes:{compared:number;retained:boolean;items:Difference[]}};
export type Copy={ticket:number;taken:number[]};

function format(file?:Coverage){
  return file?.version?/\.(txt|docx)$/i.exec(file.name)?.[1].toLowerCase():undefined
}
export function others(files:Coverage[],slot:number){
  const kind=format(files[slot]);
  return kind?files.flatMap((file,i)=>i!==slot&&format(file)===kind?[i]:[]):[]
}
export function eligible(files:Coverage[]){
  return files.flatMap((_,i)=>others(files,i).length?[i]:[])
}
export function result(items:Difference[],taken:number[]){
  return items.map((item,i)=>{
    const accepted=taken.includes(i);
    return {index:item.index,accepted,value:accepted?item.after:item.before}
  })
}
