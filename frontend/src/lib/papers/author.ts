export type Role='decision'|'proposal'|'question'|'information';
export type Choice={line:number;role:Role};
export type Paragraph={index:number;text:string};
export type Outline={
  kind:'monthly'|'minutes';heading:string;lead:string;summary:string;
  section:string;rows:string[][];detail_title:string;detail:string;footnote:string
};
export type WordReview={ticket:number;outline:Outline};
