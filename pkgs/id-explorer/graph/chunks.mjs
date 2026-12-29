// ID graph chunk object model. Wire details in ../docs/chunk-object-model.md.
// Storage callbacks are scoped by the host. They never receive a user-supplied URL.
import { createBlake3 } from "./blake3.mjs";
import { descriptor, digest } from "./pack.mjs";

export const CDC = Object.freeze({
  algorithm: "fastcdc-gear32-v1", min: 16 << 10, avg: 64 << 10, max: 256 << 10,
});
export const GROUP_SIZE = 128;
export const MANIFEST = "id.chunk-manifest/v1";
const GROUP = "id.chunk-group/v1";
const PREFIX = "id:chunks/v1/";
const utf8 = new TextEncoder();
const decoder = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true });
const rawId = value => typeof value === "string" && /^content\/raw-blake3-256\.[0-9a-f]{64}$/.test(value);
const validSize = n => Number.isSafeInteger(n) && n >= 0;
const wholeHash = hasher => "content/raw-blake3-256." + hasher.digestHex();

function requireValid(ok, reason) {
  if (!ok) throw new Error("Invalid chunked object: " + reason);
}

const gear = new Uint32Array(256);
let seed = 0x9e3779b9;
for (let i = 0; i < gear.length; i++) {
  seed ^= seed << 13;
  seed ^= seed >>> 17;
  seed ^= seed << 5;
  gear[i] = seed;
}

function cut(length, fingerprint) {
  return length === CDC.max || !(fingerprint & (length < CDC.avg ? 0x1ffff : 0x7fff));
}

// A valid digest alone cannot prove that the advertised chunker was used.
// Reject early cuts and skipped cuts, allowing a short final tail only.
function canonicalChunk(bytes, final) {
  let fingerprint = 0;
  for (let i = CDC.min - 1; i < bytes.length; i++) {
    fingerprint = ((fingerprint << 1) + gear[bytes[i]]) >>> 0;
    if (cut(i + 1, fingerprint)) return i + 1 === bytes.length;
  }
  return final;
}

export async function* contentChunks(parts, maxBytes) {
  requireValid(validSize(maxBytes), "byte budget");
  let buffer = new Uint8Array(CDC.max), length = 0, fingerprint = 0;
  for await (const part of parts) {
    requireValid(part instanceof Uint8Array && part.length <= maxBytes, "source or byte budget");
    maxBytes -= part.length;
    for (let i = 0; i < part.length; i++) {
      const byte = part[i];
      buffer[length++] = byte;
      if (length < CDC.min) continue;
      fingerprint = ((fingerprint << 1) + gear[byte]) >>> 0;
      if (!cut(length, fingerprint)) continue;
      yield buffer.slice(0, length);
      length = fingerprint = 0;
    }
  }
  if (length) yield buffer.slice(0, length);
}

function nodeFile(label, bytes) {
  return { kind: "file", format: "json", label, hash: digest(bytes), size: bytes.length, sources: [] };
}

async function putNode(store, node) {
  const bytes = utf8.encode(JSON.stringify(node));
  const file = nodeFile(node.schema, bytes);
  const id = descriptor(file);
  await store.putNode(id, file, bytes);
  return id;
}

async function getNode(store, id, schema, limit, groupIndex = null) {
  requireValid(rawId(id), "node ID");
  const bytes = await store.getNode(id, limit, groupIndex);
  requireValid(bytes instanceof Uint8Array && bytes.length <= limit &&
    descriptor(nodeFile(schema, bytes)) === id, "manifest digest");
  const json = decoder.decode(bytes);
  const node = JSON.parse(json);
  requireValid(node?.schema === schema && JSON.stringify(node) === json, "manifest encoding");
  return node;
}

// Return the publishable descriptor only after reading staged storage through
// the receiving verifier. A failed write, dedupe hit on bad bytes or short
// source cannot create a completion marker.
export async function storeChunkedObject(parts, store, { maxBytes, expectedHash, signal }) {
  signal?.throwIfAborted();
  const whole = createBlake3(), groups = [];
  let size = 0, count = 0, groupBytes = 0, chunks = [];
  async function flush() {
    signal?.throwIfAborted();
    const id = await putNode(store, { schema: GROUP, chunks });
    groups.push([id, groupBytes, chunks.length]);
    chunks = [];
    groupBytes = 0;
  }
  for await (const bytes of contentChunks(parts, maxBytes)) {
    signal?.throwIfAborted();
    whole.update(bytes);
    const hash = digest(bytes);
    await store.putChunk(hash, bytes, count, size);
    chunks.push([hash, bytes.length]);
    groupBytes += bytes.length;
    size += bytes.length;
    count++;
    if (chunks.length === GROUP_SIZE) await flush();
  }
  if (chunks.length) await flush();
  signal?.throwIfAborted();
  const hash = wholeHash(whole);
  requireValid(expectedHash === undefined || expectedHash === hash, "expected whole hash");
  const manifest = await putNode(store, { schema: MANIFEST, chunker: CDC, hash, size, count, groups });
  const file = { kind: "file", format: "bytes", label: "id.chunked/v1", hash, size, sources: [PREFIX + manifest] };
  const id = descriptor(file);
  for await (const _ of readChunkedObject(store, id, file, { maxBytes, signal })) {
    // Consume to EOF to check the whole content hash.
  }
  signal?.throwIfAborted();
  return { id, file, manifest, count };
}

