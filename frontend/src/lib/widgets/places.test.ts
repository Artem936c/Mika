import {expect,it} from 'vitest';
import {visiblePicks, projectScreens, initialPicks, type Preview} from './places';

const glance:Preview={
  ticket:17,mode:'work',
  screens:[{id:'main',full:[0,0,1920,1080],work:[0,0,1920,1040],scale:100},
           {id:'left',full:[-1440,-180,1440,900],work:[-1440,-180,1440,860],scale:150}],
  windows:[{title:'Private',process:'writer.exe',frame:[90,0,1400,710],movable:true}],
  steps:[
    {frame:[-1440,-180,1440,860],screen:1,candidate:0,status:'ready',fallback:false,process:'writer.exe'},
    {frame:[0,0,1920,1040],screen:0,candidate:null,status:'choose',fallback:false,process:'writer.exe'}
  ]
};
it('places a negative screen without reapplying display scale',()=>{
  const map=projectScreens(glance.screens);
  expect(map[1].left).toBe(0);
  expect(map[1].top).toBe(0);
  expect(map[0].top).toBeGreaterThan(0);
  expect(map[0].left).toBeCloseTo(100*1440/3360);
  expect(map[0].width+map[0].left).toBeCloseTo(100);
  expect(projectScreens([])).toEqual([]);
});
it('sends only picked ordinals and refuses conflicts, ambiguous and closed windows',()=>{
  const selected=initialPicks(glance);
  expect(selected).toEqual(['0','']);
  expect(visiblePicks(glance,selected)).toEqual([{slot:0,candidate:0}]);
  expect(visiblePicks(glance,['0','0'])).toBeNull();
  expect(visiblePicks(glance,['4',''])).toBeNull();
  expect(visiblePicks(glance,['','0'])).toEqual([{slot:1,candidate:0}]);
  expect(visiblePicks({...glance,windows:[{...glance.windows[0],movable:false}]},selected)).toBeNull();
});
