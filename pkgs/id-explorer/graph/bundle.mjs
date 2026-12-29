// Canonical reusable and custom ID bundles. Operation, signing identity
// and content address are independent of the delivering peer.
import { descriptor, digest } from "./pack.mjs";
import { storeChunkedObject } from "./chunks.mjs";
import { graphId, natural, requireRead as check } from "./read-pull.mjs";
import { bundleManifest, checkBundleManifest } from "./bundle-manifest.mjs";
import { compressItem, decompressItem } from "./bundle-codecs.mjs";

const utf8 = new TextEncoder();
const decoder = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true });
const encode = object => utf8.encode(JSON.stringify(object));
const magic = utf8.encode("id.bundle/v1\n");
const prefix = magic.length + 4;
const maxHeader = 1 << 20;
const ceilings = { maxObjectBytes: 24 << 20, outputBytes: 32 << 20, wireBytes: 40 << 20 };
const token = s => typeof s === "string" && /^[a-zA-Z0-9._:/-]{1,160}$/.test(s);
const order = (a, b) => a.object < b.object ? -1 : a.object > b.object ? 1 : 0;

function context({ scope, budget, authorize, signal }) {
  check(typeof authorize === "function" && (scope === undefined || token(scope)), "forbidden");
  const limits = { ...ceilings, ...budget };
  for (const key of Object.keys(ceilings))
    check(natural(limits[key]) && limits[key] <= ceilings[key], "budget");
  signal?.throwIfAborted();
  const custom = scope !== undefined;
  return {
    limits, scope, authorize, signal, custom,
    audience: custom ? digest(encode(["id.bundle-audience/v1", scope])) : null,
    cacheControl: custom ? "private, no-store, no-transform" : "public, max-age=0, must-revalidate, no-transform",
  };
}

async function allowed(ctx, row) {
  ctx.signal?.throwIfAborted();
  let decision;
  try { decision = await ctx.authorize({ object: row.object, file: structuredClone(row.file) }, ctx.scope); }
  catch { decision = false; }
  ctx.signal?.throwIfAborted();
  return decision === "public" || (ctx.custom && decision === "scoped");
}

async function preflight(ctx, rows) {
  let permit = true;
  for (const row of rows) if (!await allowed(ctx, row)) permit = false;
  check(permit, "forbidden");
}

function member(object, file) {
  check(graphId(object) && file?.kind === "file" && descriptor(file) === object, "descriptor");
  const { format, hash, kind, label, size, sources } = file;
  let chunkManifest = null;
  if (label === "id.chunked/v1") {
    const prefix = "id:chunks/v1/";
    check(sources.length === 1 && sources[0].startsWith(prefix), "chunk_manifest");
    chunkManifest = sources[0].slice(prefix.length);
    check(graphId(chunkManifest), "chunk_manifest");
  }
  return { object, file: { format, hash, kind, label, size, sources: [...sources] }, chunkManifest };
}

function bounds(ctx, rows) {
  let size = 0, metadata = 0;
  for (const [i, row] of rows.entries()) {
    check(!i || order(rows[i - 1], row) < 0, "order");
    size += row.file.size;
    metadata += encode(row.file).length;
    check(row.file.size <= ctx.limits.maxObjectBytes && size <= ctx.limits.outputBytes &&
      metadata <= maxHeader, "budget");
  }
}

async function verifyMember(row, bytes, signal) {
  signal?.throwIfAborted();
  check(row.file.size === bytes.length && digest(bytes) === row.file.hash, "content");
  if (!row.chunkManifest) return;
  const nodes = new Map(), chunks = new Map();
  const built = await storeChunkedObject([bytes], {
    putNode(id, file, data) { nodes.set(id, { file, data }); },
    getNode: id => nodes.get(id).data,
    putChunk(hash, data, index, offset) { chunks.set(hash, bytes.subarray(offset, offset + data.length)); },
    getChunk: hash => chunks.get(hash),
  }, { maxBytes: row.file.size, expectedHash: row.file.hash, signal });
  check(built.id === row.object && built.manifest === row.chunkManifest, "chunk_manifest");
  return { nodes, chunks };
}

// This attests assembly only. A custody, name binding or executable
// admission decision requires its own authority and evidence.
function attestation(hash, { actor, role, issued, authority = null }) {
  check(graphId(hash) && token(actor) && ["publisher", "server"].includes(role) &&
    natural(issued) && (authority === null || graphId(authority)), "receipt");
  return { schema: "id.bundle-attestation/v1", operation: "assemble", hash, actor, role, issued, authority };
}

async function sign(hash, signer) {
  const record = attestation(hash, signer);
  const sig = await crypto.subtle.sign("Ed25519", signer.key, encode(record));
  const signature = Array.from(new Uint8Array(sig), n => n.toString(16).padStart(2, "0")).join("");
  return { record, signature };
}

async function trustRecord(trust, record) {
  check(record.actor === trust?.actor && record.role === trust.role &&
    record.authority === (trust.authority ?? null) &&
    (trust.accept === undefined || await trust.accept({ ...record }) === true), "untrusted");
}

