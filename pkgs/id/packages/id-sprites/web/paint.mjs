import {palettes} from './art.mjs';
import {validate} from './assets.mjs';

// Palette swaps are exact. Non-indexed user inks survive a theme change.
const ramps = new Map(Object.entries(palettes).map(([name,p])=>[
  name,new Map(palettes.grove.map((color,i)=>[color,p[i]]))
]));
export const effects = ['natural','glint','ripple','ember','nocturne','outline','scanlines','ghost'];

export function shade(sprite, index, {theme='grove', effect='natural', time=0, shift=0}={}) {
  const {width:w,height:h} = sprite;
  const pixels = sprite.frames[index].pixels;
  const ramp = ramps.get(theme) ?? ramps.get('grove');
  const out = new Uint8ClampedArray(w*h*4);
  const angle = shift*Math.PI/180;
  const co=Math.cos(angle), si=Math.sin(angle);
  for (let y=0;y<h;y++) {
    const offset = effect==='ripple' ? Math.round(Math.sin(y*.55 + time*.006)*w*.065) : 0;
    for (let x=0;x<w;x++) {
      const i=y*w+x;
      const p = x+offset>=0 && x+offset<w ? pixels[i+offset] : '';
      if (!p) {
        if(effect==='outline' && ((x && pixels[i-1]) || (x<w-1 && pixels[i+1]) ||
          pixels[i-w] || pixels[i+w])) out.set([255,222,138,255],i*4);
        continue;
      }
      const color = ramp.get(p) ?? p;
      const c = parseInt(color.slice(1,7),16);
      let r = c>>16, g=(c>>8)&255, b=c&255;
      let a = color.length===9 ? parseInt(color.slice(7),16) : 255;
      if (shift) {
        const mean = (r+g+b)/3;
        [r,g,b]=[mean+(r-mean)*co+(b-g)*si/Math.sqrt(3),
          mean+(g-mean)*co+(r-b)*si/Math.sqrt(3),
          mean+(b-mean)*co+(g-r)*si/Math.sqrt(3)];
      }
      const l = .28*r+.60*g+.12*b;
      if (effect==='nocturne') [r,g,b]=[.52*l+14,.78*l+14,1.13*l+42];
      if (effect==='ember') [r,g,b]=[l*1.7+24,l*.94,l*l/390];
      if (effect==='ghost') [r,g,b,a]=[.4*l+40,l+60,l+85,a*(.72+.2*Math.sin(time/230))];
      if (effect==='scanlines' && y%2) [r,g,b]=[r*.6,g*.6,b*.6];
      if (effect==='glint') {
        const t = Math.max(0,1-Math.abs(x/w+.6*y/h-(time%1900/1900*2.4-.35))/.15);
        r+=140*t;g+=130*t;b+=100*t;
      }
      out.set([r,g,b,a],i*4);
    }
  }
  return out;
}
export function paint(canvas,sprite,index=0,options) {
  const {width,height} = sprite;
  if (canvas.width!==width) canvas.width=width;
  if (canvas.height!==height) canvas.height=height;
  canvas.getContext('2d').putImageData(new ImageData(shade(sprite,index,options),width,height),0,0);
}
export function fromPixels(data) {
  const pixels = [];
  for(let i=0;i<data.length;i+=4) {
    pixels.push(data[i+3] ? '#'+Array.from(data.subarray(i,i+(data[i+3]===255?3:4)),
      v=>v.toString(16).padStart(2,'0')).join('') : '');
  }
  return pixels;
}
export async function decodeImage(bytes, name='user/image', slot='custom', region) {
  // Never evaluate uploaded SVGs, shader code or HTML.
  const sig = String.fromCharCode(...bytes.subarray(0,12));
  if (!(sig.startsWith('\x89PNG\r\n\x1a\n') || sig.startsWith('\xff\xd8\xff') ||
    (sig.startsWith('RIFF') && sig.endsWith('WEBP')) || /^GIF8[79]a/.test(sig))) {
    throw new Error('Choose PNG, JPEG, WebP or GIF');
  }
  const bitmap = await createImageBitmap(new Blob([bytes]));
  try {
    const {x,y,w:width,h:height}=region ?? {x:0,y:0,w:bitmap.width,h:bitmap.height};
    if (![x,y,width,height].every(Number.isInteger) || width<1 || height<1 || x<0 || y<0 ||
      width>512 || height>512 || x+width>bitmap.width || y+height>bitmap.height)
      throw new Error('Choose a region within the sheet up to 512 × 512');
    const canvas = document.createElement('canvas');
    canvas.width=width; canvas.height=height;
    const ctx=canvas.getContext('2d',{willReadFrequently:true});
    ctx.drawImage(bitmap,x,y,width,height,0,0,width,height);
    const pixels=fromPixels(ctx.getImageData(0,0,width,height).data);
    return validate({name,slot,width,height,frames:[{ms:110,pixels}]});
  } finally {bitmap.close();}
}

// Uniform-cell atlas for original artwork. A row may contain more than one clip.
// Named subtextures preserve logical sizes, positions, durations and edge masks.
export function layoutAtlas(collection, columns=32) {
  if (!Array.isArray(collection) || !collection.length || !Number.isInteger(columns) ||
      columns<1 || columns>256) throw Error('Invalid atlas');
  const names=new Set();
  let width=0,height=0,count=0;
  for(const s of collection) {
    validate(s);
    if(names.has(s.name)) throw Error('Duplicate atlas name');
    names.add(s.name);
    width=Math.max(width,s.width);
    height=Math.max(height,s.height);
    count+=s.frames.length;
  }
  columns=Math.min(count,columns);
  const rows=Math.ceil(count/columns);
  if(width*columns>8192 || height*rows>8192 || width*height*columns*rows>16777216)
    throw Error('Atlas too large');
  let cursor=0;
  const sprites=collection.map(({name,slot,tileset,mask,frames,width:w,height:h})=>({
    name,slot,tileset,mask,frames:frames.map(({ms})=>{
      const i=cursor++;
      return {x:i%columns*width,y:Math.floor(i/columns)*height,w,h,ms};
    })
  }));
  return {format:'id-sprite-atlas/v1',width:columns*width,height:rows*height,sprites};
}
export function paintAtlas(collection,theme='grove',columns=32) {
  const layout=layoutAtlas(collection,columns);
  const sheet=document.createElement('canvas');
  sheet.width=layout.width;sheet.height=layout.height;
  const ctx=sheet.getContext('2d');
  layout.sprites.forEach((entry,i)=>entry.frames.forEach(({x,y,w,h},j)=>{
    ctx.putImageData(new ImageData(shade(collection[i],j,{theme}),w,h),x,y);
  }));
  return {layout:{...layout,theme},sheet};
}
