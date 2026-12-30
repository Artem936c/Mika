// Coarse measurements stay local. Only these numeric values reach the project
// builder. Keep pixel buffers and the original file out of app state and IPC.
import type { Lang } from '../locale.svelte';

type RGB = [number, number, number];
export type Sketch = { width:number; height:number; columns:number; dark:boolean; rgb:RGB; graphic:boolean };
export type Brief = { title:string; request:string; locale:Lang; sketch:Sketch|null; filter:boolean|null };

function checked(width:number, height:number):[number,number] {
  if (!Number.isInteger(width) || !Number.isInteger(height) ||
      Math.min(width,height)<32 || Math.max(width,height)>8192 || width*height>24_000_000) {
    throw Error('size');
  }
  return [width,height];
}

// Reject invalid metadata and large images before allocating decoded pixels.
export function dimensions(data:Uint8Array):[number,number] {
  const source=new DataView(data.buffer,data.byteOffset,data.byteLength);
  if ([137,80,78,71,13,10,26,10,0,0,0,13,73,72,68,82].every((n,i)=>data[i]===n)) {
    return checked(source.getUint32(16),source.getUint32(20));
  }
  if (data[0]===255 && data[1]===216) {
    let i=2;
    while(i<data.length-3 && data[i]===255) {
      while(data[i]===255) i++;
      const marker=data[i++];
      const length=source.getUint16(i);
      if (length<2) break;
      if ([192,193,194].includes(marker) && length>=8) {
        return checked(source.getUint16(i+5),source.getUint16(i+3));
      }
      if(marker===218 || marker===217) break;
      i+=length;
    }
  }
  throw Error('format');
}

const W=96,H=64;
export function measureSketch(data:Uint8ClampedArray, width:number, height:number):Sketch {
  checked(width,height);
  if(data.length!==W*H*4) throw Error('size');
  const paper=[0,0,0];
  for(let x=0;x<W;x++) for(let channel=0;channel<3;channel++) {
    paper[channel]+=data[4*x+channel]/W;
  }
  const dark=paper[0]*.21+paper[1]*.72+paper[2]*.07<132;
  let rgb:RGB=[91,73,188], strength=30, mark=0;
  const coverage=new Uint8Array(W);
  for(let y=0;y<H;y++) for(let x=0;x<W;x++) {
    const i=4*(x+W*y);
    const r=data[i], g=data[i+1], b=data[i+2];
    const saturation=Math.max(r,g,b)-Math.min(r,g,b);
    if(saturation>strength) {
      rgb=[r,g,b];
      strength=saturation;
    }
    if(saturation>45 && x<19 && y<17) mark++;
    if(y>=20 && Math.abs(r-paper[0])+Math.abs(g-paper[1])+Math.abs(b-paper[2])>42) coverage[x]++;
  }
  let columns=0, run=0;
  for (let x=0;x<=W;x++) {
    if(coverage[x]>=5) run++;
    else {
      if (run>=8) columns++;
      run=0;
    }
  }
  return { width,height,columns:Math.max(1,Math.min(4,columns)),dark,rgb,graphic:mark>=35 };
}

export async function readSketch(file:File):Promise<Sketch> {
  if(file.size>6*1024*1024 || !['image/png','image/jpeg'].includes(file.type)) throw Error('format');
  dimensions(new Uint8Array(await file.slice(0,65536).arrayBuffer()));
  const image=await createImageBitmap(file);
  try {
    checked(image.width,image.height);
    const canvas=document.createElement('canvas');
    canvas.width=W;
    canvas.height=H;
    const ctx=canvas.getContext('2d');
    if(!ctx) throw Error('canvas');
    ctx.fillStyle='#fff';
    ctx.fillRect(0,0,W,H);
    ctx.drawImage(image,0,0,W,H);
    return measureSketch(ctx.getImageData(0,0,W,H).data,image.width,image.height);
  } finally {
    image.close();
  }
}
