// The public ID graph is authoritative. The editor and game player use the
// same integrity checks, including when a link was sent by an unknown user.
import { descriptor, digest } from './pack.mjs';
import { defaultAlias, personID, trueColor } from '../player/club/identity.mjs';
import { encode,validName } from '../../id/packages/id-sprites/web/codec.mjs';

// Graph provenance keeps the full author ID. Gallery cards, accessible
// names and exported captions only need a stable public display name.
export function spriteAuthor(actor) {
  if (actor==='id:catalog') return 'ID catalog';
  return personID(actor) ? defaultAlias(trueColor(actor)) : 'Community member';
}

const api='/try/graph/api';
const max=1<<20;
const valid=/^content\/raw-blake3-256\.[a-f0-9]{64}$/;
const read={mode:'same-origin',credentials:'omit',redirect:'error',referrerPolicy:'no-referrer'};
function requireValue(ok,reason='Invalid public sprite') { if(!ok)throw Error(reason); }
function identity(bytes,name,catalog=false) {
  return descriptor({kind:'file',format:'json',label:name,hash:digest(bytes),size:bytes.length,sources:catalog?['id:sprite/v1','id:sprite/v1/catalog']:['id:sprite/v1']});
}
async function request(response) {
  if(response.ok)return response;
  const error=await response.json().catch(()=>null);
  const problem=Error(error?.error || 'Public graph is unavailable. Please try again.');
  problem.status=response.status;
  throw problem;
}
export function spriteLink(id,game=false){
  requireValue(valid.test(id));
  const link=new URL(game?'/try/player/?app=pacifism':'/try/sprites/',location.origin);
  link.searchParams.set('sprite',id);
  return link.href;
}
export async function publishSprite(sprite,parent,send=fetch){
  const bytes=encode(sprite);
  requireValue(bytes.length<=max,'Public sprites can be up to 1 MiB. Try fewer or smaller frames.');
  const id=identity(bytes,sprite.name);
  if(id===parent)return id;
  if(parent)requireValue(valid.test(parent),'Invalid parent');
  const body=JSON.stringify({sprite:JSON.parse(new TextDecoder().decode(bytes)),...(parent?{parent}:{})});
  const response=await request(await send(api+'?room=sprites',{
    ...read,method:'POST',credentials:'same-origin',referrerPolicy:'same-origin',headers:{'content-type':'application/json'},body,
  }));
  requireValue((await response.json()).id===id,'Graph returned an unexpected ID');
  return id;
}
export function spriteEntry(item){
  const obj=item?.object;
  try {
    return Boolean(valid.test(item?.id) && obj?.kind==='file' && obj.format==='json' &&
      obj.size>0 && obj.size<=max && (obj.sources.length===1 ||
      (obj.sources.length===2 && obj.sources[1]==='id:sprite/v1/catalog' && item.actor==='id:catalog')) &&
      obj.sources[0]==='id:sprite/v1' && descriptor(obj)===item.id);
  }catch{return false;}
}
export async function listSprites(before,send=fetch,filter={}) {
  const query=new URLSearchParams({room:'sprites',limit:'12'});
  for(const key of ['name','slot','sha256','sprite','q','width','height','frames','origin']){
    if(filter[key])query.set(key,filter[key]);
  }
  if(before)query.set('before',before);
  const result=await (await request(await send(api+'?'+query,read))).json();
  return {items:result.items.filter(spriteEntry),next:result.next};
}
export async function loadSprite(id,send=fetch,known){
  requireValue(valid.test(id),'Invalid sprite link');
  const item=known ?? (await listSprites(null,send,{sprite:id})).items[0];
  requireValue(item?.id===id && spriteEntry(item),'This graph object is not a sprite');
  const {object}=item;
  const response=await request(await send(api+'?'+new URLSearchParams({blob:id}),read));
  const reader=response.body.getReader();
  const bytes=new Uint8Array(object.size);
  let offset=0;
  try{
    for(;;){
      const {done,value}=await reader.read();
      if(done)break;
      requireValue(value.length<=bytes.length-offset,'Oversized sprite response');
      bytes.set(value,offset);offset+=value.length;
    }
  }finally{await reader.cancel();}
  requireValue(offset===bytes.length && digest(bytes)===object.hash,'Damaged public sprite');
  const sprite=JSON.parse(new TextDecoder('utf-8',{fatal:true}).decode(bytes));
  requireValue(identity(encode(sprite),sprite.name,object.sources.length===2)===id,'Noncanonical public sprite');
  return sprite;
}

// Adapter for new Library({graph: publicSprites()}). A name is a discovery
// mechanism only. Never silently switch a game to another publisher's work.
export function publicSprites(send=fetch) {
  return async key=>{
    if(valid.test(key))return encode(await loadSprite(key,send));
    const pin=/^(?:sha256:)?([a-f0-9]{64})$/.exec(key)?.[1];
    requireValue(typeof key==='string' && key.length>0,'Missing public sprite key');
    const {items,next}=await listSprites(null,send,pin?{sha256:pin}:{name:key});
    requireValue(items.length>0,'Public sprite not found');
    requireValue(pin || items.length===1&&!next,'Multiple matches. Choose a public revision or hash.');
    const selected=items.find(row=>row.actor==='id:catalog')??items[0];
    const artwork=await loadSprite(selected.id,send,selected);
    const bytes=encode(artwork);
    if(pin){
      const sha=await crypto.subtle.digest('SHA-256',bytes);
      requireValue(Array.from(new Uint8Array(sha),n=>n.toString(16).padStart(2,'0')).join('')===pin,'Wrong sprite hash');
    }else requireValue(artwork.name===key,'Wrong sprite name');
    return bytes;
  };
}

// Catalog references carry only validated public identifiers. Never transmit
// the caller's selected artwork, session, private URL, or a filesystem path.
const caches=new WeakMap();
export async function referenceSprite(name,send=fetch) {
  requireValue(validName(name),'Invalid catalog name');
  let entries=caches.get(send);
  if(!entries)caches.set(send,entries=new Map());
  if(entries.has(name))return entries.get(name);
  const pending=(async()=>{
    const response=await request(await send(api+'?room=sprites&reference=1',{
      ...read,method:'POST',referrerPolicy:'same-origin',headers:{'content-type':'application/json'},
      body:JSON.stringify({reference:name}),
    }));
    const {id}=await response.json();
    requireValue(valid.test(id),'Invalid catalog response');
    return id;
  })();
  entries.set(name,pending);
  if(entries.size>512)entries.delete(entries.keys().next().value);
  try{return await pending;}
  catch(e){if(entries.get(name)===pending)entries.delete(name);throw e;}
}
export async function resolveCatalog(name,send=fetch) {
  const id=await referenceSprite(name,send);
  const item=(await listSprites(null,send,{sprite:id,origin:'catalog'})).items[0];
  requireValue(item?.object?.sources[1]==='id:sprite/v1/catalog' && item.object.label===name,'Catalog entry unavailable');
  return {id,sprite:await loadSprite(id,send,item)};
}
