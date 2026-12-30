import type {LoadView,Measurement,Stage} from '../lib/widgets/load';

export function mockCounters(){
  let target:string|null=null;
  return (r:Measurement,privateMode:boolean):LoadView=>{
    if(privateMode||r.action==='clear')target=null;
    if(!privateMode&&r.action==='start')target=r.name.trim()||null;
    const now=Math.floor(Date.now()/1000);
    const before={cpu:15,memory:49,disk:21,gpu:null},during={cpu:72,memory:64,disk:52,gpu:null},after={cpu:18,memory:52,disk:13,gpu:null};
    const history=Array.from({length:48},(_,i)=>{
      const phase=i<14?'before':i<35?'during':'after';
      const stage:Stage=target?phase:'idle';
      const sample={before,during,after}[phase];
      return {stage,at:now-(47-i)*3,data:{cpu:sample.cpu+Math.round(9*Math.sin(7*i)+3*Math.sin(2*i)),memory:sample.memory+Math.round(1.5*Math.cos(i/3)),
        disk:sample.disk+Math.round(12*Math.cos(1.9*i)),gpu:null}};
    });
    return {target,phase:target?'after':'idle',before,during,after,history,began:target?history[14].at:null,ended:target?history[35].at:null};
  };
}
