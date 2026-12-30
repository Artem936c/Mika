import {invoke} from '@tauri-apps/api/core';
import {fault,freshRow,type Review,type InboxRequest} from './inbox';

class Inbox{
  data=$state.raw<Review|null>(null);
  open=$state(false);
  sources=$state(false);
  busy=$state(false);
  error=$state('');
  selected=$state<number|null>(null);
  original=$state.raw<{id:number;text:string}|null>(null);
  onlyOpen=$state(true);
  private generation=0;
  private allowed=false;
  private stateRequest=0;
  private lastRead=0;
  private sequence=0;

  watch(node:HTMLElement,ticket:number){
    const session=this.data?.session;
    if(!session)return;
    let onScreen=false;
    const beat=(closed=false)=>{
      const visible=!closed&&this.open&&this.allowed&&this.data?.view.draft?.ticket===ticket&&
        !document.hidden&&document.hasFocus()&&onScreen&&node.isConnected;
      void invoke('inbox_attention',{session,sequence:++this.sequence,ticket:visible?ticket:null}).catch(()=>{});
    };
    const change=()=>beat();
    const obs=new IntersectionObserver(entries=>{
      onScreen=entries.some(e=>e.isIntersecting&&e.intersectionRatio>=.90);
      beat();
    },{threshold:[0,.9]});
    obs.observe(node);
    window.addEventListener('focus',change);
    window.addEventListener('blur',change);
    document.addEventListener('visibilitychange',change);
    const timer=window.setInterval(change,800);
    return ()=>{
      clearInterval(timer);obs.disconnect();
      window.removeEventListener('focus',change);window.removeEventListener('blur',change);
      document.removeEventListener('visibilitychange',change);
      beat(true);
    };
  }

  private query(request:InboxRequest,session=this.data?.session??null){
    return invoke<Review|null>('inbox_review',{session,request});
  }
  private accept(review:Review|null){
    if(review&&this.data?.session===review.session&&review.view.revision<this.data.view.revision)return;
    this.data=review;
    if(!freshRow(review?.view??null,this.selected))this.select(null);
  }
  private invalidate(){
    this.generation++;this.stateRequest++;
    this.data=null;this.busy=false;this.error='';this.open=false;this.sources=false;
    this.select(null);
  }
  setAllowed(visible:boolean){
    if(visible===this.allowed)return;
    this.allowed=visible;
    if(!visible){
      const session=this.data?.session;
      this.invalidate();
      if(session)void this.query({action:'end'},session).catch(()=>{});
    }else void this.sync();
  }
  display(){
    if(!this.allowed)return;
    this.open=true;this.error='';this.onlyOpen=true;
    this.sources=!this.data?.view.feeds.length;
    void this.sync();
  }
  select(id:number|null){this.selected=id;this.original=null;}
  close(){this.open=false; this.original=null; this.error='';}
  poll(now:number){
    if(this.allowed&&this.data&&!this.busy&&Math.abs(now-this.lastRead)>=5)void this.sync();
  }
  async sync(revoked=false){
    if(!this.allowed)return;
    const n=++this.stateRequest,g=this.generation;
    if(revoked){this.original=null;}
    this.lastRead=Math.floor(Date.now()/1000);
    try{
      const r=await this.query({action:'status'});
      if(n!==this.stateRequest||g!==this.generation)return;
      if(!r&&this.data){this.invalidate();return;}
      this.accept(r);
    }catch{
      if(n===this.stateRequest&&g===this.generation)this.invalidate();
    }
  }
  async end(){
    const session=this.data?.session;
    this.invalidate();
    if(session)await this.query({action:'end'},session).catch(()=>this.sync());
  }
  async run(request:InboxRequest){
    if(!this.allowed||this.busy)return false;
    this.busy=true;this.error='';this.original=null;
    const g=this.generation;
    try{
      const r=await this.query(request);
      if(g!==this.generation){
        if(request.action==='begin'&&r)void this.query({action:'end'},r.session).catch(()=>{});
        return false;
      }
      this.stateRequest++;
      this.accept(r);
      if(request.action==='select'&&r){this.open=true;this.sources=true;}
      return !!r;
    }catch(err){
      if(g===this.generation){
        this.error=fault(err);
        if(request.action==='select'){this.open=true;this.sources=true;}
        await this.sync();
      }
      return false;
    }finally{if(g===this.generation)this.busy=false;}
  }
  async originalFor(id:number){
    const session=this.data?.session;
    if(!session||this.busy||!this.allowed)return;
    this.busy=true;this.error='';this.select(id);
    const g=this.generation;
    try{
      const text=await invoke<string>('inbox_original',{session,id});
      if(this.open&&g===this.generation&&this.data?.session===session&&this.selected===id&&freshRow(this.data.view,id))
        this.original={id,text};
    }catch(e){if(g===this.generation)this.error=fault(e);}
    finally{if(g===this.generation)this.busy=false;}
  }
}
export const inbox=new Inbox();
