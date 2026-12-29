import { descriptor, MAX_PACK } from "../graph/pack.mjs";
import { stableId } from "./namespace-registry.mjs";

const check = ok => { if (!ok) throw Error("storage-unavailable"); };
const headers = {
  "cache-control": "private, no-store", "content-type": "application/octet-stream",
  "content-disposition": "attachment", "content-security-policy": "default-src 'none'; sandbox",
  "referrer-policy": "no-referrer", "cross-origin-resource-policy": "same-origin",
  "x-content-type-options": "nosniff",
};

async function flat(parts, size, current) {
  check(size <= MAX_PACK);
  const data = new Uint8Array(size);
  let at = 0;
  for await (const chunk of parts) {
    current();
    check(chunk instanceof Uint8Array && chunk.length <= size - at);
    data.set(chunk, at);
    at += chunk.length;
  }
  check(at === size);
  return data;
}

// No speculative pull across pauses. Iterator cleanup reconciles egress.
function deliver(iterator, current) {
  return new ReadableStream({
    async pull(controller) {
      try {
        current();
        const part = await iterator.next();
        current();
        if (part.done) controller.close();
        else controller.enqueue(part.value);
      } catch {
        try { await iterator.return(); } finally { controller.error(Error("storage-unavailable")); }
      }
    },
    async cancel() { await iterator.return(); },
  }, { highWaterMark: 0 });
}

// The host resolves a publication to a descriptor and an action-specific
// permission. Browser input cannot supply the namespace, owner or byte cap.
export async function publicationTransfer(request, { origin, resolveFile, session, host, actor }) {
  const path = origin + "/private/storage/file/";
  const action = request.url.slice(path.length);
  const publication = request.headers.get("x-id-publication");
  check(request.url.startsWith(path) && ["store", "serve", "pin", "replica"].includes(action) &&
    publication && stableId.test(publication) && !request.headers.has("content-encoding") &&
    !request.headers.has("range"));
  const dependency = request.headers.get("x-id-dependency");
  check(dependency === null || stableId.test(dependency));
  const store = action === "store";
  if (store) check(request.headers.get("content-type") === "application/octet-stream");
  else if (request.body !== null) {
    // Workers can send an empty POST as a stream. Check its contents too.
    const length = request.headers.get("content-length");
    check(length === null || length === "0");
    for await (const part of request.body) check(part.byteLength === 0);
  }
  const grant = await resolveFile(actor(session), publication, action, dependency);
  // A build-only or older resolver may ignore the extra argument. Never
  // perform an operation on a different object when a member was requested.
  check(grant && (dependency === null || grant.object === dependency));
  const { namespace, object, file } = grant;
  check(typeof namespace === "string" && stableId.test(namespace) && file.kind === "file" &&
    descriptor(file) === object && typeof grant.current === "function");
  session.live = () => grant.current() === true;
  const current = () => actor(session);
  current();
  const chunked = file.label === "id.chunked/v1";
  const signal = session.signal;
  if (store) {
    const length = request.headers.get("content-length");
    check(length === null || length === String(file.size));
    const parts = request.body ?? [];
    if (chunked) await host.storeChunks(session, namespace, object, file, parts, { signal });
    else {
      const bytes = await flat(parts, file.size, current);
      host.store(session, namespace, { object, file, bytes });
    }
  } else if (action === "serve") {
    return download(host, session, namespace, object, chunked, current, signal);
  } else host.request(session, namespace, object, action);
  current();
  return new Response(null, { status: 204, headers });
}

async function download(host, session, namespace, object, chunked, current, signal) {
  if (chunked) {
    const stream = host.readChunks(session, namespace, object, { signal });
    return new Response(deliver(stream, current), { headers });
  }
  const { bytes } = await host.serve(session, namespace, object, { signal });
  current();
  return new Response(bytes, { headers });
}

// Opt-in read adapter for an independently approved public projection.
// The path commits to both IDs. No fallback to latest, cookies or unmetered
// caches. The caller supplies neither a scope nor an admission decision.
export async function publishedTransfer(request, { origin, host, resolvePublished }) {
  const prefix = origin + "/published/";
  check(request.method === "GET" && request.body === null && request.url.startsWith(prefix) &&
    !["authorization", "cookie", "range", "x-id-publication", "x-id-dependency"]
      .some(name => request.headers.has(name)));
  const path = request.url.slice(prefix.length).split("/");
  check(path.length === 4);
  const binding = path.slice(0, 2).join("/"), object = path.slice(2).join("/");
  check(stableId.test(binding) && stableId.test(object));
  request.signal.throwIfAborted();
  const grant = await resolvePublished(binding, object);
  request.signal.throwIfAborted();
  check(grant?.binding === binding && grant.object === object && grant.file?.kind === "file" && descriptor(grant.file) === object);
  const stream = host.publicReader({ binding, namespace: grant.namespace, object,
    current: () => !request.signal.aborted && grant.current() === true }, request.signal);
  async function cancel() {
    try { stream.close(); } finally { await stream.parts.return(); }
  }
  try {
    return new Response(new ReadableStream({
      async pull(controller) {
        try {
          const part = await stream.parts.next();
          if (part.done) {
            stream.close();
            controller.close();
          } else stream.deliver(part.value, bytes => controller.enqueue(bytes));
        } catch {
          try { await cancel(); } finally { controller.error(Error("storage-unavailable")); }
        }
      },
      cancel,
    }, { highWaterMark: 0 }), { headers });
  } catch (error) {
    await cancel();
    throw error;
  }
}
