// Public app API. Each lookup names an exact descriptor. An object's sources
// are data, never automatic download locations. Signed-in cookies are reserved
// for an explicit publish, and never used to replicate a topic.
import { descriptor, digest, pack, unpack } from "../graph/pack.mjs";
import { activity, appVerb, relations, subjectOf, targets } from "./action-record.mjs";
import { graphId, normalizeTarget } from "./discussion.mjs";
import { hasOverride } from "./target.mjs";

const api="/try/graph/api";
const text=new TextEncoder();
function check(ok) {
  if (!ok) throw new Error("Public graph object or reference failed verification.");
}
function connected({signal,guard}) {
  signal?.throwIfAborted();
  if (guard && !guard()) throw new Error("Public graph disconnected.");
  if (typeof window!=="undefined") {
    let frame=window;
    while (true) {
      const url=new URL(frame.location.href);
      if (!frame.navigator.onLine || url.origin!==new URL(import.meta.url).origin ||
          hasOverride(url.searchParams)) throw new Error("Public graph disconnected.");
      if (frame===frame.parent) break;
      frame=frame.parent;
    }
  }
}
async function get(params,options) {
  connected(options);
  const response=await (options.send ?? fetch)(api+"?"+new URLSearchParams(params),{
    credentials:"omit",mode:"same-origin",redirect:"error",referrerPolicy:"no-referrer",
    cache:"no-store",signal:options.signal,
  });
  if (!response.ok) throw new Error("Public graph read failed ("+response.status+").");
  return response;
}

async function verify(record,options) {
  check(record && graphId.test(record.id));
  if (record.object?.kind==="pack") {
    const bytes=new Uint8Array(await (await get({pack:record.id,full:0},options)).arrayBuffer());
    check(bytes.length===record.object.size && digest(bytes)===record.id);
    const state=unpack(bytes);
    return {id:record.id,object:{kind:"pack",size:bytes.length,label:state.objects.size+" objects"}};
  }
  check(descriptor(record.object)===record.id);
  return {id:record.id,object:record.object};
}

function verifiedBytes(object,bytes) {
  check(object.kind==="file" && object.size===bytes.length && object.hash===digest(bytes));
  return bytes;
}

export async function pullBytes(id,options={}) {
  check(typeof id==="string" && graphId.test(id));
  const record=await verify(await (await get({id},options)).json(),options);
  check(record.id===id && record.object.kind==="file" && record.object.size<=8*1024*1024);
  return verifiedBytes(record.object,new Uint8Array(await (await get({blob:id},options)).arrayBuffer()));
}

// A caller may request a publication by action ID or by the ID it published.
// Only one hop of metadata is replicated. Quotes never cause a second topic
// to be downloaded. Binary content is a separate opt-in.
export async function pullObject(id,options={}) {
  check(typeof id==="string" && graphId.test(id));
  const raw=await (await get({pull:id},options)).json();
  const result=await verify(raw,options);
  check(result.id===id || raw.action?.id===id);
  if (raw.text!=null) {
    check(result.object.format==="text" && typeof raw.text==="string");
    verifiedBytes(result.object,text.encode(raw.text));
    result.text=raw.text;
  }
  check(Array.isArray(raw.refs) && raw.refs.length<=12 && Array.isArray(raw.edges) && raw.edges.length<=14);
  result.refs=[];
  result.edges=[];
  for (const r of raw.refs) result.refs.push(await verify(r,options));
  const known=new Set([result.id,...result.refs.map(r=>r.id)]);
  if (raw.action) {
    const record=await verify(raw.action,options);
    const computed=activity(raw.action.value);
    const v=computed.value;
    check(record.id===computed.id && v.object===result.id && v.subject===subjectOf(v.target));
    check(targets(v).every(t=>known.has(t)) && targets(v).length===known.size);
    result.action={...record,value:v};
    const expected=relations(result.id,v,record.id);
    check(raw.edges.length===expected.length && expected.every((e,i)=>e.id===raw.edges[i].id));
    known.add(record.id);
    check((raw.image?.id ?? null)===v.image);
  }
  for (const e of raw.edges) {
    const edge=await verify(e,options);
    const o=edge.object;
    check(o.kind==="property"?o.subject===result.id:
      o.kind==="link" && known.has(o.from) && known.has(o.to));
    result.edges.push(edge);
  }
  if (raw.image) {
    const image=result.refs.find(x=>x.id===raw.image.id);
    check(image && image.object.format==="bytes" && image.object.size<=512*1024 &&
      result.edges.some(e=>e.object.from===result.id && e.object.relation==="image" && e.object.to===image.id));
    result.image={...image};
    if (options.images) {
      const response=await get({image:image.id},options);
      result.image.bytes=verifiedBytes(image.object,new Uint8Array(await response.arrayBuffer()));
    }
  }
  connected(options);
  return result;
}

// Application actions are explicit publications. Pass a stable nonce and
// expected viewer when retrying. Never serialize ambient application state.
export async function publishAction(input,options={}) {
  if (!input || !appVerb.test(input.verb) || !input.viewer || !input.nonce)
    throw new Error("Specify an app.* action, viewer and nonce.");
  const body={...input,target:normalizeTarget(input.target),room:"links"};
  connected(options);
  const response=await (options.send ?? fetch)(api+"?details=1",{
    method:"POST",headers:{"content-type":"application/json"},body:JSON.stringify(body),
    credentials:"same-origin",redirect:"error",mode:"same-origin",signal:options.signal,
    referrerPolicy:"no-referrer",cache:"no-store",
  });
  const result=await response.json();
  if (!response.ok) throw new Error(result.error || "Could not publish the action.");
  check(graphId.test(result.id) && graphId.test(result.action));
  return result;
}

export async function actionsFor(id,{verb,after,before,limit=25,...options}={}) {
  check(typeof id==="string" && graphId.test(id));
  const params={actionsFor:id,limit};
  if (after!=null) params.after=after;
  if (before!=null) params.before=before;
  if (verb!=null) params.verb=verb;
  const page=await (await get(params,options)).json();
  check(Array.isArray(page.items) && page.items.length<=50);
  for (const row of page.items) {
    const a=activity(row.value);
    check(row.id===a.id && targets(a.value).includes(id) && (!verb || a.value.verb===verb));
  }
  return page;
}

// Export the verified one-hop graph without fetching a quoted message,
// attachment or arbitrary source. Nested packs and open graph fragments
// must be resolved separately, never silently dropped from the export.
export function referencePack(post) {
  const objects=new Map();
  for (const record of [post,post.action,...post.refs,...post.edges]) {
    if (!record) continue;
    if (record.object.kind==="pack") throw new Error("Open the collection in Connections to export it.");
    check(descriptor(record.object)===record.id);
    objects.set(record.id,record.object);
  }
  return pack({objects,blobs:new Map()},false);
}
