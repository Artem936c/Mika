export type Box={x:number;y:number;w:number;h:number};
export type Language='ru'|'en'|'profile';
export type ScanCell={text:string;area:Box;original:Box;suggestion:string|null;confirmed:string|null};
export type ScanRow={
  cells:ScanCell[];
  shifted:boolean;
  repeated:boolean;
  header:boolean;
  columns:(number|null)[];
  invalid:boolean;
  check:{quantity:string;price:string;expected:string;matches:boolean|null}|null
};
export type ScanPage={
  number:number;
  status:'read'|'render'|'limit'|'no_language'|'blank'|'unreadable'|'ocr_error'|'clipped';
  layer:'none'|'verified'|'different'|'unchecked'|'broken';
  language:Language|null;
  width:number;
  height:number;
  turn:number;
  skew:number;
  text:string;
  rows:ScanRow[];
};
export type Pages={
  review:number;file:number;total:number;signed:boolean;installed:Language[];pages:ScanPage[];ready:boolean
};
export type Fragment={
  proof:number|null;reread:string|null;image:{width:number;height:number;mark:Box|null;png:string}
};

export const unresolved=(cell:ScanCell)=>!!cell.suggestion&&!cell.confirmed;
export const hasQuestion=(page:ScanPage)=>page.status!=='read'||['different','unchecked','broken'].includes(page.layer)
  ||page.rows.some(r=>r.shifted||r.invalid||r.check?.matches===false||r.cells.some(unresolved));
