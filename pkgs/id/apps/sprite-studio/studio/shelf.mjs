// A separate transaction per named work avoids overwriting other tabs' saves.
// Index contains canonical pixel data plus the public ancestor, if any.
const namespace='id.sprite-studio';
const legacy=namespace+'.saved.v1';
let opening,openedName;
function database(){
  const name=namespace+(globalThis.idSaveSuffix||'');
  if(opening && openedName===name)return opening;
  // A connection belongs to exactly one local save scope.
  opening?.then(db=>db.close(),()=>{});
  openedName=name;
  const pending=new Promise((resolve,reject)=>{
    const req=indexedDB.open(name,1);
    req.onupgradeneeded=()=>req.result.createObjectStore('drawings',{keyPath:'name'});
    req.onsuccess=()=>{
      const db=req.result;
      // A blocked request can still succeed after a retry.
      if(opening!==pending){db.close();reject(Error('Drawing library changed. Retry.'));return;}
      const release=()=>{if(opening===pending)opening=null;};
      db.onversionchange=()=>{release();db.close();};
      db.onclose=release;
      resolve(db);
    };
    req.onerror=()=>reject(req.error);
    req.onblocked=()=>reject(Error('Close other editor tabs and retry.'));
  });
  opening=pending;
  pending.catch(()=>{if(opening===pending)opening=null;});
  return pending;
}
async function run(write,operation){
  const db=await database();
  return new Promise((resolve,reject)=>{
    const tx=db.transaction('drawings',write?'readwrite':'readonly');
    const request=operation(tx.objectStore('drawings'));
    tx.oncomplete=()=>resolve(request.result);
    tx.onabort=()=>reject(tx.error || request?.error || Error('Drawing transaction failed.'));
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
      try{
        await run(true,store=>store.add(row));
        rows.push(row);
        globalThis.idSaveChanged?.('sprite',row.name);
      }catch(error){
        if(error?.name!=='ConstraintError')throw error;
        const existing=await run(false,store=>store.get(row.name));
        if(existing&&!rows.some(item=>item.name===existing.name))rows.push(existing);
      }
    }
    if(old.length){
      try{localStorage.removeItem(legacy);}catch{}
    }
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
