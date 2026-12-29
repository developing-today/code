import {accountSuffix} from "./club/identity.mjs";
// A versioned private working copy. Only the host can access the backup
// API. The public host separately saves the user's named checkpoints.
import { validProgress } from "./saves.mjs";

const $ = id => document.getElementById("auto-"+id);
const conflict = "Another tab changed this autosave. Reload before saving again.";
const switched = "Launchpad ID changed. Reload to use the new account.";

// A player can be closed while offline or before the checkpoint POST
// finishes. Revisit the active ID's outbox from Launchpad, including its
// legacy guest games. Never load a different ID's payload into memory.
function database() {
  return new Promise((resolve,reject)=>{
    const request=indexedDB.open("id-player-progress",1);
    request.onupgradeneeded=()=>request.result.createObjectStore("working");
    request.onsuccess=()=>resolve(request.result);
    request.onerror=request.onblocked=()=>reject(Error("Storage unavailable"));
  });
}

function automaticBackup(row) {
  return row.enabled || (row.preference===undefined && !row.base &&
    !row.earlier && (!row.copy || row.unsent));
}

export async function resumeBackups(owner,device,allowed) {
  const db=await database();
  const review=new Set();
  try {
    const keys=await new Promise((resolve,reject)=>{
      const tx=db.transaction("working","readonly");
      const request=tx.objectStore("working").getAllKeys();
      tx.oncomplete=()=>resolve(request.result);
      tx.onabort=()=>reject(tx.error);
    });
    const seen=new Set();
    for (const key of keys) {
      if (!allowed()) break;
      if (!Array.isArray(key) || key.length!==3) continue;
      const [id,app,version]=key;
      if (id!==owner && !(device && id==="guest")) continue;
      if (!/^[a-z0-9-]+$/.test(app) || typeof version!=="string" || app==="launchpad") continue;
      const name=app+"/"+version;
      if (seen.has(name)) continue;
      seen.add(name);
      const slot=await openSlot([owner,app,version],device,db);
      const row=await slot();
      if (!row?.unsent || row.revision===undefined || !row.copy || row.earlier || !automaticBackup(row) || !allowed()) continue;
      const {payload}=row.copy;
      if (!validProgress(app,payload)) { review.add(app);continue; }
      const res=await fetch("/try/player/progress",{
        method:"POST",mode:"same-origin",redirect:"error",referrerPolicy:"origin",cache:"no-store",
        headers:{"content-type":"application/json"},signal:AbortSignal.timeout(12000),
        body:JSON.stringify({owner,app,version,op:"write",base:row.base??null,payload}),
      });
      if ([400,409,413].includes(res.status)) { review.add(app);continue; }
      if (!res.ok) throw Error("Checkpoint pending");
      const {head,history}=await res.json();
      if (!head || history?.[0]?.id!==head) throw Error("Missing acknowledgement");
      // A concurrent player edit always wins. Keep the local edit revision
      // unchanged for this metadata-only acknowledgement, so open tabs can
      // continue to save. The server checks their base again on upload.
      try { await slot(row.revision,{...row,base:head,enabled:true,unsent:false}); }
      catch (error) { if (error.message!==conflict) throw error; }
    }
    return review;
  } finally {db.close();}
}

// Compare and put in a single IndexedDB transaction. Nothing large passes
// through synchronous Web Storage, even when many apps share the origin.
async function openSlot(key, migrateGuest=false, shared) {
  const db=shared ?? await database();
  db.onversionchange = ()=>db.close();
  if (migrateGuest) {
    // Before private device IDs, only the guest could use this slot. Adopt
    // it once, in one transaction, and never over an existing account row.
    await new Promise((resolve,reject)=>{
      const tx=db.transaction("working","readwrite");
      const store=tx.objectStore("working");
      const old=["guest",key[1],key[2]];
      const target=store.get(key);
      target.onsuccess=()=>{
        if (target.result) return;
        const read=store.get(old);
        read.onsuccess=()=>{
          const guest=read.result;
          if (!guest?.copy || guest.claimed || guest.base || guest.preference===false) return;
          store.add({...guest,enabled:true,unsent:true,base:null},key);
          // Preserve a readable local fallback. Changing its revision also
          // fences an older tab that still thinks it owns this row.
          store.put({...guest,claimed:key[0],revision:crypto.randomUUID()},old);
        };
      };
      tx.oncomplete=()=>resolve();
      tx.onabort=()=>reject(tx.error);
    });
  }
  return (revision, next) => new Promise((resolve,reject)=>{
    const tx = db.transaction("working",next ? "readwrite" : "readonly");
    const store = tx.objectStore("working");
    const read = store.get(key);
    let mismatch = false;
    read.onsuccess = ()=>{
      if (revision !== undefined && revision !== (read.result?.revision ?? 0)) {
        mismatch = true;
        tx.abort();
      } else if (next) store.put(next,key);
    };
    tx.onabort = ()=>reject(Error(mismatch ? conflict : "Storage unavailable"));
    tx.oncomplete = ()=>resolve(read.result);
  });
}

