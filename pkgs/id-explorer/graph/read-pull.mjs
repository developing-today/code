// Private protocol adapters. No public Worker route is registered here.
// Callers supply a trusted endpoint and a policy-scoped object resolver.
import { GROUP_SIZE, readChunkManifest, readChunkGroup, verifyChunk } from "./chunks.mjs";
import { MAX_ANSWER } from "../player/graph-read.mjs";

export const graphId = value => typeof value === "string" && /^content\/raw-blake3-256\.[0-9a-f]{64}$/.test(value);
export const natural = n => Number.isSafeInteger(n) && n >= 0;
export function requireRead(ok, code = "bad_frame") {
  if (!ok) throw Object.assign(new Error("Graph read refused: " + code), { code });
}

function validPull({ kind, object, index, offset, count }) {
  requireRead(graphId(object) && ["manifest", "group", "chunk"].includes(kind) &&
    natural(index) && natural(offset) && natural(count) && count > 0 && count <= MAX_ANSWER &&
    (kind === "chunk" || offset === 0) && (kind !== "manifest" || index === 0), "bad_args");
}

// Native JS hosts use this adapter directly. Every pull stands alone. A
// requester can never address a bare chunk hash or select its storage key.
export function createPullSource({ authorize, lookup, maxObjectBytes }) {
  return async function pull(request, signal) {
    const { object, kind, index, offset, count } = request;
    validPull(request);
    signal?.throwIfAborted();
    requireRead(await authorize(object, signal) === true, "forbidden");
    const { file, store } = await lookup(object, signal);
    let manifest;
    const root = await readChunkManifest({
      async getNode(id, limit) {
        manifest = await store.getNode(id, limit);
        return manifest;
      },
    }, object, file, maxObjectBytes);
    signal?.throwIfAborted();
    let result;
    if (kind === "manifest") {
      requireRead(manifest.length <= count, "metadata");
      result = { bytes: new Uint8Array(manifest) };
    } else if (kind === "group") {
      requireRead(index < root.groups.length, "bad_args");
      const [id] = root.groups[index];
      const bytes = await store.getNode(id, count);
      requireRead(bytes instanceof Uint8Array && bytes.length <= count, "metadata");
      result = { bytes: new Uint8Array(bytes) };
    } else {
      requireRead(index < root.count, "bad_args");
      const group = await readChunkGroup(store, root, Math.floor(index / GROUP_SIZE));
      const [hash, length] = group[index % GROUP_SIZE];
      requireRead(offset + count <= length, "bad_args");
      signal?.throwIfAborted();
      // A range-capable store avoids reading the same whole chunk per frame.
      // The receiving host always verifies the complete reassembly.
      const bytes = store.getFragment
        ? await store.getFragment(hash, offset, count, length, signal)
        : verifyChunk(await store.getChunk(hash, length), hash, length).subarray(offset, offset + count);
      requireRead(bytes instanceof Uint8Array && bytes.length === count);
      result = { index, offset, hash, length, bytes: new Uint8Array(bytes) };
    }
    signal?.throwIfAborted();
    requireRead(await authorize(object, signal) === true, "forbidden");
    return result;
  };
}

const decimal = text => /^(0|[1-9][0-9]{0,15})$/.test(text) ? Number(text) : NaN;
const fields = ["index", "offset", "length", "hash"];

// The enclosing route must establish identity and classification first.
export async function pullResponse(request, source) {
  try {
    const args = new URL(request.url).searchParams;
    requireRead(request.method === "GET" && [...args].length === 5 &&
      ["object", "kind", "index", "offset", "count"].every(k => args.has(k)), "bad_args");
    const query = { kind: args.get("kind"), object: args.get("object"), index: decimal(args.get("index")),
      offset: decimal(args.get("offset")), count: decimal(args.get("count")) };
    const frame = await source(query, request.signal);
    const headers = {
      "content-type": "application/octet-stream", "cache-control": "no-store, no-transform",
      "content-length": String(frame.bytes.length), "x-content-type-options": "nosniff",
    };
    if (query.kind === "chunk") for (const key of fields) headers["x-id-" + key] = String(frame[key]);
    return new Response(frame.bytes, { headers });
  } catch (error) {
    const status = error.code === "forbidden" ? 403 : error.code === "bad_args" ? 400 : 503;
    return new Response(null, { status, headers: { "cache-control": "no-store" } });
  }
}

export function webPull(endpoint, send = fetch) {
  const url = new URL(endpoint);
  requireRead(url.protocol === "https:" && !url.username && !url.password && !url.search && !url.hash, "endpoint");
  return async (query, signal) => {
    validPull(query);
    let response;
    try {
      response = await send(url.href + "?" + new URLSearchParams(query), {
        signal, credentials: "omit", redirect: "error", referrerPolicy: "no-referrer", cache: "no-store",
      });
    } catch {
      signal?.throwIfAborted();
      requireRead(false, "interrupted");
    }
    try {
      requireRead(response.status === 200 && response.body, response.status === 403 ? "forbidden" : "unavailable");
      const { headers } = response, size = decimal(headers.get("content-length"));
      // Identity only. There is no unmetered decompression path.
      requireRead(!headers.has("content-encoding") && natural(size) && size > 0 && size <= query.count);
      const bytes = new Uint8Array(size), reader = response.body.getReader();
      let used = 0;
      try {
        for (;;) {
          let part;
          try { part = await reader.read(); }
          catch { requireRead(false, "interrupted"); }
          if (part.done) break;
          requireRead(part.value instanceof Uint8Array && part.value.length > 0 && part.value.length <= size - used);
          bytes.set(part.value, used);
          used += part.value.length;
        }
        requireRead(used === size, "interrupted");
      } finally { reader.releaseLock(); }
      if (query.kind !== "chunk") return { bytes };
      const frame = { bytes };
      for (const key of fields) {
        const value = headers.get("x-id-" + key);
        frame[key] = key === "hash" ? value : decimal(value);
      }
      return frame;
    } finally { response.body?.cancel().catch(() => {}); }
  };
}
