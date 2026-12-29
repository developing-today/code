// Trusted hosts only. Backing transactions must roll back on rejection.
// The native helper uses the same logical key, value and keep limits.
import { orderedKey } from "./ordered-reads.mjs";
import { descriptor, digest, unpack } from "./pack.mjs";
import { MAX_ANSWER } from "../player/graph-read.mjs";

const exact = id => typeof id === "string" && /^content\/raw-blake3-256\.[a-f0-9]{64}$/.test(id);
function check(ok, reason = "invalid public cache request") {
  if (!ok) throw Error(reason);
}
const utf8 = text => new TextEncoder().encode(text).length;
function cost(key, value) {
  const size = value instanceof Uint8Array ? value.length : utf8(JSON.stringify(value));
  check(size < 128 * 1024);
  return utf8(key) + size + 1;
}
function same(a, b) {
  if (a instanceof Uint8Array || b instanceof Uint8Array)
    return a instanceof Uint8Array && b instanceof Uint8Array &&
      a.length === b.length && a.every((v, i) => v === b[i]);
  return JSON.stringify(a) === JSON.stringify(b);
}

// Validate inside the storage transaction or the native host's serial queue.
// An independently verified descriptor is never a substitute for raw bytes.
export async function verifiedSelection(ids, get) {
  check(Array.isArray(ids) && ids.length > 0 && ids.length <= 256 && ids.every(exact));
  const selected = [...new Set(ids)];
  const sizes = new Map(), files = [];
  for (const id of selected) {
    const value = await get(id);
    check(value !== undefined, "missing");
    if (value instanceof Uint8Array) {
      check(digest(value) === id);
      sizes.set(id, value.length);
    } else {
      check(value?.file?.kind === "file" && descriptor(value.file) === id);
      files.push(value.file);
    }
  }
  for (const file of files) check(sizes.has(file.hash) && sizes.get(file.hash) === file.size);
  return selected;
}

export function publicOrderedCache({ store, scope, bytes, current = () => true }) {
  check(Number.isSafeInteger(bytes) && bytes >= 0 && typeof store?.get === "function" &&
    typeof store.transaction === "function" && typeof current === "function");
  const keyOf = id => orderedKey(scope, "public", id);
  const prefix = keyOf("").slice(0, -2);
  const inventory = JSON.stringify(["id.ordered-index/v1", scope, "public"]);
  function admitted(key) {
    if (typeof key !== "string" || !key.startsWith(prefix) || utf8(key) > 4096) return false;
    try {
      const parts = JSON.parse(key);
      return Array.isArray(parts) && typeof parts[3] === "string" && keyOf(parts[3]) === key;
    } catch { return false; }
  }
  // Only the bounded FIFO index is scanned on ordinary writes. A browser
  // upgraded from the unindexed adapter adopts its own prior rows once.
  async function index(tx) {
    let rows = await tx.get(inventory);
    if (rows === undefined) {
      rows = [];
      if (tx.keys) {
        for (const key of await tx.keys(prefix)) {
          if (admitted(key)) rows.push([key, cost(key, await tx.get(key)), false]);
        }
      }
    }
    check(Array.isArray(rows) && rows.every(row => Array.isArray(row) && row.length === 3 &&
      admitted(row[0]) && Number.isSafeInteger(row[1]) && row[1] > 0 && typeof row[2] === "boolean") &&
      new Set(rows.map(row => row[0])).size === rows.length, "invalid inventory");
    return rows;
  }
  function write(job) {
    check(current() === true);
    return store.transaction(async tx => {
      const rows = await index(tx);
      check(current() === true);
      const result = await job(tx, rows);
      check(current() === true);
      return result;
    });
  }
  // Reserve the whole selection before evicting anything. Members of a
  // single import must never evict each other, even when left unpinned.
  function replace(values, keep, allowed = () => {}) {
    const sizes = new Map();
    for (const [key, value] of values) sizes.set(key, cost(key, value));
    return write(async (tx, rows) => {
      allowed();
      const entries = new Map(values);
      const others = [];
      for (const row of rows) {
        const [key, , kept] = row;
        if (entries.has(key)) {
          if (!kept) continue;
          check(same(await tx.get(key), entries.get(key)), "kept");
          entries.delete(key);
        }
        others.push(row);
      }
      if (!entries.size) { allowed(); return 0; }
      const added = [...entries.keys()].map(key => [key, sizes.get(key), keep]);
      let total = others.concat(added).reduce((n, row) => n + row[1], 0);
      const victims = new Set();
      const fits = () => total <= bytes && others.length + added.length - victims.size <= 2048;
      for (const [id, amount, kept] of others) {
        if (fits()) break;
        if (kept) continue;
        victims.add(id);
        total -= amount;
      }
      check(fits(), "quota");
      for (const id of victims) await tx.delete(id);
      for (const [key, value] of entries) await tx.put(key, value);
      await tx.put(inventory, others.filter(row => !victims.has(row[0])).concat(added));
      allowed();
      return victims.size;
    });
  }
  function erase(key, explicit) {
    return write(async (tx, rows) => {
      check(explicit || !rows.some(([id, , kept]) => id === key && kept), "kept");
      await tx.delete(key);
      await tx.put(inventory, rows.filter(row => row[0] !== key));
    });
  }
  return Object.freeze({
    async get(key) {
      if (!admitted(key) || current() !== true) return undefined;
      const value = await store.get(key);
      return current() === true ? value : undefined;
    },
    set(key, input) {
      check(admitted(key));
      if (input === null) return erase(key, false);
      check(input && typeof input === "object");
      return replace(new Map([[key, structuredClone(input)]]), false);
    },
    // Trusted hosts select both the descriptor and the bytes explicitly.
    // A valid graph pack proves integrity only. It grants no visibility.
    async importPack(input, { refs, authorize, keep = false } = {}) {
      check(scope === "anonymous-v1" && current() === true && typeof authorize === "function" &&
        typeof keep === "boolean" && Array.isArray(refs) && refs.length > 0 && refs.length <= 256);
      const selection = [...refs];
      check(selection.every(exact));
      const { objects, blobs } = unpack(input);
      const entries = new Map();
      const ids = await verifiedSelection(selection, ref => {
        check(!objects.has(ref) || !blobs.has(ref), "ambiguous reference");
        const value = objects.has(ref) ? { file: objects.get(ref) } : blobs.get(ref);
        entries.set(keyOf(ref), value);
        return value;
      });
      const members = ids.map(ref => {
        const file = objects.get(ref);
        const size = file ? file.size : blobs.get(ref).length;
        check(size <= MAX_ANSWER, "result_too_large");
        return { ref, kind: file ? "file" : "bytes", hash: file?.hash ?? ref, size };
      });
      function allowed() {
        check(current() === true);
        for (const member of members)
          check(authorize({ ...member, scope, policy: "public", keep }) === true, "not authorized");
      }
      allowed();
      return replace(entries, keep, allowed);
    },
    keep(ids) {
      check(Array.isArray(ids) && ids.length <= 256);
      const selection = ids.slice();
      return write(async (tx, rows) => {
        const verified = await verifiedSelection(selection, id => tx.get(keyOf(id)));
        const wanted = new Set(verified.map(keyOf));
        for (const row of rows) if (wanted.delete(row[0])) row[2] = true;
        check(!wanted.size, "missing");
        await tx.put(inventory, rows);
      });
    },
    remove(id) {
      check(exact(id));
      return erase(keyOf(id), true);
    },
  });
}
