// Optional private host boundary for provisioned, publicly classified
// releases. No route, credential or grant comes from a listing.
import { resolveCachePolicy } from "../graph/cache-policy.mjs";
import { checkBundleSet } from "../graph/bundle.mjs";
import { serveBootPack } from "../graph/boot.mjs";
import { descriptor,digest } from "../graph/pack.mjs";
import { graphId } from "../graph/read-pull.mjs";
import { validProgress,maxBytes } from "../player/saves.mjs";
import { admit } from "../player/isolation/sandbox.mjs";
import { readBoundedJson } from "./bounded-body.mjs";
import { releaseManifest,releaseNames } from "./named-release.mjs";
import { NamespaceDelegates } from "./namespace-delegates.mjs";
import { offlinePlan } from "./offline-install.mjs";
import { storeCatalog } from "./store.mjs";
import { TakedownPolicy } from "./takedown-policy.mjs";

const encode = value=>new TextEncoder().encode(JSON.stringify(value));
const hash = value=>digest(encode(value));
const headers = { "cache-control":"private, no-store","x-content-type-options":"nosniff",
  "cross-origin-resource-policy":"same-origin" };
const refuse = status=>new Response(null,{ status,headers });
const requireAccess = allowed=>{
  if (!allowed) throw Object.assign(Error("offline-denied"),{ code:"offline-denied" });
};
function available(value) {
  if (value==="unavailable" || value?.status==="unavailable") throw Error("Temporarily unavailable");
  return value;
}
const denied = error=>["offline-denied","revoked","forbidden","admission","privileges",
  "capability","library","review"].includes(error?.code);
const fields = (body,keys)=>body && typeof body==="object" && !Array.isArray(body) &&
  Object.keys(body).length===keys.length && keys.every(key=>Object.hasOwn(body,key));

// The wire bundle is an object in its own right, including when the
// verified response is a newly assembled subset of a larger plan.
function includeBundle(delivery,hash,size) {
  requireAccess(graphId(hash) && Number.isSafeInteger(size) && size>0);
  delivery.include(hash,descriptor({ format:"bytes",hash,kind:"file",label:"id.bundle/v1",size,sources:[] }));
}

// Supply separate durable private storage. A lost reply is replayable only
// for the same proposed revision. Newer edits and other accounts are untouched.
export function privateProgressCommit(storage) {
  const { sql } = storage;
  sql.exec(`CREATE TABLE IF NOT EXISTS offline_progress (
    owner TEXT, installation TEXT, head TEXT NOT NULL, payload TEXT NOT NULL,
    PRIMARY KEY(owner,installation))`);
  return ({ owner,installation,head,base,payload },signal)=>storage.transactionSync(()=>{
    signal.throwIfAborted();
    const [row] = sql.exec("SELECT head FROM offline_progress WHERE owner=? AND installation=?",
      owner,installation).toArray();
    const current = row?.head??null;
    if (current===head) return { ok:true,head };
    if (current!==base) return { ok:false,head:current };
    sql.exec("INSERT OR REPLACE INTO offline_progress VALUES (?,?,?,?)",owner,installation,head,payload);
    return { ok:true,head };
  });
}

