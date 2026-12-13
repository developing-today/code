// One opt-in identity per Launchpad WebView storage partition. Never export a
// private key or send a credential before its IndexedDB transaction commits.
import { hasOverride } from "../community/target.mjs";

const hex = bytes => Array.from(new Uint8Array(bytes), b=>b.toString(16).padStart(2,"0")).join("");
const valid = value => typeof value==="string" && /^[0-9a-f]{64}$/.test(value);
const storageError = "Cannot read or save an ID in this app. Check device storage or use browser approval.";

function checkHost() {
  if (window !== window.top || !isSecureContext || location.protocol !== "https:" ||
      location.origin !== new URL(import.meta.url).origin || !/IDLaunchpadAndroid\//.test(navigator.userAgent) ||
      hasOverride(new URL(location.href).searchParams))
    throw Error("Open Sign in from the ID button in Launchpad.");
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
  catch { throw Error("Update Android System WebView to create a device ID, or use browser approval."); }
  const id=hex(await crypto.subtle.exportKey("raw",pair.publicKey));
  // add, never put. Another sign-in screen may have won the creation race.
  await keyStore("readwrite",store=>store.add({id,privateKey:pair.privateKey},"primary"));
  return id;
}

// Bind this device action to the displayed account, intended operation and
// exact HTTPS origin. The separate external-signer form cannot supply bytes.
export async function deviceResponse(id,challenge,step,owner) {
  const purpose=step==="verify" ? "Confirm ID linking for "+owner :
    step==="second" ? "Link this ID for mutual access with "+owner : "ID Launchpad sign-in";
  const prefix=purpose+"\n"+location.origin+"\n";
  if (!valid(id) || typeof challenge!=="string" || !challenge.startsWith(prefix) ||
      !valid(challenge.slice(prefix.length)) || (step && !/^u-[0-9a-f]{64}$/.test(owner)) ||
      (step==="verify" && owner!=="u-"+id) || (step==="second" && owner==="u-"+id))
    throw Error("Unexpected sign-in request. Close the dialog and try again.");
  const record=await saved();
  if (record?.id!==id) throw Error("The device ID changed. Reopen sign-in to check the ID.");
  const bytes=new TextEncoder().encode(challenge);
  const signature=hex(await crypto.subtle.sign("Ed25519",record.privateKey,bytes));
  return {id,signature};
}
