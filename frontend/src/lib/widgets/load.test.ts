import {it,expect} from 'vitest';
import {fresh,segments,statsCard,comparison,type LoadView} from './load';

const a={cpu:21.4,memory:40,disk:22,gpu:null};
const b={cpu:91,memory:56,disk:8,gpu:null};
const c={cpu:34,memory:41,disk:11,gpu:null};
const sample:LoadView={target:'SECRET.exe',began:6,ended:33,before:a,during:b,after:c,phase:'after',
  history:[{at:3,data:a,stage:'before'},{at:6,data:b,stage:'during'},
    {at:9,data:{...b,cpu:null},stage:'unknown'},{at:33,data:c,stage:'after'}]};
it('excludes private labels from the widget and separates gaps from zero',()=>{
  expect(segments(sample.history,'cpu')).toHaveLength(2);
  expect(segments(sample.history,'gpu')).toHaveLength(0);
  expect(JSON.stringify(statsCard(sample,34))).not.toMatch(/SECRET/);
  expect(statsCard(sample,64).status).toBe('offline');
  expect(statsCard(sample,11).status).toBe('offline');
});
it('never labels a past reading current after sleep or a clock jump',()=>{
  expect([32,33,45,46,NaN].map(t=>fresh(33,t))).toEqual([false,true,true,false,false]);
});
it('compares only collected measures',()=>{
  expect(comparison(sample)).toEqual({key:'cpu',delta:69.6});
  expect(comparison({...sample,during:a})).toBeNull();
  expect(comparison({...sample,during:{...b,cpu:null}})).toEqual({key:'memory',delta:16});
});
