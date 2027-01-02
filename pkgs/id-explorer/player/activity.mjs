// Small updates commit synchronously (including the last keystroke before
// navigation). Large bodies are immutable. Publish their pointer only after
// IndexedDB commits and only while our previous revision is still current.
const prefix = "id-activity/v1/";
const large = "@body/";
const limit = 8 * 1024 * 1024;
const invalid = () => new Error("Cannot reopen this version of the save.");
const conflict = () => new Error("Another tab changed this save. Reload to reopen it.");
const offline = () => new Error("Device storage unavailable. Download a copy before leaving.");
const external = value => value?.startsWith(large);

async function bodies(key, write) {
  const db = await new Promise((resolve,reject)=>{
    const request = indexedDB.open("id-activity-v1",1);
    request.onupgradeneeded = ()=>request.result.createObjectStore("bodies");
    request.onsuccess = ()=>resolve(request.result);
    request.onerror = ()=>reject(request.error);
  });
  try {
    return await new Promise((resolve,reject)=>{
      const tx=db.transaction("bodies",write===undefined?"readonly":"readwrite");
      const store=tx.objectStore("bodies");
      const req=write===undefined ? store.get(key) : write===null ? store.delete(key) : store.add(write,key);
      tx.oncomplete=()=>resolve(req.result);
      tx.onabort=()=>reject(tx.error);
    });
  } finally { db.close(); }
}

export function deviceSlot(id, storage=()=>localStorage, body=bodies) {
  const key=prefix+id;
  let head, blocked=false, generation=0;
  function check() {
    if (head===undefined) throw offline();
    if (storage().getItem(key)!==head) throw conflict();
  }
  // An unscoped slot is also a prefix of other players’ scoped slots.
  // Only accept the single UUID issued by this slot's large-body writer.
  const prefixForBody=large+id+"/";
  const owned=value=>value?.startsWith(prefixForBody) &&
    /^[a-f0-9]{8}-[a-f0-9]{4}-4[a-f0-9]{3}-[89ab][a-f0-9]{3}-[a-f0-9]{12}$/.test(value.slice(prefixForBody.length));
  function prune(value) {
    if (owned(value)) body(value,null).catch(()=>{});
  }
  function commit(value) {
    check();
    const before=head;
    if (value===before) return;
    if (value===null) storage().removeItem(key);
    else storage().setItem(key,value);
    head=value;
    prune(before);
  }
  return {
    key,
    async read() {
      head=storage().getItem(key);
      if (!external(head)) return head;
      if (!owned(head)) throw invalid();
      const value=await body(head);
      check();
      if (typeof value!=="string") throw invalid();
      return value;
    },
    protect() { blocked=true; },
    async write(value) {
      if (blocked) throw new Error("Previous save needs recovery. Download it before starting over.");
      check();
      if (!value || value.length>limit) throw new Error("This session is too large for automatic recovery.");
      if (value.length<96000) {
        try { commit(value); return; }
        catch (e) { if (e.name!=="QuotaExceededError") throw e; }
      }
      const token=large+id+"/"+crypto.randomUUID();
      const before=head, writing=generation;
      try { await body(token,value); }
      catch {
        if (generation!==writing || head!==before) throw conflict();
        return commit(value);
      }
      try {
        if (generation!==writing || head!==before) throw conflict();
        commit(token);
      } catch (e) { prune(token); throw e; }
    },
    remove() {
      // On the first large save the pointer is still null. Revoke the
      // in-flight write even if clearing the pointer would be a no-op.
      generation++;
      commit(null);
    },
    current() { check(); return !blocked; },
    available() { return head!==undefined; },
    syncRemoved() {
      generation++;
      if (head!==undefined) head=null;
      blocked=false;
    },
  };
}

// These hybrids have durable game state as well as a calculator answer.
// Keep the legacy one-command envelope readable, but never discard a new
// guest snapshot in order to reconstruct a result from a fresh random seed.
const snapshotCalculators = new Set(["floor-pack","paint-plan","print-fit"]);
const validCommand = value => typeof value === "string" && value.length <= 16384;
export function encodeCalculatorActivity(id, command, readSnapshot) {
  if (!validCommand(command)) throw invalid();
  if (!snapshotCalculators.has(id)) return JSON.stringify([command]);
  const snapshot = readSnapshot();
  if (typeof snapshot !== "string" || !snapshot || snapshot.length > limit) throw invalid();
  return JSON.stringify({snapshot,command});
}
export function decodeCalculatorActivity(id, state) {
  const value = JSON.parse(state);
  if (Array.isArray(value) && value.length === 1 && validCommand(value[0]))
    return {command:value[0]};
  if (snapshotCalculators.has(id) && value && typeof value === "object" &&
      Object.keys(value).length === 2 && Object.hasOwn(value,"snapshot") &&
      Object.hasOwn(value,"command") && validCommand(value.command) &&
      typeof value.snapshot === "string" && value.snapshot && value.snapshot.length <= limit)
    return {snapshot:value.snapshot,command:value.command};
  throw invalid();
}

