// #32491. Host-only reconciliation of an already pinned graph object.
// The same scoped store works with #32483 writers, #32484 pull sources,
// extracted bundles, uploads, peer catch-up and offline verification.
import { CDC, GROUP_SIZE, MANIFEST, chunkAccumulator, readChunkGroup,
  readChunkManifest, readChunkedObject, storeChunkedObject, verifyChunk } from "./chunks.mjs";
import { descriptor, digest } from "./pack.mjs";
import { graphId, natural, requireRead as check } from "./read-pull.mjs";
import { MAX_ANSWER } from "../player/graph-read.mjs";

const schema = "id.partial-discrepancy/v1";
export const PARTIAL_DISCREPANCY = schema + ":";
const prefix = "id:chunks/v1/";
const defaultLimit = 64 << 20;

export function partialStore(store) {
  return {
    async putNode(id, file, bytes) {
      check(file.kind === "file" && descriptor(file) === id && bytes.length === file.size &&
        digest(bytes) === file.hash, "metadata");
      const copy = structuredClone(file);
      await store.set(copy.hash, new Uint8Array(bytes));
      await store.set(id, { file: copy });
    },
    async getNode(id, limit = Infinity) {
      const entry = await store.get(id);
      let file;
      try {
        file = entry?.file;
        if (file?.kind !== "file" || file.size > limit || descriptor(file) !== id) return;
      } catch { return; }
      const { hash, size } = file;
      const data = await store.get(hash);
      if (data instanceof Uint8Array && data.length === size && digest(data) === hash)
        return new Uint8Array(data);
    },
    async putChunk(hash, bytes) {
      verifyChunk(bytes, hash, bytes.length);
      await store.set(hash, new Uint8Array(bytes));
    },
    async getChunk(hash, size) {
      const data = await store.get(hash);
      if (data instanceof Uint8Array && data.length === size) return new Uint8Array(data);
    },
  };
}

async function permitted(ctx) {
  ctx.signal?.throwIfAborted();
  let decision;
  try { decision = await ctx.authorize(ctx.object, ctx.signal); }
  catch { decision = false; }
  ctx.signal?.throwIfAborted();
  check(decision === true, "forbidden");
}

function stop(record, cause) {
  throw Object.assign(new Error("Graph sync stopped at a provenance discrepancy", { cause }),
    { code: "discrepancy", record: structuredClone(record) });
}

// Serialize reports per scoped store, never share bytes or grants between
// requests. The persisted marker also quarantines the pin across restarts.
const reports = new WeakMap();

async function discrepancy(ctx, reason, actualHash = null, index = null) {
  await permitted(ctx);
  const { store, key, object, manifest, expectedHash, report } = ctx;
  if (!reports.has(store)) reports.set(store, new Map());
  const pending = reports.get(store);
  if (!pending.has(key)) {
    const publish = async () => {
      const existing = await store.get(key);
      if (existing) return { record: existing };
      const record = { schema, operation: "partial-sync", object, manifest, expectedHash,
        actualHash, reason, index, observedAt: Date.now() };
      await store.set(key, structuredClone(record));
      try { await report(structuredClone(record)); }
      catch (cause) { return { record, cause }; }
      return { record };
    };
    pending.set(key, publish().finally(() => pending.delete(key)));
  }
  const { record, cause } = await pending.get(key);
  stop(record, cause);
}

async function receive(ctx, kind, index, offset, count) {
  const { pull, signal, object, metering } = ctx;
  check(typeof pull === "function", "not-held");
  await permitted(ctx);
  check(count <= ctx.bandwidthBytes - metering.bandwidthBytes, "bandwidthBytes");
  metering.bandwidthBytes += count;
  metering.pulls++;
  const frame = await pull({ object, kind, index, offset, count }, signal);
  await permitted(ctx);
  const data = frame?.bytes;
  if (frame?.index !== index || frame.offset !== offset || !natural(frame.length) || frame.encoding ||
      !(data instanceof Uint8Array) || !data.length || data.length > count) {
    return discrepancy(ctx, "frame", null, index);
  }
  metering.bandwidthBytes -= count - data.length;
  metering[kind === "chunk" ? "dataBytes" : "metadataBytes"] += data.length;
  return frame;
}

async function fetchNode(ctx, kind, index, id, limit) {
  let node;
  for (let offset = 0; ;) {
    const count = Math.min(MAX_ANSWER, (node?.length ?? limit) - offset,
      ctx.bandwidthBytes - ctx.metering.bandwidthBytes);
    check(count > 0, "bandwidthBytes");
    const frame = await receive(ctx, kind, index, offset, count);
    if (frame.hash !== id || frame.length <= offset || frame.length > limit ||
        (node && node.length !== frame.length) || frame.bytes.length !== Math.min(count, frame.length - offset)) {
      return discrepancy(ctx, kind, null, index);
    }
    node ??= new Uint8Array(frame.length);
    node.set(frame.bytes, offset);
    offset += frame.bytes.length;
    if (offset === node.length) return node;
  }
}

