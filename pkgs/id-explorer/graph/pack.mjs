// ID graph packs. The canonical bytes are shared with pkgs/id/scripts/graph/collection.py.
import { blake3Hex } from "./blake3.mjs";

export const MAX_PACK = 16 << 20;
const MAX_HEADER = 8 << 20;
const MAX_OBJECTS = 1000;
const utf8 = new TextEncoder();
const v1 = utf8.encode("id.graph-pack/v1\n");
const v2 = utf8.encode("id.graph-pack/v2\n");
const prefix = v1.length + 4;
const rawId = /^content\/raw-blake3-256\.[0-9a-f]{64}$/;

function requireValid(condition, message) {
  if (!condition) throw new Error(message);
}

export function digest(bytes) {
  requireValid(bytes instanceof Uint8Array, "Expected binary content");
  return "content/raw-blake3-256." + blake3Hex(bytes);
}

// Python compares Unicode scalars. JS's default sort compares UTF-16 code units.
export function codepointOrder(a, b) {
  let i = 0;
  while (i < a.length && i < b.length) {
    const point = a.codePointAt(i);
    const diff = point - b.codePointAt(i);
    if (diff) return diff;
    i += point > 0xffff ? 2 : 1;
  }
  return a.length - b.length;
}

function label(s, limit = 1024) {
  // Equivalent to Python's str.strip() and strict UTF-8 encode.
  requireValid(typeof s === "string" && s.length <= limit &&
    /[^\p{White_Space}\x1c-\x1f]/u.test(s) && !/[\ud800-\udfff]/u.test(s) &&
    utf8.encode(s).length <= limit, "Missing, invalid or oversized label");
}

function fields(obj, expected) {
  requireValid(obj && typeof obj === "object" && !Array.isArray(obj) &&
    Object.keys(obj).length === expected.length &&
    expected.every(key => Object.hasOwn(obj, key)), "Invalid descriptor fields");
}

function checkId(id) {
  requireValid(typeof id === "string" && rawId.test(id), "Expected a canonical BLAKE3 ID");
}

// Build fresh records in sorted field order. No input-supplied JSON serializers.
function canonical(obj) {
  if (obj?.kind === "file") {
    fields(obj, ["format", "hash", "kind", "label", "size", "sources"]);
    const { format, hash, kind, label: name, size, sources } = obj;
    checkId(hash);
    // Up to Number.MAX_SAFE_INTEGER, as in collection.py and portable_graph.rs.
    requireValid(Number.isSafeInteger(size) && size >= 0, "Invalid content size");
    requireValid(["bytes", "text", "json", "record"].includes(format), "Unknown format");
    label(name);
    requireValid(Array.isArray(sources) && sources.length <= 64, "Invalid sources");
    for (let i = 0; i < sources.length; i++) {
      label(sources[i]);
      if (i) requireValid(codepointOrder(sources[i - 1], sources[i]) < 0, "Sources must be sorted and unique");
    }
    return { format, hash, kind, label: name, size, sources: [...sources] };
  }
  if (obj?.kind === "property") {
    fields(obj, ["key", "kind", "subject", "value"]);
    const { key, kind, subject, value } = obj;
    checkId(subject);
    label(key, 128);
    requireValid(typeof value === "boolean" || Number.isSafeInteger(value) ||
      (typeof value === "string" && value.length <= 4096 && !/[\ud800-\udfff]/u.test(value) &&
        utf8.encode(value).length <= 4096), "Expected text up to 4 KiB, a safe integer or a boolean");
    return { key, kind, subject, value };
  }
  requireValid(obj?.kind === "link", "Unknown descriptor");
  const keys = ["from", "kind", "note", "relation", "to"];
  if (Object.hasOwn(obj, "undirected")) keys.push("undirected");
  fields(obj, keys);
  const { from, kind, note, relation, to } = obj;
  checkId(from);
  checkId(to);
  label(relation, 128);
  if (note !== "") label(note, 4096);
  if (Object.hasOwn(obj, "undirected")) {
    requireValid(obj.undirected === true && from <= to, "Expected a canonical undirected link");
    return { from, kind, note, relation, to, undirected: true };
  }
  return { from, kind, note, relation, to };
}

export function descriptor(obj) {
  return digest(utf8.encode(JSON.stringify(canonical(obj))));
}

// Check each input before deduplication so a later valid copy cannot mask a bad one.
// Resolve links after combining inputs, allowing a delta to refer to an existing file.
function inventory(inputs, full) {
  requireValid(typeof full === "boolean", "Invalid graph pack mode");
  const objects = new Map();
  const sizes = new Map();
  let objectBytes = 0;
  for (const input of inputs) {
    requireValid(input instanceof Map && input.size <= MAX_OBJECTS, "Expected at most 1000 objects");
    for (const [id, obj] of input) {
      checkId(id);
      const normalized = canonical(obj);
      const bytes = utf8.encode(JSON.stringify(normalized));
      requireValid(digest(bytes) === id, "Descriptor digest mismatch");
      if (objects.has(id)) continue;
      objectBytes += bytes.length;
      requireValid(objectBytes <= MAX_HEADER && objects.size < MAX_OBJECTS, "Collection exceeds browser limits");
      objects.set(id, normalized);
      if (normalized.kind === "file") {
        const { hash, size } = normalized;
        requireValid(!sizes.has(hash) || sizes.get(hash) === size, "Conflicting content sizes");
        sizes.set(hash, size);
      }
    }
  }
  const sorted = Object.create(null);
  let magic = v1;
  for (const id of [...objects.keys()].sort()) {
    const obj = objects.get(id);
    if (obj.kind === "link") {
      requireValid(objects.has(obj.from) && objects.has(obj.to), "Unresolved link");
      if (obj.undirected) magic = v2;
    } else if (obj.kind === "property") {
      requireValid(objects.has(obj.subject), "Unresolved property subject");
      magic = v2;
    }
    sorted[id] = obj;
  }
  const header = utf8.encode(JSON.stringify({ full, objects: sorted }));
  requireValid(header.length <= MAX_HEADER, "Header exceeds 8 MiB");
  return { objects, header, sizes, magic };
}

