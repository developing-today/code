// The editor owns naming and persistence. Finish one write before assigning
// the next name, even when a catalog batch is downloading several sprites.
import {encode,fileBytes,verified} from '../../../packages/id-sprites/web/assets.mjs';
import {openPack} from '../../../packages/id-sprites/tools/kenney/import-zip.mjs';
import {fromPixels} from '../../../packages/id-sprites/web/paint.mjs';
import {pngInfo,decodePNG} from '../../../../id-explorer/graph/kenney/png.mjs';
import {classify,fit,isKenney} from '../../../../id-explorer/graph/kenney/catalog.mjs';

export const MAX_IMPORT=500;
const maxPixels=8_000_000;
const unpack=bytes=>JSON.parse(new TextDecoder('utf-8',{fatal:true}).decode(bytes));
const leaf=name=>name.split('/').pop().replace(/\.(png|gif|webp|jpe?g|json)$/i,'') || 'sprite';

function limit(n){
  if(!Number.isInteger(n)||n<1||n>MAX_IMPORT)
    throw Error('Choose 1 to '+MAX_IMPORT+' images. For a larger pack, open the ZIP and import a smaller selection.');
}

// Turn Files, an already-open ZIP/manifest, or the explicit catalog selection
// into read jobs. Local inputs never initiate a catalog or network request.
async function entries(source,{library,slot,pin,signal,send=fetch}){
  const jobs=[];
  function pack({assets,read}){
    limit(jobs.length+assets.length);
    for(const asset of assets)jobs.push({
      name:asset?.name,
      load:async()=>({sprite:await library.fromPack(asset,read,undefined,slot)}),
    });
  }
  if(Array.isArray(source?.catalog)){
    limit(source.catalog.length);
    // Importing a whole pack is local. Do not publish a graph entry for
    // every preview. Individual opens still use resolveCatalog in the editor.
    for(const row of source.catalog)jobs.push({
      name:row?.name,
      load:async()=>{
        return {sprite:await catalogDrawing(row,signal,send)};
      },
    });
  }else if(Array.isArray(source?.assets)){
    limit(source.assets.length);
    pack(source);
  }else{
    limit(source?.length);
    if(pin&&source.length!==1)throw Error('Clear the SHA-256 field or choose just one file.');
    let zipBytes=0;
    for(const file of source){
      if(signal?.aborted)break;
      const name=file.name;
      if(/\.zip$/i.test(name)){
        zipBytes+=file.size;
        if(zipBytes>256*1024*1024)throw Error('Select up to 256 MiB of ZIP files.');
        // Always use the same path, CRC and decompression checks as Open ZIP.
        if(pin)await verified(await fileBytes(file),pin);
        const slug=leaf(name.replace(/\.zip$/i,'')).toLowerCase().replace(/[^a-z0-9]+/g,'-').replace(/^-|-$/g,'');
        let opened;
        try{opened=await openPack(file,slug||'local');}
        catch(error){limit(jobs.length+1);jobs.push({name,load:()=>{throw error;}});continue;}
        pack(opened);
      }else if(source.length===1&&/\.json$/i.test(name)){
        // Also accept the editor's "All originals JSON" collection.
        const key=await verified(await fileBytes(file),pin);
        const item=unpack(key);
        if(Array.isArray(item)){
          limit(item.length);
          for(const sprite of item)jobs.push({name:sprite?.name,load:()=>({sprite})});
        }else jobs.push({name,load:async()=>({sprite:await library.resolve({source:'bytes',key,slot})})});
      }else{
        jobs.push({name,load:async()=>({sprite:await library.resolve({
          source:'bytes',key:await fileBytes(file),slot,pin,
        })})});
      }
      limit(jobs.length);
    }
  }
  return jobs;
}

export async function bulkImport(source,options){
  const {signal,freshName,save,onProgress}=options;
  const jobs=await entries(source,options);
  const total=jobs.length, errors=[];
  let done=0,failed=0,pixels=0;
  // Bound memory and graph traffic independently of selection size. Prefetch
  // only catalog assets. Local ZIPs and images decode one at a time.
  const pending=[];
  const width=source.catalog?3:1;
  while(done<total&&!signal?.aborted){
    while(pending.length<width&&done+pending.length<total){
      const job=jobs[done+pending.length];
      pending.push(Promise.resolve().then(job.load).catch(error=>({error})));
    }
    const name=jobs[done].name||'unnamed image';
    try{
      const {sprite,id,error}=await pending.shift();
      if(signal?.aborted)break;
      if(error)throw error;
      // Round-trip through the canonical codec before any IndexedDB write.
      const clean=unpack(encode({...sprite,name:freshName(leaf(name))}));
      const size=clean.width*clean.height*clean.frames.length;
      if(pixels+size>maxPixels){
        errors.push('Batch exceeds 8 million pixels. Import the remaining images in smaller groups.');
        failed+=total-done;
        done=total;
        onProgress?.({done,total,name,failed});
        break;
      }
      await save(clean,name,id??null);
      pixels+=size;
    }catch(error){
      failed++;
      if(errors.length<5)errors.push(name+': '+error.message);
    }
    onProgress?.({done:++done,total,name,failed});
  }
  return {done,total,saved:done-failed,failed,canceled:!!signal?.aborted,errors};
}

// Preview and import use the same verified image bytes and size limits.
export async function catalogDrawing(row,signal,send=fetch){
  const name=row?.name;
  if(!isKenney(name))throw Error('Select an image from the Kenney catalog.');
  // Reconstruct the fixed host path from the validated catalog key.
  // The Worker checks the source's git hash and exact dimensions.
  const response=await send('/try/sprites/kenney.png?name='+encodeURIComponent(name),{
    mode:'same-origin',credentials:'omit',redirect:'error',referrerPolicy:'no-referrer',signal,
  });
  if(!response.ok)throw Error('Kenney image unavailable. Try this image again.');
  const bytes=new Uint8Array(await response.arrayBuffer());
  const info=pngInfo(bytes);
  const {width,height,pixels}=await decodePNG(bytes,fit(info.width,info.height));
  return {name,slot:classify(name),width,height,frames:[{ms:110,pixels:fromPixels(pixels)}]};
}
