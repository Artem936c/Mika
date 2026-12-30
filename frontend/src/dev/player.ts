import type {Adjustment,Player} from '../lib/widgets/player';

export function mockPlayers(active:boolean){
  const players:Player[]=active?[
    {app:'VLC',artist:'Aurora Fields',title:'Summer Morning',level:83,transport:true,playing:true,muted:false},
    {app:'Spotify',artist:'Night Harbour',title:'On the Coast',level:64,transport:true,playing:false,muted:false},
    {app:'Edge',artist:'',title:'Video',level:null,transport:true,playing:false,muted:false}
  ]:[];
  let ticket=0,undo:(()=>void)|undefined;
  return {
    read:()=>({ticket:++ticket,players:structuredClone(players)}),
    resume(){undo?.();undo=undefined;},
    change(r:{ticket:number;slot:number;request:Adjustment}){
      if(r.ticket!==ticket||!players[r.slot])throw 'changed';
      ++ticket;
      const p=players[r.slot],a=r.request;
      if(a.action==='transport'){
        if(a.command==='next')p.title='Evening Light';
        if(a.command==='previous')p.title='Summer Morning';
        if(a.command==='play'||a.command==='pause')p.playing=a.command==='play';
      }else{
        if(p.level===null)throw 'blocked';
        const old=p.level;
        p.level=a.percent;
        if(a.action==='call')undo=()=>{if(p.level===a.percent)p.level=old};
      }
      return a.action==='call';
    }
  };
}
