// Private Linux host, same serialized SQL lane and signed allowances as
// graph storage. These packs contain private source and builder evidence.
// Never make them flat holdings, public downloads or guest handles.
import { descriptor, digest, MAX_PACK, unpack } from "../graph/pack.mjs";
import { validPersonID } from "../src/linked-ids.mjs";
import { canReadNamespace } from "../src/namespace-policy.mjs";
import { stableId } from "../src/namespace-registry.mjs";
import { activeAccount, catalogRoot, initializeControl } from "../src/namespace-state.mjs";
import { StorageAllowances } from "../src/storage-allowances.mjs";
import { StorageUsage } from "../src/storage-usage.mjs";

const part = 128 << 10;
const graph = id => typeof id === "string" && stableId.test(id);
const keyOf = key => typeof key === "string" && /^private-roc-builds\/v1\/[a-f0-9]{64}$/.test(key);
const stores = new WeakMap();
function check(ok) {
  if (!ok) throw Error("private-archive-unavailable");
}

// Keep this accounting object distinct from ordinary file holdings.
// Its opaque generation and payload never leave the private database.
const holding = ({ generation, hash, size }) => ({ kind: "file", format: "bytes",
  label: "id.roc.private-archive/v1", hash, size, sources: [generation] });

// A full canonical graph pack stores each distinct blob once in sorted
// hash order. Index the entry's exact range for independent reauthorization
// after restart. Never fetch the whole pack before the dependency walk.
function entryRange(data, source) {
  const { objects, blobs } = unpack(data);
  const file = objects.get(source);
  check(file?.kind === "file" && file.format === "text" && file.size > 0 && file.size <= (6 << 20));
  let end = data.length;
  for (const hash of [...blobs.keys()].sort().reverse()) {
    end -= blobs.get(hash).length;
    if (hash === file.hash) {
      check(digest(data.subarray(end, end + file.size)) === hash);
      return { start: end, length: file.size };
    }
  }
  throw Error("private-archive-unavailable");
}

