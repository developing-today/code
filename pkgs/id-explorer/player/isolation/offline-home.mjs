// A trusted top-level client supplies account unlock. Nothing in the
// static shell, service worker or query string identifies a user.
import { createOfflineLibrary } from "./offline-library.mjs";
import { useOfflineHistory } from "../../src/offline-history.mjs";
import { createBrotliDecoder } from "../../graph/brotli-decoder.mjs";

export function startOfflineHome(unlock,decoderPin) {
  if (globalThis!==globalThis.top || !location.pathname.endsWith("/private-offline/") ||
      location.search || location.hash || !isSecureContext) throw Error("Private host required");
  const status = document.getElementById("status");
  const button = document.getElementById("unlock");
  const lock = document.getElementById("lock");
  const shelf = document.getElementById("library");
  const shell = document.getElementById("shell");
  let attempt, close;

  function clear() {
    const previous = attempt;
    attempt = undefined;
    previous?.abort();
    close?.();
    close = undefined;
    shelf.replaceChildren();
    button.disabled = false;
    button.hidden = false;
    lock.hidden = true;
    status.textContent = "Locked. Unlock this device’s account to see its offline copies.";
  }
  clear();
  globalThis.addEventListener("pagehide",clear);
  lock.onclick = event=>{ if (event.isTrusted) clear(); };
  button.onclick = async event=>{
    if (!event.isTrusted || attempt) return;
    const active = attempt = new AbortController();
    button.disabled = true;
    lock.hidden = false;
    status.textContent = "Checking your account…";
    try {
      const signal = active.signal;
      const bytes = await (await fetch("./decoder.wasm",{ credentials:"omit",redirect:"error",signal })).arrayBuffer();
      const decodeBrotli = await createBrotliDecoder(new Uint8Array(bytes),decoderPin);
      signal.throwIfAborted();
      const runtime = await unlock({ signal,decodeBrotli,
        createWorker:()=>new Worker(new URL("./worker.mjs",import.meta.url),{ type:"module" }) });
      signal.throwIfAborted();
      runtime.signal.throwIfAborted();
      const lifetime = AbortSignal.any([signal,runtime.signal]);
      const library = createOfflineLibrary(useOfflineHistory({ ...runtime,signal:lifetime }));
      runtime.signal.addEventListener("abort",clear,{ once:true,signal });
      close = library.shelf(shelf);
      button.hidden = true;
      status.textContent = "Unlocked on this device.";
    } catch {
      if (attempt!==active) return;
      clear();
      status.textContent = "Cannot unlock offline apps. Check your account or reconnect.";
    }
  };
  // An already active worker can serve a disconnected startup. Never wait
  // for a new registration or an online update before offering unlock.
  prepareOfflineShell(location.href).then(()=>{
    shell.textContent = "Offline shell installed. Each app requires its own verified copy.";
  }).catch(()=>{ shell.textContent = "Shell unavailable. Reconnect to prepare this page for offline use."; });
}

// Store prepares the shell before offering installation, so a user need
// not visit the offline page while online to bootstrap its service worker.
export async function prepareOfflineShell(scope) {
  const worker = navigator.serviceWorker;
  const existing = await worker.getRegistration(scope);
  const script = new URL("./sw.mjs",scope).href;
  if (existing?.active && existing.scope===scope && existing.active.scriptURL===script) return;
  const registration = await worker.register(script,{ type:"module",scope,updateViaCache:"none" });
  const pending = registration.installing;
  if (pending) await new Promise((resolve,reject)=>{
    const changed = ()=>{
      if (pending.state==="activated") resolve();
      if (pending.state==="redundant") reject(Error("Shell install failed"));
    };
    pending.addEventListener("statechange",changed);
    changed();
  });
  if (registration.scope!==scope || registration.active?.scriptURL!==script) throw Error("Shell install failed");
}
