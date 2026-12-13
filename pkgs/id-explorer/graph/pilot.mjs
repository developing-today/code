// This entry is lazy-loaded only by Pacifism on Launchpad. A public sprite
// never supplies game events. Produce an indexed IDSP1 document locally.
import { loadSprite } from './sprites.mjs';
import { quantizeSprite } from '../../id/packages/id-sprites/web/binding.mjs';
import { art } from '../../id/packages/id-sprites/web/art.mjs';
import { compatible,diff } from '../../id/packages/id-sprites/web/assets.mjs';

export async function pilotPatch(candidate) {
  const base=art.find(sprite=>sprite.name==='hero/pilot');
  if(!compatible(base,candidate))throw Error('Choose a 24 × 24 hero with eight frames.');
  const sprite=quantizeSprite(candidate);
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

export {mountPicker} from './picker.mjs';
export {referenceSprite} from './sprites.mjs';
