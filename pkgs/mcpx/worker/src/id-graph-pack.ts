// Pure-TypeScript standard BLAKE3-256 and canonical `id.graph-pack/v1|v2`
// encoder for hosted ID graph write operations (`id.graph.link`, `id.blob.put`).
//
// Zero external dependencies; matches:
//   - Official BLAKE3 specification (64-byte blocks, 1024-byte chunks, binary CV tree)
//   - Canonical wire format in `pkgs/id-explorer/graph/pack.mjs`

const IV0 = 0x6a09e667 | 0;
const IV1 = 0xbb67ae85 | 0;
const IV2 = 0x3c6ef372 | 0;
const IV3 = 0xa54ff53a | 0;
const IV4 = 0x510e527f | 0;
const IV5 = 0x9b05688c | 0;
const IV6 = 0x1f83d9ab | 0;
const IV7 = 0x5be0cd19 | 0;

const CHUNK_START = 1;
const CHUNK_END = 2;
const PARENT = 4;
const ROOT = 8;

const BLOCK_LEN = 64;
const CHUNK_LEN = 1024;
const MAX_STACK_DEPTH = 54;

const IS_LE = new Uint8Array(new Uint32Array([1]).buffer)[0] === 1;
const HEX_TABLE: readonly string[] = Array.from({ length: 256 }, (_, i) => i.toString(16).padStart(2, "0"));

const UTF8_ENCODER = new TextEncoder();
const UTF8_DECODER = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true });

export const MAX_PACK_BYTES = 16 << 20;
const MAX_HEADER_BYTES = 8 << 20;
const MAX_PACK_OBJECTS = 1000;

const MAGIC_V1 = UTF8_ENCODER.encode("id.graph-pack/v1\n");
const MAGIC_V2 = UTF8_ENCODER.encode("id.graph-pack/v2\n");
const PREFIX_LEN = MAGIC_V1.length + 4; // 17-byte magic + 4-byte BE header length = 21

export const CANONICAL_ID_RE = /^content\/raw-blake3-256\.[0-9a-f]{64}$/;

function loadPartialBlockWords(bytes: Uint8Array, offset: number, len: number, dst: Int32Array): Int32Array {
  dst.fill(0);
  const fullWords = len >>> 2;
  let off = offset;
  for (let i = 0; i < fullWords; i += 1, off += 4) {
    dst[i] =
      (bytes[off] ?? 0) |
      ((bytes[off + 1] ?? 0) << 8) |
      ((bytes[off + 2] ?? 0) << 16) |
      ((bytes[off + 3] ?? 0) << 24);
  }
  const rem = len & 3;
  if (rem > 0) {
    let w = bytes[off] ?? 0;
    if (rem > 1) w |= (bytes[off + 1] ?? 0) << 8;
    if (rem > 2) w |= (bytes[off + 2] ?? 0) << 16;
    dst[fullWords] = w;
  }
  return dst;
}

