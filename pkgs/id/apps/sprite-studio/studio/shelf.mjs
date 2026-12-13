// A separate transaction per named work avoids overwriting other tabs' saves.
// Index contains canonical pixel data plus the public ancestor, if any.
const namespace='id.sprite-studio';
const legacy=namespace+'.saved.v1';
let opening;
function database(){
  if(!opening)opening=new Promise((resolve,reject)=>{
    const req=indexedDB.open(namespace+(globalThis.idSaveSuffix||''),1);
    req.onupgradeneeded=()=>req.result.createObjectStore('drawings',{keyPath:'name'});
    req.onsuccess=()=>resolve(req.result);
    req.onerror=()=>reject(req.error);
    req.onblocked=()=>reject(Error('Close other editor tabs and retry.'));
  });
  return opening;
}
async function run(write,operation){
  const db=await database();
  return new Promise((resolve,reject)=>{
    const tx=db.transaction('drawings',write?'readwrite':'readonly');
    const request=operation(tx.objectStore('drawings'));
    tx.oncomplete=()=>resolve(request.result);
    tx.onabort=()=>reject(tx.error || Error('Drawing transaction failed.'));
  });
}
export async function readShelf(){
  const rows=await run(false,store=>store.getAll());
  if (globalThis.idSaveSuffix) return rows;
  let old;
  try { old=JSON.parse(localStorage.getItem(legacy)||'[]'); }catch{ return rows; }
  if(Array.isArray(old)){
    for(const artwork of old){
      if(!artwork?.name || rows.some(item=>item.name===artwork.name))continue;
      const row={name:artwork.name,artwork};
      await run(true,store=>store.add(row));
      rows.push(row);
      globalThis.idSaveChanged?.('sprite',row.name);
    }
    if(old.length)localStorage.removeItem(legacy);
  }
  return rows;
}
export async function keepDrawing(artwork,parent){
  const row={name:artwork.name,artwork,parent};
  try{await run(true,store=>store.add(row));}
  catch(error){
    if(error.name==='ConstraintError')throw Error('This name is already taken. Choose another name.');
    throw Error('Device storage unavailable or full. Export a file to keep this drawing.');
  }
  globalThis.idSaveChanged?.('sprite',row.name);
}
export async function deleteDrawing(name) {
  await run(true,store=>store.delete(name));
  globalThis.idSaveChanged?.('sprite',name,true);
}
