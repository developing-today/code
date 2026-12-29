// This entry is lazy-loaded only by Pacifism on Launchpad. A public sprite
// never supplies game events. Produce an indexed IDSP1 document locally.
import { loadSprite } from './sprites.mjs';
import { quantizeSprite } from '../../id/packages/id-sprites/web/binding.mjs';
import { art } from '../../id/packages/id-sprites/web/art.mjs';
import { compatible,diff,validate } from '../../id/packages/id-sprites/web/assets.mjs';
import { catalogDrawing } from '../../id/apps/sprite-studio/studio/bulk.mjs';
import { isKenney,kenneyCatalog } from './kenney/catalog.mjs';

const original=art.find(sprite=>sprite.name==='hero/pilot');
const visible=ink=>!!ink && (ink.length!==9 || parseInt(ink.slice(-2),16)>=128);

// A common crop across frames preserves motion. Letterbox to keep the
// silhouette intact, using nearest-neighbor sampling for pixel art.
export function fitPilot(input,span=24) {
  const {name,width,height,frames}=validate(input);
  let left=width,right=-1,top=height,bottom=-1;
  const usable=[];
  for(const frame of frames) {
    let found=false;
    for(let i=0;i<frame.pixels.length;i++) if(visible(frame.pixels[i])) {
      const x=i%width,y=Math.floor(i/width);
      left=Math.min(left,x);right=Math.max(right,x);
      top=Math.min(top,y);bottom=Math.max(bottom,y);
      found=true;
    }
    if(found) usable.push(frame);
  }
  if(!usable.length) throw Error('This sprite is transparent. Add a visible pixel in Studio.');
  // Even a correctly sized hero may be blank after alpha quantization.
  // Only preserve its exact framing if every animation step stays visible.
  if(span===24 && usable.length===frames.length && compatible(original,input))
    return quantizeSprite(input);
  const w=right-left+1,h=bottom-top+1,scale=span/Math.max(w,h);
  const dw=Math.max(1,Math.round(scale*w)),dh=Math.max(1,Math.round(scale*h));
  const origin=Math.floor((24-dh)/2)*24+Math.floor((24-dw)/2);
  const cache=new Map();
  const converted=original.frames.map(({ms},index)=>{
    const frame=usable[Math.floor(index*usable.length/original.frames.length)];
    if(!cache.has(frame)) {
      const out=Array(576).fill('');
      for(let y=0;y<dh;y++) for(let x=0;x<dw;x++) {
        const sx=left+Math.floor((x+.5)*w/dw),sy=top+Math.floor((y+.5)*h/dh);
        out[origin+y*24+x]=frame.pixels[sy*width+sx];
      }
      // Keep thin lines and isolated pixels that fell between sample points.
      if(scale<1) for(let i=0;i<frame.pixels.length;i++) if(visible(frame.pixels[i])) {
        const x=Math.floor((i%width-left)*dw/w),y=Math.floor((Math.floor(i/width)-top)*dh/h);
        const at=origin+y*24+x;
        if(!visible(out[at]))out[at]=frame.pixels[i];
      }
      cache.set(frame,out);
    }
    return {ms,pixels:cache.get(frame)};
  });
  return quantizeSprite({name,slot:'hero',width:24,height:24,frames:converted});
}

// Preserve exact compatible heroes when possible. The Roc host limits a
// patch to 24 KiB. Dense images need an inset to fit into that same save.
export async function localPilot(source) {
  for(const span of [24,18,15,12]) {
    const sprite=fitPilot(source,span);
    try {return {sprite,value:await pilotPatch(sprite)};}
    catch(error) {if(!(error instanceof RangeError)) throw error;}
  }
  throw Error('This drawing is too detailed for a pilot.');
}

// Pinned packs contain names only. Fetch an image only when its card
// becomes visible. Choosing it never publishes a local drawing.
export const pilotPacks={
  async list(query) {
    let saved;
    try { saved=JSON.parse((globalThis.idSaveStorage ?? localStorage).getItem('id.sprite-studio.packs.v1')); } catch {}
    const pins=new Set(Array.isArray(saved)?saved:[]);
    if(/^[a-z0-9_-]+$/.test(query))pins.add(query);
    if(!pins.size)return [];
    return (await kenneyCatalog()).filter(row=>pins.has(row.name.split('/')[2]));
  },
  async read(name,signal) {
    if(!isKenney(name))throw Error('Invalid pack artwork');
    return catalogDrawing({name},signal);
  },
};

export async function pilotPatch(candidate) {
  const base=art.find(sprite=>sprite.name==='hero/pilot');
  if(!compatible(base,candidate))throw Error('Choose a 24 × 24 hero with eight frames.');
  const sprite=quantizeSprite(candidate);
  if(!sprite.frames.some(frame=>frame.pixels.some(Boolean)))
    throw Error('This pilot is transparent. Choose artwork with visible pixels.');
  let best;
  for(const hero of art.filter(s=>s.slot==='hero')){
    const patch=JSON.stringify(await diff(hero,sprite));
    if(!best || patch.length<best.length)best=patch;
  }
  if(best.length>24576)throw RangeError('This drawing needs a larger checkpoint than Pacifism supports.');
  return best;
}
export async function sharedPilot(id){
  return pilotPatch(await loadSprite(id));
}

// Read the private shelf only in response to the player's explicit choice.
// Keep user-assigned names and artwork out of URLs and public requests.
export async function savedPilots(){
  const {readShelf}=await import('../../id/apps/sprite-studio/studio/shelf.mjs');
  return (await readShelf()).map(({artwork})=>
    ({name:artwork.name,patch:async()=>(await localPilot(artwork)).value}));
}

export {mountPicker} from './picker.mjs';
export {referenceSprite} from './sprites.mjs';
