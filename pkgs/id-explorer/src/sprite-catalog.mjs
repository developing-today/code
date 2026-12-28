// Only data in these pinned sources is eligible for anonymous graph caching.
// Bump when changing stock pixels, frame timing, names or the Kenney snapshot.
import { sheet } from './tiny-town.mjs';
import { decodePNG } from '../graph/kenney/png.mjs';
import { isKenney,kenneySprite } from '../graph/kenney/worker.mjs';
export const catalogVersion='id-sprites-2026-12-25-v2';
let local;
let town;
export async function catalogSprite(name,env){
  if(typeof name!=='string'||!name)return null;
  if(!name.startsWith('kenney/')){
    if(!local){
      const {art}=await import('../../id/packages/id-sprites/web/art.mjs');
      local=new Map(art.map(s=>[s.name,s]));
    }
    return local.get(name)??null;
  }
  const tile=/^kenney\/tiny-town\/tiles\/tile_(\d{4})\.png$/.exec(name);
  if(tile && +tile[1]<132){
    if(!town)town=await decodePNG(Uint8Array.from(atob(sheet),c=>c.charCodeAt(0)));
    const pixels=[],tileX=+tile[1]%12,tileY=Math.floor(+tile[1]/12);
    for(let y=0;y<16;y++)for(let x=0;x<16;x++){
      const i=((tileY*16+y)*town.width+tileX*16+x)*4;
      const a=town.pixels[i+3];
      pixels.push(!a?'':'#'+Array.from(town.pixels.subarray(i,i+(a===255?3:4)),
        n=>n.toString(16).padStart(2,'0')).join(''));
    }
    return {name,slot:'tile',width:16,height:16,frames:[{ms:110,pixels}]};
  }
  return isKenney(name)?kenneySprite(name,env):null;
}
