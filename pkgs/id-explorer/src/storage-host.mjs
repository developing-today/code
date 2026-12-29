// #32543. Private authenticated host, one serialized SQLite storage lane.
// This flat-file adapter accepts one MAX_PACK (16 MiB) object per call.
// Each upload writes <=128 payload rows of <=128 KiB plus one descriptor.
// Delivery has a host-chosen wire budget <=17 MiB including the batch
// header. Larger/CDC transfers belong to the separate streaming transport.
import { descriptor, digest, MAX_PACK } from "../graph/pack.mjs";
import { chunkStorage } from "./chunk-storage.mjs";
import { deliverTransfer } from "../graph/transfer-delivery.mjs";
import { validPersonID } from "./linked-ids.mjs";
import { canReadNamespace } from "./namespace-policy.mjs";
import { stableId } from "./namespace-registry.mjs";
import { activeAccount, catalogRoot, initializeControl } from "./namespace-state.mjs";
import { StorageAllowances } from "./storage-allowances.mjs";
import { StorageUsage } from "./storage-usage.mjs";

const part = 128 << 10;
const graph = value => typeof value === "string" && stableId.test(value);
const newId = () => digest(new TextEncoder().encode(crypto.randomUUID()));
function check(ok) {
  if (!ok) throw Object.assign(new Error("Storage unavailable"), { code: "storage-unavailable" });
}

// Copy only the descriptor fields that can be hashed by the graph.
// A hostile extra property must not become a large structured clone.
function field(row, key) {
  const d = Object.getOwnPropertyDescriptor(row, key);
  check(d?.enumerable && Object.hasOwn(d, "value"));
  return d.value;
}
function uploadFile(input, chunked = false) {
  const names = ["kind", "format", "hash", "label", "size", "sources"];
  check(input && Reflect.ownKeys(input).length === names.length);
  const file = Object.fromEntries(names.map(key => [key, field(input, key)]));
  const { sources } = file;
  check(file.kind === "file" && (file.label === "id.chunked/v1") === chunked &&
    Array.isArray(sources) && sources.length <= 64 && Reflect.ownKeys(sources).length === sources.length + 1);
  file.sources = Array.from({ length: sources.length }, (_, i) => field(sources, i));
  return file;
}