async function account() {
  const res = await fetch("/try/player/profile",{cache:"no-store",mode:"same-origin",signal:AbortSignal.timeout(6000)});
  if (!res.ok) throw Error();
  const {id} = await res.json();
  if (id !== null && !/^u-[a-f0-9]{64}$/.test(id)) throw Error();
  return id;
}

const when = time => new Date(time).toLocaleString(undefined,{dateStyle:"short",timeStyle:"short"});
// Use a single account lookup for both draft recovery and committed history.
let privateSaves;
export async function progressOwner(refresh=false) {
  try {
    if (!document.body.hasAttribute("data-private-saves")) return await account();
    // The portable edition has no account code or network dependency.
    const url=new URL("/try/community/private-saves.mjs",location.href);
    privateSaves ??= await import(url.href);
    const owner=await privateSaves.saveOwner(refresh);
    return /^u-[a-f0-9]{64}$/.test(owner) ? owner : undefined;
  } catch { return undefined; }
}

export function gameBackupEnabled() {
  try { return privateSaves?.backupsEnabled()===true; } catch { return false; }
}

export async function signedInDevice(owner) {
  if (!/^u-[a-f0-9]{64}$/.test(owner)) return false;
  try { return await account()===owner; } catch { return false; }
}

export async function deviceOwner(owner) {
  try { return !!owner && !!await privateSaves?.isDeviceOwner(owner); }
  catch { return false; }
}