async function verifySignature(hash, receipt, trust) {
  const { record, signature } = receipt ?? {};
  check(record && typeof signature === "string" && /^[0-9a-f]{128}$/.test(signature), "receipt");
  const expected = attestation(hash, record);
  check(Object.keys(record).length === Object.keys(expected).length &&
    Object.keys(expected).every(key => record[key] === expected[key]), "receipt");
  const sig = Uint8Array.from(signature.match(/../g), s => parseInt(s, 16));
  check(await crypto.subtle.verify("Ed25519", trust.key, sig, encode(expected)), "signature");
  await trustRecord(trust, expected);
  return { record: expected, signature };
}

function header(ctx, manifest, rows) {
  return { audience: ctx.audience, manifest, files: rows.map(row => row.file) };
}

/** Publish one set, or prepare a private miss set with an opaque session scope. */
export async function assembleBundle(options) {
  const ctx = context(options);
  const { items, target = "native", signer } = options;
  check(Array.isArray(items) && items.length && items.length <= 1000, "membership");
  check(target === "native" || target === "web", "codec");
  const rows = items.map(({ object, file, compressed = false, bytes }) => {
    check(typeof compressed === "boolean" && bytes instanceof Uint8Array && bytes.length === file.size, "member");
    return { ...member(object, file), bytes, codec: compressed ? "raw" : target === "web" ? "brotli" : "zstd" };
  }).sort(order);
  bounds(ctx, rows);
  for (const row of rows) row.bytes = new Uint8Array(row.bytes);
  await preflight(ctx, rows);
  let total = 0;
  const parts = [];
  for (const row of rows) {
    await verifyMember(row, row.bytes, ctx.signal);
    const packed = await compressItem(row.codec, row.bytes, ctx.limits.wireBytes - total);
    total += packed.length;
    check(total <= ctx.limits.wireBytes, "budget");
    parts.push(packed);
  }
  const manifest = bundleManifest(rows.map(({ object, chunkManifest, codec }, i) =>
    ({ object, chunkManifest, codec, length: parts[i].length })));
  const metadata = encode(header(ctx, manifest, rows));
  check(metadata.length <= maxHeader && prefix + metadata.length + total <= ctx.limits.wireBytes, "budget");
  const bytes = new Uint8Array(prefix + metadata.length + total);
  bytes.set(magic);
  new DataView(bytes.buffer).setUint32(magic.length, metadata.length);
  bytes.set(metadata, prefix);
  for (const [i, item] of manifest.items.entries()) bytes.set(parts[i], prefix + metadata.length + item.offset);
  const hash = digest(bytes), receipt = await sign(hash, signer);
  const file = { format: "bytes", hash, kind: "file", label: "id.bundle/v1", size: bytes.length, sources: [] };
  await preflight(ctx, rows);
  return { bytes, hash, object: descriptor(file), file, manifest, receipt, cacheControl: ctx.cacheControl };
}

async function open(ctx, { hash, bytes: input, receipt, trust, expectedObjects }) {
  check(input instanceof Uint8Array && input.length >= prefix && input.length <= ctx.limits.wireBytes, "budget");
  const bytes = new Uint8Array(input);
  check(graphId(hash) && digest(bytes) === hash && magic.every((n, i) => bytes[i] === n), "content");
  const verified = await verifySignature(hash, receipt, trust);
  const length = new DataView(bytes.buffer).getUint32(magic.length);
  check(length > 0 && length <= maxHeader && prefix + length <= bytes.length, "manifest");
  const text = decoder.decode(bytes.subarray(prefix, prefix + length));
  const parsed = JSON.parse(text);
  check(parsed.audience === ctx.audience, "forbidden");
  const manifest = checkBundleManifest(parsed.manifest);
  check(Array.isArray(parsed.files) && parsed.files.length === manifest.items.length && parsed.files.length, "manifest");
  if (expectedObjects !== undefined) {
    check(Array.isArray(expectedObjects) && expectedObjects.length === manifest.items.length &&
      manifest.items.every((entry, i) => entry.object === expectedObjects[i]), "membership");
  }
  const rows = manifest.items.map((entry, i) => {
    const row = member(entry.object, parsed.files[i]);
    check(row.chunkManifest === entry.chunkManifest &&
      (entry.codec !== "raw" || entry.length === row.file.size), "manifest");
    return row;
  });
  bounds(ctx, rows);
  const last = manifest.items.at(-1);
  check(JSON.stringify(header(ctx, manifest, rows)) === text &&
    last.offset + last.length === bytes.length - prefix - length, "manifest");
  await preflight(ctx, rows);
  return { ...verified, manifest, rows, bytes, start: prefix + length };
}

/** The caller supplies pinned identity and a verified release hash, never
 * a signature key or a policy selected by the requesting peer. */
