// The private archive uses the existing chunk format. Store bindings and
// bare hash reads never leave the host. Only a complete read creates a
// non-serializable proof for the synchronous namespace eligibility check.
import { descriptor } from "../graph/pack.mjs";
import { graphId, natural } from "../graph/read-pull.mjs";
import { readChunkedObject, storeChunkedObject } from "../graph/chunks.mjs";

const verified = new WeakMap();
const check = value => { if (!value) throw Error("closure-tree"); };
export const verifiedTree = (token, id) => graphId(id) && verified.get(token) === id;

export function privateChunks(bucket, scope, fresh) {
  check(graphId(scope));
  function key(kind, id) {
    check(graphId(id));
    return "id-private/closure-chunks/v1/" + scope.slice(-64) + "/" + kind + "/" + id.slice(-64);
  }
  async function read(kind, id, limit) {
    fresh();
    const row = await bucket.get(key(kind, id));
    fresh();
    check(natural(row?.size) && row.size <= limit);
    const bytes = new Uint8Array(await row.arrayBuffer());
    fresh();
    check(bytes.length === row.size);
    return bytes;
  }
  async function write(kind, id, bytes) {
    fresh();
    await bucket.put(key(kind, id), bytes, { onlyIf: { etagDoesNotMatch: "*" } });
    fresh();
  }
  return {
    getNode: (id, limit) => read("node", id, limit),
    getChunk: (id, size) => read("body", id, size),
    putNode: (id, file, bytes) => write("node", id, bytes),
    putChunk: (id, bytes) => write("body", id, bytes),
  };
}

function snapshot(id, input, maxBytes) {
  const file = structuredClone(input);
  check(natural(maxBytes) && file?.kind === "file" && file.label === "id.chunked/v1" &&
    file.format === "bytes" && file.size <= maxBytes && descriptor(file) === id);
  Object.freeze(file.sources);
  return Object.freeze(file);
}

function scoped(chunks, fresh) {
  function call(name) {
    return async (...args) => {
      fresh();
      const data = await chunks[name](...args);
      fresh();
      return data;
    };
  }
  return { getNode: call("getNode"), getChunk: call("getChunk") };
}

export async function verifyTree(id, item, maxBytes, fresh) {
  const file = snapshot(id, item.file, maxBytes);
  const store = scoped(item.chunks, fresh);
  async function* range({ start = 0, end = file.size, signal } = {}) {
    fresh();
    for await (const bytes of readChunkedObject(store, id, file, { start, end, signal, maxBytes })) {
      fresh();
      yield bytes;
    }
    fresh();
  }
  // A verified prefix is not enough to issue a custody observation.
  for await (const part of range()) fresh();
  const streamed = Object.freeze({});
  verified.set(streamed, id);
  return Object.freeze({ id, file, streamed, range });
}

// An ordinary build keeps its signed descriptor. Its chunk descriptor
// exists only inside the private archive and has to agree on both the
// complete digest and length. Do not expose a partially verified module.
export async function readBuild(file, tree, bucket, scope, fresh) {
  const id = descriptor(tree);
  const index = snapshot(id, tree, file.size);
  check(index.size === file.size && index.hash === file.hash);
  const bytes = new Uint8Array(file.size);
  let offset = 0;
  for await (const chunk of readChunkedObject(privateChunks(bucket, scope, fresh), id, index,
    { maxBytes: file.size })) {
    fresh();
    bytes.set(chunk, offset);
    offset += chunk.length;
  }
  fresh();
  check(offset === file.size);
  return bytes;
}

export function retainBuild({ file, bytes }, bucket, scope, fresh) {
  return storeChunkedObject([bytes], privateChunks(bucket, scope, fresh), {
    maxBytes: file.size, expectedHash: file.hash,
  });
}

// Recompute CDC and verify every stored byte. Commit the root only if
// both the whole hash and the original descriptor match after readback.
export async function retainTree(item, bucket, scope, fresh) {
  check(verifiedTree(item.streamed, item.id));
  const { file } = item;
  const saved = await storeChunkedObject(item.range(), privateChunks(bucket, scope, fresh), {
    maxBytes: file.size, expectedHash: file.hash,
  });
  check(saved.id === item.id);
  fresh();
}