export function installProgress(meta,{ownerAtOpen,device,clearSession,hosted,lockSession,capture,replace}) {
  const root = document.getElementById("autosave");
  if (!root || meta.service || meta.id==="launchpad") return;
  root.hidden = false;
  const cloud = $("cloud");
  const automatic=hosted && !!privateSaves && document.body.hasAttribute("data-private-saves");
  const allowed=()=>!automatic || privateSaves.backupsEnabled();
  const enabled=()=>!!owner && !!row?.enabled && allowed();
  const latest=()=>remote?.history[0];
  let owner, slot, row, previousSession = true, active = false;
  let localTimer, cloudTimer, lastUpload = 0, retry = 0;
  let ready = false, pending = false, pendingDisk = 0, busy = false, reading = false;
  let checkpointOnDevice = false;
  let stopped = "", warning = "", remote, changes = 0;
  let saved = Promise.resolve(), manualOpened = false, parked;

  function draw() {
    const clash = remote && row?.copy && remote.head !== row.base;
    const locked = !ready || !!stopped || busy || reading;
    const note = stopped || warning || (!ready ? "Opening…" :
      !checkpointOnDevice && (pendingDisk || pending) ? "Saving on device…" :
      owner && !allowed() ? (row.copy ? "Saved locally · " : "")+"Cloud backups paused" :
      clash ? "Changed on another device" :
      !row.copy && remote?.head ? "Backup available" :
      !row.copy && enabled() ? "Cloudflare sync on" :
      !row.copy ? owner && !row.enabled ? "Sync this app" : "Cached locally" :
      row.enabled && row.earlier ? "Earlier version · Cached locally" :
      row.enabled && !row.unsent && row.base && remote?.head === row.base ?
        (meta.id==="abyss-ledger" ? "Synced to Cloudflare graph" : "Synced to Cloudflare") :
      row.enabled && row.unsent ? "Cached locally · Sync pending" :
      previousSession ? "Checkpoint from "+when(row.copy.time) : "Cached locally");
    if ($("note").textContent !== note) $("note").textContent = note;
    const openCloud=automatic && !row?.copy && !!latest();
    $("resume").textContent=openCloud ? "Open latest backup" : "Open checkpoint";
    $("resume").disabled = locked || (!row?.copy && !openCloud);
    $("previous").hidden = !row?.previous;
    $("previous").disabled = locked;
    $("forget").disabled = locked || !row?.copy;
    $("private").hidden = !owner || !ready;
    cloud.disabled = locked || !allowed();
    cloud.checked = enabled();
    $("keep").hidden = !(clash && enabled());
    $("keep").disabled = $("refresh").disabled = $("clear").disabled = locked;
    $("clear").hidden = !remote?.head;
    for (const button of $("history").children) button.disabled = locked;
  }
  function stop(reason) {
    stopped = reason;
    if (reason===switched) lockSession();
    clearTimeout(localTimer);
    clearTimeout(cloudTimer);
    draw();
  }
  function persist(fields) {
    if (stopped) return;
    const {revision} = row;
    row = {...row,...fields,revision:crypto.getRandomValues(new Uint32Array(4)).join("-")};
    pendingDisk++;
    // Requests in one database are sequenced in creation order. Enqueue
    // immediately so a pagehide flush can finish after the document exits.
    const next = row;
    saved = slot(revision,next).then(()=>{
      // Report the durable checkpoint, not each brief write during live play.
      checkpointOnDevice = !!next.copy;
    }).catch(error=>{
      if (!stopped) stop(error.message === conflict ? conflict : "Device storage unavailable. Save manually.");
    }).finally(()=>{pendingDisk--;draw();});
    draw();
  }
  function newCopy(payload,time=Date.now()) {
    const previous = previousSession && row.copy && row.copy.payload !== payload ? row.copy : row.previous;
    previousSession = false;
    return {copy:{payload,time}, previous, earlier:false};
  }
  function flush() {
    clearTimeout(localTimer);
    localTimer = null;
    if (stopped || !pending) return;
    pending = false;
    try {
      const payload = parked ?? JSON.stringify(capture());
      parked = undefined;
      if (!validProgress(meta.id,payload)) throw Error();
      // When the player joins a table before profile lookup completes,
      // keep only the solo snapshot taken at the moment of the swap.
      if (!ready) { parked = payload; pending = true; return; }
      if (warning.startsWith("This position") || warning.startsWith("Could not open")) warning = "";
      if (payload !== row.copy?.payload) {
        persist({...newCopy(payload),unsent:true});
        schedule();
      }
    } catch {
      warning = "This position can’t be autosaved. Try a smaller save.";
    }
    draw();
  }
  // Timer paints alone never start a new session or replace a prior game.
  // Once playing, sample ongoing simulation at most once every two seconds.
  function changed(tick = false) {
    if (stopped || (tick && !active)) return;
    active = true;
    if (!tick) changes++;
    parked = undefined;
    pending = true;
    if (!localTimer) {
      localTimer = setTimeout(flush,tick ? 2000 : 400);
      draw();
    }
  }
  function schedule(delay = Math.max(600,10000-(Date.now()-lastUpload))) {
    if (stopped || !enabled() || !row.unsent || !row.copy || busy || reading ||
        (remote && row.base !== remote.head) || cloudTimer) return;
    cloudTimer = setTimeout(()=>sync("write"),delay);
  }
  function history(data) {
    remote = data;
    $("history").replaceChildren(...remote.history.map(({id,savedAt,bytes},i)=>{
      const button = document.createElement("button");
      button.type = "button";
      button.textContent = (i===0 ? "Latest" : "Version "+(i+1))+" · "+when(savedAt)+" · "+Math.ceil(bytes/1024)+" KB";
      button.onclick = ()=>restore({id,time:savedAt});
      return button;
    }));
  }
  async function request(fields,retried=false) {
    if (stopped || (fields.op==="write" && !enabled())) throw Error();
    const body=JSON.stringify({owner,app:meta.id,version:meta.version,...fields});
    const res = await fetch("/try/player/progress",{
      // The player document suppresses referrers. Firefox can send a null
      // Origin on same-origin POSTs under that policy. Permit only the site
      // origin on this fixed endpoint, never a game URL or invite token.
      method:"POST",mode:"same-origin",redirect:"error",referrerPolicy:"origin",
      cache:"no-store",headers:{"content-type":"application/json"},
      signal:AbortSignal.timeout(12000),
      body,keepalive:document.hidden && body.length<16000,
    });
    if (res.status===401 || res.status===403) {
      if (automatic) {
        // Blocked cookies can reject renewal without an identity change.
        // Keep the local slot editable and let the ordinary backoff run.
        if (retried) throw Error();
        // Renew an expired backup credential only for the same owner.
        const current=await progressOwner(true);
        if (current===undefined) throw Error();
        if (current===owner) return request(fields,true);
      }
      stop(switched);
    }
    if (!res.ok && res.status!==409) throw Error();
    const data = await res.json();
    if (fields.op==="read") {
      if (!res.ok || data.id !== fields.id || typeof data.payload !== "string") throw Error();
      return data.payload;
    }
    if (!Array.isArray(data.history) || data.history.length>3 || data.head!==(data.history[0]?.id ?? null))
      throw Error();
    history(data);
    return res.ok;
  }
  async function sync(op,keep=false) {
    clearTimeout(cloudTimer);
    cloudTimer = null;
    if (!owner || stopped || busy || reading || !ready) return;
    if (op==="write" && (!enabled() || !row.copy || !keep && !row.unsent)) return;
    busy = true;
    draw();
    try {
      await saved;
      const {copy,base,revision} = row;
      if (stopped) return;
      await slot(revision);
      if (stopped || (op==="write" && !enabled())) return;
      if (op==="list") await request({op});
      if (op==="clear" && await request({op,base:remote.head}))
        persist({base:null,enabled:false,preference:false,unsent:!!row.copy});
      if (op==="write") {
        lastUpload = Date.now();
        if (await request({op,base:keep ? remote.head : base,payload:copy.payload}))
          persist({base:remote.head,unsent:copy !== row.copy,earlier:false});
      }
      warning = "";
      retry = 0;
    } catch (error) {
      if (error.message === conflict) stop(conflict);
      else {
        warning = "Backup unavailable. Check backups to retry.";
        retry = Math.min(120000,retry ? retry*2 : 5000);
      }
    } finally {
      busy = false;
      draw();
      schedule(retry || undefined);
    }
  }
  async function restore(source) {
    if (!source || busy || reading || stopped || !ready) return;
    // The session may have auto-recovered a newer file or draft while
    // history still contains a previously committed version.
    if (!confirm("Open this version in place of the current session?")) return;
    flush();
    reading = true;
    draw();
    const start = changes;
    try {
      await saved;
      const payload = source.id ? await request({op:"read",id:source.id}) : source.payload;
      if (!validProgress(meta.id,payload)) throw Error();
      const value = {player:1,seats:[],...JSON.parse(payload)};
      await slot(row.revision);
      // If the user edited during a slow fetch or while compiling the
      // candidate, never throw away that input.
      await replace(value,()=>!stopped && start===changes);
      pending = false;
      active = true;
      warning = "";
      if (source !== row.copy) {
        previousSession = true;
        const current = newCopy(payload,source.time);
        // Inspecting an older revision must not roll back the cloud head
        // or evict a retained version. Publish only after the next edit.
        persist({...current,base:source.id ? remote.head : row.base,
          unsent:false,earlier:!source.id || source.id!==remote.head});
      }
      previousSession = false;
    } catch (error) {
      if (error.message === conflict) stop(conflict);
      else warning = "Could not open this version. Your session is unchanged.";
    } finally {
      reading = false;
      draw();
      schedule();
    }
  }
  $("resume").onclick = ()=>restore(row.copy ?? (automatic && latest() ? {id:latest().id,time:latest().savedAt} : null));
  $("previous").onclick = ()=>restore(row.previous);
  async function forget() {
    active = pending = false;
    parked = undefined;
    clearTimeout(localTimer);
    localTimer = null;
    clearTimeout(cloudTimer);
    cloudTimer = null;
    changes++;
    warning = "";
    await opened;
    if (!ready || stopped) return;
    persist({copy:null,previous:null,unsent:false,base:row.base});
    await saved;
  }
  $("forget").onclick = async ()=>{
    if (!confirm("Clear the device session and local history? Open work, separate drafts and Cloudflare backups will stay.")) return;
    if (await clearSession()) await forget();
  };
  $("clear").onclick = ()=>{
    if (confirm("Delete all Cloudflare checkpoints for this app and ID and turn automatic checkpoint backup off? Named saves and files will stay.")) sync("clear");
  };
  $("keep").onclick = ()=>{
    if (!confirm("Make this device’s autosave the newest backup? The oldest version may expire.")) return;
    flush();
    sync("write",true);
  };
  $("refresh").onclick = ()=>sync("list");
  cloud.onchange = ()=>{
    warning = "";
    persist({enabled:cloud.checked,preference:cloud.checked});
    if (row.enabled) sync("list");
    else {
      clearTimeout(cloudTimer);
      cloudTimer = null;
      warning = "";
      draw();
    }
  };
  function reconnect() {
    // If the write reached the server but the reply was lost, retry its
    // exact base before listing. The server recognizes an identical replay.
    if (enabled()) sync(row.unsent && row.copy && (!remote || row.base===remote.head) ? "write" : "list");
  }
  window.addEventListener("online",reconnect);
  if (automatic) window.addEventListener("id-backup-preference",()=>{
    clearTimeout(cloudTimer);
    cloudTimer=null;
    draw();
    reconnect();
  });
  function leaving() {
    flush();
    if (automatic && enabled() && row.unsent && (!remote || row.base===remote.head)) sync("write");
  }
  window.addEventListener("pagehide",leaving);
  document.addEventListener("visibilitychange",()=>{
    if (document.hidden) leaving();
  });
  async function begin() {
    // A profile outage must not expose the guest slot or attach a guest's
    // changes to the next person who signs in.
    let namespace = "device";
    if (hosted) {
      owner = ownerAtOpen;
      namespace = owner===undefined ? "unverified" : owner || "guest";
    }
    slot = await openSlot([namespace,meta.id,meta.version],automatic && !!owner && device);
    const existing = await slot();
    row = existing ?? {revision:0,base:null,enabled:false,unsent:false};
    checkpointOnDevice = !!row.copy;
    // Legacy sessions had no explicit preference marker. A disabled
    // account with prior backup history must stay disabled. A new or
    // never-backed-up working copy now follows the host default.
    if (automatic && owner && automaticBackup(row)) row={...row,enabled:true};
    if (manualOpened && row.enabled) persist({enabled:false,preference:false});
    ready = true;
    $("description").textContent =
      (owner ? "Private to "+(device ? "device" : "Launchpad")+" ID"+accountSuffix(owner)+". "
        : "Anyone using this browser profile can open device saves. ")+
      "Open checkpoint restores the last committed changes. "+
      (namespace==="unverified" ? "Account unavailable. These offline saves stay separate." : "");
    draw();
    if (!existing && automatic && owner && !pending && document.getElementById("activity")?.hasAttribute("data-recovered"))
      pending=true;
    if (pending) flush();
    if (enabled()) reconnect();
  }
  const opened = begin().catch(()=>stop("Device storage unavailable. Save manually."));
  return {changed,flush,forget,lock:()=>stop(switched),
    async preserveBeforeNewRun(captureCurrent) {
      await opened;
      if (stopped || !ready || reading) return false;
      // A manually resumed run can advance from clock ticks alone, which
      // ordinary autosave deliberately ignores until the first player input.
      // An explicit new run must archive it, but not a pristine start screen.
      if (active || captureCurrent) {
        changed();
        flush();
      }
      await saved;
      if (stopped || warning.startsWith("This position")) return false;
      previousSession = true;
      return true;
    },
    checkpoint() {
      if (!automatic || stopped) return;
      changed();
      flush();
      if (ready && enabled() && row.unsent && (!remote || row.base===remote.head)) sync("write");
    },
    manual() {
      if (automatic) {
        // Manual copies are private to this ID. Opening an old version
        // should not disable backup or roll back the head until an edit.
        active = pending = false;
        parked = undefined;
        changes++;
        draw();
        return;
      }
      // Older slots may have been created by a different browser user.
      // Never automatically upload a manual import or a derivative.
      manualOpened = true;
      active = pending = false;
      parked = undefined;
      changes++;
      if (row?.enabled) persist({enabled:false,preference:false});
      if (owner) warning = "Manual copy opened. Enable backup to include future edits.";
      draw();
    },
  };
}
