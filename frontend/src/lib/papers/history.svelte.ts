import {invoke} from '@tauri-apps/api/core';
type Entry={
  id:number;at:number;version:{id:number;revision:number}|null;current:boolean;extra:boolean;
  state:'prepared'|'started'|'confirmed'|'unknown'|'not_done';
};
type Summary={rows:Entry[];messages:number};
const call=<T>(token:number,request:object)=>invoke<T>('paper_task',{token,id:0,request});

export class History{
  rows=$state<Entry[]>([]);
  messages=$state(0);
  checked=$state<{id:number;same:boolean}|null>(null);
  error=$state('');
  busy=$state(false);
  private token=0;
  private generation=0;
  constructor(private readonly tasks:boolean){}
  private async refresh(sequence:number){
    const data=await call<Summary>(0,{action:'history',messages:this.tasks});
    if(sequence!==this.generation)return;
    this.rows=data.rows;
    this.messages=data.messages;
  }
  async read(){
    if(this.busy)return;
    this.error='';
    this.checked=null;
    this.busy=true;
    const n=++this.generation;
    try{await this.refresh(n)}
    catch(e){if(n===this.generation){this.rows=[];this.messages=0;this.error=String(e)}}
    finally{if(n===this.generation)this.busy=false}
  }
  async check(id:number){
    if(this.busy||!this.rows.some(v=>v.id===id&&(v.state==='unknown'||v.state==='confirmed')))return;
    const n=++this.generation;
    this.busy=true;
    this.error='';
    this.checked=null;
    this.token=Date.now()*1024+crypto.getRandomValues(new Uint16Array(1))[0]%1024;
    try{
      const same=await call<boolean>(this.token,{action:'verify_output',attempt:id});
      if(n!==this.generation)return;
      this.token=0;
      await this.refresh(n);
      if(n===this.generation)this.checked={id,same};
    }catch(e){
      if(n===this.generation&&String(e)!=='cancelled'){
        this.error=String(e);
        if(this.error==='stopped'){this.rows=[];this.messages=0}
      }
    }finally{if(n===this.generation){this.token=0;this.busy=false}}
  }
  close(){
    ++this.generation;
    if(this.token)void call(this.token,{action:'end'}).catch(()=>{});
    this.token=0;this.busy=false;this.checked=null;this.rows=[];this.error='';this.messages=0;
  }
}