function compressBlock(
  cv0: number,
  cv1: number,
  cv2: number,
  cv3: number,
  cv4: number,
  cv5: number,
  cv6: number,
  cv7: number,
  m0: number,
  m1: number,
  m2: number,
  m3: number,
  m4: number,
  m5: number,
  m6: number,
  m7: number,
  m8: number,
  m9: number,
  m10: number,
  m11: number,
  m12: number,
  m13: number,
  m14: number,
  m15: number,
  cntLo: number,
  cntHi: number,
  blockLen: number,
  flags: number,
  out: Int32Array,
  outOff: number,
): void {
  let s0 = cv0 | 0;
  let s1 = cv1 | 0;
  let s2 = cv2 | 0;
  let s3 = cv3 | 0;
  let s4 = cv4 | 0;
  let s5 = cv5 | 0;
  let s6 = cv6 | 0;
  let s7 = cv7 | 0;
  let s8 = IV0;
  let s9 = IV1;
  let s10 = IV2;
  let s11 = IV3;
  let s12 = cntLo | 0;
  let s13 = cntHi | 0;
  let s14 = blockLen | 0;
  let s15 = flags | 0;
  let t = 0;

  for (let r = 0; r < 7; r += 1) {
    // Column 0
    s0 = (s0 + s4 + m0) | 0;
    t = s12 ^ s0;
    s12 = (t >>> 16) | (t << 16);
    s8 = (s8 + s12) | 0;
    t = s4 ^ s8;
    s4 = (t >>> 12) | (t << 20);
    s0 = (s0 + s4 + m1) | 0;
    t = s12 ^ s0;
    s12 = (t >>> 8) | (t << 24);
    s8 = (s8 + s12) | 0;
    t = s4 ^ s8;
    s4 = (t >>> 7) | (t << 25);

    // Column 1
    s1 = (s1 + s5 + m2) | 0;
    t = s13 ^ s1;
    s13 = (t >>> 16) | (t << 16);
    s9 = (s9 + s13) | 0;
    t = s5 ^ s9;
    s5 = (t >>> 12) | (t << 20);
    s1 = (s1 + s5 + m3) | 0;
    t = s13 ^ s1;
    s13 = (t >>> 8) | (t << 24);
    s9 = (s9 + s13) | 0;
    t = s5 ^ s9;
    s5 = (t >>> 7) | (t << 25);

    // Column 2
    s2 = (s2 + s6 + m4) | 0;
    t = s14 ^ s2;
    s14 = (t >>> 16) | (t << 16);
    s10 = (s10 + s14) | 0;
    t = s6 ^ s10;
    s6 = (t >>> 12) | (t << 20);
    s2 = (s2 + s6 + m5) | 0;
    t = s14 ^ s2;
    s14 = (t >>> 8) | (t << 24);
    s10 = (s10 + s14) | 0;
    t = s6 ^ s10;
    s6 = (t >>> 7) | (t << 25);

    // Column 3
    s3 = (s3 + s7 + m6) | 0;
    t = s15 ^ s3;
    s15 = (t >>> 16) | (t << 16);
    s11 = (s11 + s15) | 0;
    t = s7 ^ s11;
    s7 = (t >>> 12) | (t << 20);
    s3 = (s3 + s7 + m7) | 0;
    t = s15 ^ s3;
    s15 = (t >>> 8) | (t << 24);
    s11 = (s11 + s15) | 0;
    t = s7 ^ s11;
    s7 = (t >>> 7) | (t << 25);

    // Diagonal 0
    s0 = (s0 + s5 + m8) | 0;
    t = s15 ^ s0;
    s15 = (t >>> 16) | (t << 16);
    s10 = (s10 + s15) | 0;
    t = s5 ^ s10;
    s5 = (t >>> 12) | (t << 20);
    s0 = (s0 + s5 + m9) | 0;
    t = s15 ^ s0;
    s15 = (t >>> 8) | (t << 24);
    s10 = (s10 + s15) | 0;
    t = s5 ^ s10;
    s5 = (t >>> 7) | (t << 25);

    // Diagonal 1
    s1 = (s1 + s6 + m10) | 0;
    t = s12 ^ s1;
    s12 = (t >>> 16) | (t << 16);
    s11 = (s11 + s12) | 0;
    t = s6 ^ s11;
    s6 = (t >>> 12) | (t << 20);
    s1 = (s1 + s6 + m11) | 0;
    t = s12 ^ s1;
    s12 = (t >>> 8) | (t << 24);
    s11 = (s11 + s12) | 0;
    t = s6 ^ s11;
    s6 = (t >>> 7) | (t << 25);

    // Diagonal 2
    s2 = (s2 + s7 + m12) | 0;
    t = s13 ^ s2;
    s13 = (t >>> 16) | (t << 16);
    s8 = (s8 + s13) | 0;
    t = s7 ^ s8;
    s7 = (t >>> 12) | (t << 20);
    s2 = (s2 + s7 + m13) | 0;
    t = s13 ^ s2;
    s13 = (t >>> 8) | (t << 24);
    s8 = (s8 + s13) | 0;
    t = s7 ^ s8;
    s7 = (t >>> 7) | (t << 25);

    // Diagonal 3
    s3 = (s3 + s4 + m14) | 0;
    t = s14 ^ s3;
    s14 = (t >>> 16) | (t << 16);
    s9 = (s9 + s14) | 0;
    t = s4 ^ s9;
    s4 = (t >>> 12) | (t << 20);
    s3 = (s3 + s4 + m15) | 0;
    t = s14 ^ s3;
    s14 = (t >>> 8) | (t << 24);
    s9 = (s9 + s14) | 0;
    t = s4 ^ s9;
    s4 = (t >>> 7) | (t << 25);

    if (r < 6) {
      const n0 = m2,
        n1 = m6,
        n2 = m3,
        n3 = m10;
      const n4 = m7,
        n5 = m0,
        n6 = m4,
        n7 = m13;
      const n8 = m1,
        n9 = m11,
        n10 = m12,
        n11 = m5;
      const n12 = m9,
        n13 = m14,
        n14 = m15,
        n15 = m8;
      m0 = n0;
      m1 = n1;
      m2 = n2;
      m3 = n3;
      m4 = n4;
      m5 = n5;
      m6 = n6;
      m7 = n7;
      m8 = n8;
      m9 = n9;
      m10 = n10;
      m11 = n11;
      m12 = n12;
      m13 = n13;
      m14 = n14;
      m15 = n15;
    }
  }

  out[outOff] = s0 ^ s8;
  out[outOff + 1] = s1 ^ s9;
  out[outOff + 2] = s2 ^ s10;
  out[outOff + 3] = s3 ^ s11;
  out[outOff + 4] = s4 ^ s12;
  out[outOff + 5] = s5 ^ s13;
  out[outOff + 6] = s6 ^ s14;
  out[outOff + 7] = s7 ^ s15;
}

