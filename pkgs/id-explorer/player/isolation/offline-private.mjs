// A signed-in top-level host can mount the same library in Store or
// Super. Only public trust roots ship in the static shell.
import { browserObjects } from "../graph-read.mjs";
import { createBootCache } from "../../graph/boot-cache.mjs";
import { resolveCachePolicy } from "../../graph/cache-policy.mjs";
import { createBrotliDecoder } from "../../graph/brotli-decoder.mjs";
import { digest } from "../../graph/pack.mjs";
import { graphId } from "../../graph/read-pull.mjs";
import { offlinePlan } from "../../src/offline-install.mjs";
import { devicePermit,deviceSession } from "./offline-device.mjs";
import { prepareOfflineShell } from "./offline-home.mjs";
import { createOfflineLibrary } from "./offline-library.mjs";

const encode = value=>new TextEncoder().encode(JSON.stringify(value));
const hash = value=>digest(encode(value));
const verifyKey = bytes=>crypto.subtle.importKey("raw",new Uint8Array(bytes),"Ed25519",false,["verify"]);
const requireAccess = ok=>{ if (!ok) throw Error("Offline permission unavailable"); };

async function post(device,body,signal) {
  device.check();
  const response = await fetch("/private-install/",{ method:"POST",credentials:"same-origin",
    mode:"same-origin",redirect:"manual",cache:"no-store",referrerPolicy:"same-origin",
    signal:AbortSignal.any([device.signal,signal,AbortSignal.timeout(10000)]),
    headers:{ "content-type":"application/json" },body:JSON.stringify({ ...body,epoch:device.epoch }) });
  device.check();
  if ([401,403].includes(response.status)) {
    device.invalidate();
    throw Error("Session changed");
  }
  return response;
}

async function validate({ grant,proof },device,roots) {
  requireAccess(await crypto.subtle.verify("Ed25519",await verifyKey(roots.permit),
    new Uint8Array(proof),encode(grant)));
  const { schema,origin,owner,epoch,session,approval,issued,expires,plan,home } = grant;
  requireAccess(schema==="id.offline-permit/v1" && origin===location.origin &&
    home===roots.home && epoch===device.epoch && /^u-[0-9a-f]{64}$/.test(owner) &&
    owner!=="u-"+"0".repeat(64) && graphId(session) && graphId(approval) &&
    Number.isSafeInteger(issued) && issued<=Date.now() && Date.now()<expires &&
    offlinePlan(plan).id===plan.id);
  device.bind(expires);
}