export function decodeActivity(text,meta,seatLimit) {
  if (typeof text!=="string" || text.length>limit) throw invalid();
  const d=JSON.parse(text);
  const seat=n=>Number.isInteger(n) && n>=1 && n<=seatLimit;
  const alarm=a=>Array.isArray(a) && a.length===2 && typeof a[0]==="string" &&
    Number.isSafeInteger(a[1]) && a[1]>0;
  if (d?.format!=="id.activity/v1" || d.id!==meta.id || d.version!==meta.version ||
      !seat(d.player) || !Array.isArray(d.seats) || d.seats.length>seatLimit ||
      !d.seats.every(seat) || new Set(d.seats).size!==d.seats.length ||
      !Array.isArray(d.alarms) || d.alarms.length>256 || !d.alarms.every(alarm) ||
      (d.alarms.length && !meta.permissions?.includes("schedule.at")) ||
      (d.seed!=null && !/^\d{1,16}$/.test(d.seed)) ||
      (d.toolCommand!=null && (typeof d.toolCommand!=="string" || d.toolCommand.length>16384)) ||
      typeof d.state!=="string" || !d.state || d.state==="{}" || d.state==="null") throw invalid();
  return d;
}

export function downloadActivity(id, data) {
  const link=document.createElement("a");
  link.href=URL.createObjectURL(new Blob([data],{type:"application/json"}));
  link.download=id+".activity.json";
  link.click();
  setTimeout(()=>URL.revokeObjectURL(link.href),30000);
}

export async function connectActivity({id,key,capture,install,committed,active,forgetDrafts,openSeparate,isolated=false}) {
  const slot=deviceSlot(key);
  const el=document.getElementById("activity");
  const retry=document.getElementById("activity-retry");
  let pending, writing, dirty=false, stopped=false, clearing=false, last=0, damaged=null;
  function status(message,warn=false) {
    el.hidden=false;
    el.textContent=message;
    el.classList.toggle("unsaved",warn);
    retry.hidden=!warn;
  }
  async function drain() {
    while (pending && !stopped) {
      const {data,source}=pending;
      pending=null;
      try {
        await slot.write(data);
        if (!stopped) {
          committed(source);
          status("Cached locally");
        }
      } catch (error) {
        status(error.name==="Error"?error.message:offline().message,true);
      }
    }
  }
  function save(timed=false) {
    if (stopped || clearing || !active()) return;
    dirty=true;
    if (timed && performance.now()-last<1200) return;
    try {
      pending=capture();
      last=performance.now();
      dirty=false;
      if (!writing) writing=drain().finally(()=>{writing=null; if (pending && !stopped) save();});
      return writing;
    } catch { status("Could not save the current state.",true); }
  }
  function flush() { if (dirty) save(); }
  function reset() {
    if (!active() || stopped || clearing) return false;
    if (!confirm("Start over in this browser? This clears the local cache and drafts. Cloud backups and public posts stay available.")) return false;
    try {
      if (slot.available()) slot.remove();
      if (!forgetDrafts()) throw offline();
      stopped=true;
      pending=null;
      return true;
    } catch (error) {
      status(error.message,true);
      return false;
    }
  }
  async function replace(data,stillCurrent=()=>true) {
    if (writing) await writing;
    const canReplace=()=>active() && !stopped && !clearing && slot.current() && stillCurrent();
    if (!canReplace()) throw conflict();
    await install(data,canReplace,false);
    await save();
    if (el.classList.contains("unsaved")) throw offline();
  }
  document.getElementById("recovery").hidden=false;
  document.getElementById("activity-export").onclick=()=>{
    try {
      if (active()) downloadActivity(id,capture().data);
    } catch { status("Unable to download this session.",true); }
  };
  const file=document.getElementById("activity-file");
  document.getElementById("activity-import").onclick=()=>file.click();
  file.onchange=async()=>{
    const input=file.files[0];
    file.value="";
    if (!input || !active()) return;
    try {
      if (input.size>limit*4) throw invalid();
      const data=await input.text();
      if (!confirm("Replace this session and its automatic save with this file? Only open files you trust.")) return;
      const before=capture().data;
      await replace(data,()=>before===capture().data);
    } catch { status("Could not open or save this file. Check the app and version.",true); }
  };
  retry.onclick=()=>save();
  window.addEventListener("storage",e=>{
    if ((e.key===slot.key || e.key===null) && !stopped) {
      try { slot.current(); } catch { status(conflict().message,true); }
    }
  });
  status(isolated ? "Separate session · this browser only" : "Caching locally · syncs when signed in");
  try {
    const data=await slot.read();
    if (data!==null) {
      damaged=data;
      await install(data,()=>slot.current(),true);
      damaged=null;
      el.dataset.recovered="";
      status("Restored from local cache");
    }
  } catch {
    slot.protect();
    status(damaged===null ? "Cannot access the device save. Download before leaving." :
      "Could not reopen this save. The original is protected.",true);
    if (damaged!==null) {
      const get=document.getElementById("activity-original");
      get.hidden=false;
      get.onclick=()=>downloadActivity(id,damaged);
      const separate=document.getElementById("activity-separate");
      if (separate && openSeparate) {
        separate.hidden=false;
        separate.onclick=()=>{if (active()) openSeparate();};
      }
    }
  }
  async function forget() {
    if (!active() || stopped || clearing) return false;
    try {
      pending=null;
      dirty=false;
      if (writing) await writing;
      if (!slot.current()) throw conflict();
      slot.remove();
      delete el.dataset.recovered;
      status("Device save cleared");
      return true;
    } catch (error) {
      status(error.message,true);
      return false;
    }
  }
  async function prepareClearCache() {
    clearing=true;
    pending=null;
    dirty=false;
    if (writing) await writing.catch(()=>null);
  }
  function clearCacheSync(removed=true) {
    clearing=false;
    if (!removed) return;
    pending=null;
    dirty=false;
    slot.syncRemoved();
    delete el.dataset.recovered;
    status("Device save cleared");
  }
  return {save,flush,replace,reset,forget,prepareClearCache,clearCacheSync};
}
