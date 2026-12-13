// This entry is lazy-loaded only by Pacifism on Launchpad. A public sprite
// never supplies game events. Produce an indexed IDSP1 document locally.
import { loadSprite } from './sprites.mjs';
import { art,palettes } from '../../id/packages/id-sprites/web/art.mjs';
import { compatible,diff } from '../../id/packages/id-sprites/web/assets.mjs';

export async function pilotPatch(candidate) {
  const base=art.find(sprite=>sprite.name==='hero/pilot');
  if(!compatible(base,candidate))throw Error('Choose a 24 × 24 hero with eight frames.');
  const colors=palettes.grove;
  const cache=new Map([['',''],...colors.map(color=>[color,color])]);
  const channels=ink=>[1,3,5].map(i=>parseInt(ink.slice(i,i+2),16));
  function nearest(ink){
    if(cache.has(ink))return cache.get(ink);
    if(ink.length===9 && parseInt(ink.slice(7),16)<128)return '';
    const rgb=channels(ink);
    let distance=Infinity,result='';
    for(const color of colors){
      const d=channels(color).reduce((sum,c,i)=>sum+(c-rgb[i])**2,0);
      if(d<distance){distance=d;result=color;}
    }
    cache.set(ink,result);
    return result;
  }
  const sprite={...candidate,frames:candidate.frames.map(({ms,pixels})=>({ms,pixels:pixels.map(nearest)}))};
  let best;
  for(const hero of art.filter(s=>s.slot==='hero')){
    const patch=JSON.stringify(await diff(hero,sprite));
    if(!best || patch.length<best.length)best=patch;
  }
  if(best.length>24576)throw Error('This drawing needs a larger checkpoint than Pacifism supports.');
  return best;
}
export async function sharedPilot(id){
  return pilotPatch(await loadSprite(id));
}

// Read the private shelf only in response to the player's explicit choice.
// Keep user-assigned names and artwork out of URLs and public requests.
export async function savedPilots(){
  const {readShelf}=await import('../../id/apps/sprite-studio/studio/shelf.mjs');
  const base=art.find(sprite=>sprite.name==='hero/pilot');
  return (await readShelf()).flatMap(({artwork})=>
    compatible(base,artwork)?[{name:artwork.name,patch:()=>pilotPatch(artwork)}]:[]);
}