// The catalog and authenticated session supply ownership, classification
// and permissions. authorize() includes the existing content withdrawal
// check. No volume decision files, removes or decides a takedown.
export function storageHost(storage, { authority, operator, access, actor, authorize, classification,
  ceiling, member, meter, transfer, authorizePublic, now = Date.now, maxChunkBytes = 64 << 20, retentionMs }) {
  const sql = (statement, ...args) => storage.sql.exec(statement, ...args).toArray();
  initializeControl(authority.sql);
  const root = namespace => {
    check(graph(namespace));
    const value = catalogRoot(authority.sql, namespace);
    check(value?.normalized && graph(value.era) && ["none", "control"].includes(value.freeze));
    return value;
  };
  const publisher = namespace => root(namespace).owner;
  const usage = new StorageUsage(storage, { publisher, now, retentionMs });
  const allowances = new StorageAllowances(storage, { publisher, usage, operator, access, now });
  sql(`CREATE TABLE IF NOT EXISTS graph_holdings(
    namespace TEXT NOT NULL, object TEXT NOT NULL, generation TEXT UNIQUE NOT NULL,
    file TEXT NOT NULL, classification TEXT NOT NULL, PRIMARY KEY(namespace,object))`);
  sql(`CREATE TABLE IF NOT EXISTS graph_holding_parts(
    generation TEXT NOT NULL, position INTEGER NOT NULL, payload BLOB NOT NULL, PRIMARY KEY(generation,position))`);
  // A drop debits the original account in StorageUsage. Remove just this
  // namespace's copy in that same transaction, even after an owner change.
  sql(`CREATE TRIGGER IF NOT EXISTS storage_release AFTER DELETE ON storage_items BEGIN
    DELETE FROM graph_holding_parts WHERE generation=(
      SELECT generation FROM graph_holdings WHERE namespace=OLD.namespace AND object=OLD.object);
    DELETE FROM graph_holdings WHERE namespace=OLD.namespace AND object=OLD.object;
  END`);

  // Only the server can open a public delivery. A missing or expired
  // authenticated session must never be converted to an anonymous read.
  const readers = new WeakMap();
  function inspect(session, namespace, object, action) {
    check(graph(object));
    const grant = readers.get(session);
    const user = grant ? null : actor(session);
    if (!grant) check(validPersonID(user) && activeAccount(authority.sql, user));
    const { owner: account, era, classification: level } = root(namespace);
    const tier = classification(namespace, object);
    const scope = Object.freeze({ account, namespace, era, object, action, classification: tier, user });
    if (grant) {
      check(action === "serve" && grant.namespace === namespace && grant.object === object &&
        level === "public" && tier === "public" && grant.current() === true &&
        authorizePublic(Object.freeze({ ...scope, binding: grant.binding })) === true);
      return scope;
    }
    check(canReadNamespace(level, tier) && canReadNamespace(tier, ceiling(session)));
    if (action !== "serve") check(user === account ||
      (account.startsWith("group:") && member?.(session, account, action) === true));
    check(authorize(session, scope) === true);
    return scope;
  }

  function current(session, pin) {
    const next = inspect(session, pin.namespace, pin.object, pin.action);
    check(next.user === pin.user && next.account === pin.account && next.era === pin.era &&
      next.classification === pin.classification);
  }

  // The meter resolver picks a redacted, access-scoped series. Its loss
  // cannot affect storage admission or the durable charge.
  function sink(namespace, account) {
    return { observe(observation) {
      try { return meter(namespace, account).observe(observation) === true; } catch { return false; }
    } };
  }

  function holding(namespace, object) {
    return sql("SELECT * FROM graph_holdings WHERE namespace=? AND object=?", namespace, object)[0];
  }

  function store(session, namespace, input) {
    check(input && Reflect.ownKeys(input).length === 3);
    const object = field(input, "object"), bytes = field(input, "bytes");
    const scope = inspect(session, namespace, object, "store");
    check(bytes instanceof Uint8Array && bytes.byteLength <= MAX_PACK);
    const data = new Uint8Array(bytes);
    const file = uploadFile(field(input, "file"));
    // An interrupted stream holds account-wide capacity across aliases.
    streams.pruneUploads();
    const id = newId();
    const result = usage.store({ id, namespace, object, bytes: data, file }, event => {
      current(session, scope);
      check(event.account === scope.account);
      if (!allowances.admit(event)) return false;
      const existing = holding(namespace, object);
      if (existing) {
        check(existing.classification === scope.classification && descriptor(JSON.parse(existing.file)) === object);
        return true;
      }
      sql("INSERT INTO graph_holdings VALUES(?,?,?,?,?)", namespace, object, id, JSON.stringify(file), scope.classification);
      for (let i = 0; i < data.length; i += part)
        sql("INSERT INTO graph_holding_parts VALUES(?,?,?)", id, i, data.slice(i, i + part).buffer);
      return true;
    }, sink(namespace, scope.account));
    return result.id;
  }

  function drop(session, namespace, object) {
    const scope = inspect(session, namespace, object, "drop");
    check(holding(namespace, object)?.classification === scope.classification);
    current(session, scope);
    const result = usage.apply({ id: newId(), namespace, object, kind: "drop" });
    check(!holding(namespace, object));
    sink(namespace, result.account).observe({ storage: result.delta });
    return result.id;
  }

  // Count accepted requests, never claim a physical replica was completed.
  function request(session, namespace, object, kind) {
    check(kind === "pin" || kind === "replica");
    const scope = inspect(session, namespace, object, kind);
    const result = usage.apply({ id: newId(), namespace, object, kind }, event => {
      current(session, scope);
      check(event.account === scope.account && holding(namespace, object)?.classification === scope.classification);
      return allowances.admit(event);
    }, sink(namespace, scope.account));
    return result.id;
  }

  function source(generation, file) {
    const data = new Uint8Array(file.size);
    for (let i = 0; i < data.length; i += part) {
      const row = sql("SELECT payload FROM graph_holding_parts WHERE generation=? AND position=?", generation, i)[0];
      check(row?.payload.byteLength === Math.min(part, data.length - i));
      data.set(new Uint8Array(row.payload), i);
    }
    check(digest(data) === file.hash);
    return data;
  }

  async function serve(session, namespace, object, { signal } = {}) {
    signal?.throwIfAborted();
    const scope = inspect(session, namespace, object, "serve");
    const stored = holding(namespace, object);
    check(stored?.classification === scope.classification);
    const file = JSON.parse(stored.file);
    check(file.kind === "file" && file.label !== "id.chunked/v1" && descriptor(file) === object && file.size <= MAX_PACK);
    const { generation } = stored;
    let reservedAt;
    // A pending reservation leaves the rolling allowance at its exclusive
    // cutoff. Neither an async retry nor a new request can extend it.
    const inWindow = () => {
      const at = now();
      return Number.isSafeInteger(at) && at >= reservedAt && at - reservedAt < usage.windowMs;
    };
    const permit = () => {
      signal?.throwIfAborted();
      current(session, scope);
      check(inWindow() && holding(namespace, object)?.generation === generation);
      return scope.classification === "public" ? "public" : "scoped";
    };
    const { policy, expectedVersion, authority: policyAuthority, inputs, bandwidthBytes, onBytes } =
      transfer(scope, file.size);
    check(Number.isSafeInteger(bandwidthBytes) && bandwidthBytes > 0 && bandwidthBytes <= MAX_PACK + (1 << 20));
    const id = newId(), observer = sink(namespace, scope.account);
    const handle = usage.meter({ id, namespace, bytes: bandwidthBytes, meter: observer }, event => {
      reservedAt = event.at;
      permit();
      check(event.account === scope.account);
      return allowances.admit(event);
    });
    let actual = 0;
    try {
      const cache = new Map();
      const { decision, observed } = await deliverTransfer({
        items: [{ object, file, ratio: 1 }], store: cache, meter: handle, budget: handle.budget,
        policy, expectedVersion, authority: policyAuthority, inputs, signal, authorize: permit, authorizeBytes: inWindow,
        source() { permit(); return source(generation, file); },
        onBytes(n) { actual += n; onBytes?.(n); },
      });
      permit();
      const bytes = cache.get(file.hash);
      check(bytes instanceof Uint8Array && bytes.length === file.size && digest(bytes) === file.hash &&
        actual === decision.actualBytes);
      return { object, file, bytes, decision, observed };
    } finally {
      // A pre-decision rejection (e.g. cancellation during negotiation)
      // has no decision log. Close that reservation with measured bytes
      // only. The normal observer already reconciles even on failure.
      if (usage.reconcile({ id, namespace, bytes: actual }))
        observer.observe({ storage: { storedBytes: 0, egressBytes: actual, replicaRequests: 0, pinRequests: 0 } });
    }
  }

  const streams = chunkStorage({ storage, sql, inspect, current, holding, now, usage, allowances,
    newId, sink, uploadFile, maxBytes: maxChunkBytes });
  streams.pruneUploads();
  function publicReader({ binding, namespace, object, current: live }) {
    check(graph(binding) && typeof live === "function" && typeof authorizePublic === "function");
    const session = Object.freeze({});
    readers.set(session, { binding, namespace, object, current: live });
    const pin = inspect(session, namespace, object, "serve");
    const stored = holding(namespace, object);
    const generation = stored?.generation;
    check(graph(generation) && stored.classification === "public");
    return { session, checkCurrent() {
      current(session, pin);
      check(holding(namespace, object)?.generation === generation);
    } };
  }
  return Object.freeze({ allowances, store, drop, request, serve, ...streams, publicReader });
}