function compressChunk(
  bytes: Uint8Array,
  offset: number,
  len: number,
  counter: number,
  extraFlags: number,
  out: Int32Array,
  outOff: number,
  scratchBlock: Int32Array,
  scratchDigest: Int32Array,
): void {
  let cv0 = IV0;
  let cv1 = IV1;
  let cv2 = IV2;
  let cv3 = IV3;
  let cv4 = IV4;
  let cv5 = IV5;
  let cv6 = IV6;
  let cv7 = IV7;
  const cntLo = counter | 0;
  const cntHi = Math.floor(counter / 0x100000000) | 0;

  if (len === 0) {
    compressBlock(
      cv0,
      cv1,
      cv2,
      cv3,
      cv4,
      cv5,
      cv6,
      cv7,
      0,
      0,
      0,
      0,
      0,
      0,
      0,
      0,
      0,
      0,
      0,
      0,
      0,
      0,
      0,
      0,
      cntLo,
      cntHi,
      0,
      CHUNK_START | CHUNK_END | extraFlags,
      out,
      outOff,
    );
    return;
  }

  const end = offset + len;
  const canDirect = IS_LE && ((bytes.byteOffset + offset) & 3) === 0;
  const words = canDirect ? new Int32Array(bytes.buffer, bytes.byteOffset + offset, len >>> 2) : null;
  let pos = offset;
  let wOff = 0;
  let blockFlags = CHUNK_START;

  for (;;) {
    const remaining = end - pos;
    const isLast = remaining <= BLOCK_LEN;
    const blockLen = isLast ? remaining : BLOCK_LEN;
    const flags = isLast ? blockFlags | CHUNK_END | extraFlags : blockFlags;
    const dst = isLast ? out : scratchDigest;
    const dstOff = isLast ? outOff : 0;

    if (words !== null && blockLen === BLOCK_LEN) {
      compressBlock(
        cv0,
        cv1,
        cv2,
        cv3,
        cv4,
        cv5,
        cv6,
        cv7,
        words[wOff]!,
        words[wOff + 1]!,
        words[wOff + 2]!,
        words[wOff + 3]!,
        words[wOff + 4]!,
        words[wOff + 5]!,
        words[wOff + 6]!,
        words[wOff + 7]!,
        words[wOff + 8]!,
        words[wOff + 9]!,
        words[wOff + 10]!,
        words[wOff + 11]!,
        words[wOff + 12]!,
        words[wOff + 13]!,
        words[wOff + 14]!,
        words[wOff + 15]!,
        cntLo,
        cntHi,
        BLOCK_LEN,
        flags,
        dst,
        dstOff,
      );
      wOff += 16;
    } else {
      const m = loadPartialBlockWords(bytes, pos, blockLen, scratchBlock);
      compressBlock(
        cv0,
        cv1,
        cv2,
        cv3,
        cv4,
        cv5,
        cv6,
        cv7,
        m[0]!,
        m[1]!,
        m[2]!,
        m[3]!,
        m[4]!,
        m[5]!,
        m[6]!,
        m[7]!,
        m[8]!,
        m[9]!,
        m[10]!,
        m[11]!,
        m[12]!,
        m[13]!,
        m[14]!,
        m[15]!,
        cntLo,
        cntHi,
        blockLen,
        flags,
        dst,
        dstOff,
      );
    }

    if (isLast) return;
    cv0 = scratchDigest[0]!;
    cv1 = scratchDigest[1]!;
    cv2 = scratchDigest[2]!;
    cv3 = scratchDigest[3]!;
    cv4 = scratchDigest[4]!;
    cv5 = scratchDigest[5]!;
    cv6 = scratchDigest[6]!;
    cv7 = scratchDigest[7]!;
    pos += BLOCK_LEN;
    blockFlags = 0;
  }
}

