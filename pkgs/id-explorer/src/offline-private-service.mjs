// Optional private host boundary. One provisioned, publicly classified
// release per scope. No route, credential or grant comes from a listing.
import { resolveCachePolicy } from "../graph/cache-policy.mjs";
import { checkBundleSet } from "../graph/bundle.mjs";
import { serveBootPack } from "../graph/boot.mjs";
import { descriptor,digest } from "../graph/pack.mjs";
import { graphId } from "../graph/read-pull.mjs";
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
const fields = (body,keys)=>body && typeof body==="object" && !Array.isArray(body) &&
  Object.keys(body).length===keys.length && keys.every(key=>Object.hasOwn(body,key));

// The wire bundle is an object in its own right, including when the
// verified response is a newly assembled subset of a larger plan.
function includeBundle(delivery,hash,size) {
  requireAccess(graphId(hash) && Number.isSafeInteger(size) && size>0);
  delivery.include(hash,descriptor({ format:"bytes",hash,kind:"file",label:"id.bundle/v1",size,sources:[] }));
}

export function privateOfflineService({ storage,accounts,home,authority,signingKey,archive,policy,entry,pack }) {
  const catalog = storeCatalog(storage);
  const delegates = new NamespaceDelegates(accounts.namespaces,{});
  const local = new TakedownPolicy(accounts.namespaces);
  const plan = offlinePlan(entry);
  const { appId:app,buildSha256:sha } = plan.variant;
  const ids = [plan.boot,...plan.late];
  requireAccess(plan.id===entry.id && typeof entry.title==="string" && entry.title.length<=160);
  const title = entry.title;

  return async request=>{
    const url = new URL(request.url);
    if (request.method!=="POST" || url.pathname!=="/private-install/" || url.search ||
        request.headers.get("origin")!==url.origin ||
        request.headers.get("content-type")?.split(";")[0]!=="application/json") return refuse(403);
    let body;
    try { body = await readBoundedJson(request,96<<10); } catch { return refuse(400); }
    const { op,epoch,session,approval } = body??{};
    const common = ["op","epoch","session","approval"];
    if (typeof epoch!=="string" || !/^[0-9a-f-]{36}$/.test(epoch) ||
        !(op==="catalog" ? fields(body,["op","epoch"]) :
          graphId(session) && graphId(approval) &&
          (op==="status" ? fields(body,common) : op==="pack" && fields(body,[...common,"id","members"]) &&
            ids.includes(body.id) && Array.isArray(body.members) && body.members.length>0 &&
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

    try {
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
      revisionPin = hash([plan.id,revision,record,permit]);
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
          publisher:release.publisher,admission:hash(record),policy };
        const proof = await crypto.subtle.sign("Ed25519",signingKey,encode(grant));
        const payload = encode({ grant,proof:[...new Uint8Array(proof)],title,plans,
          binding:{ id,signed,receipt,chain },artifact,
          manifest:{ file:canonical.file,bytes:[...canonical.bytes] },record,signature:[...signature] });
        requireAccess(payload.length<=2<<20);
        response = new Response(payload,{ headers:{ ...headers,"content-type":"application/json" } });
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
      if (!current() || available(await archive.admission(reader,artifact,signal))?.record!==record ||
          await status()!=="active") return refuse(410);
      const last = await accounts.sessionInfo(request);
      if (!last || identity(last)!==identityPin) return refuse(401);
      if (!current()) return refuse(410);
      return response;
    } catch (error) {
      return refuse(["offline-denied","revoked","forbidden","admission","privileges","capability","library","review"].includes(error?.code) ? 410 : 503);
    }
  };
}