export async function serveBundle(options) {
  const ctx = context(options);
  const { bytes, record, signature, rows } = await open(ctx, options);
  await trustRecord(options.trust, record);
  await preflight(ctx, rows);
  ctx.signal?.throwIfAborted();
  return new Response(bytes, { headers: {
    "cache-control": ctx.cacheControl, "content-type": "application/octet-stream",
    "content-length": String(bytes.length), etag: '"' + record.hash + '"',
    "x-id-bundle-hash": record.hash, "x-id-bundle-receipt": JSON.stringify({ record, signature }),
  } });
}

async function install(ctx, store, { row, bytes, tree }) {
  async function put(id, value) {
    check(await allowed(ctx, row), "forbidden");
    await store.set(id, value);
  }
  if (tree) {
    for (const [hash, data] of tree.chunks) await put(hash, new Uint8Array(data));
    for (const [id, { file, data }] of tree.nodes) {
      await put(file.hash, new Uint8Array(data));
      await put(id, { file });
    }
  }
  await put(row.file.hash, bytes);
  await put(row.object, { file: structuredClone(row.file) });
}

// Telemetry only. A bounded signature groups decoded binary members.
// This is never a parser, admission check, MIME override or execution hint.
// Do not inspect a filename, path, caller label or arbitrary payload text.
function contentClass(format, bytes) {
  if (format !== "bytes") return format === "text" || format === "json" ? format : "other";
  const matches = (offset, signature) => {
    if (offset + signature.length > bytes.length) return false;
    for (let i = 0; i < signature.length; i++)
      if (bytes[offset + i] !== signature.charCodeAt(i)) return false;
    return true;
  };
  if (matches(0, "\0asm\x01\0\0\0")) return "wasm";
  if (matches(0, "\x89PNG\r\n\x1a\n") || matches(0, "\xff\xd8\xff") ||
      matches(0, "GIF87a") || matches(0, "GIF89a")) return "image";
  if (matches(0, "RIFF")) {
    if (matches(8, "WEBP")) return "image";
    if (matches(8, "WAVE")) return "audio";
    if (matches(8, "AVI ")) return "video";
  }
  if (matches(0, "fLaC")) return "audio";
  if (matches(4, "ftyp")) {
    if (matches(8, "M4A ")) return "audio";
    if (matches(8, "M4V ")) return "video";
    if (matches(8, "avif")) return "image";
  }
  return "other";
}

function compressionStats(staged, manifest) {
  const stats = new Map();
  for (const [i, { row, bytes }] of staged.entries()) {
    const { codec, length } = manifest.items[i];
    const type = contentClass(row.file.format, bytes);
    const key = type + "-" + codec;
    if (!stats.has(key)) stats.set(key, { type, codec, original: 0, packed: 0 });
    const entry = stats.get(key);
    entry.original += bytes.length;
    entry.packed += length;
  }
  return [...stats.values()];
}

/** Verify and extract everything before any installed descriptor becomes
 * available. The host owns the account-scoped store and its read policy. */
export async function extractBundle(options) {
  const ctx = context(options);
  const { store, trust, decodeBrotli } = options;
  check(typeof store?.set === "function", "store");
  const { rows, manifest, record, bytes, start } = await open(ctx, options);
  const staged = [];
  for (const [i, row] of rows.entries()) {
    ctx.signal?.throwIfAborted();
    const { codec, offset, length } = manifest.items[i];
    const item = await decompressItem(codec, bytes.subarray(start + offset, start + offset + length),
      row.file.size, decodeBrotli);
    const tree = await verifyMember(row, item, ctx.signal);
    staged.push({ row, bytes: item, tree });
  }
  await trustRecord(trust, record);
  await preflight(ctx, rows);
  // Measure before the destination takes ownership of the decoded buffers.
  const stats = options.measureCompression === true ? compressionStats(staged, manifest) : undefined;
  for (const entry of staged) await install(ctx, store, entry);
  ctx.signal?.throwIfAborted();
  return { hash: record.hash, manifest, objects: rows.map(row => row.object),
    ...(stats && { compression: stats }) };
}

// Apply the same verification and CDC reconstruction to host-supplied
// files and hits in a principal's store as to newly decoded members.
export async function localBundleMember(options) {
  const ctx = context(options);
  const row = member(options.object, options.file);
  bounds(ctx, [row]);
  await preflight(ctx, [row]);
  const input = await options.read(row.file.hash, row.file.size, ctx.signal);
  if (input == null) return false;
  if (!(input instanceof Uint8Array) || input.length !== row.file.size) return false;
  const bytes = new Uint8Array(input);
  if (digest(bytes) !== row.file.hash) return false;
  const tree = await verifyMember(row, bytes, ctx.signal);
  await install(ctx, options.store, { row, bytes, tree });
  return true;
}

// Validate the combined local and remote inventory before any body
// reads. Partial transfers do not get a second decoded-object budget.
export async function checkBundleSet(items, options) {
  const ctx = context(options);
  check(Array.isArray(items) && items.length <= 1000, "membership");
  const rows = items.map(({ object, file }) => member(object, file));
  bounds(ctx, rows);
  await preflight(ctx, rows);
}