function compressParent(
  left: Int32Array,
  leftOff: number,
  right: Int32Array,
  rightOff: number,
  flags: number,
  out: Int32Array,
  outOff: number,
): void {
  compressBlock(
    IV0,
    IV1,
    IV2,
    IV3,
    IV4,
    IV5,
    IV6,
    IV7,
    left[leftOff]!,
    left[leftOff + 1]!,
    left[leftOff + 2]!,
    left[leftOff + 3]!,
    left[leftOff + 4]!,
    left[leftOff + 5]!,
    left[leftOff + 6]!,
    left[leftOff + 7]!,
    right[rightOff]!,
    right[rightOff + 1]!,
    right[rightOff + 2]!,
    right[rightOff + 3]!,
    right[rightOff + 4]!,
    right[rightOff + 5]!,
    right[rightOff + 6]!,
    right[rightOff + 7]!,
    0,
    0,
    BLOCK_LEN,
    PARENT | flags,
    out,
    outOff,
  );
}

function computeBlake3Words(bytes: Uint8Array): Int32Array {
  const cv = new Int32Array(8);
  const scratchBlock = new Int32Array(16);
  const scratchDigest = new Int32Array(8);
  const len = bytes.length;
  if (len <= CHUNK_LEN) {
    compressChunk(bytes, 0, len, 0, ROOT, cv, 0, scratchBlock, scratchDigest);
    return cv;
  }

  const stack = new Int32Array(MAX_STACK_DEPTH * 8);
  const fullChunks = Math.floor((len - 1) / CHUNK_LEN);
  let stackDepth = 0;
  for (let i = 0; i < fullChunks; i += 1) {
    compressChunk(bytes, i * CHUNK_LEN, CHUNK_LEN, i, 0, cv, 0, scratchBlock, scratchDigest);
    let total = i + 1;
    while ((total & 1) === 0) {
      stackDepth -= 1;
      compressParent(stack, stackDepth * 8, cv, 0, 0, cv, 0);
      total = Math.floor(total / 2);
    }
    const dst = stackDepth * 8;
    for (let k = 0; k < 8; k += 1) stack[dst + k] = cv[k]!;
    stackDepth += 1;
  }

  const lastOff = fullChunks * CHUNK_LEN;
  compressChunk(bytes, lastOff, len - lastOff, fullChunks, 0, cv, 0, scratchBlock, scratchDigest);
  while (stackDepth > 0) {
    stackDepth -= 1;
    const flags = stackDepth === 0 ? ROOT : 0;
    compressParent(stack, stackDepth * 8, cv, 0, flags, cv, 0);
  }
  return cv;
}

/** One-shot standard BLAKE3-256 returning a 32-byte Uint8Array. */
export function blake3(bytes: Uint8Array): Uint8Array {
  const words = computeBlake3Words(bytes);
  const out = new Uint8Array(32);
  for (let i = 0; i < 8; i += 1) {
    const w = words[i]!;
    const j = i * 4;
    out[j] = w & 0xff;
    out[j + 1] = (w >>> 8) & 0xff;
    out[j + 2] = (w >>> 16) & 0xff;
    out[j + 3] = (w >>> 24) & 0xff;
  }
  return out;
}

