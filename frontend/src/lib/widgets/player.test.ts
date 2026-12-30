import {describe,expect,it} from 'vitest';
import {canAdjust,choosePlayer,playingCard,type Player} from './player';
const a:Player={app:'VLC',artist:'Artist A',title:'Track A',level:83,muted:false,transport:true,playing:true};
const b={...a,app:'Spotify',title:'Track B'};
describe('media controls',()=>{
  it('only defaults to a unique player, keeps a reviewed title after sorting and drops a changed source',()=>{
    expect(choosePlayer([a,b])).toBeNull();
    expect(choosePlayer([a])).toBe(0);
    expect(choosePlayer([b,a],a)).toBe(1);
    expect(choosePlayer([b],a)).toBeNull();
    expect(choosePlayer([a,a],a)).toBeNull();
    expect(choosePlayer([{...a,title:'Next'},b],a)).toBeNull();
    expect(JSON.stringify(playingCard([a,b]))).not.toMatch(/Track [AB]/);
  });
  it('cannot raise volume on a lower-for-call action or change a shared channel',()=>{
    expect(canAdjust(a,20,true)).toBe(true);
    expect(canAdjust(a,93,true)).toBe(false);
    expect(canAdjust(a,93,false)).toBe(true);
    expect(canAdjust({...a,muted:true},20,true)).toBe(false);
    expect(canAdjust({...a,level:null},20,false)).toBe(false);
    expect(canAdjust(a,1000,false)).toBe(false);
  });
});
