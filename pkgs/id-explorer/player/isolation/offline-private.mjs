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
import { startOfflineProgress,syncNotices } from "./offline-progress.mjs";
import { prepareOfflineShell } from "./offline-home.mjs";
import { createOfflineLibrary } from "./offline-library.mjs";

const encode = value=>new TextEncoder().encode(JSON.stringify(value));
const hash = value=>digest(encode(value));
const verifyKey = bytes=>crypto.subtle.importKey("raw",new Uint8Array(bytes),"Ed25519",false,["verify"]);
class CachePolicyConflict extends Error {}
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

async function validate({ grant,proof },device,roots,live) {
  requireAccess(await crypto.subtle.verify("Ed25519",await verifyKey(roots.permit),
    new Uint8Array(proof),encode(grant)));
  const grouped = grant.schema==="id.offline-collection/v1";
  const items = grouped ? grant.items : [{ grant,title:live?.title }];
  requireAccess(Array.isArray(items) && items.length && (!grouped || !live || live.releases.length===items.length));
  const rows = new Map();
  let until = 0;
  for (const [index,item] of items.entries()) {
    const { schema,origin,owner,epoch,session,approval,issued,expires,plan,home,policy,admission } = item.grant;
    const data = grouped ? live?.releases[index] : live;
    requireAccess(schema==="id.offline-permit/v1" && origin===location.origin && owner===grant.owner &&
      home===roots.home && epoch===device.epoch && /^u-[0-9a-f]{64}$/.test(owner) &&
      owner!=="u-"+"0".repeat(64) && graphId(session) && graphId(approval) &&
      Number.isSafeInteger(issued) && issued<=Date.now() && Number.isSafeInteger(expires) && issued<expires &&
      session===items[0].grant.session && hash(policy)===hash(items[0].grant.policy) &&
      !rows.has(plan.id) && offlinePlan(plan).id===plan.id && (!live || admission===hash(data.record)));
    rows.set(plan.id,{ ...item,data });
    until = Math.max(until,expires);
  }
  device.bind(until);
  return { rows,grouped };
}

function releaseAccess({ grant,data },context) {
  const { device,grouped,permit,authority,issuer,decodeBrotli,createWorker } = context;
  const { signal,check } = device;
  const { owner,session,approval,plan,home,publisher,admission,expires } = grant;
  const { appId,buildSha256 } = plan.variant;
  const { binding,target } = plan.query.pin;
  const keys = [plan.boot,...plan.late];
  const auth = grouped ? { session,approval,installation:plan.id } : { session,approval };
  const ended = new AbortController();
  const releaseSignal = AbortSignal.any([signal,ended.signal]);
  let timer;
  function expire() {
    if (Date.now()>=expires) ended.abort();
    else if (!releaseSignal.aborted) timer = setTimeout(expire,Math.min(2147483647,expires-Date.now()));
  }
  releaseSignal.addEventListener("abort",()=>clearTimeout(timer),{ once:true });
  if (permit.withdrawn || permit.withdrawnApprovals?.includes(approval)) ended.abort();
  else expire();
  const permitted = ()=>!releaseSignal.aborted && Date.now()<expires && device.active();
  async function withdraw() {
    ended.abort();
    try { await devicePermit(device,null,{ owner,approval }); }
    catch { if (device.active()) device.invalidate(); }
  }
  async function status(id,abort=signal) {
    check();
    if (!keys.includes(id) || !permitted()) return "revoked";
    let response;
    try { response = await post(device,{ op:"status",...auth },abort); }
    catch {
      check();
      abort.throwIfAborted();
      return permitted() ? "unavailable":"revoked";
    }
    if (response.status===410) await withdraw();
    if (!permitted()) return "revoked";
    if (response.status===204) return "current";
    if (response.status===503) return "unavailable";
    return "not-held";
  }
  return {
    status,
    async progress(key,account,observe) {
      if (!grant.progress || !permitted()) return;
      return startOfflineProgress({ owner,account,key,plan,signal:releaseSignal,observe,
        async submit(edit,abort,enabled) {
          if (await status(plan.boot,abort)!=="current" || !permitted() || !enabled())
            throw Error("Permission unavailable");
          const result = await post(device,{ op:"progress",...auth,...edit },abort);
          if (result.status===410) await withdraw();
          return result;
        } });
    },
    pack(id) {
      requireAccess(keys.includes(id));
      if (!permitted()) throw Object.assign(Error("Offline permission expired"),{ code:"revoked" });
      return { decodeBrotli,plan:data?.plans[id],authorize:()=>permitted() ? "public":false,
        trust:{ actor:"release",role:"publisher",key:issuer },
        async request(members,abort=signal) {
          requireAccess(data && permitted());
          const result = await post(device,{ op:"pack",id,members,...auth },abort);
          if (result.status===410) await withdraw();
          requireAccess(permitted());
          return result;
        } };
    },
    host:{
      authority,home,releaseSignal,ceiling:()=>"public",createWorker,
      current:row=>permitted() && row.binding===binding && row.target===target,
      status:(app,sha,_,record)=>permitted() && app===appId && sha===buildSha256 &&
        hash(record)===admission ? "active":"revoked",
      catalog:{
        published:(app,actor,sha)=>permitted() && app===appId && actor===publisher && sha===buildSha256,
        watchPublication:()=>()=>{},
      },
      resolve:query=>query.pin?.binding===binding ? data?.binding : null,
      admission:id=>id===data?.artifact ?
        { record:data.record,signature:new Uint8Array(data.signature) } : null,
      read:id=>id===target && data ? { file:data.manifest.file,bytes:new Uint8Array(data.manifest.bytes) } : null,
    },
  };
}