/** One-shot standard BLAKE3-256 returning a 64-character lowercase hex digest. */
export function blake3Hex(bytes: Uint8Array): string {
  const words = computeBlake3Words(bytes);
  let out = "";
  for (let i = 0; i < 8; i += 1) {
    const w = words[i]!;
    out +=
      HEX_TABLE[w & 0xff]! +
      HEX_TABLE[(w >>> 8) & 0xff]! +
      HEX_TABLE[(w >>> 16) & 0xff]! +
      HEX_TABLE[(w >>> 24) & 0xff]!;
  }
  return out;
}

export function isCanonicalId(value: unknown): value is string {
  return typeof value === "string" && CANONICAL_ID_RE.test(value);
}

export function graphDigest(bytes: Uint8Array): string {
  return `content/raw-blake3-256.${blake3Hex(bytes)}`;
}

export function codepointOrder(a: string, b: string): number {
  let i = 0;
  while (i < a.length && i < b.length) {
    const pa = a.codePointAt(i)!;
    const pb = b.codePointAt(i)!;
    const diff = pa - pb;
    if (diff !== 0) return diff;
    i += pa > 0xffff ? 2 : 1;
  }
  return a.length - b.length;
}

export interface FileDescriptor {
  format: "bytes" | "text" | "json" | "record";
  hash: string;
  kind: "file";
  label: string;
  size: number;
  sources: string[];
}

export interface PropertyDescriptor {
  key: string;
  kind: "property";
  subject: string;
  value: boolean | number | string;
}

export interface LinkDescriptor {
  from: string;
  kind: "link";
  note: string;
  relation: string;
  to: string;
  undirected?: true;
}

export type GraphDescriptor = FileDescriptor | PropertyDescriptor | LinkDescriptor;

function requireValid(condition: unknown, message: string): asserts condition {
  if (!condition) throw new Error(message);
}

function validateLabel(s: unknown, limit = 1024): asserts s is string {
  requireValid(
    typeof s === "string" &&
      s.length <= limit &&
      /[^\p{White_Space}\x1c-\x1f]/u.test(s) &&
      !/[\ud800-\udfff]/u.test(s) &&
      UTF8_ENCODER.encode(s).length <= limit,
    "Missing, invalid or oversized label",
  );
}

function validateExactFields(obj: unknown, expected: readonly string[]): asserts obj is Record<string, unknown> {
  requireValid(
    obj !== null &&
      typeof obj === "object" &&
      !Array.isArray(obj) &&
      Object.keys(obj).length === expected.length &&
      expected.every((k) => Object.hasOwn(obj, k)),
    "Invalid descriptor fields",
  );
}

function checkId(id: unknown): asserts id is string {
  requireValid(isCanonicalId(id), "Expected a canonical BLAKE3 ID");
}

/**
 * Validate and rebuild a graph descriptor with canonical sorted keys matching
 * `pkgs/id-explorer/graph/pack.mjs:canonical()`.
 */
export function canonicalizeDescriptor(obj: unknown): GraphDescriptor {
  requireValid(obj !== null && typeof obj === "object" && !Array.isArray(obj), "Expected a descriptor object");
  const rec = obj as Record<string, unknown>;
  if (rec["kind"] === "file") {
    validateExactFields(rec, ["format", "hash", "kind", "label", "size", "sources"]);
    const format = rec["format"];
    const hash = rec["hash"];
    const name = rec["label"];
    const size = rec["size"];
    const sources = rec["sources"];
    checkId(hash);
    requireValid(typeof size === "number" && Number.isSafeInteger(size) && size >= 0, "Invalid content size");
    requireValid(
      format === "bytes" || format === "text" || format === "json" || format === "record",
      "Unknown format",
    );
    validateLabel(name);
    requireValid(Array.isArray(sources) && sources.length <= 64, "Invalid sources");
    const outSources: string[] = [];
    for (let i = 0; i < sources.length; i += 1) {
      const src = sources[i];
      validateLabel(src);
      if (i > 0) {
        requireValid(codepointOrder(outSources[i - 1]!, src) < 0, "Sources must be sorted and unique");
      }
      outSources.push(src);
    }
    return { format, hash, kind: "file", label: name, size, sources: outSources };
  }
  if (rec["kind"] === "property") {
    validateExactFields(rec, ["key", "kind", "subject", "value"]);
    const key = rec["key"];
    const subject = rec["subject"];
    const value = rec["value"];
    checkId(subject);
    validateLabel(key, 128);
    requireValid(
      typeof value === "boolean" ||
        (typeof value === "number" && Number.isSafeInteger(value)) ||
        (typeof value === "string" &&
          value.length <= 4096 &&
          !/[\ud800-\udfff]/u.test(value) &&
          UTF8_ENCODER.encode(value).length <= 4096),
      "Expected text up to 4 KiB, a safe integer or a boolean",
    );
    return { key, kind: "property", subject, value };
  }
  requireValid(rec["kind"] === "link", "Unknown descriptor");
  const expectedKeys = ["from", "kind", "note", "relation", "to"];
  if (Object.hasOwn(rec, "undirected")) expectedKeys.push("undirected");
  validateExactFields(rec, expectedKeys);
  const from = rec["from"];
  const note = rec["note"];
  const relation = rec["relation"];
  const to = rec["to"];
  checkId(from);
  checkId(to);
  validateLabel(relation, 128);
  requireValid(typeof note === "string", "Invalid link note");
  if (note !== "") validateLabel(note, 4096);
  if (Object.hasOwn(rec, "undirected")) {
    requireValid(rec["undirected"] === true && from <= to, "Expected a canonical undirected link");
    return { from, kind: "link", note, relation, to, undirected: true };
  }
  return { from, kind: "link", note, relation, to };
}