async function runtime({ signal:parent,decodeBrotli,createWorker,roots },reader) {
  const device = deviceSession(parent);
  const { signal,check } = device;
  try {
    let live,stored;
    if (reader) {
      const response = await post(device,{ op:"catalog" },signal);
      if (response.status===410) await devicePermit(device,null,{ owner:reader });
      requireAccess(response.ok);
      live = await response.json();
      const { grant,proof } = live;
      await validate({ grant,proof },device,roots);
      requireAccess(grant.owner===reader && grant.admission===hash(live.record));
      stored = await devicePermit(device,{ grant,proof });
    } else {
      stored = await devicePermit(device);
      await validate(stored.permit,device,roots);
    }

    const { grant } = stored.permit;
    const { owner,session,approval,plan,home,publisher,admission } = grant;
    const { appId,buildSha256 } = plan.variant;
    const { binding,target } = plan.query.pin;
    const keys = [plan.boot,...plan.late];
    const authority = await verifyKey(roots.admission);
    const issuer = await verifyKey(roots.issuer);
    const account = ()=>device.active() ? owner : null;
    const policy = resolveCachePolicy(grant.policy);
    let withdrawn = stored.permit.withdrawn===true;
    async function withdraw() {
      withdrawn = true;
      try { await devicePermit(device,null,{ owner,approval }); }
      catch { if (device.active()) device.invalidate(); }
    }
    async function status(id,abort=signal) {
      check();
      if (!keys.includes(id)) return "revoked";
      let response;
      try { response = await post(device,{ op:"status",session,approval },abort); }
      catch {
        check();
        abort.throwIfAborted();
        return withdrawn ? "revoked":"unavailable";
      }
      if (!withdrawn && response.status===410) await withdraw();
      if (withdrawn) return "revoked";
      if (response.status===204) return "current";
      if (response.status===503) return "unavailable";
      return "not-held";
    }
    if (!live) requireAccess(await status(plan.boot)!=="not-held");
    check();
    const cache = createBootCache({ owner,account,policy,key:stored.key,objects:browserObjects(),
      deviceBytes:roots.deviceBytes,upstream:home,signal,status,expectedVersion:()=>policy.version,
      allowPin:id=>keys.includes(id) && device.active(),
      requireFresh:()=>policy.settings.allowStale!==true });
    const permitted = ()=>!withdrawn && device.active();
    return {
      owner,signal,account,cache,keepHistory:!!live,
      authorized:row=>device.active() && row.id===plan.id,
      forListing:row=>row.id===appId && row.sha256===buildSha256 &&
        (!row.version || row.version===plan.query.version) ? plan.id : null,
      // An updated Store label cannot promote this single-release permit.
      // It can still identify a previously opened copy of these exact bytes.
      bookmarkQuery:row=>row.id===appId && row.sha256===buildSha256 ? plan.query : null,
      lookup:id=>live && id===plan.id ? { ...plan,title:live.title } : null,
      watchAccess(wake) {
        const timer = setInterval(()=>{
          if (device.active() && !document.hidden && navigator.onLine) wake().catch(()=>{});
        },roots.checkMs);
        document.addEventListener("visibilitychange",()=>{
          if (!document.hidden && device.active()) wake().catch(()=>{});
        },{ signal });
        return ()=>clearInterval(timer);
      },
      pack(id) {
        requireAccess(keys.includes(id));
        return { decodeBrotli,plan:live?.plans[id],authorize:()=>device.active() ? "public":false,
          trust:{ actor:"release",role:"publisher",key:issuer },
          async request(members,abort=signal) {
            requireAccess(live && permitted());
            const result = await post(device,{ op:"pack",id,members,session,approval },abort);
            if (result.status===410) await withdraw();
            requireAccess(permitted());
            return result;
          } };
      },
      host:{
        authority,home,releaseSignal:signal,ceiling:()=>"public",createWorker,
        current:row=>permitted() && row.binding===binding && row.target===target,
        status:(app,sha,_,record)=>permitted() && app===appId && sha===buildSha256 &&
          hash(record)===admission ? "active":"revoked",
        catalog:{
          published:(app,actor,sha)=>permitted() && app===appId && actor===publisher && sha===buildSha256,
          // monitorOfflineAccess owns the foreground and reconnect checks.
          watchPublication:()=>()=>{},
        },
        resolve:query=>query.pin?.binding===binding ? live?.binding : null,
        admission:id=>id===live?.artifact ?
          { record:live.record,signature:new Uint8Array(live.signature) } : null,
        read:id=>id===target && live ? { file:live.manifest.file,bytes:new Uint8Array(live.manifest.bytes) } : null,
      },
    };
  } catch (error) {
    device.close();
    throw error;
  }
}

export const unlock = options=>runtime(options);

export async function connectPrivateOffline({ owner,signal,roots,decoderPin }) {
  requireAccess(owner && document.body.hasAttribute("data-private-offline"));
  await prepareOfflineShell(new URL("/private-offline/",location.origin).href);
  const response = await fetch("/private-offline/decoder.wasm",{ signal,credentials:"omit",redirect:"error" });
  const decodeBrotli = await createBrotliDecoder(new Uint8Array(await response.arrayBuffer()),decoderPin);
  const createWorker = ()=>new Worker("/private-offline/worker.mjs",{ type:"module" });
  return createOfflineLibrary(await runtime({ signal,roots,decodeBrotli,createWorker },owner));
}

export async function mountPrivateOffline(options) {
  if (!isSecureContext || window!==top || !document.body.hasAttribute("data-private-offline")) return;
  const store = location.pathname==="/try/store/";
  if (!store && location.pathname!=="/try/super/") return;
  const controller = new AbortController();
  const { signal } = controller;
  addEventListener("pagehide",()=>controller.abort(),{ once:true });
  try {
    const response = await fetch("/try/player/profile",{ signal,cache:"no-store",mode:"same-origin",
      credentials:"same-origin",redirect:"error" });
    requireAccess(response.ok);
    const { id:owner } = await response.json();
    if (!owner) return;
    const attach = store ? (await import("/try/store/store.mjs")).attachOfflineStore :
      (await import("/try/super/main.mjs")).attachOfflineSuper;
    const library = await connectPrivateOffline({ ...options,owner,signal });
    attach(library);
    const notice = document.querySelector("[data-offline-status]");
    if (notice) {
      const link = document.createElement("a");
      link.href = "/private-offline/";
      link.textContent = "Open offline library";
      notice.replaceChildren(link);
      library.signal.addEventListener("abort",()=>notice.replaceChildren(),{ once:true });
    }
  } catch {
    controller.abort();
    const notice = document.querySelector("[data-offline-status]");
    if (notice) notice.textContent = "Offline setup unavailable. Check this account or reconnect.";
  }
}
