import type {Profile} from './catalog';
import {decodeField,type Measurement} from './field';

type Lease={task:number;pixels:boolean;profile:Profile;last:number};
/** In-memory handoff between Home and the persistent desktop host.
 * There is no method to bind or launch a job here. */
export class Keeper {
  private current:Lease|null=null;
  private pending:Lease|null=null;
  constructor(private sample:(task:number)=>Promise<unknown>,private close:(id:number)=>void,
    private publish:(id:number|null,data:Measurement[])=>void){}
  park(source:Lease){
    this.stop();
    this.current={...source};
  }
  stop(id=this.current?.task){
    const ref=this.current;
    if(!ref||ref.task!==id)return;
    this.current=this.pending=null;
    this.publish(null,[]);
    this.close(ref.task);
  }
  private valid(now:number,profile:Profile,pinned:boolean){
    const r=this.current;
    if(!r)return null;
    if(!pinned||profile!==r.profile||profile==='call'||now<r.last||now-r.last>6500){this.stop();return null;}
    return r;
  }
  take(now:number,profile:Profile,pinned:boolean){
    const ref=this.valid(now,profile,pinned);
    this.current=this.pending=null;
    return ref;
  }
  async tick(now:number,profile:Profile,pinned:boolean){
    const ref=this.valid(now,profile,pinned);
    if(!ref||this.pending||now-ref.last<1450)return;
    this.pending=ref;
    const result=decodeField(await this.sample(ref.task).catch(()=>null));
    if(this.current!==ref)return;
    this.pending=null;
    if(result.state==='stopped'||result.state==='numbers'||result.state==='drawing'){this.stop();return;}
    ref.last=now;
    this.publish(ref.task,result.state==='reading'?[result.data]:result.state==='combined'?result.data.values:[]);
  }
}