export function privateRocArchives(storage, { locate, authorize, ceiling, operator, access, meter,
  now = Date.now, retentionMs }) {
  const sql = (q, ...args) => storage.sql.exec(q, ...args).toArray();
  initializeControl(sql);
  function root(namespace) {
    check(graph(namespace));
    const value = catalogRoot(sql, namespace);
    check(value?.normalized && graph(value.era) && ["none", "control"].includes(value.freeze));
    return value;
  }
  const publisher = namespace => root(namespace).owner;
  const usage = new StorageUsage(storage, { publisher, now, retentionMs });
  const allowances = new StorageAllowances(storage, { publisher, usage, operator, access, now });
  sql(`CREATE TABLE IF NOT EXISTS roc_archives(
    namespace TEXT NOT NULL, cache_key TEXT NOT NULL, era TEXT NOT NULL, scope TEXT NOT NULL,
    generation TEXT UNIQUE NOT NULL, object TEXT NOT NULL, hash TEXT NOT NULL, size INTEGER NOT NULL,
    entry_start INTEGER NOT NULL, entry_size INTEGER NOT NULL,
    PRIMARY KEY(namespace,cache_key), UNIQUE(namespace,object))`);
  sql(`CREATE TABLE IF NOT EXISTS roc_archive_parts(
    generation TEXT NOT NULL, position INTEGER NOT NULL, payload BLOB NOT NULL, PRIMARY KEY(generation,position))`);
  // A retained archive is a replay root. It cannot lose its charge through
  // a flat-file removal, namespace transfer or an unrelated cleanup job.
  sql(`CREATE TRIGGER IF NOT EXISTS retain_roc_archive BEFORE DELETE ON storage_items
    WHEN EXISTS(SELECT 1 FROM roc_archives WHERE namespace=OLD.namespace AND object=OLD.object)
    BEGIN SELECT RAISE(ABORT,'retained Roc archive'); END`);

  function bind({ actor, app, publisher, scope, source }) {
    check(validPersonID(actor) && graph(scope) && graph(source) &&
      typeof app === "string" && typeof publisher === "string");
    const identity = Object.freeze({ actor, app, publisher, scope, source });
    const { namespace, account } = locate(identity);
    const { era } = root(namespace);
    function permit(action, key) {
      check(keyOf(key));
      const live = locate(identity), owner = root(namespace);
      check(live.namespace === namespace && live.account === account && owner.era === era &&
        owner.owner === account && activeAccount(sql, actor) && canReadNamespace(owner.classification, "private") &&
        canReadNamespace("private", ceiling(actor)));
      if (validPersonID(publisher)) check(actor === publisher && account === publisher);
      else check(/^g-[a-z0-9][a-z0-9-]{0,62}$/.test(publisher) && account.startsWith("group:") &&
        graph(account.slice(6)) && sql("SELECT 1 FROM publishers WHERE namespace=? AND member=?", publisher, actor).length);
      check(authorize(Object.freeze({ ...identity, namespace, account, era, action, key })) === true);
    }
    function lookup(key) {
      const row = sql(`SELECT r.*,s.account,s.bytes FROM roc_archives r LEFT JOIN storage_items s
        ON s.namespace=r.namespace AND s.object=r.object WHERE r.namespace=? AND r.cache_key=?`, namespace, key)[0];
      if (!row) return null;
      check(row.era === era && row.scope === scope && row.account === account && graph(row.generation) &&
        row.size === row.bytes && Number.isSafeInteger(row.size) && row.size > 0 && row.size <= MAX_PACK &&
        descriptor(holding(row)) === row.object);
      return row;
    }
    function read(row, start, length) {
      check(Number.isSafeInteger(start) && Number.isSafeInteger(length) && length > 0 &&
        start >= 0 && start + length <= row.size);
      const bytes = new Uint8Array(length);
      for (let i = 0; i < length;) {
        const at = start + i, skip = at % part, count = Math.min(part - skip, length - i);
        const chunk = sql(`SELECT substr(payload,?,?) AS data FROM roc_archive_parts
          WHERE generation=? AND position=?`, skip + 1, count, row.generation, at - skip)[0]?.data;
        check(chunk?.byteLength === count);
        bytes.set(new Uint8Array(chunk), i);
        i += count;
      }
      return bytes;
    }
    let last;
    return Object.freeze({
      owner: Object.freeze({ namespace, account, era }),
      key() { check(keyOf(last)); return last; },
      live(key) {
        try { permit("access", key); return !!lookup(key); } catch { return false; }
      },
      entry(key) {
        permit("entry", key);
        const row = lookup(key);
        check(row && row.entry_size <= (6 << 20));
        return read(row, row.entry_start, row.entry_size);
      },
      get(key) {
        permit("read", key);
        const row = lookup(key);
        if (!row) return null;
        return { size: row.size, arrayBuffer() {
          permit("materialize", key);
          const data = read(row, 0, row.size);
          check(digest(data) === row.hash);
          last = key;
          return data.buffer;
        } };
      },
      put(key, input, options) {
        permit("store", key);
        check(options?.onlyIf?.etagDoesNotMatch === "*" && input instanceof Uint8Array &&
          input.length > 0 && input.length <= MAX_PACK);
        if (lookup(key)) return;
        const bytes = new Uint8Array(input);
        const { start, length } = entryRange(bytes, source);
        const generation = digest(new TextEncoder().encode(crypto.randomUUID()));
        const file = holding({ generation, hash: digest(bytes), size: bytes.length });
        const object = descriptor(file);
        // StorageUsage opens the transaction. Roll back policy counters,
        // index, payload parts and attribution together on any failure.
        usage.store({ id: generation, namespace, object, file, bytes }, event => {
          permit("commit", key);
          check(event.account === account && event.delta.storedBytes === bytes.length);
          if (!allowances.admit(event)) return false;
          sql("INSERT INTO roc_archives VALUES(?,?,?,?,?,?,?,?,?,?)", namespace, key, era, scope,
            generation, object, file.hash, bytes.length, start, length);
          for (let i = 0; i < bytes.length; i += part)
            sql("INSERT INTO roc_archive_parts VALUES(?,?,?)", generation, i, bytes.slice(i, i + part).buffer);
          return true;
        }, { observe: row => meter(namespace, account).observe(row) });
      },
    });
  }
  const handle = Object.freeze({ bind, allowances });
  stores.set(handle, storage);
  return handle;
}

export function bindRocArchive(archives, storage, identity) {
  check(storage && stores.get(archives) === storage);
  return archives.bind(identity);
}
