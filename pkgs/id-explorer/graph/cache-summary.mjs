// Per-session negotiation hints for a single authenticated upstream and
// classification tier. Never use these hints as evidence of access or bytes.
import { digest } from "./pack.mjs";
import { graphId, requireRead } from "./read-pull.mjs";

export const MAX_SUMMARY_BYTES = 16 << 10;
export const SMALL_EXACT = 64;
export const SYNC_EXACT = 256;
const maxSets = 12, maxMembers = 65536;
const schema = "id.cache-summary/v1";
const encoder = new TextEncoder(), decoder = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true });
const encode = value => encoder.encode(JSON.stringify(value));
const token = value => typeof value === "string" && /^[a-zA-Z0-9._-]{1,128}$/.test(value);
const valid = ok => requireRead(ok, "cache-summary");
const budget = ok => requireRead(ok, "cache-budget");
const allowed = ok => requireRead(ok, "forbidden");

function context({ scope, entitled, classify, resolveSet, maxBytes = MAX_SUMMARY_BYTES, fullSync = false }) {
  const { upstream, tier, session } = scope ?? {};
  valid(token(upstream) && token(session) && ["public", "account", "private"].includes(tier) &&
    typeof entitled === "function" && typeof classify === "function" && typeof fullSync === "boolean");
  budget(Number.isSafeInteger(maxBytes) && maxBytes > 0 && maxBytes <= MAX_SUMMARY_BYTES);
  const pin = Object.freeze({ upstream, tier, session });
  let remaining = maxMembers;
  return {
    scope: pin, maxBytes, fullSync,
    async check() { allowed(await entitled(pin) === true); },
    async visible(hash) { return await classify(hash, pin) === tier; },
    async members(set) {
      // Only the trusted host can map a set ID to its verified closure.
      valid(typeof resolveSet === "function");
      const rows = await resolveSet(set, pin);
      valid(Array.isArray(rows) && rows.length > 0);
      budget(rows.length <= remaining);
      remaining -= rows.length;
      const hashes = [...new Set(rows)].sort();
      valid(hashes.every(graphId));
      return hashes;
    },
  };
}

function declaration(row) {
  const { id, kind } = row ?? {};
  valid(graphId(id) && ["release", "bundle", "offline"].includes(kind));
  return Object.freeze({ kind, id });
}

// Seven independent 32-bit words of a content digest. A single traversal
// defines both insertion and lookup, including the final partial byte.
function probe(bits, hash, insert) {
  const hex = hash.slice(-64);
  for (let i = 0; i < 56; i += 8) {
    const index = Number.parseInt(hex.slice(i, i + 8), 16) % (bits.length * 8);
    const mask = 1 << (index % 8);
    if (insert) bits[index >>> 3] |= mask;
    else if (!(bits[index >>> 3] & mask)) return false;
  }
  return true;
}

function lengthFor(mode, count, ctx) {
  valid(Number.isSafeInteger(count) && count >= 0 && count <= maxMembers);
  if (mode === "exact") {
    budget(count <= (ctx.fullSync ? SYNC_EXACT : SMALL_EXACT));
    return count * 32;
  }
  valid(mode === "bloom" && count > SMALL_EXACT);
  return Math.ceil(count * 6 / 5); // 9.6 bits per item, about 1% false positives
}

function hashBytes(hash) {
  const result = new Uint8Array(32);
  const hex = hash.slice(-64);
  for (let i = 0; i < 32; i++) result[i] = Number.parseInt(hex.slice(i * 2, i * 2 + 2), 16);
  return result;
}

function contentId(bytes) {
  return "content/raw-blake3-256." + Array.from(bytes, b => b.toString(16).padStart(2, "0")).join("");
}

// A wire copy cannot establish which hashes the creator actually held.
// Keep that evidence only on a trusted local request, never on the wire.
// The batch and delivery paths consume the original handle once.
const observations = new WeakMap();

export function takeBloomObservation(summary) {
  const original = observations.get(summary);
  if (!original) return;
  observations.delete(summary);
  if (digest(summary) !== original.commitment) return;
  return async trials => {
    try {
      const { ctx, inventory, bits } = original;
      await ctx.check();
      let probes = 0, falseHits = 0;
      for (const [hash, suggested] of trials) {
        if (inventory.has(hash) || !await ctx.visible(hash)) continue;
        // An ignored hint or an unexpected omission is not a filter trial.
        if (probe(bits, hash, false) !== suggested) return;
        probes++;
        if (suggested) falseHits++;
      }
      await ctx.check();
      if (probes) return { probes, falseHits };
    } catch { /* No observation after a scope loss or failed classification. */ }
  };
}