function checkBlob(hash, bytes, size) {
  requireValid(bytes instanceof Uint8Array && bytes.length === size && digest(bytes) === hash,
    "Missing, unreferenced or damaged content");
}

export function merge(a, b) {
  const { objects, sizes, header } = inventory([a.objects, b.objects], true);
  const blobs = new Map();
  let total = prefix + header.length;
  for (const input of [a.blobs, b.blobs]) {
    requireValid(input instanceof Map && input.size <= sizes.size, "Unexpected blob map");
    for (const [hash, bytes] of input) {
      requireValid(bytes instanceof Uint8Array && bytes.length <= MAX_PACK, "Invalid blob");
      checkBlob(hash, bytes, sizes.get(hash));
      if (blobs.has(hash)) continue;
      total += bytes.length;
      requireValid(total <= MAX_PACK, "Collection exceeds 16 MiB");
      blobs.set(hash, new Uint8Array(bytes));
    }
  }
  return { objects, blobs };
}

export function pack(state, full = false) {
  const { header, sizes, magic } = inventory([state.objects], full);
  const hashes = full ? [...sizes.keys()].sort() : [];
  const total = hashes.reduce((n, hash) => n + sizes.get(hash), prefix + header.length);
  requireValid(total <= MAX_PACK, "Graph pack exceeds 16 MiB");
  const output = new Uint8Array(total);
  output.set(magic);
  new DataView(output.buffer).setUint32(magic.length, header.length);
  output.set(header, prefix);
  let offset = prefix + header.length;
  for (const hash of hashes) {
    const bytes = state.blobs.get(hash);
    checkBlob(hash, bytes, sizes.get(hash));
    output.set(bytes, offset);
    offset += bytes.length;
  }
  return output;
}

export function unpack(bytes) {
  requireValid(bytes instanceof Uint8Array && bytes.length >= prefix && bytes.length <= MAX_PACK &&
    [v1, v2].some(m => m.every((byte, i) => bytes[i] === byte)), "Invalid graph pack or exceeds 16 MiB");
  const length = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength).getUint32(v1.length);
  let offset = prefix + length;
  requireValid(length > 0 && length <= MAX_HEADER && offset <= bytes.length, "Invalid graph pack header length");
  const text = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(bytes.subarray(prefix, offset));
  const parsed = JSON.parse(text);
  requireValid(parsed?.objects && typeof parsed.objects === "object" && !Array.isArray(parsed.objects),
    "Invalid graph pack header");
  requireValid(Object.keys(parsed.objects).length <= MAX_OBJECTS, "Expected at most 1000 objects");
  const { objects, sizes, header, magic } = inventory([new Map(Object.entries(parsed.objects))], parsed.full);
  requireValid(magic.every((byte, i) => bytes[i] === byte), "Graph pack version does not match its contents");
  // Byte equality rejects duplicate keys, noncanonical escaping, extra fields and whitespace.
  requireValid(header.length === length && header.every((byte, i) => bytes[prefix + i] === byte),
    "Noncanonical graph pack header");
  const blobs = new Map();
  if (parsed.full) {
    for (const hash of [...sizes.keys()].sort()) {
      const size = sizes.get(hash);
      requireValid(offset + size <= bytes.length, "Truncated content");
      const blob = new Uint8Array(bytes.subarray(offset, offset + size));
      checkBlob(hash, blob, size);
      blobs.set(hash, blob);
      offset += size;
    }
  }
  requireValid(offset === bytes.length, "Trailing data");
  return { objects, blobs };
}

// Membership only. Boot is a use of id.bundle/v1, never a graph-pack
// variant. Distinct descriptors may legitimately use identical content.
export function bootMembers(events, listed = []) {
  requireValid(Array.isArray(events) && events.length <= 256 &&
    Array.isArray(listed) && listed.length <= MAX_OBJECTS, "Invalid boot references");
  const refs = new Map();
  for (const { ref, binding, bytes, error } of events) {
    requireValid(error === undefined, "A refused graph read cannot supply a boot dependency");
    // A page pins the immutable result snapshot, never just its first slice.
    const snapshot = binding?.schema === "id.graph.page/v1" ? binding.snapshot : undefined;
    const id = snapshot ?? (binding ? binding.object : ref);
    checkId(id);
    const content = snapshot ?? (binding ? binding.content : digest(bytes));
    checkId(content);
    requireValid(!refs.has(id) || refs.get(id).content === content, "Conflicting boot observations");
    refs.set(id, { ref: id, content, observed: true, listed: false });
  }
  for (const ref of listed) {
    checkId(ref);
    const row = refs.get(ref) ?? { ref, observed: false };
    refs.set(ref, { ...row, listed: true });
  }
  requireValid(refs.size <= MAX_OBJECTS, "Too many boot references");
  return [...refs.values()].sort((a, b) => codepointOrder(a.ref, b.ref));
}