export function computeDescriptorId(obj: GraphDescriptor): string {
  return graphDigest(UTF8_ENCODER.encode(JSON.stringify(canonicalizeDescriptor(obj))));
}

export interface PackedGraphMetadata {
  bytes: Uint8Array;
  version: "v1" | "v2";
  rootId: string;
  headerBytes: Uint8Array;
}

/**
 * Pack a metadata-only (`full: false`) canonical `id.graph-pack/v1` or `v2`
 * binary envelope matching `pkgs/id-explorer/graph/pack.mjs:pack(state, false)`.
 */
export function packGraphMetadata(input: ReadonlyMap<string, GraphDescriptor>): PackedGraphMetadata {
  requireValid(input.size > 0 && input.size <= MAX_PACK_OBJECTS, "Expected 1..1000 graph objects");
  const objects = new Map<string, GraphDescriptor>();
  let objectBytes = 0;
  for (const [id, rawObj] of input) {
    checkId(id);
    const normalized = canonicalizeDescriptor(rawObj);
    const serialized = UTF8_ENCODER.encode(JSON.stringify(normalized));
    requireValid(graphDigest(serialized) === id, "Descriptor digest mismatch");
    if (objects.has(id)) continue;
    objectBytes += serialized.byteLength;
    requireValid(objectBytes <= MAX_HEADER_BYTES && objects.size < MAX_PACK_OBJECTS, "Graph pack exceeds limits");
    objects.set(id, normalized);
  }

  const sorted: Record<string, GraphDescriptor> = Object.create(null) as Record<string, GraphDescriptor>;
  let version: "v1" | "v2" = "v1";
  for (const id of [...objects.keys()].sort()) {
    const obj = objects.get(id)!;
    if (obj.kind === "link") {
      requireValid(objects.has(obj.from) && objects.has(obj.to), "Unresolved link");
      if (obj.undirected) version = "v2";
    } else if (obj.kind === "property") {
      requireValid(objects.has(obj.subject), "Unresolved property subject");
      version = "v2";
    }
    sorted[id] = obj;
  }

  const magic = version === "v2" ? MAGIC_V2 : MAGIC_V1;
  const headerBytes = UTF8_ENCODER.encode(JSON.stringify({ full: false, objects: sorted }));
  requireValid(headerBytes.byteLength <= MAX_HEADER_BYTES, "Header exceeds 8 MiB");
  const total = PREFIX_LEN + headerBytes.byteLength;
  requireValid(total <= MAX_PACK_BYTES, "Graph pack exceeds 16 MiB");

  const output = new Uint8Array(total);
  output.set(magic, 0);
  new DataView(output.buffer, output.byteOffset, output.byteLength).setUint32(magic.byteLength, headerBytes.byteLength);
  output.set(headerBytes, PREFIX_LEN);
  return {
    bytes: output,
    version,
    rootId: graphDigest(output),
    headerBytes,
  };
}

/**
 * Unpack and strictly verify a canonical metadata-only (`full: false`)
 * `id.graph-pack/v1|v2` envelope.
 */
