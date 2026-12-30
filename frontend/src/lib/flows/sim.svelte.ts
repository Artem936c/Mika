// The trial transport accepts branch choices only. It cannot ask for inputs,
// schedule execution, or forward anything to flow_execute.
export type Fixture={address:string;pass:boolean;attempt:number};
export type Visit={kind:string;address:string;effects:string[];pass:boolean;to:string;count:number;limit:number;group:boolean;explicit:boolean};
export type Result={complete:boolean;actions:number;visits:Visit[];unseen:string[];other:{address:string;to:string}[]};
export class Simulation {
  result=$state.raw<Result|null>(null);
  busy=$state(false);
  failed=$state(false);
  items=$state.raw<Fixture[]>([]);
  private serial=0;
  constructor(private ask:(items:Fixture[])=>Promise<Result>){}
  async load(items=this.items){
    const request=++this.serial;
    this.busy=true;this.failed=false;
    try{
      const result=await this.ask(items);
      if(this.serial!==request)return;
      this.result=result;
      this.items=items;
    }catch{
      if(this.serial===request){this.result=null;this.failed=true}
    }finally{if(this.serial===request)this.busy=false}
  }
  pick(row:Visit,pass:boolean,attempt:number){
    if(this.busy||row.group||!this.result?.visits.includes(row)||!Number.isInteger(attempt)||attempt<1||attempt>row.limit)return;
    const items=this.items.filter(f=>f.address!==row.address);
    return this.load([...items,{address:row.address,pass,attempt:pass?attempt:1}]);
  }
  reset(){return this.load([])}
  close(){
    this.serial++;this.busy=false;this.failed=false;this.result=null;this.items=[];
  }
}
