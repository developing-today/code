import {accountSuffix} from "../player/club/identity.mjs";
// Public Launchpad only. This module runs before game modules. The document's
// authenticated scope fixes the local namespace even if a sibling tab logs in.
import { deviceID, ensureDeviceID, deviceResponse } from "../store/device-id.mjs";
import { hasOverride } from "./target.mjs";
import { slots, records, metadata } from "./save-local.mjs";
import { reconcile } from "./save-model.mjs";

const valid=id=>typeof id==="string" && /^u-[a-f0-9]{64}$/.test(id);
const declared=document.body?.dataset.privateSaves;
const active=(declared==="device" || valid(declared)) && !hasOverride(new URL(location.href).searchParams);
const get=k=>{try{return localStorage.getItem(k);}catch{return null;}};
const hint="id-save-primary/v1";
const deviceScope=declared==="device" || (valid(declared) && declared===get(hint));
const suffix=deviceScope?"":"/"+declared;
const preference="id-save-paused/v1"+suffix;
export const backupsEnabled=()=>active && get(preference)!=="yes";
export async function isDeviceOwner(id) {
  if (!deviceScope || !valid(id)) return false;
  try { return id==="u-"+await deviceID(); } catch { return false; }
}

const post=async data=>{
  const result=await fetch("/try/store/save-session",{
    method:"POST",mode:"same-origin",cache:"no-store",redirect:"error",referrerPolicy:"origin",
    headers:{"content-type":"application/json"},body:JSON.stringify(data),signal:AbortSignal.timeout(7000),
  });
  if (!result.ok) throw Error("Unable to verify this device.");
  return result.json();
};
let device, verification, initialized;
async function localID() {
  if (declared!=="device") return declared;
  if (!device) {
    device="u-"+await ensureDeviceID();
    try { localStorage.setItem(hint,device); } catch {}
  }
  return device;
}
async function check() {
  const owner=await localID();
  const state=await post({op:"status"});
  if (valid(state.account)) {
    if (declared!=="device" && deviceScope && !await isDeviceOwner(declared)) throw Error();
    return state.account;
  }
  if (state.account!==null) throw Error();
  if (declared!=="device" && !await isDeviceOwner(owner)) return null;
  if (state.device===owner) return owner;
  const id=owner.slice(2);
  const {ticket,challenge}=await post({op:"begin",id});
  const signed=await deviceResponse(id,challenge,"backup");
  const answer=await post({op:"finish",ticket,...signed});
  if (answer.device!==owner) throw Error();
  return owner;
}
export async function saveOwner(refresh=false) {
  if (!active) return undefined;
  try {
    if (refresh || !initialized) {
      if (!verification) verification=check().finally(()=>{verification=null;});
      const confirmed=await verification;
      if (confirmed===await localID()) initialized=true;
      else {
        switched=true;
        describe("ID changed · Reload");
      }
      return switched && !refresh ? undefined : confirmed;
    }
    return await localID();
  } catch {
    return refresh ? undefined : localID().catch(()=>undefined);
  }
}

const ledger=metadata();
const scope=slots(suffix,changed);
const kinds=new Map([["app",scope.adapter]]);
const path=location.pathname;
const onStore=path.startsWith("/try/store/");
const app=new URL(location.href).searchParams.get("app");
if (onStore || path.startsWith("/try/sprites/") || app==="pacifism" || path.startsWith("/try/realms/"))
  kinds.set("sprite",records("sprite",suffix));
if (onStore || path.startsWith("/try/flight/")) kinds.set("flight",records("flight",suffix));
if (onStore || app==="notebook" || app==="roc-notebook") kinds.set("notebook",records("notebook",suffix));
const pending=new Map(), conflicts=new Map();
let switched=false, timer, running=false, again=false, delay=3000, indicator, panel, message, controls, caption;
const sha=async bytes=>Array.from(new Uint8Array(await crypto.subtle.digest("SHA-256",bytes)),
  n=>n.toString(16).padStart(2,"0")).join("");