export function privateOfflineService({ storage,accounts,home,authority,signingKey,archive,policy,entry,collection,pack,commitProgress }) {
  const catalog = storeCatalog(storage);
  const delegates = new NamespaceDelegates(accounts.namespaces,{});
  const local = new TakedownPolicy(accounts.namespaces);
  const provisions = new Map();
  const grouped = collection!==undefined;
  const entries = grouped ? collection.entries : [entry];
  requireAccess(Array.isArray(entries) && entries.length && (!grouped || entry===undefined));
  for (const row of entries) {
    const plan = offlinePlan(row);
    requireAccess(plan.id===row.id && !provisions.has(plan.id) &&
      typeof row.title==="string" && row.title.length<=160);
    provisions.set(plan.id,{ plan,title:row.title });
  }
  let scope, sets;
  if (grouped) {
    scope = collection.scope;
    requireAccess(typeof scope==="string" && scope.trim() && scope.length<=160);
    sets = { complete:[...provisions.keys()] };
    for (const kind of ["recommended","popular"]) {
      const ids = collection[kind];
      requireAccess(Array.isArray(ids) && ids.length && new Set(ids).size===ids.length &&
        ids.every(id=>provisions.has(id)));
      sets[kind] = [...ids];
    }
  }

  async function confirmCatalog(rows,stillCurrent,reply) {
    for (const row of rows) if (!await row.confirm()) return refuse(410);
    if (!await stillCurrent()) return refuse(401);
    if (!rows.every(row=>row.current())) return refuse(410);
    return reply();
  }

  async function catalogResponse(rows,stillCurrent) {
    const items = rows.map(({ grant,title })=>({ grant,title }));
    let result;
    if (grouped) {
      const { owner,session,policy } = items[0].grant;
      // One encrypted inventory has one policy. Never inherit a more
      // permissive member's settings, or silently shorten a ranked set.
      if (!items.every(({ grant })=>grant.owner===owner && grant.session===session)) return refuse(503);
      if (!items.every(({ grant })=>hash(grant.policy)===hash(policy))) {
        // Even the conflict signal is private. Disclose no member details.
        return confirmCatalog(rows,stillCurrent,()=>new Response(null,
          { status:409,headers:{ ...headers,"x-id-offline-conflict":"cache-policy" } }));
      }
      const available = new Set(items.map(({ grant })=>grant.plan.id));
      const selections = Object.fromEntries(Object.entries(sets).map(([kind,ids])=>
        [kind,ids.every(id=>available.has(id)) ? ids : null]));
      result = { grant:{ schema:"id.offline-collection/v1",owner,scope,selections,items },
        releases:rows.map(row=>row.release) };
    } else result = { ...items[0],...rows[0].release };
    const proof = await crypto.subtle.sign("Ed25519",signingKey,encode(result.grant));
    const payload = encode({ ...result,proof:[...new Uint8Array(proof)] });
    if (payload.length>2<<20) return refuse(503);
    return confirmCatalog(rows,stillCurrent,()=>new Response(payload,
      { headers:{ ...headers,"content-type":"application/json" } }));
  }

  return async request=>{
    const url = new URL(request.url);
    if (request.method!=="POST" || url.pathname!=="/private-install/" || url.search ||
        request.headers.get("origin")!==url.origin ||
        request.headers.get("content-type")?.split(";")[0]!=="application/json") return refuse(403);
    let body;
    try { body = await readBoundedJson(request,commitProgress ? 2*maxBytes+1024 : 96<<10); } catch { return refuse(400); }
    const { op,epoch,session,approval } = body??{};
    const common = ["op","epoch","session","approval"];
    if (grouped && op!=="catalog") {
      if (!graphId(body?.installation)) return refuse(400);
      common.push("installation");
    }
    if (typeof epoch!=="string" || !/^[0-9a-f-]{36}$/.test(epoch) ||
        !(op==="catalog" ? fields(body,["op","epoch"]) :
          graphId(session) && graphId(approval) &&
          (op==="status" ? fields(body,common) :
            op==="progress" ? fields(body,[...common,"job","base","payload"]) &&
              typeof body.job==="string" && /^[0-9a-f-]{36}$/.test(body.job) &&
              (body.base===null || graphId(body.base)) && typeof body.payload==="string" :
            op==="pack" && fields(body,[...common,"id","members"]) &&
            graphId(body.id) && Array.isArray(body.members) && body.members.length>0 &&
            body.members.length<=1000 && body.members.every(graphId)))) return refuse(400);
    const signal = request.signal;
    let who;
    try { who = await accounts.sessionInfo(request); } catch { return refuse(503); }
    if (!who || who.expires<=Date.now()) return refuse(401);
    // This fingerprint only detects a session change. It cannot be used
    // in place of the original HttpOnly cookie, even to check status.
    const identity = row=>hash(["id.offline-session/v1",url.origin,epoch,row.id,row.root,row.sessionHash,row.expires]);
    const identityPin = identity(who);
    if (op!=="catalog" && session!==identityPin) return refuse(401);
    const reader = who.id;
    const names = releaseNames(delegates,{ home,ceiling:()=>"public",
      eligible:(ns,name)=>policy.eligible(reader,ns,name) });
    async function stillCurrent() {
      const last = await accounts.sessionInfo(request);
      return last && identity(last)===identityPin;
    }
    async function serve({ plan,title }) {
      const { appId:app,buildSha256:sha } = plan.variant;
      const ids = [plan.boot,...plan.late];
      if (op==="pack" && !ids.includes(body.id)) return refuse(400);
      const revision = catalog.publicationRevision(app);
      const access = ()=>available(policy.access(reader,plan.id));
      const { binding,target } = plan.query.pin;
      const projection = { ...plan.query,binding,target };
      const delivery = local.watchDelivery(projection);
      delivery.include(plan.id);
      let release,revisionPin,permit;
      function current() {
        const now = Date.now();
        const rule = access();
        return !signal.aborted && who.expires>now && release.expires>now &&
          rule?.expires>now && hash(rule)===hash(permit) &&
          names.current(projection) && catalog.published(app,release.publisher,sha,revision) && delivery.current();
      }

      permit = structuredClone(access());
      // A missing policy or a changed catalog revision is not a network miss.
      if (!permit?.policy || !Number.isSafeInteger(permit?.expires) || permit.expires<=Date.now() ||
          !names.current(projection) || !delivery.current()) return refuse(410);
      const manifest = available(await archive.read(reader,target,signal));
      requireAccess(manifest?.bytes instanceof Uint8Array && manifest.bytes.length<=65536);
      const content = JSON.parse(new TextDecoder().decode(manifest.bytes));
      const { artifact } = content;
      requireAccess(content.app===app && content.buildSha256===sha && content.boot===plan.boot &&
        content.variantHash===plan.variant.variantHash && graphId(artifact));
      const packet = available(await archive.admission(reader,artifact,signal));
      if (!packet) return refuse(410);
      const { record,signature } = packet;
      requireAccess(typeof record==="string" && record.length<=65536);
      release = JSON.parse(record);
      const progress = permit.progress===true && typeof commitProgress==="function";
      revisionPin = hash([plan.id,revision,record,permit,...(progress ? ["private-progress/v1"] : [])]);
      if ((op!=="catalog" && approval!==revisionPin) || !current()) return refuse(410);
      requireAccess(["reviewed","first-party"].includes(release.route) &&
        release.priv.noAdditional && !release.priv.askedFor.length && !release.priv.canAskFor.length &&
        !release.libraries.length);
      const canonical = releaseManifest({ ...content,record });
      requireAccess(canonical.id===target && digest(manifest.bytes)===canonical.file.hash);
      delivery.include(canonical.file.hash,artifact,...content.demos);
      const status = async()=>available(await archive.status(reader,app,sha,signal,record));
      await admit({ record,signature },{ authority,status },signal);
      if (!current()) return refuse(410);
      const confirm = async()=>current() &&
        available(await archive.admission(reader,artifact,signal))?.record===record && await status()==="active";
      let response;
      // A change to even a late dependency ends the whole permission.
      // A status check only needs plans and current clearance.
      const plans = {};
      for (const key of ids) {
        const source = available(await pack(reader,key,signal,false));
        const row = structuredClone(source?.plan);
        if (source?.scope!==undefined || !row?.rows?.length || row.rows.length>1000 ||
            hash(["id.boot/v1",row])!==key || row.target!=="web") return refuse(410);
        await checkBundleSet(row.rows,{ authorize:source.authorize,signal });
        delivery.include(key);
        includeBundle(delivery,row.hash,row.wireBytes);
        for (const { object,file } of row.rows) delivery.include(object,file.hash);
        plans[key] = row;
      }
      if (!current()) return refuse(410);
      if (op==="catalog") {
        const { id,signed,receipt,chain } = names.resolve(plan.query);
        const policy = resolveCachePolicy(permit.policy).preferences;
        const grant = { schema:"id.offline-permit/v1",origin:url.origin,epoch,owner:reader,
          session:identityPin,approval:revisionPin,issued:Date.now(),
          expires:Math.min(permit.expires,who.expires,release.expires),home,plan,
          publisher:release.publisher,admission:hash(record),policy,...(progress && { progress:true }) };
        return { grant,title,current,confirm,release:{ plans,binding:{ id,signed,receipt,chain },artifact,
          manifest:{ file:canonical.file,bytes:[...canonical.bytes] },record,signature:[...signature] } };
      } else if (op==="progress") {
        if (!progress) return refuse(403);
        const { job,base,payload } = body;
        if (!validProgress(app,payload) || Object.keys(JSON.parse(payload)).length!==1) return refuse(400);
        // The host supplies a private atomic compare-and-swap store. Bind
        // each proposed revision to this owner, installation and exact edit.
        const head = hash(["id.offline-progress/v1",reader,plan.id,job,base,payload]);
        if (!await confirm()) return refuse(410);
        if (!await stillCurrent()) return refuse(401);
        if (!current()) return refuse(410);
        const result = await commitProgress({ owner:reader,installation:plan.id,job,base,head,payload },signal);
        if (result?.ok===false && graphId(result.head) && result.head!==base)
          response = Response.json({ head:result.head },{ status:409,headers });
        else if (result?.ok===true && result.head===head)
          response = Response.json({ head },{ headers });
        else return refuse(503);
      } else if (op==="pack") {
        const source = available(await pack(reader,body.id,signal,true));
        requireAccess(source.scope===undefined);
        if (body.members.some(id=>!source.plan.rows.some(row=>row.object===id)) ||
            new Set(body.members).size!==body.members.length) return refuse(400);
        const sent = await serveBootPack(body.members,{ ...source,signal,id:body.id,variant:plan.variant });
        includeBundle(delivery,sent.headers.get("x-id-bundle-hash"),Number(sent.headers.get("content-length")));
        const out = new Headers(headers);
        for (const key of ["content-length","content-type","x-id-bundle-receipt","x-id-bundle-hash"])
          if (sent.headers.has(key)) out.set(key,sent.headers.get(key));
        response = new Response(sent.body,{ status:sent.status,headers:out });
      } else response = new Response(null,{ status:204,headers });
      // The archive, catalog and account can change during transfer.
      if (!await confirm()) return refuse(410);
      if (!await stillCurrent()) return refuse(401);
      if (!current()) return refuse(410);
      return response;
    }

    try {
      if (op!=="catalog") {
        const selected = grouped ? provisions.get(body.installation) : provisions.values().next().value;
        return selected ? await serve(selected) : refuse(410);
      }
      const rows = [];
      for (const provision of provisions.values()) {
        let row;
        try { row = await serve(provision); }
        catch (error) {
          if (grouped && denied(error)) continue;
          throw error;
        }
        if (row instanceof Response) {
          if (grouped && row.status===410) continue;
          return row;
        }
        rows.push(row);
      }
      return rows.length ? await catalogResponse(rows,stillCurrent) : refuse(410);
    } catch (error) {
      return refuse(denied(error) ? 410 : 503);
    }
  };
}
