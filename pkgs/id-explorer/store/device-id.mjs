// One device identity per Launchpad storage partition. Never export a
// private key or send a credential before its IndexedDB transaction commits.
import { hasOverride } from "../community/target.mjs";

const hex = bytes => Array.from(new Uint8Array(bytes), b=>b.toString(16).padStart(2,"0")).join("");
const valid = value => typeof value==="string" && /^[0-9a-f]{64}$/.test(value);
const storageError = "Cannot read or save an ID in this app. Check device storage or use browser approval.";

function checkHost() {
  if (!isSecureContext || location.protocol !== "https:" ||
      location.origin !== new URL(import.meta.url).origin ||
      hasOverride(new URL(location.href).searchParams))
    throw Error("Use the public Launchpad in its own window.");
  if (window!==window.top) {
    // Reading top.location throws for a cross-origin embed. Only the
    // first-party apps may participate in private saves inside Launchpad.
    const parent=new URL(window.top.location.href);
    if (window.parent!==window.top || parent.origin!==location.origin ||
        !["/try/store/","/try/store/index.html"].includes(parent.pathname) ||
        !document.body?.hasAttribute("data-private-saves") ||
        hasOverride(parent.searchParams))
      throw Error("Open the game directly in Launchpad.");
  }
}

async function keyStore(mode,access) {
  checkHost();
  let db;
  try {
    db=await new Promise((resolve,reject)=>{
      const open=indexedDB.open("id-launchpad-device",1);
      open.onupgradeneeded=()=>open.result.createObjectStore("identities");
      open.onsuccess=()=>resolve(open.result);
      open.onerror=()=>reject(open.error);
    });
    return await new Promise((resolve,reject)=>{
      const tx=db.transaction("identities",mode);
      tx.onabort=()=>reject(tx.error);
      const request=access(tx.objectStore("identities"));
      tx.oncomplete=()=>resolve(request.result);
    });
  } catch (e) {
    if (e?.name==="ConstraintError") throw Error("A device ID already exists. Reopen sign-in to use it.");
    throw Error(storageError);
  } finally { db?.close(); }
}

async function saved() {
  const record=await keyStore("readonly",store=>store.get("primary"));
  if (record === undefined) return null;
  const key=record?.privateKey;
  if (!valid(record?.id) || !(key instanceof CryptoKey) || key.type!=="private" ||
      key.algorithm.name!=="Ed25519" || key.extractable || !key.usages.includes("sign"))
    throw Error("Cannot open the existing device ID. No key was replaced.");
  return record;
}

export async function deviceID() {
  return (await saved())?.id;
}

export async function createDeviceID() {
  checkHost();
  let pair;
  try { pair=await crypto.subtle.generateKey("Ed25519",false,["sign","verify"]); }
  catch { throw Error("Update your browser or Android System WebView to create a device ID."); }
  const id=hex(await crypto.subtle.exportKey("raw",pair.publicKey));
  // add, never put. Another sign-in screen may have won the creation race.
  await keyStore("readwrite",store=>store.add({id,privateKey:pair.privateKey},"primary"));
  return id;
}

// Loading, saving and sign-in may all race in different tabs. IndexedDB
// arbitrates the winner. A broken or unreadable key must never be replaced.
export async function ensureDeviceID() {
  const current=await deviceID();
  if (current) return current;
  try { return await createDeviceID(); }
  catch (error) {
    const winner=await deviceID();
    if (!winner) throw error;
    return winner;
  }
}

// Bind this device action to the displayed account, intended operation and
// exact HTTPS origin. The separate external-signer form cannot supply bytes.
export async function deviceResponse(id,challenge,step,owner) {
  const linking=step==="verify" || step==="second";
  const purpose=step==="backup" ? "ID Launchpad private saves" :
    step==="verify" ? "Confirm ID linking for "+owner :
    step==="second" ? "Link this ID for mutual access with "+owner : "ID Launchpad sign-in";
  const prefix=purpose+"\n"+location.origin+"\n";
  if ((step!=="backup" && window!==window.top) || !valid(id) || typeof challenge!=="string" || !challenge.startsWith(prefix) ||
      !valid(challenge.slice(prefix.length)) ||
      (linking ? typeof owner!=="string" || !/^u-[0-9a-f]{64}$/.test(owner)
        : owner!==undefined || (step!==undefined && step!=="backup")) ||
      (step==="verify" && owner!=="u-"+id) || (step==="second" && owner==="u-"+id))
    throw Error("Unexpected sign-in request. Close the dialog and try again.");
  const record=await saved();
  if (record?.id!==id) throw Error("The device ID changed. Reopen sign-in to check the ID.");
  const bytes=new TextEncoder().encode(challenge);
  const signature=hex(await crypto.subtle.sign("Ed25519",record.privateKey,bytes));
  return {id,signature};
}

// Only a first-party top-level launch may upgrade the local ID to a posting
// session. Never switch a signed-in tab or consume an account/link request.
const signedOutKey="id.launchpad.signed-out/v1";
export function rememberSignOut(out) {
  try {
    if (out) localStorage.setItem(signedOutKey,"yes");
    else localStorage.removeItem(signedOutKey);
  } catch {}
}
export function automaticRoute(url) {
  return url.protocol==="https:" && /^\/try\/(store|player|super|community)\/(index\.html)?$/.test(url.pathname) &&
    !hasOverride(url.searchParams) &&
    !["signin","connected","android","pair","native-google","cabinet","switch","logout","approve-link"].some(k=>url.searchParams.has(k));
}
let opening;
export function openDeviceSession() {
  if (opening) return opening;
  opening=(async()=>{
    const url=new URL(location.href);
    if (window!==window.top || !automaticRoute(url) || url.origin!==new URL(import.meta.url).origin) return false;
    const active=()=>!localStorage.getItem(signedOutKey) && location.href===url.href;
    if (!active()) return false;
    const signal=AbortSignal.timeout(6000);
    const request=async(command)=>{
      const res=await fetch(command?"/try/store/auth":"/try/player/profile",{
        mode:"same-origin",credentials:"same-origin",redirect:"error",cache:"no-store",signal,
        ...(command?{method:"POST",headers:{"content-type":"application/json"},body:JSON.stringify(command)}:{}),
      });
      if (!res.ok) throw Error("Device session unavailable");
      return res.json();
    };
    const connect=async()=>{
      if (!active() || (await request()).id!==null) return false;
      const id=await ensureDeviceID();
      if (!active()) return false;
      const {ticket,options}=await request({op:"key",automatic:true});
      const response=await deviceResponse(id,options.challenge);
      if (!active()) return false;
      const user=await request({op:"finish",ticket,response,automatic:true});
      if (user.id!=="u-"+id || (await request()).id!==user.id) return false;
      localStorage.setItem("id-save-primary/v1",user.id);
      localStorage.setItem("id.launchpad.auth-changed",crypto.randomUUID());
      return true;
    };
    return navigator.locks ? navigator.locks.request("id-device-session",{signal},connect) : connect();
  })().catch(()=>false).finally(()=>{opening=undefined;});
  return opening;
}