const removedKey=(kind,name)=>"id-removed/v1"+suffix+"/"+kind+"/"+name;

async function call(owner,command,bytes) {
  if (switched || !backupsEnabled()) throw Error("Paused");
  const res=await fetch("/try/store/saves",{
    method:"POST",mode:"same-origin",cache:"no-store",redirect:"error",referrerPolicy:"origin",
    headers:{"content-type":"application/octet-stream","x-id-save":encodeURIComponent(JSON.stringify({owner,...command}))},
    body:bytes,signal:AbortSignal.timeout(30000),
  });
  if (res.status===401 || res.status===403) initialized=false;
  if (!res.ok) {
    const error=Error(res.status===413 ? "Save too large" : res.status===507 ? "Cloud storage full" : "Sync pending");
    error.status=res.status;
    throw error;
  }
  if (command.op==="read") return new Uint8Array(await res.arrayBuffer());
  return res.json();
}
async function list(owner,kind) {
  const items=new Map();
  let cursor;
  do {
    const page=await call(owner,{op:"list",kind,cursor});
    for (const item of page.items) items.set(item.name,item);
    cursor=page.cursor;
  } while (cursor);
  return items;
}

function mark(kind,name) {
  if (!pending.has(kind)) pending.set(kind,new Set());
  pending.get(kind).add(name);
}
function changed(kind,name,removed) {
  if (!active || !kinds.get(kind)?.accepts(name)) return;
  if (kind==="app" && removed==null) {
    try { removed=scope.storage.getItem(name)===null; } catch { return; }
  }
  try {
    if (removed) localStorage.setItem(removedKey(kind,name),"yes");
    else localStorage.removeItem(removedKey(kind,name));
  } catch {}
  mark(kind,name);
  if (!backupsEnabled() || switched) return;
  describe("Saved locally · Sync pending");
  schedule(kind==="flight" && name==="@auto" ? 1200 : 240);
}

