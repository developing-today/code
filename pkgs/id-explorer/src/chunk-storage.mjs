// #32543. Use the existing CDC manifest and verifier. Generation IDs
// separate concurrent/restarted streams from later objects with the same name.
import { readChunkedObject, storeChunkedObject } from "../graph/chunks.mjs";
import { descriptor } from "../graph/pack.mjs";

const label = "id.chunked/v1";
const valid = n => Number.isSafeInteger(n) && n >= 0;
function check(ok) {
  if (!ok) throw Object.assign(new Error("Storage unavailable"), { code: "storage-unavailable" });
}

export function chunkStorage({ storage, sql, inspect, current, holding, now, usage, allowances,
  newId, sink, uploadFile, maxBytes }) {
  check(valid(maxBytes));
  sql(`CREATE TABLE IF NOT EXISTS graph_holding_chunks(
    generation TEXT NOT NULL, digest TEXT NOT NULL, payload BLOB NOT NULL, PRIMARY KEY(generation,digest))`);
  sql(`CREATE TRIGGER IF NOT EXISTS storage_chunk_release AFTER DELETE ON graph_holdings BEGIN
    DELETE FROM graph_holding_chunks WHERE generation=OLD.generation;
  END`);

  function discard(id) {
    if (!sql("SELECT 1 FROM storage_uploads WHERE id=?", id).length) return;
    sql("DELETE FROM graph_holding_chunks WHERE generation=?", id);
    sql("DELETE FROM storage_uploads WHERE id=?", id);
  }

  // Work is bounded per pass. A suspended writer cannot recreate a
  // reclaimed generation when it resumes after this transaction.
  function pruneUploads() {
    const at = now();
    check(valid(at));
    return storage.transactionSync(() => {
      const stale = sql("SELECT id FROM storage_uploads WHERE expires<=? ORDER BY expires LIMIT 4", at);
      for (const { id } of stale) discard(id);
      return stale.length;
    });
  }

  function reader(id, permit) {
    function get(hash, limit) {
      permit();
      const row = sql("SELECT payload FROM graph_holding_chunks WHERE generation=? AND digest=?", id, hash)[0];
      check(row && row.payload.byteLength <= limit);
      return new Uint8Array(row.payload);
    }
    return { getNode: get, getChunk: get };
  }

  async function storeChunks(session, namespace, object, input, parts, { signal } = {}) {
    signal?.throwIfAborted();
    const scope = inspect(session, namespace, object, "store");
    const file = uploadFile(input, true);
    check(file.size <= maxBytes && descriptor(file) === object && file.format === "bytes");
    pruneUploads();
    const id = newId();
    function admit(event) {
      current(session, scope);
      signal?.throwIfAborted();
      check(event.account === scope.account && !holding(namespace, object));
      return allowances.admit(event);
    }
    const reservation = usage.beginUpload({ id, namespace, object, bytes: file.size }, admit);
    function permit() {
      signal?.throwIfAborted();
      current(session, scope);
      const at = now();
      check(valid(at) && at < reservation.expires &&
        sql("SELECT 1 FROM storage_uploads WHERE id=?", id).length);
    }
    function put(hash, bytes) {
      permit();
      sql("INSERT OR IGNORE INTO graph_holding_chunks VALUES(?,?,?)", id, hash, bytes.slice().buffer);
    }
    const abandon = () => storage.transactionSync(() => discard(id));
    const cancel = () => {
      try { abandon(); } catch { /* retry on unwind or after expiry */ }
    };
    async function* guarded() {
      permit();
      for await (const bytes of parts) {
        permit();
        yield bytes;
      }
    }
    signal?.addEventListener("abort", cancel, { once: true });
    try {
      const saved = await storeChunkedObject(guarded(), { ...reader(id, permit),
        putChunk: put, putNode: (hash, _file, bytes) => put(hash, bytes),
      }, { expectedHash: file.hash, maxBytes: file.size, signal });
      permit();
      check(saved.id === object);
      return reservation.finish(event => {
        if (!admit(event)) return false;
        sql("INSERT INTO graph_holdings VALUES(?,?,?,?,?)", namespace, object, id,
          JSON.stringify(saved.file), scope.classification);
        return true;
      }, sink(namespace, scope.account));
    } finally {
      signal?.removeEventListener("abort", cancel);
      abandon();
    }
  }

  async function* readChunks(session, namespace, object, { start = 0, end, signal } = {}) {
    signal?.throwIfAborted();
    const scope = inspect(session, namespace, object, "serve");
    const held = holding(namespace, object);
    check(held?.classification === scope.classification);
    const file = JSON.parse(held.file);
    check(file.label === label && descriptor(file) === object && file.size <= maxBytes);
    if (end === undefined) end = file.size;
    check(valid(start) && valid(end) && start <= end && end <= file.size);
    const id = newId(), observer = sink(namespace, scope.account);
    let actual = 0, deadline;
    function permit() {
      signal?.throwIfAborted();
      current(session, scope);
      const at = now();
      check(valid(at) && at < deadline && holding(namespace, object)?.generation === held.generation);
    }
    usage.meter({ id, namespace, bytes: end - start, meter: observer }, event => {
      deadline = event.at + usage.windowMs;
      permit();
      return event.account === scope.account && allowances.admit(event);
    });
    // A reader may pause between pulls. An aborted request must settle
    // without waiting for a transport to call next() again.
    function settle() {
      if (usage.reconcile({ id, namespace, bytes: actual }))
        observer.observe({ storage: { storedBytes: 0, egressBytes: actual, replicaRequests: 0, pinRequests: 0 } });
    }
    const cancel = () => {
      try { settle(); } catch { /* the reservation remains charged */ }
    };
    signal?.addEventListener("abort", cancel, { once: true });
    try {
      const store = reader(held.generation, permit);
      for await (const bytes of readChunkedObject(store, object, file, { start, end, maxBytes, signal })) {
        permit();
        check(actual + bytes.length <= end - start);
        actual += bytes.length;
        yield bytes;
      }
      check(actual === end - start);
    } finally {
      signal?.removeEventListener("abort", cancel);
      settle();
    }
  }

  return { storeChunks, readChunks, pruneUploads };
}
