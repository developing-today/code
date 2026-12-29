// IndexedDB backing for the private reconnect protocol. Never stage
// private graph parts in the shared public graph cache. The authenticated
// host supplies a nonextractable account key separately in each client.
import { digest } from "./pack.mjs";
import { natural, requireRead as check } from "./read-pull.mjs";
import { reconnectTag } from "./reconnect-client.mjs";

const utf8 = new TextEncoder();
const encode = value => utf8.encode(JSON.stringify(value));
const parse = bytes => JSON.parse(new TextDecoder("utf-8",{ fatal:true }).decode(bytes));
const hash = value => digest(encode(value)).slice(-64);
const maxObject = 64 << 20;
const maxRecord = 256 << 10;

export async function browserReconnect({ owner, policy, account, signal, key }, idb=globalThis.indexedDB) {
  const scope = reconnectTag(owner,policy);
  check(key instanceof CryptoKey && !key.extractable && key.algorithm.name==="AES-GCM" &&
    key.algorithm.length===256 && key.usages.includes("encrypt") && key.usages.includes("decrypt"),"key");
  let closed = false;
  function active() {
    check(!closed && !signal?.aborted && account()===owner,"forbidden");
  }
  active();
  const db = await new Promise((resolve,reject)=>{
    const request = idb.open("id.private-reconnect/v1",1);
    request.onupgradeneeded = ()=>{
      const database = request.result;
      database.createObjectStore("parts");
      const jobs = database.createObjectStore("jobs",{ keyPath:"sequence",autoIncrement:true });
      jobs.createIndex("byToken","token",{ unique:true });
      jobs.createIndex("waiting",["waiting","sequence"]);
    };
    request.onerror = ()=>reject(request.error);
    request.onsuccess = ()=>resolve(request.result);
  });
  function close() {
    signal?.removeEventListener("abort",close);
    closed = true;
    db.close();
  }
  db.onversionchange = close;
  try { active(); } catch (error) { close(); throw error; }
  signal?.addEventListener("abort",close,{ once:true });

  async function transaction(table,mode,perform) {
    active();
    const result = await new Promise((resolve,reject)=>{
      const tx = db.transaction(table,mode);
      let output;
      tx.onabort = ()=>reject(tx.error ?? Error("Interrupted reconnect write"));
      tx.oncomplete = ()=>resolve(output);
      perform(tx.objectStore(table),value=>{ output = value; });
    });
    active();
    return result;
  }
  async function seal(name,bytes,limit) {
    active();
    check(bytes.length<=limit,"size");
    const iv = crypto.getRandomValues(new Uint8Array(12));
    const data = await crypto.subtle.encrypt({ name:"AES-GCM",iv,additionalData:encode(name) },key,bytes);
    active();
    return { iv,data };
  }
  async function unseal(name,{ iv,data },limit) {
    active();
    check(iv instanceof Uint8Array && iv.length===12 && data instanceof ArrayBuffer &&
      data.byteLength>=16 && data.byteLength<=limit+16,"checkpoint");
    let bytes;
    try { bytes = await crypto.subtle.decrypt({ name:"AES-GCM",iv,additionalData:encode(name) },key,data); }
    catch { check(false,"checkpoint"); }
    active();
    return new Uint8Array(bytes);
  }

  const store = {
    async set(id,value) {
      const token = hash([scope,"part",id]), raw = value instanceof Uint8Array;
      const sealed = await seal([token,raw],raw?value:encode(value),raw?maxObject:maxRecord);
      await transaction("parts","readwrite",parts=>parts.put({ ...sealed,raw },token));
    },
    async get(id) {
      const token = hash([scope,"part",id]);
      const row = await transaction("parts","readonly",(parts,done)=>{
        const request = parts.get(token);
        request.onsuccess = ()=>done(request.result);
      });
      if (!row) return;
      const bytes = await unseal([token,row.raw],row,row.raw?maxObject:maxRecord);
      return row.raw ? bytes : parse(bytes);
    },
  };

  const jobKey = row=>JSON.stringify([owner,policy,row.job]);
  const identify = name=>hash([scope,"job",name]);
  async function read(row) {
    const { token,revision,waiting } = row;
    const state = parse(await unseal([token,revision,waiting],row,maxRecord));
    check(state.owner===owner && state.policy===policy && state.revision===revision &&
      token===identify(jobKey(state)),"scope");
    return state;
  }
  const checkpoints = {
    async read(name) {
      const row = await transaction("jobs","readonly",(jobs,done)=>{
        const request = jobs.index("byToken").get(identify(name));
        request.onsuccess = ()=>done(request.result);
      });
      if (row) return read(row);
    },
    async compareAndSwap(name,expected,next) {
      const token = identify(name), revision = next.revision;
      check(next.owner===owner && next.policy===policy && jobKey(next)===name &&
        natural(revision) && (expected===null ? revision===0 : revision===expected+1),"scope");
      const waiting = !next.blocked &&
        (next.heads.length<next.outgoing.length || next.received<next.incoming.length) ? scope : undefined;
      const sealed = await seal([token,revision,waiting],encode(next),maxRecord);
      // Do all crypto before the transaction. Compare and write the
      // revision, encrypted checkpoint and pending index atomically.
      return transaction("jobs","readwrite",(jobs,done)=>{
        const request = jobs.index("byToken").get(token);
        request.onsuccess = ()=>{
          const current = request.result;
          if ((current?.revision ?? null)!==expected) return done(false);
          const record = { token,revision,waiting,...sealed };
          if (current) record.sequence = current.sequence;
          jobs.put(record);
          done(true);
        };
      });
    },
    async pending(who,classification,after) {
      check(who===owner && policy===classification && natural(after),"scope");
      const range = IDBKeyRange.bound([scope,after],[scope,Number.MAX_SAFE_INTEGER],true);
      const rows = await transaction("jobs","readonly",(jobs,done)=>{
        const request = jobs.index("waiting").getAll(range,16);
        request.onsuccess = ()=>done(request.result);
      });
      return Promise.all(rows.map(async row=>({ sequence:row.sequence,job:(await read(row)).job })));
    },
  };
  return { store,checkpoints,close };
}
