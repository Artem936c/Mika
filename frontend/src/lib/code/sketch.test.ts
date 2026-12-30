import { describe, expect, it } from 'vitest';
import { dimensions, measureSketch } from './sketch';

const pixels=(cards:boolean) => {
  const data = new Uint8ClampedArray(96*64*4);
  for(let y=0;y<64;y++) for(let x=0;x<96;x++) {
    const ink = y>21 && y<60 && x>3 && x<92 && (!cards || x%32>=3 && x%32<29);
    const logo = cards && x>3 && x<17 && y>3 && y<13;
    const paper = cards ? 242 : 24;
    const shade = !ink ? paper : cards ? 206 : 88;
    data.set(logo ? [20,145,129,255] : [shade,shade,shade,255],4*(x+96*y));
  }
  return data;
};

describe('private sketch measurement', () => {
  it('retains the coarse layout and accent of two unfamiliar sketches without their pixels', () => {
    const rows = measureSketch(pixels(false), 360, 760);
    const cards = measureSketch(pixels(true), 1440, 850);
    expect(rows).toMatchObject({width:360,height:760,columns:1,dark:true,graphic:false});
    expect(cards).toEqual({width:1440,height:850,columns:3,dark:false,rgb:[20,145,129],graphic:true});
    expect(() => measureSketch(new Uint8ClampedArray(3), 360, 760)).toThrow();
    expect(() => measureSketch(pixels(true), 32768, 64)).toThrow();
  });
  it('refuses unexpected or oversized inputs before creating a bitmap', () => {
    const png = new Uint8Array([137,80,78,71,13,10,26,10,0,0,0,13,73,72,68,82,0,0,1,104,0,0,2,248]);
    expect(dimensions(png)).toEqual([360,760]);
    png[17]=32;
    expect(() => dimensions(png)).toThrow();
    expect(dimensions(new Uint8Array([255,216,255,192,0,17,8,3,82,5,160,3]))).toEqual([1440,850]);
    expect(() => dimensions(new Uint8Array([255,216,255,192]))).toThrow();
    expect(() => dimensions(new Uint8Array([60,115,118,103,62]))).toThrow();
  });
});
