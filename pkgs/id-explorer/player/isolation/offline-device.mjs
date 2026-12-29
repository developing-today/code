// Profile-scoped unlock for a trusted private origin. There is one active
// sealed permit or signed collection. User keys never enter the graph store, shell or guest.
import { digest } from "../../graph/pack.mjs";

const epochKey = "id.launchpad.auth-changed";
const signedOut = "id.launchpad.signed-out/v1";
const encode = input=>new TextEncoder().encode(JSON.stringify(input));

function epochNow() {
  try {
    const epoch = localStorage.getItem(epochKey);
    return !localStorage.getItem(signedOut) && /^[0-9a-f-]{36}$/.test(epoch) ? epoch : null;
  } catch { return null; }
}

export function deviceSession(parent) {
  const epoch = epochNow();
  if (!globalThis.isSecureContext || globalThis.top!==globalThis || !epoch ||
      typeof navigator.locks?.request!=="function") throw Error("Private device required");
  const stop = new AbortController();
  const signal = AbortSignal.any([stop.signal,parent]);
  let expires = Infinity, timer;
  function active() {
    if (Date.now()>=expires || epochNow()!==epoch) stop.abort();
    return !signal.aborted;
  }
  function check() { active(); signal.throwIfAborted(); }
  function expire() {
    if (active()) timer = setTimeout(expire,Math.min(2147483647,Math.max(0,expires-Date.now())));
  }
  function bind(until) {
    if (!Number.isSafeInteger(until)) throw Error("Missing expiry");
    expires = until;
    check();
    expire();
  }
  function invalidate() {
    // End the same signed-in generation in all tabs. The saved permit
    // can no longer be decrypted. Do not delete saves or a successor.
    if (epochNow()===epoch) localStorage.removeItem(epochKey);
    stop.abort();
  }
  signal.addEventListener("abort",()=>clearTimeout(timer),{ once:true });
  addEventListener("storage",active,{ signal });
  addEventListener("pagehide",()=>stop.abort(),{ signal });
  document.addEventListener("visibilitychange",active,{ signal });
  return { signal,epoch,active,check,bind,invalidate,close:()=>stop.abort() };
}

function open() {
  return new Promise((resolve,reject)=>{
    const request = indexedDB.open("id.private-offline/v1",1);
    request.onupgradeneeded = ()=>request.result.createObjectStore("vault");
    request.onerror = ()=>reject(request.error);
    request.onsuccess = ()=>resolve(request.result);
  });
}

function access(db,key,value) {
  return new Promise((resolve,reject)=>{
    const tx = db.transaction("vault",value ? "readwrite":"readonly");
    const objects = tx.objectStore("vault");
    const req = value ? objects.put(value,key) : objects.get(key);
    tx.oncomplete = ()=>resolve(req.result);
    tx.onabort = ()=>reject(tx.error);
  });
}

export function devicePermit(session,fresh,withdraw) {
  const { signal,check,epoch } = session;
  return navigator.locks.request("id.private-offline/v1",{ signal },async()=>{
    const db = await open();
    try {
      check();
      const sealed = fresh ? null : await access(db,"active");
      if (withdraw && !sealed) return;
      const name = owner=>digest(encode(["id.offline-device/v1",location.origin,owner]));
      const slot = fresh ? name(fresh.grant.owner) : sealed.slot;
      if (withdraw && slot!==name(withdraw.owner)) return;
      let key = await access(db,slot);
      if (!key && fresh) {
        key = await crypto.subtle.generateKey({ name:"AES-GCM",length:256 },false,["encrypt","decrypt"]);
        check();
        await access(db,slot,key);
      }
      const iv = fresh ? crypto.getRandomValues(new Uint8Array(12)) : sealed.iv;
      const params = { name:"AES-GCM",iv,additionalData:encode([location.origin,epoch,slot]) };
      let permit = fresh;
      if (fresh) {
        const data = await crypto.subtle.encrypt(params,key,encode(fresh));
        check();
        await access(db,"active",{ slot,iv,data });
      } else {
        const clear = await crypto.subtle.decrypt(params,key,sealed.data);
        permit = JSON.parse(new TextDecoder().decode(clear));
        if (name(permit.grant.owner)!==slot) throw Error("Wrong device");
        // An authenticated withdrawal supersedes the saved decision even
        // if cached inventory or the currently open panel is unavailable.
        const approval = withdraw?.approval;
        const member = approval && permit.grant.items?.some(row=>row.grant.approval===approval);
        if (withdraw && (!approval || approval===permit.grant.approval || member)) {
          const update = member ? { withdrawnApprovals:[...new Set([...(permit.withdrawnApprovals??[]),approval])] }
            : { withdrawn:true };
          const iv = crypto.getRandomValues(new Uint8Array(12));
          const data = await crypto.subtle.encrypt({ ...params,iv },key,encode({ ...permit,...update }));
          check();
          await access(db,"active",{ slot,iv,data });
        }
      }
      check();
      return { key,permit };
    } finally { db.close(); }
  });
}