export async function readChunkManifest(store, id, file, maxBytes) {
  requireValid(validSize(maxBytes) && file?.kind === "file" && file.size <= maxBytes &&
    descriptor(file) === id && file.sources.length === 1 && file.sources[0].startsWith(PREFIX), "descriptor");
  const rootId = file.sources[0].slice(PREFIX.length);
  const { size: pinnedSize, hash: pinnedHash } = file;
  // An upper bound from the pinned size, including one short tail.
  const maxGroups = Math.ceil(Math.ceil(pinnedSize / CDC.min) / GROUP_SIZE);
  const root = await getNode(store, rootId, MANIFEST, 512 + maxGroups * 128);
  requireValid(Object.keys(root).join() === "schema,chunker,hash,size,count,groups" &&
    JSON.stringify(root.chunker) === JSON.stringify(CDC) && root.hash === pinnedHash &&
    root.size === pinnedSize && validSize(root.count) && Array.isArray(root.groups) &&
    root.groups.length === Math.ceil(root.count / GROUP_SIZE) && root.groups.length <= maxGroups, "root");
  let size = 0;
  for (const [i, group] of root.groups.entries()) {
    requireValid(Array.isArray(group) && group.length === 3 && rawId(group[0]) &&
      validSize(group[1]) && group[2] === Math.min(GROUP_SIZE, root.count - i * GROUP_SIZE), "group");
    const last = i === root.groups.length - 1;
    requireValid(group[1] >= group[2] * CDC.min - (last ? CDC.min - 1 : 0) &&
      group[1] <= group[2] * CDC.max, "group length");
    size += group[1];
  }
  requireValid(size === root.size, "group total");
  return root;
}

export async function readChunkGroup(store, root, index) {
  const [id, size, count] = root.groups[index];
  const group = await getNode(store, id, GROUP, 64 + 112 * count, index);
  requireValid(Object.keys(group).join() === "schema,chunks" && Array.isArray(group.chunks) &&
    group.chunks.length === count, "chunk list");
  let total = 0;
  for (const [i, pair] of group.chunks.entries()) {
    const last = index * GROUP_SIZE + i === root.count - 1;
    requireValid(Array.isArray(pair) && pair.length === 2 && rawId(pair[0]) &&
      validSize(pair[1]) && pair[1] >= (last ? 1 : CDC.min) && pair[1] <= CDC.max, "chunk length or hash");
    total += pair[1];
  }
  requireValid(total === size, "chunk total");
  return group.chunks;
}

export function verifyChunk(bytes, hash, size) {
  requireValid(bytes instanceof Uint8Array && bytes.length === size && size > 0 &&
    size <= CDC.max && digest(bytes) === hash, "chunk digest or length");
  return bytes;
}

// Bind to the verified manifest entry, never the first frame's claims.
// A rejected frame invalidates the accumulator. Resume starts a fresh one.
export function chunkAccumulator(index, hash, size) {
  requireValid(validSize(index) && rawId(hash) && validSize(size) && size > 0 && size <= CDC.max, "chunk");
  let buffer = new Uint8Array(size), used = 0;
  return frame => {
    const bytes = frame?.bytes;
    if (!buffer || frame?.index !== index || frame.hash !== hash || frame.length !== size ||
        frame.offset !== used || !(bytes instanceof Uint8Array) || !bytes.length ||
        bytes.length > 44 * 1024 || bytes.length > size - used) {
      buffer = null;
      throw new Error("Invalid chunk fragment");
    }
    buffer.set(bytes, used);
    used += bytes.length;
    if (used !== size) return null;
    const complete = buffer;
    buffer = null;
    return verifyChunk(complete, hash, size);
  };
}

// Half-open ranges. Check each entire chunk before slicing or yielding.
// Check a full read's digest before releasing the last verified chunk.
export async function* readChunkedObject(store, id, file, { start = 0, end = file.size, maxBytes, signal }) {
  signal?.throwIfAborted();
  const root = await readChunkManifest(store, id, file, maxBytes);
  signal?.throwIfAborted();
  requireValid(validSize(start) && validSize(end) && start <= end && end <= root.size, "range");
  const whole = start === 0 && end === root.size ? createBlake3() : null;
  if (root.size === 0) requireValid(wholeHash(whole) === root.hash, "whole hash");
  if (start === end) return;
  let offset = 0;
  for (const [i, [, size]] of root.groups.entries()) {
    if (offset >= end) break;
    if (offset + size <= start) { offset += size; continue; }
    signal?.throwIfAborted();
    const chunks = await readChunkGroup(store, root, i);
    for (const [j, [hash, length]] of chunks.entries()) {
      if (offset >= end) break;
      const next = offset + length;
      if (next > start) {
        signal?.throwIfAborted();
        // Hashes can repeat. Position binds a remote fragment to the
        // corresponding occurrence in this authenticated manifest.
        const data = await store.getChunk(hash, length, i * GROUP_SIZE + j);
        signal?.throwIfAborted();
        const bytes = verifyChunk(data, hash, length);
        requireValid(canonicalChunk(bytes, next === root.size), "CDC boundary");
        whole?.update(bytes);
        if (whole && next === root.size) requireValid(wholeHash(whole) === root.hash, "whole hash");
        // A view would expose unrequested bytes through .buffer, including
        // over structured clone. Never lend the store's backing allocation.
        yield new Uint8Array(bytes.subarray(Math.max(0, start - offset), Math.min(length, end - offset)));
      }
      offset = next;
    }
  }
}
