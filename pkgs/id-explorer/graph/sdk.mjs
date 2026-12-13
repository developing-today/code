// Public Launchpad client. Raw files and unpublished drawings never enter
// resolve(). Use Library.resolve on the device for those choices.
import {art} from '../../id/packages/id-sprites/web/art.mjs';
import {Library,compatible,hashOf} from '../../id/packages/id-sprites/web/assets.mjs';
import {bindSprite} from '../../id/packages/id-sprites/web/binding.mjs';
import {listSprites,loadSprite,referenceSprite,resolveCatalog} from './sprites.mjs';
import {isKenney,kenneyCatalog} from './kenney/catalog.mjs';
import {mountPicker} from './picker.mjs';

export {Library,compatible,bindSprite,mountPicker,listSprites,loadSprite,referenceSprite};
export {paint,paintAtlas,shade,effects} from '../../id/packages/id-sprites/web/paint.mjs';
export {encode,frameIndex,diff,applyDiff} from '../../id/packages/id-sprites/web/assets.mjs';
export {publicSprites,publishSprite,spriteLink} from './sprites.mjs';

const town=Array.from({length:132},(_,i)=>({
  name:'kenney/tiny-town/tiles/tile_'+String(i).padStart(4,'0')+'.png',
  pack:'Tiny Town',width:16,height:16,slot:'tile',frames:1,
}));
const local=art.map(({name,width,height,slot,tags,frames,tileset})=>({
  name,width,height,slot,tags,frames:frames.length,tileset,
})).concat(town);
const names=new Set(local.map(s=>s.name));
const isCatalog=name=>names.has(name)||isKenney(name);
const graph=/^content\/raw-blake3-256\.[a-f0-9]{64}$/;
const sha=/^(?:sha256:)?([a-f0-9]{64})$/;
const normalize=text=>text.toLowerCase().replace(/[-_./]+/g,' ');
export function matches(row,words,filter={}){
  if(['slot','width','height','frames'].some(k=>filter[k] && filter[k]!==((k==='frames'&&!row.frames)?1:row[k])))return false;
  if(!words.length)return true;
  const label=normalize([row.name,row.title,row.slot,row.pack,row.tileset,...(row.tags||[])].join(' '));
  return words.every(term=>label.includes(term));
}
export function searchWords(query){
  return normalize(query.trim()).split(/\s+/).filter(Boolean);
}

export function createCatalog({send=fetch,inventory=kenneyCatalog}={}){
  // Each search page has a single source. The curated list is deterministic,
  // and community results use a server cursor so new releases never shift it.
  async function search({source='catalog',q='',cursor=null,limit=24,...filter}={}){
    if(source==='community'){
      const result=await listSprites(cursor,send,{...filter,q,origin:'user'});
      return {next:result.next,items:result.items.map(row=>({
        ...row.sprite,name:row.object.label,actor:row.actor,id:row.id,source,
      }))};
    }
    if(!['catalog','included','kenney'].includes(source))throw Error('Unknown catalog source');
    const offset=cursor??0;
    if(!Number.isSafeInteger(offset)||offset<0||!Number.isInteger(limit)||limit<1||limit>120)
      throw Error('Invalid catalog page');
    const words=searchWords(q);
    const rows=source==='included'?local:source==='kenney'?await inventory(send):local.concat(await inventory(send));
    const items=[];
    let total=0;
    for(const row of rows){
      if(!matches(row,words,filter))continue;
      if(total>=offset&&items.length<limit)items.push({...row,source,frames:row.frames??1});
      total++;
    }
    return {items,total,next:offset+items.length<total?offset+items.length:null};
  }
  async function resolve(key){
    if(typeof key!=='string'||!key||key.length>240)throw Error('Invalid sprite key');
    if(graph.test(key))return {id:key,sprite:await loadSprite(key,send)};
    if(isCatalog(key))return resolveCatalog(key,send);
    const pin=key.match(sha)?.[1];
    const {items,next}=await listSprites(null,send,pin?{sha256:pin}:{name:key,origin:'user'});
    if(!items.length)throw Error('No public sprite matches that key');
    if(!pin && (next||items.length!==1))throw Error('Multiple matches. Select a graph ID.');
    const selected=items.find(row=>row.actor==='id:catalog')??items[0];
    const {id}=selected;
    const sprite=await loadSprite(id,send,selected);
    if(pin?await hashOf(sprite)!==pin:sprite.name!==key)throw Error('Wrong sprite revision');
    return {id,sprite};
  }
  const reference=async key=>isCatalog(key)?referenceSprite(key,send):(await resolve(key)).id;
  const bind=request=>bindSprite({resolve},request);
  const customize=(button,options)=>mountPicker(button,{send,reference:options.stock?undefined:referenceSprite,...options});
  return {search,resolve,reference,bind,customize};
}
