// A foreground wake is a reason to ask the trusted host again. Neither
// the event nor its payload is evidence of availability or withdrawal.
import { installedBootIds } from "../graph/boot-cache.mjs";
import { offlineInstallation } from "./offline-install.mjs";

export function monitorOfflineAccess(runtime) {
  const { cache,account,owner,signal } = runtime;
  const listeners = new Map();
  let requested = false, running;
  const active = ()=>!signal.aborted && account()===owner;

  function watch(id,notify,lifetime) {
    if (!active() || lifetime.aborted) return;
    if (!listeners.has(id)) listeners.set(id,new Set());
    const set = listeners.get(id);
    set.add(notify);
    lifetime.addEventListener("abort",()=>{
      set.delete(notify);
      if (!set.size) listeners.delete(id);
    },{ once:true });
  }

  function publish(id,outcome) {
    const snapshot = Object.freeze(outcome);
    for (const notify of [...(listeners.get(id)??[])]) {
      if (!active()) return;
      try { notify(snapshot); } catch { /* An inactive panel cannot stop the rest of a scan. */ }
    }
  }

  async function scan() {
    try {
      let checked = 0, blocked = 0;
      while (active() && requested) {
        requested = false;
        let installed;
        try { installed = new Set(await installedBootIds(cache)); }
        catch (error) {
          if (active()) for (const id of [...listeners.keys()]) {
            publish(id,{ error:error?.code??"cache-unavailable" });
            blocked++;
          }
          // Only a new wake received during this pass can set requested.
          // Honor it even if the first read failed. Never retry on our own.
          continue;
        }
        // Visible releases come first. Each other installed copy must also
        // learn a denial even when no detail panel for it is open.
        const first = [...listeners.keys()].filter(id=>installed.has(id));
        for (const id of new Set([...first,...installed])) {
          if (!active()) break;
          let result;
          try {
            const control = await offlineInstallation(id,runtime);
            result = await control.revalidate();
          } catch (error) { result = { error:error?.code??"access-unknown" }; }
          if (!active()) break;
          checked++;
          if (result.error) blocked++;
          publish(id,result);
        }
      }
      return Object.freeze({ checked,blocked });
    } finally {
      // A wake in the next microtask must start a new pass rather than
      // join a completed promise.
      running = undefined;
    }
  }

  function revalidate() {
    requested = true;
    if (!running) running = Promise.resolve().then(scan);
    return running;
  }
  function wake() { revalidate().catch(()=>{}); }
  const unwatch = runtime.watchAccess?.(revalidate,signal);
  if (typeof unwatch==="function") signal.addEventListener("abort",unwatch,{ once:true });
  globalThis.addEventListener?.("online",wake,{ signal });
  globalThis.addEventListener?.("pageshow",event=>{ if (event.persisted) wake(); },{ signal });
  signal.addEventListener("abort",()=>listeners.clear(),{ once:true });
  if (globalThis.document && globalThis.navigator?.onLine===true) wake();
  return Object.freeze({ watch,revalidate });
}