/**
 * held is the trusted local inventory of verified payload hashes. Complete
 * sets are suggestions, resolved locally and accepted only if every member
 * occurs in that inventory under the target tier. Return the whole wire
 * value, including header, set commitments and checksum.
 */
export async function createCacheSummary({ held, sets = [], measureBloom = false, ...options }) {
  const ctx = context(options);
  valid(Array.isArray(held) && Array.isArray(sets));
  budget(held.length <= maxMembers && sets.length <= maxSets);
  const inventory = new Set(held);
  valid([...inventory].every(graphId));
  const declarations = Array.from(sets, row => {
    const set = declaration(row);
    valid(Object.keys(row).length === 2);
    return set;
  });
  await ctx.check();
  const visible = new Set();
  for (const hash of inventory) if (await ctx.visible(hash)) visible.add(hash);
  const covered = new Set(), complete = [];
  for (const set of declarations) {
    if (complete.some(row => row.kind === set.kind && row.id === set.id) || !await ctx.visible(set.id)) continue;
    const members = await ctx.members(set);
    if (!members.every(hash => visible.has(hash))) continue;
    complete.push({ ...set, root: digest(encode(members)) });
    for (const hash of members) covered.add(hash);
  }
  const rest = [...visible].filter(hash => !covered.has(hash));
  const count = rest.length;
  const mode = count <= SMALL_EXACT || ctx.fullSync ? "exact" : "bloom";
  const header = encode({ schema, scope: ctx.scope, sets: complete, mode, count });
  const length = lengthFor(mode, count, ctx);
  const size = 4 + header.length + length + 32;
  budget(size <= ctx.maxBytes);
  const wire = new Uint8Array(size);
  new DataView(wire.buffer).setUint32(0, header.length);
  wire.set(header, 4);
  const payload = wire.subarray(4 + header.length, -32);
  if (mode === "exact") rest.sort().forEach((hash, i) => payload.set(hashBytes(hash), i * 32));
  else for (const hash of rest) probe(payload, hash, true);
  wire.set(hashBytes(digest(wire.subarray(0, -32))), size - 32);
  await ctx.check();
  if (mode === "bloom" && measureBloom === true)
    observations.set(wire, { ctx, inventory, bits: new Uint8Array(payload), commitment: digest(wire) });
  return wire;
}

/**
 * Resolve declarations again under this server's authenticated context.
 * Use the synchronous predicate only inside this request, after item-level
 * authorization. Every omission still needs local verification and delta.
 */
export async function cacheMembership(wire, options) {
  const ctx = context(options);
  valid(wire instanceof Uint8Array && wire.length >= 36);
  budget(wire.length <= ctx.maxBytes);
  const bytes = new Uint8Array(wire);
  valid(contentId(bytes.subarray(-32)) === digest(bytes.subarray(0, -32)));
  const end = 4 + new DataView(bytes.buffer).getUint32(0);
  valid(end <= bytes.length - 32);
  let text, header;
  try {
    text = decoder.decode(bytes.subarray(4, end));
    header = JSON.parse(text);
  } catch { valid(false); }
  valid(header && typeof header === "object");
  const { scope, sets, mode, count } = header;
  allowed(JSON.stringify(scope) === JSON.stringify(ctx.scope));
  valid(Array.isArray(sets) && sets.length <= maxSets);
  const seen = new Set();
  const declarations = Array.from(sets, row => {
    const set = declaration(row);
    const key = set.kind + "/" + set.id;
    valid(!seen.has(key) && graphId(row.root));
    seen.add(key);
    return { ...set, root: row.root };
  });
  valid(text === JSON.stringify({ schema, scope: ctx.scope, sets: declarations, mode, count }));
  const payload = bytes.subarray(end, -32);
  valid(payload.length === lengthFor(mode, count, ctx));
  await ctx.check();
  const exact = new Set();
  for (const row of declarations) {
    const set = declaration(row);
    allowed(await ctx.visible(set.id));
    const members = await ctx.members(set);
    valid(digest(encode(members)) === row.root);
    for (const hash of members) {
      allowed(await ctx.visible(hash));
      exact.add(hash);
    }
  }
  if (mode === "exact") {
    let previous = "";
    for (let i = 0; i < payload.length; i += 32) {
      const hash = contentId(payload.subarray(i, i + 32));
      valid(previous < hash && !exact.has(hash));
      allowed(await ctx.visible(hash));
      exact.add(hash);
      previous = hash;
    }
  }
  await ctx.check();
  return hash => graphId(hash) && (exact.has(hash) || (mode === "bloom" && probe(payload, hash, false)));
}
