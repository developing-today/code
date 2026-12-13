// Resolve only pinned, hash-checked CC0 images. No URL comes from the user.
import {classify,fit,isKenney,mirror,nameOf,pathBase,shard} from './catalog.mjs';
import {decodePNG,pngInfo} from './png.mjs';
export {isKenney,decodePNG};

function requireValue(ok,message='Kenney image unavailable',status=503){
  if(!ok)throw Object.assign(Error(message),{status});
}
async function readBytes(response,size){
  requireValue(response.ok&&response.body);
  const reader=response.body.getReader();
  const bytes=new Uint8Array(size);
  let cursor=0;
  try{
    while(true){
      const {done,value}=await reader.read();
      if(done)break;
      requireValue(value.length<=size-cursor,'Excess image data',413);
      bytes.set(value,cursor);cursor+=value.length;
    }
  }finally{await reader.cancel().catch(()=>{});}
  requireValue(cursor===size,'Incomplete Kenney image');
  return bytes;
}
async function gitHash(bytes){
  // Git blob identity from the individually pinned tree. After conversion the
  // sprite is addressed by the graph's ordinary BLAKE3 and SHA-256 digests.
  const header=new TextEncoder().encode('blob '+bytes.length+'\0');
  const source=new Uint8Array(header.length+bytes.length);
  source.set(header);source.set(bytes,header.length);
  const sha=await crypto.subtle.digest('SHA-1',source);
  return Array.from(new Uint8Array(sha),x=>x.toString(16).padStart(2,'0')).join('');
}
async function resolvePNG(name,env,send){
  requireValue(isKenney(name),'Expected a Kenney image name',404);
  // Route through the static asset binding. A missing deployment must never
  // fall through to a network lookup based on a user-supplied path.
  const index=await env.STARTER.fetch(new Request(
    'https://id-launchpad.developing-today.workers.dev'+pathBase+'hash/'+shard(name)+'.json'));
  requireValue(index.ok,'Kenney index unavailable');
  const row=(await index.json())[name];
  requireValue(Array.isArray(row),'Unknown Kenney sprite',404);
  const [path,sha,w,h,size]=row;
  requireValue(nameOf(path)===name && !path.split('/').some(p=>!p||p==='.'||p==='..') &&
    /^[a-f0-9]{40}$/.test(sha),'Invalid Kenney entry');
  requireValue(Number.isSafeInteger(size)&&size>0&&size<=2097152,'Oversized image',413);
  const url='https://raw.githubusercontent.com/shorepine/kenney/'+mirror+'/'+path.split('/').map(encodeURIComponent).join('/');
  const stop=new AbortController();
  const timer=setTimeout(()=>stop.abort(),12000);
  let bytes;
  try{
    const response=await send(url,{credentials:'omit',redirect:'error',signal:stop.signal,
      cf:{cacheEverything:true,cacheTtlByStatus:{'200-299':86400,'400-599':0}}});
    bytes=await readBytes(response,size);
  }finally{clearTimeout(timer);}
  requireValue(await gitHash(bytes)===sha,'Kenney image failed integrity check');
  const {width,height}=pngInfo(bytes);
  requireValue(width===w&&height===h,'Unexpected PNG dimensions',422);
  return {bytes,sha,width,height};
}

const hex=Array.from({length:256},(_,n)=>n.toString(16).padStart(2,'0'));
export async function kenneySprite(name,env,send=fetch){
  const source=await resolvePNG(name,env,send);
  const {width,height,pixels}=await decodePNG(source.bytes,fit(source.width,source.height));
  const ink=new Array(width*height);
  for(let i=0;i<ink.length;i++){
    const j=i*4,a=pixels[j+3];
    ink[i]=a?'#'+hex[pixels[j]]+hex[pixels[j+1]]+hex[pixels[j+2]]+(a===255?'':hex[a]):'';
  }
  return {name,slot:classify(name),width,height,frames:[{ms:110,pixels:ink}]};
}

export async function kenneyThumbnail(request,env,send=fetch){
  if(request.method!=='GET')return new Response('GET only',{status:405,headers:{Allow:'GET'}});
  const query=new URL(request.url).searchParams;
  try{
    requireValue(query.getAll('name').length===1,'Expected a single name',400);
    const {bytes,sha}=await resolvePNG(query.get('name'),env,send);
    return new Response(bytes,{headers:{
      'content-type':'image/png','cache-control':'public, max-age=86400',
      'x-content-type-options':'nosniff','cross-origin-resource-policy':'same-origin',
      'content-security-policy':"default-src 'none'; sandbox",'etag':'"'+sha+'"',
    }});
  }catch(error){
    return new Response('Kenney image unavailable',{status:error.status??503,headers:{'cache-control':'no-store'}});
  }
}