export function unpackGraphMetadata(bytes: Uint8Array): {
  version: "v1" | "v2";
  full: boolean;
  objects: Map<string, GraphDescriptor>;
} {
  requireValid(bytes.byteLength >= PREFIX_LEN && bytes.byteLength <= MAX_PACK_BYTES, "Invalid graph pack size");
  const isV1 = MAGIC_V1.every((b, i) => bytes[i] === b);
  const isV2 = MAGIC_V2.every((b, i) => bytes[i] === b);
  requireValid(isV1 || isV2, "Invalid graph pack magic");
  const headerLen = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength).getUint32(MAGIC_V1.byteLength);
  const end = PREFIX_LEN + headerLen;
  requireValid(headerLen > 0 && headerLen <= MAX_HEADER_BYTES && end <= bytes.byteLength, "Invalid header length");
  const parsed = JSON.parse(UTF8_DECODER.decode(bytes.subarray(PREFIX_LEN, end))) as {
    full?: unknown;
    objects?: unknown;
  };
  requireValid(typeof parsed.full === "boolean", "Invalid graph pack mode");
  requireValid(
    parsed.objects !== null && typeof parsed.objects === "object" && !Array.isArray(parsed.objects),
    "Invalid graph pack objects",
  );
  const entries = Object.entries(parsed.objects as Record<string, unknown>);
  const normalized = new Map<string, GraphDescriptor>();
  for (const [id, obj] of entries) {
    normalized.set(id, canonicalizeDescriptor(obj));
  }
  const repacked = packGraphMetadata(normalized);
  requireValid(repacked.version === (isV2 ? "v2" : "v1"), "Graph pack version does not match its contents");
  if (!parsed.full) {
    requireValid(
      repacked.headerBytes.byteLength === headerLen &&
        repacked.headerBytes.every((b, i) => bytes[PREFIX_LEN + i] === b) &&
        end === bytes.byteLength,
      "Noncanonical graph pack header or trailing data",
    );
  }
  return { version: repacked.version, full: parsed.full, objects: normalized };
}

export interface CanonicalLinkPackResult {
  bytes: Uint8Array;
  version: "v1" | "v2";
  rootId: string;
  linkId: string;
  from: string;
  to: string;
  relation: string;
  note: string;
  undirected: boolean;
}

/**
 * Build a canonical `id.graph-pack/v1` (directed) or `id.graph-pack/v2`
 * (undirected, enforcing `from <= to`) link pack ready to POST to
 * `POST /try/graph/api?room=connections`.
 */
export function buildCanonicalLinkPack(input: {
  fromId: string;
  fromObj: unknown;
  toId: string;
  toObj: unknown;
  relation: string;
  note?: string;
  undirected?: boolean;
}): CanonicalLinkPackResult {
  checkId(input.fromId);
  checkId(input.toId);
  const canonicalFrom = canonicalizeDescriptor(input.fromObj);
  const canonicalTo = canonicalizeDescriptor(input.toObj);
  requireValid(computeDescriptorId(canonicalFrom) === input.fromId, "from descriptor digest mismatch");
  requireValid(computeDescriptorId(canonicalTo) === input.toId, "to descriptor digest mismatch");

  const undirected = input.undirected === true;
  let from = input.fromId;
  let to = input.toId;
  if (undirected && from > to) {
    [from, to] = [to, from];
  }
  const note = input.note ?? "";
  const linkObj: LinkDescriptor = undirected
    ? { from, kind: "link", note, relation: input.relation, to, undirected: true }
    : { from, kind: "link", note, relation: input.relation, to };
  const canonicalLink = canonicalizeDescriptor(linkObj) as LinkDescriptor;
  const linkId = computeDescriptorId(canonicalLink);

  const objects = new Map<string, GraphDescriptor>();
  objects.set(input.fromId, canonicalFrom);
  objects.set(input.toId, canonicalTo);
  objects.set(linkId, canonicalLink);

  const packed = packGraphMetadata(objects);
  return {
    bytes: packed.bytes,
    version: packed.version,
    rootId: packed.rootId,
    linkId,
    from,
    to,
    relation: canonicalLink.relation,
    note: canonicalLink.note,
    undirected,
  };
}
