// This file is mounted on the first-party site only. Keep a positive list:
// no cookies, credential stores, chat drafts, session URLs or unknown keys.
import { appKey } from "./app-keys.mjs";

const enc=new TextEncoder();
const dec=new TextDecoder("utf-8",{fatal:true});
const json=value=>enc.encode(JSON.stringify(value));
function same(a,b) {
  if (!a || !b) return a===b;
  if (a.length!==b.length) return false;
  for (let i=0;i<a.length;i++) if(a[i]!==b[i]) return false;
  return true;
}

export function allowed(key,device) {
  if (typeof key!=="string" || key.length>512 || !key || /[\0-\x1f]/.test(key)) return false;
  return appKey(key) || /^id\.player-save\/v1\/[a-z0-9-]+$/.test(key) ||
    /^id-progress\/v1\/[a-z0-9-]+\/[a-zA-Z0-9.+_-]+$/.test(key) ||
    /^id-midway\/v2\/[a-z0-9-]+\/[a-zA-Z0-9.+_-]+\/[ABC]$/.test(key) ||
    /^id-midway\/v1\/[a-z0-9-]+(?:\/deal)?$/.test(key) ||
    (device && /^launchpad\/u-0{64}(?:\/community)?$/.test(key));
}

export function slots(suffix,changed) {
  const prefix=suffix ? "id-owner/v1"+suffix+"/" : "";
  const physical=name=>prefix+name;
  const names=()=>Object.keys(localStorage).filter(k=>k.startsWith(prefix)).map(k=>k.slice(prefix.length))
    .filter(name=>allowed(name,!suffix));
  const storage={
    get length(){ return names().length; },
    key(i){ return names()[i]??null; },
    keyFor:physical,
    getItem:k=>localStorage.getItem(physical(k)),
    setItem(k,v) {
      localStorage.setItem(physical(k),v);
      if (allowed(k,!suffix)) changed("app",k);
    },
    removeItem(k) {
      localStorage.removeItem(physical(k));
      if (allowed(k,!suffix)) changed("app",k);
    },
  };
  const read=name=>{
    const value=storage.getItem(name);
    return value==null ? null : enc.encode(value);
  };
  return {storage,adapter:{
    accepts:key=>allowed(key,!suffix),names,read,
    apply(name,before,bytes) {
      if (!allowed(name,!suffix) || !same(read(name),before)) return false;
      if (bytes===null) localStorage.removeItem(physical(name));
      else localStorage.setItem(physical(name),dec.decode(bytes));
      return true;
    },
  }};
}

function database(name,table,keyPath,index) {
  let opening;
  async function connect() {
    if (!opening) opening=new Promise((resolve,reject)=>{
      const req=indexedDB.open(name,1);
      req.onupgradeneeded=()=>{
        const store=req.result.createObjectStore(table,keyPath ? {keyPath} : undefined);
        if (index) store.createIndex(...index);
      };
      req.onblocked=req.onerror=()=>{opening=null; reject(Error("Cannot open local saves."));};
      req.onsuccess=()=>{
        const db=req.result;
        db.onversionchange=()=>{db.close();opening=null;};
        resolve(db);
      };
    });
    return opening;
  }
  return async (write,run)=>{
    const db=await connect();
    return new Promise((resolve,reject)=>{
      const tx=db.transaction(table,write?"readwrite":"readonly");
      const req=run(tx.objectStore(table));
      tx.oncomplete=()=>resolve(req?.result);
      tx.onabort=()=>reject(tx.error??Error("Storage changed."));
    });
  };
}

export function metadata() {
  const access=database("id-launchpad-private-v1","mirror",["owner","kind","name"]);
  return {
    async list(owner,kind) {
      const range=IDBKeyRange.bound([owner,kind],[owner,kind,[]]);
      const rows=await access(false,store=>store.getAll(range));
      return new Map(rows.map(row=>[row.name,row]));
    },
    put(owner,kind,{rev,hash,deleted,name}) {
      return access(true,store=>store.put({owner,kind,name,rev,hash,deleted}));
    },
  };
}

// Reuse the app's disk formats, including older unscoped guest shelves.
// Do not let a slow fetch race a save between comparison and installation.
export function records(kind,suffix) {
  const [name,table,key,index]={
    sprite:["id.sprite-studio","drawings","name"],
    notebook:["id-notebooks/v1","notebooks","id",["recent",["updated","id","title","revision"]]],
    flight:["id-flight-simulator","flights","name",["updated","updated"]],
  }[kind];
  const access=database(name+suffix,table,key,index);
  const encode=row=>!row ? null : kind==="flight" ? new Uint8Array(row.buffer) : json(row);
  const accepts=name=>typeof name==="string" && !!name && name.length<=512 &&
    (kind!=="notebook" || /^[0-9a-f]{32}$/.test(name)) && (kind!=="flight" || name.length<=128);
  function value(name,bytes,time) {
    if (kind==="flight") {
      if (bytes.byteLength<16 || dec.decode(bytes.subarray(0,8))!=="IDSKY001") throw Error("Damaged flight.");
      return {name,buffer:bytes.buffer.slice(bytes.byteOffset,bytes.byteOffset+bytes.byteLength),updated:time};
    }
    const row=JSON.parse(dec.decode(bytes));
    if (row?.[key]!==name) throw Error("Save name mismatch.");
    if (kind==="sprite" && (row.artwork?.name!==name || !Array.isArray(row.artwork.frames)))
      throw Error("Invalid drawing.");
    if (kind==="notebook" && (!Number.isSafeInteger(row.revision) || !Number.isSafeInteger(row.updated) ||
        typeof row.title!=="string" || !Array.isArray(row.versions) || !row.versions.length || row.versions.length>8 ||
        !row.versions.every(v=>typeof v.source==="string" && typeof v.title==="string")))
      throw Error("Invalid notebook.");
    return row;
  }
  return {
    accepts,
    names:()=>access(false,store=>store.getAllKeys()),
    read:async key=>encode(await access(false,store=>store.get(key))),
    async apply(name,before,bytes,time) {
      if (!accepts(name)) return false;
      const next=bytes===null ? null : value(name,bytes,time);
      let changed=false;
      await access(true,store=>{
        const req=store.get(name);
        req.onsuccess=()=>{
          if (!same(encode(req.result),before)) return;
          if (next) store.put(next);
          else store.delete(name);
          changed=true;
        };
      });
      return changed;
    },
  };
}