async function transfer(owner,kind,useAll,requests,resolve) {
  const adapter=kinds.get(kind);
  const [remote,bases]=await Promise.all([list(owner,kind),ledger.list(owner,kind)]);
  const keys=useAll ? new Set([...await adapter.names(),...remote.keys()]) : requests;
  const names=Array.from(keys).filter(adapter.accepts);
  const restored=[];
  let i=0, failure;
  async function one(name) {
    const key=kind+"/"+name;
    const base=bases.get(name), other=remote.get(name);
    const before=await adapter.read(name);
    const hash=before===null ? null : await sha(before);
    const tombstone=removedKey(kind,name);
    const removed=get(tombstone)==="yes";
    let action=reconcile(base,hash,other,removed);
    if (action==="conflict") {
      // Operator decisions apply to the exact two versions they reviewed.
      if (resolve?.key===key && resolve.rev===other?.rev && resolve.hash===hash)
        action=resolve.action==="pull" ? "pull" : before===null ? "remove" : "write";
      else {
        conflicts.set(key,{key,kind,name,hash,rev:other?.rev});
        return;
      }
    }
    conflicts.delete(key);
    let item=other;
    if (action==="pull") {
      if (!other) return;
      const bytes=other.deleted ? null : await call(owner,{kind,name,op:"read",rev:other.rev});
      if (bytes!==null && (bytes.length!==other.size || await sha(bytes)!==other.hash)) throw Error("Invalid cloud copy");
      if (switched || !backupsEnabled()) return;
      if (!await adapter.apply(name,before,bytes,other.updated)) {
        mark(kind,name);again=true;return;
      }
      restored.push(name);
    } else if (action==="write" || action==="remove") {
      const result=await call(owner,{kind,name,op:action,base:other?.rev??null,hash:hash??undefined},before??undefined);
      item=result.item;
      if (item.name!==name || (action==="write" ? item.hash!==hash : !item.deleted)) throw Error("Invalid acknowledgement");
    }
    if (item && base?.rev!==item.rev) await ledger.put(owner,kind,item);
    if (removed && !pending.get(kind)?.has(name)) {
      try { localStorage.removeItem(tombstone); } catch {}
    }
  }
  const lane=async()=>{
    while (i<names.length && !switched && backupsEnabled()) {
      const name=names[i++];
      try { await one(name); }
      catch (error) {
        failure=error;
        if (!error.status || [401,403,429,503,507].includes(error.status)) break;
      }
    }
  };
  await Promise.all(Array.from({length:Math.min(names.length,kind==="flight" ? 1 : 4)},lane));
  if (restored.length) window.dispatchEvent(new CustomEvent("id-saves-restored",{detail:{kind,names:restored}}));
  if (failure) throw failure;
}
let full=true, reviewGames=new Set();
async function sync(resolve) {
  if (!active || switched || !backupsEnabled()) return;
  if (running) {again=true;return;}
  clearTimeout(timer);timer=null;
  running=true;
  describe("Syncing…");
  try {
    const owner=await saveOwner(true);
    if (!owner || switched || owner!==await localID()) throw Error();
    const work=async()=>{
      const everything=full;
      const batch=new Map(pending);
      full=false;pending.clear();
      for (const kind of kinds.keys()) {
        if (everything || batch.has(kind))
          await transfer(owner,kind,everything,batch.get(kind),resolve);
      }
      if (everything && onStore && !switched && backupsEnabled()) {
        const {resumeBackups}=await import("../player/progress.mjs");
        reviewGames=await resumeBackups(owner,deviceScope,()=>!switched && backupsEnabled());
      }
    };
    if (navigator.locks?.request) await navigator.locks.request("id:saves:"+owner,work);
    else await work();
    delay=3000;
    describe(conflicts.size || reviewGames.size ? "Review changes" : pending.size ? "Sync pending" : "Synced");
  } catch (error) {
    full=true;
    describe(switched ? "ID changed · Reload" : [413,507].includes(error.status) ? error.message : "On device · Retry");
    if (!switched) {
      schedule(delay);
      delay=Math.min(120000,delay*2);
    }
  } finally {
    running=false;
    if (again || pending.size) {again=false;schedule(350);}
  }
}
function schedule(ms,all=false) {
  if (all) full=true;
  if (!active || !backupsEnabled() || switched || timer) return;
  timer=setTimeout(()=>{timer=null;sync();},ms);
}