async function runtime({ signal:parent,decodeBrotli,createWorker,roots },reader) {
  const device = deviceSession(parent);
  const { signal,check } = device;
  try {
    let live,stored;
    if (reader) {
      const response = await post(device,{ op:"catalog" },signal);
      if (response.status===409 && response.headers.get("x-id-offline-conflict")==="cache-policy")
        throw new CachePolicyConflict("Offline cache policies conflict");
      if (response.status===410) await devicePermit(device,null,{ owner:reader });
      requireAccess(response.ok);
      live = await response.json();
      requireAccess(live.grant.owner===reader);
    } else stored = await devicePermit(device);
    const { rows,grouped } = await validate(live??stored.permit,device,roots,live);
    if (live) stored = await devicePermit(device,{ grant:live.grant,proof:live.proof });
    const { permit } = stored;
    const { owner,scope,selections } = permit.grant;
    const authority = await verifyKey(roots.admission);
    const issuer = await verifyKey(roots.issuer);
    const account = ()=>device.active() ? owner : null;
    const policy = resolveCachePolicy(rows.values().next().value.grant.policy);
    const members = new Map(), keys = new Set();
    const notices = syncNotices();
    for (const [id,row] of rows) {
      const access = releaseAccess(row,{ device,grouped,permit,authority,issuer,decodeBrotli,createWorker });
      members.set(id,access);
      const { boot,late } = row.grant.plan;
      for (const key of [boot,...late]) keys.add(key);
      if (!live) requireAccess(await access.status(boot)!=="not-held");
      try { access.session = await access.progress(stored.key,account,result=>notices.observe(id,result)); }
      catch { notices.observe(id,{ state:"blocked" }); }
    }
    check();
    const cache = createBootCache({ owner,account,policy,key:stored.key,objects:browserObjects(),
      deviceBytes:roots.deviceBytes,upstream:roots.home,signal,expectedVersion:()=>policy.version,
      statusByInstallation:grouped,status:(key,abort,id)=>members.get(id).status(key,abort),
      allowPin:id=>keys.has(id) && device.active(),
      requireFresh:()=>policy.settings.allowStale!==true });
    function matching(row) {
      return [...rows.values()].map(item=>item.grant.plan).filter(({ variant })=>
        variant.appId===row.id && variant.buildSha256===row.sha256);
    }
    return {
      owner,signal,account,cache,keepHistory:!!live,
      authorized:row=>device.active() && rows.has(row.id),
      forInstallation:id=>members.get(id),
      progressFor:id=>members.get(id)?.session?.(),
      watchSync:notices.attach,
      forListing(row) {
        const found = matching(row).filter(plan=>!row.version || row.version===plan.query.version);
        return found.length===1 ? found[0].id : null;
      },
      bookmarkQuery(row) {
        const found = matching(row), query = found[0]?.query;
        return found.every(plan=>plan.query.namespace===query.namespace && plan.query.name===query.name) ? query : null;
      },
      lookup(id) {
        const item = rows.get(id);
        return live && item ? { ...item.grant.plan,title:item.title } : null;
      },
      setLimit:rows.size,
      selection:live && grouped ? kind=>{
        const ids = selections[kind];
        return ids && { kind,scope,count:ids.length,ids };
      } : undefined,
      watchAccess(wake) {
        const timer = setInterval(()=>{
          if (device.active() && !document.hidden && navigator.onLine) wake().catch(()=>{});
        },roots.checkMs);
        document.addEventListener("visibilitychange",()=>{
          if (!document.hidden && device.active()) wake().catch(()=>{});
        },{ signal });
        return ()=>clearInterval(timer);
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
  } catch (error) {
    controller.abort();
    const conflict = error instanceof CachePolicyConflict;
    let notice = document.querySelector("[data-offline-status]");
    if (conflict && !notice) {
      notice = document.createElement("aside");
      notice.setAttribute("data-offline-status","");
      notice.setAttribute("role","status");
      document.body.prepend(notice);
    }
    if (notice) notice.textContent = conflict ?
      "Offline setup paused. Apps in this catalog have conflicting cache policies. Ask the host to separate the affected apps into different catalogs, then reload." :
      "Offline setup unavailable. Check this account or reconnect.";
  }
}