async function metadata(ctx, root, index) {
  await permitted(ctx);
  const { tree, metering, file, object, maxObjectBytes } = ctx;
  const kind = root ? "group" : "manifest";
  const id = root ? root.groups[index][0] : ctx.manifest;
  const limit = root ? 64 + 112 * root.groups[index][2]
    : 512 + 128 * Math.ceil(Math.ceil(file.size / CDC.min) / GROUP_SIZE);
  let local = await tree.getNode(id, limit);
  if (!root && !local) {
    // A scalar/batch cache can have the whole body without its tree.
    // Rechunk even damaged bytes as candidates. Only IDs reachable from
    // the independently pinned manifest can be selected below.
    const held = await ctx.store.get(file.hash);
    if (held instanceof Uint8Array && held.length <= maxObjectBytes) {
      await permitted(ctx);
      await storeChunkedObject([new Uint8Array(held)], tree, { maxBytes: maxObjectBytes, signal: ctx.signal });
      local = await tree.getNode(id, limit);
    }
  }
  const data = local ?? await fetchNode(ctx, kind, index, id, limit);
  const source = { getNode: () => data };
  let parsed;
  try {
    parsed = root ? await readChunkGroup(source, root, index)
      : await readChunkManifest(source, object, file, maxObjectBytes);
  } catch { return discrepancy(ctx, kind, null, index); }
  ctx.nodes.set(id, data);
  if (root) metering[local ? "reusedGroups" : "transferredGroups"]++;
  else metering[local ? "reusedRoots" : "transferredRoots"]++;
  if (!local) {
    await permitted(ctx);
    const label = root ? "id.chunk-group/v1" : MANIFEST;
    await tree.putNode(id, { kind: "file", format: "json", label, size: data.length,
      hash: digest(data), sources: [] }, data);
  }
  return parsed;
}

async function chunk(ctx, index, hash, length) {
  await permitted(ctx);
  const { tree, metering } = ctx;
  const held = await tree.getChunk(hash, length);
  if (held && digest(held) === hash) {
    metering.reusedChunks++;
    metering.reusedBytes += length;
    return held;
  }
  const accept = chunkAccumulator(index, hash, length);
  for (let offset = 0; offset < length; offset += MAX_ANSWER) {
    const count = Math.min(MAX_ANSWER, length - offset);
    const frame = await receive(ctx, "chunk", index, offset, count);
    let bytes;
    try {
      check(frame.bytes.length === count, "frame");
      bytes = accept(frame);
    } catch { return discrepancy(ctx, "chunk", null, index); }
    if (bytes) {
      await permitted(ctx);
      await tree.putChunk(hash, bytes);
      metering.transferredChunks++;
      return bytes;
    }
  }
  return discrepancy(ctx, "chunk", null, index);
}

async function checkPin(ctx) {
  await permitted(ctx);
  const recorded = await ctx.store.get(ctx.key);
  await permitted(ctx);
  if (recorded) stop(recorded);
}

async function reconcile(ctx) {
  const { file, object, expectedHash, store, signal, maxObjectBytes } = ctx;
  await checkPin(ctx);
  if (expectedHash !== file.hash) return discrepancy(ctx, "recorded-hash", file.hash);
  const root = await metadata(ctx, null, 0);
  const bytes = new Uint8Array(file.size), offsets = [];
  let offset = 0;
  for (let i = 0; i < root.groups.length; i++) {
    // Matching subtrees need zero network traversal. Even a matching root
    // does not prove the client still holds every uncorrupted leaf.
    const entries = await metadata(ctx, root, i);
    for (const [hash, length] of entries) {
      const data = await chunk(ctx, offsets.length, hash, length);
      offsets.push(offset);
      bytes.set(data, offset);
      offset += length;
    }
  }
  // Recheck the exact bytes being published through the #32483 full-read
  // verifier, including canonical CDC boundaries and the whole commitment.
  const assembled = {
    getNode: id => ctx.nodes.get(id),
    getChunk: (_, length, i) => bytes.subarray(offsets[i], offsets[i] + length),
  };
  try {
    for await (const _ of readChunkedObject(assembled, object, file, { maxBytes: maxObjectBytes, signal })) {
      // Consume through EOF. No item escapes before final verification.
    }
  } catch {
    signal?.throwIfAborted();
    const actual = digest(bytes);
    return discrepancy(ctx, actual === expectedHash ? "assembly" : "whole-hash", actual);
  }
  await checkPin(ctx);
  await store.set(file.hash, new Uint8Array(bytes));
  await permitted(ctx);
  await store.set(object, { file: structuredClone(file) });
  await permitted(ctx);
  return { object, file, bytes, metering: ctx.metering };
}

/** A single attempt. Transport interruption propagates to the caller.
 * Omit pull for an offline read. Supply an isolated store per account. */
export async function syncPartial({ object, file: source, store, pull, authorize, report, signal,
  maxObjectBytes = defaultLimit, expectedHash = source?.hash, bandwidthBytes = maxObjectBytes + (1 << 20) }) {
  check(natural(maxObjectBytes) && natural(bandwidthBytes) && source?.size <= maxObjectBytes, "budget");
  check(graphId(object) && graphId(expectedHash) && source?.kind === "file" &&
    descriptor(source) === object && source.label === "id.chunked/v1" && source.format === "bytes" &&
    source.sources.length === 1 && source.sources[0].startsWith(prefix), "descriptor");
  const file = structuredClone(source), manifest = file.sources[0].slice(prefix.length);
  check(graphId(manifest) && typeof store?.get === "function" && typeof store.set === "function" &&
    typeof authorize === "function" && typeof report === "function", "bad_args");
  const ctx = { object, file, store, pull, authorize, report, signal, manifest, maxObjectBytes, expectedHash,
    bandwidthBytes, nodes: new Map(), key: PARTIAL_DISCREPANCY + object + ":" + expectedHash,
    metering: { pulls: 0, bandwidthBytes: 0, metadataBytes: 0, dataBytes: 0, transferredRoots: 0, reusedRoots: 0,
      transferredGroups: 0, reusedGroups: 0, transferredChunks: 0, reusedChunks: 0, reusedBytes: 0 } };
  ctx.tree = partialStore({
    get: key => store.get(key),
    async set(key, value) { await permitted(ctx); await store.set(key, value); },
  });
  try { return await reconcile(ctx); }
  catch (error) {
    if (error instanceof Error && Object.isExtensible(error)) error.metering = ctx.metering;
    throw error;
  }
}