function el(tag,label) {
  const node=document.createElement(tag);
  if (label) node.textContent=label;
  return node;
}
function action(title,run) {
  const button=el("button",title);
  button.type="button";
  button.onclick=run;
  return button;
}
function describe(status) {
  if (!indicator) return;
  const enabled=backupsEnabled();
  const msg=switched ? "ID changed · Reload" : enabled ? status : "Cached locally";
  indicator.textContent="Private saves · "+msg;
  indicator.dataset.state=!enabled ? "off" : msg==="Synced" ? "ok" : "busy";
  message.textContent=msg;
  controls.replaceChildren();
  if (!enabled || switched) return;
  for (const app of reviewGames) {
    const line=el("section");
    const link=el("a","Open "+app);
    link.href="/try/player/?app="+encodeURIComponent(app);
    line.append(link,el("p","Check History & backup in this app to review its local and online checkpoints."));
    controls.append(line);
  }
  for (const row of [...conflicts.values()].slice(0,10)) {
    const line=el("section");
    line.append(el("strong",row.name),el("p","Both copies changed. Choose which version to keep."));
    for (const [doWhat,label] of [["push","Keep this device"],["pull","Use Cloudflare copy"]]) {
      const choose=action(label,()=>{
        if (running || !confirm(label+" for “"+row.name+"”? This replaces the other version.")) return;
        mark(row.kind,row.name);
        sync({...row,action:doWhat});
      });
      choose.disabled=running && status==="Syncing…";
      line.append(choose);
    }
    controls.append(line);
  }
}
function refresh() {
  clearTimeout(timer);timer=null;
  schedule(0,true);
}
function mount() {
  panel=el("dialog");
  panel.id="id-private-panel";
  panel.setAttribute("aria-labelledby","id-private-heading");
  const title=el("h2","Private saves"); title.id="id-private-heading";
  const line=el("div");
  line.append(title,action("Close",()=>panel.close()));
  caption=el("p");
  message=el("strong");message.setAttribute("role","status");
  const toggle=el("input");toggle.type="checkbox";toggle.checked=backupsEnabled();
  const label=el("label");
  label.append(toggle," Back up to Cloudflare");
  const retry=action("Sync now",()=>switched?location.reload():refresh());
  retry.id="id-sync-now";
  const manage=el("a",onStore?"Manage IDs":"Open Launchpad");
  manage.href="/try/store/?account=1";
  if (onStore) manage.onclick=e=>{
    e.preventDefault();
    const button=document.getElementById(declared==="device"?"account":"manage-ids");
    if (button && !button.hidden) {panel.close();button.click();}
    else location.assign(manage.href);
  };
  const buttons=el("div");buttons.append(retry,manage);
  const explain=el("p","Your work saves here first. Private copies sync when connected. Pausing leaves existing backups in place. Deleting a saved file also removes its synced copy.");
  const warning=el("p",deviceScope ?
    "Link your device ID to another sign-in before uninstalling or clearing app data. Anyone using this profile can access this ID." :
    "Other IDs keep their own files. Switch in Linked IDs to open their saves.");
  controls=el("article");
  panel.append(line,message,caption,label,explain,warning,buttons,controls);
  document.body.append(panel);
  indicator=action("Private saves",()=>{
    toggle.checked=backupsEnabled();
    retry.textContent=switched ? "Reload" : "Sync now";
    retry.disabled=!switched && !backupsEnabled();
    panel.showModal();
  });
  indicator.id="id-save-status";
  indicator.setAttribute("aria-haspopup","dialog");
  const spot=document.querySelector(onStore ? "#notice" : path.startsWith("/try/sprites/") ? "#bankname" :
    path.startsWith("/try/flight/") ? "#fileTitle" : path.startsWith("/try/player/") ? "#autosave > summary" : "header");
  if (spot && path.startsWith("/try/sprites/")) spot.parentNode.after(indicator);
  else if (spot) spot.after(indicator);
  else document.body.append(indicator);
  toggle.onchange=()=>{
    try {
      if (toggle.checked) localStorage.removeItem(preference);
      else localStorage.setItem(preference,"yes");
    } catch { toggle.checked=backupsEnabled(); message.textContent="Preference unavailable"; return; }
    preferenceChanged();
  };
  function preferenceChanged() {
    toggle.checked=backupsEnabled();
    retry.disabled=!toggle.checked && !switched;
    window.dispatchEvent(new Event("id-backup-preference"));
    describe("Checking…");
    if (toggle.checked) refresh();
    else {clearTimeout(timer);timer=null;}
  }
  window.addEventListener("storage",e=>{ if (e.key===preference) preferenceChanged(); });
  describe("Checking…");
  localID().then(id=>{
    caption.textContent=(deviceScope?"Device ID":"Launchpad ID")+accountSuffix(id);
    if (backupsEnabled()) refresh();
  }).catch(()=>{
    caption.textContent="Keep this app installed. Your device ID is unavailable.";
    describe("On device · Retry");
  });
}

if (active) {
  globalThis.idSaveStorage=scope.storage;
  globalThis.idSaveSuffix=suffix;
  globalThis.idSaveChanged=changed;
  mount();
  addEventListener("online",refresh);
  addEventListener("pageshow",e=>{ if (e.persisted) refresh(); });
  document.addEventListener("visibilitychange",()=>{
    if (!document.hidden) refresh();
    else if (pending.size) sync();
  });
}
