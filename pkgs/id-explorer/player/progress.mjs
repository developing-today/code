// A versioned, private working copy. Manual saves and the user's other
// accounts never feed this store. Only the host can access the backup API.
import { validProgress } from "./saves.mjs";

const $ = id => document.getElementById("auto-"+id);
const conflict = "Another tab changed this autosave. Reload before saving again.";
const switched = "Launchpad ID changed. Reload to use the new account.";

// Compare and put in a single IndexedDB transaction. Nothing large passes
// through synchronous Web Storage, even when many apps share the origin.
async function openSlot(key) {
  const db = await new Promise((resolve,reject)=>{
    const request = indexedDB.open("id-player-progress",1);
    request.onupgradeneeded = ()=>request.result.createObjectStore("working");
    request.onsuccess = ()=>resolve(request.result);
    request.onerror = request.onblocked = ()=>reject(Error("Storage unavailable"));
  });
  db.onversionchange = ()=>db.close();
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
export async function progressOwner() {
  try { return await account(); } catch { return undefined; }
}

export function installProgress(meta,{ownerAtOpen,clearSession,hosted,lockSession,capture,replace}) {
  const root = document.getElementById("autosave");
  if (!root || meta.service || meta.permissions?.includes("schedule.at") ||
      ["launchpad","lending"].includes(meta.id)) return;
  root.hidden = false;
  const cloud = $("cloud");
  let owner, slot, row, previousSession = true, active = false;
  let localTimer, cloudTimer, lastUpload = 0, retry = 0;
  let ready = false, pending = false, pendingDisk = 0, busy = false, reading = false;
  let stopped = "", warning = "", remote, changes = 0;
  let saved = Promise.resolve(), manualOpened = false, parked;

  function draw() {
    const clash = remote && row?.copy && remote.head !== row.base;
    const locked = !ready || !!stopped || busy || reading;
    const note = stopped || warning || (!ready ? "Opening…" :
      clash ? "Changed on another device" :
      pendingDisk || pending ? "Saving on device…" :
      !row.copy && remote?.head ? "Backup available" :
      !row.copy ? owner && !row.enabled ? "Back up this app" : "On this device" :
      row.enabled && row.earlier ? "Earlier version · Saved on device" :
      row.enabled && !row.unsent && row.base && remote?.head === row.base ? "Backed up" :
      row.enabled && row.unsent ? "Saved on device · Backup pending" :
      previousSession ? "Checkpoint from "+when(row.copy.time) : "Saved on device");
    if ($("note").textContent !== note) $("note").textContent = note;
    $("resume").disabled = locked || !row?.copy;
    $("previous").hidden = !row?.previous;
    $("previous").disabled = locked;
    $("forget").disabled = locked || !row?.copy;
    $("private").hidden = !owner || !ready;
    cloud.disabled = locked;
    cloud.checked = !!row?.enabled;
    $("keep").hidden = !(clash && row.enabled);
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
    saved = slot(revision,row).catch(error=>{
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
    if (stopped || !row?.enabled || !row.unsent || !row.copy || busy || reading ||
        (remote && row.base !== remote.head) || cloudTimer) return;
    cloudTimer = setTimeout(()=>sync("write"),delay);
  }
  function history(data) {
    remote = data;
    $("history").replaceChildren(...remote.history.map(({id,savedAt,bytes},i)=>{
      const button = document.createElement("button");
      button.textContent = (i===0 ? "Latest" : "Version "+(i+1))+" · "+when(savedAt)+" · "+Math.ceil(bytes/1024)+" KB";
      button.onclick = ()=>restore({id,time:savedAt});
      return button;
    }));
  }
  async function request(fields) {
    const res = await fetch("/try/player/progress",{
      // The player document suppresses referrers. Firefox can send a null
      // Origin on same-origin POSTs under that policy. Permit only the site
      // origin on this fixed endpoint, never a game URL or invite token.
      method:"POST",mode:"same-origin",redirect:"error",referrerPolicy:"origin",
      cache:"no-store",headers:{"content-type":"application/json"},
      signal:AbortSignal.timeout(12000),
      body:JSON.stringify({owner,app:meta.id,version:meta.version,...fields}),
    });
    if (res.status===401 || res.status===403) stop(switched);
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
    if (op==="write" && (!row.enabled || !row.copy || !keep && !row.unsent)) return;
    busy = true;
    draw();
    try {
      await saved;
      const {copy,base,revision} = row;
      if (stopped) return;
      await slot(revision);
      if (stopped || (op==="write" && !row.enabled)) return;
      if (op==="list") await request({op});
      if (op==="clear" && await request({op,base:remote.head}))
        persist({base:null,enabled:false,unsent:!!row.copy});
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
  $("resume").onclick = ()=>restore(row.copy);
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
    if (confirm("Delete all Cloudflare versions of this app for this ID and turn backup off?")) sync("clear");
  };
  $("keep").onclick = ()=>{
    if (!confirm("Make this device’s autosave the newest backup? The oldest version may expire.")) return;
    flush();
    sync("write",true);
  };
  $("refresh").onclick = ()=>sync("list");
  cloud.onchange = ()=>{
    warning = "";
    persist({enabled:cloud.checked});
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
    if (row?.enabled) sync(row.unsent && row.copy && (!remote || row.base===remote.head) ? "write" : "list");
  }
  window.addEventListener("online",reconnect);
  window.addEventListener("pagehide",flush);
  document.addEventListener("visibilitychange",()=>{
    if (document.hidden) flush();
  });
  async function begin() {
    // A profile outage must not expose the guest slot or attach a guest's
    // changes to the next person who signs in.
    let namespace = "device";
    if (hosted) {
      owner = ownerAtOpen;
      namespace = owner===undefined ? "unverified" : owner || "guest";
    }
    slot = await openSlot([namespace,meta.id,meta.version]);
    row = await slot() ?? {revision:0,base:null,enabled:false,unsent:false};
    if (manualOpened && row.enabled) persist({enabled:false});
    ready = true;
    $("description").textContent =
      (owner ? "For this Launchpad ID. " : "Anyone using this browser profile can open device saves. ")+
      "Open checkpoint restores the last committed changes. "+
      (namespace==="unverified" ? "Account unavailable. These offline saves stay separate." : "");
    draw();
    if (pending) flush();
    if (owner && row.enabled) reconnect();
  }
  const opened = begin().catch(()=>stop("Device storage unavailable. Save manually."));
  return {changed,flush,forget,lock:()=>stop(switched),
    manual() {
      // Older slots may have been created by a different browser user.
      // Never automatically upload a manual import or a derivative.
      manualOpened = true;
      active = pending = false;
      parked = undefined;
      changes++;
      if (row?.enabled) persist({enabled:false});
      if (owner) warning = "Manual copy opened. Enable backup to include future edits.";
      draw();
    },
  };
}
