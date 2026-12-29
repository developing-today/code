// #32543. One private host boundary for publisher accounting. Never give
// a guest these handles or accept the namespace from download parameters.
// The trusted caller pins it to the authorized publication before serving.
import { descriptor, digest } from "../graph/pack.mjs";
import { validPersonID } from "./linked-ids.mjs";

const day = 86_400_000;
const graph = value => typeof value === "string" && /^content\/raw-blake3-256\.[a-f0-9]{64}$/.test(value);
const principal = value => validPersonID(value) ||
  (typeof value === "string" && value.startsWith("group:") && graph(value.slice(6)));
const natural = n => Number.isSafeInteger(n) && n >= 0 && !Object.is(n, -0);
const utf8 = new TextEncoder();
const stamp = fields => digest(utf8.encode(JSON.stringify(fields)));
const admissions = new WeakMap();

// A copied event, an old callback or a second database cannot spend
// allowance using another transaction's usage snapshot.
export function isStorageAdmission(usage, storage, event) {
  const active = admissions.get(event);
  return !!active && active.usage === usage && active.storage === storage;
}

function check(ok, code = "storage-event") {
  if (!ok) throw Object.assign(new Error(code), { code });
}

function counters(storedBytes = 0, egressBytes = 0, replicaRequests = 0, pinRequests = 0) {
  return Object.freeze({ storedBytes, egressBytes, replicaRequests, pinRequests });
}

function event(input) {
  check(input && Object.getPrototypeOf(input) === Object.prototype);
  const field = name => {
    const d = Object.getOwnPropertyDescriptor(input, name);
    check(d?.enumerable && Object.hasOwn(d, "value"));
    return d.value;
  };
  const id = field("id"), namespace = field("namespace"), kind = field("kind");
  check(graph(id) && graph(namespace) && ["store", "drop", "egress", "replica", "pin"].includes(kind));
  const hasObject = kind !== "egress", hasBytes = kind === "store" || kind === "egress";
  const object = hasObject ? field("object") : null, bytes = hasBytes ? field("bytes") : 0;
  check((!hasObject || graph(object)) && natural(bytes) &&
    Reflect.ownKeys(input).length === 3 + Number(hasObject) + Number(hasBytes));
  return { id, namespace, kind, object, bytes };
}

function publish(meter, observation) {
  // The optional #32474 sink retains a bounded, redacted series. Its
  // availability is never an input to the admission decision.
  try { return meter?.observe(observation) === true; } catch { return false; }
}

export class StorageUsage {
  #storage; #publisher; #now; #window;
  constructor(storage, { publisher, now = Date.now, retentionMs = day }) {
    check(typeof publisher === "function" && typeof now === "function" &&
      natural(retentionMs) && retentionMs > 0 && retentionMs <= day);
    this.#storage = storage;
    this.#publisher = publisher;
    this.#now = now;
    this.#window = retentionMs;
    // Idempotency tombstones contain only opaque digests. They outlive
    // the observations so a delayed retry cannot delete a re-added object
    // or turn a prior download into a fresh charge.
    this.#sql(`CREATE TABLE IF NOT EXISTS storage_receipts (
      id TEXT PRIMARY KEY, fingerprint TEXT NOT NULL, completion TEXT)`);
    this.#sql(`CREATE TABLE IF NOT EXISTS storage_items (
      namespace TEXT NOT NULL, object TEXT NOT NULL, account TEXT NOT NULL, bytes INTEGER NOT NULL,
      PRIMARY KEY(namespace,object))`);
    // Admission reads one live total per publishing relationship, not
    // every descriptor ever stored by the account.
    this.#sql(`CREATE TABLE IF NOT EXISTS storage_gauges (
      namespace TEXT NOT NULL, account TEXT NOT NULL, bytes INTEGER NOT NULL CHECK(bytes>=0),
      PRIMARY KEY(namespace,account))`);
    this.#sql("CREATE INDEX IF NOT EXISTS storage_owner ON storage_gauges(account)");
    this.#sql(`CREATE TABLE IF NOT EXISTS storage_uploads (
      id TEXT PRIMARY KEY, namespace TEXT NOT NULL, object TEXT NOT NULL, account TEXT NOT NULL,
      bytes INTEGER NOT NULL, expires INTEGER NOT NULL, UNIQUE(namespace,object))`);
    this.#sql("CREATE INDEX IF NOT EXISTS storage_upload_owner ON storage_uploads(account)");
    this.#sql("CREATE INDEX IF NOT EXISTS storage_upload_expiry ON storage_uploads(expires)");
    this.#sql(`CREATE TABLE IF NOT EXISTS storage_events (
      id TEXT PRIMARY KEY, namespace TEXT NOT NULL, account TEXT NOT NULL, at INTEGER NOT NULL,
      kind TEXT NOT NULL, bytes INTEGER NOT NULL, pending INTEGER NOT NULL)`);
    this.#sql("CREATE INDEX IF NOT EXISTS storage_account_window ON storage_events(account,at)");
    this.#sql("CREATE INDEX IF NOT EXISTS storage_namespace_window ON storage_events(namespace,at)");
    this.#sql("CREATE INDEX IF NOT EXISTS storage_expiry ON storage_events(at)");
  }

  #sql(statement, ...args) { return this.#storage.sql.exec(statement, ...args).toArray(); }
  #clock() {
    const at = this.#now();
    check(natural(at), "storage-clock");
    return at;
  }

  get windowMs() { return this.#window; }

  #usage(column, value, at, reserved = false, account) {
    const where = account === undefined ? column + "=?" : column + "=? AND account=?";
    const args = account === undefined ? [value] : [value, account];
    let { stored } = this.#sql(`SELECT coalesce(sum(bytes),0) AS stored FROM storage_gauges
      WHERE ${where}`, ...args)[0];
    if (reserved) stored += this.#sql(`SELECT coalesce(sum(bytes),0) AS reserved FROM storage_uploads
      WHERE ${where}`, ...args)[0].reserved;
    const { egress, replicas, pins } = this.#sql(`SELECT coalesce(sum(bytes),0) AS egress,
      count(*) FILTER(WHERE kind='replica') AS replicas, count(*) FILTER(WHERE kind='pin') AS pins
      FROM storage_events WHERE ${where} AND at>? AND pending<=?`, ...args, at - this.#window, +reserved)[0];
    check([stored, egress, replicas, pins].every(natural), "storage-overflow");
    return counters(stored, egress, replicas, pins);
  }

  // Ordinary publisher reports contain measurements only. Admission also
  // counts the maximum reserved for every concurrent in-flight response.
  account(account, { reserved = false } = {}) {
    check(principal(account) && typeof reserved === "boolean");
    return this.#usage("account", account, this.#clock(), reserved);
  }

  namespace(namespace, { reserved = false, account } = {}) {
    check(graph(namespace) && typeof reserved === "boolean" && (account === undefined || principal(account)));
    return this.#usage("namespace", namespace, this.#clock(), reserved, account);
  }

  // Internal policy projection. Use the same trusted cutoff as the
  // effective allowance and rate counters, including at a window edge.
  reportAt(account, namespace, at, { includePrevious = false } = {}) {
    check(principal(account) && (namespace === null || graph(namespace)) &&
      natural(at) && typeof includePrevious === "boolean");
    const accountUsage = this.#usage("account", account, at);
    const usage = namespace === null ? accountUsage :
      this.#usage("namespace", namespace, at, false, includePrevious ? undefined : account);
    return Object.freeze({ accountUsage, usage });
  }

  // Retain the maximum supported observation window so an administrator
  // can lengthen an active short window without losing its earlier events.
  prune() {
    this.#sql(`DELETE FROM storage_events WHERE id IN (
      SELECT id FROM storage_events WHERE at<=? ORDER BY at LIMIT 256)`, this.#clock() - day);
  }

  #record(raw, admit, pending, upload) {
    const { id, namespace, kind, object, bytes } = event(raw);
    const fingerprint = stamp([namespace, kind, object, bytes, pending]);
    return this.#storage.transactionSync(() => {
      const at = this.#clock(), owner = this.#publisher(namespace);
      check(principal(owner), "storage-publisher");
      // Remove the reservation inside the same transaction that admits
      // the verified descriptor. Failed admission rolls this back.
      if (upload === "finish") {
        const held = this.#sql("SELECT * FROM storage_uploads WHERE id=?", id)[0];
        check(held && held.namespace === namespace && held.object === object && held.account === owner &&
          held.bytes === bytes && held.expires > at, "storage-upload");
        this.#sql("DELETE FROM storage_uploads WHERE id=?", id);
      }
      const existing = this.#sql("SELECT fingerprint FROM storage_receipts WHERE id=?", id)[0];
      if (existing) {
        // Replaying a receipt never grants a second transfer budget.
        check(!pending && !upload && existing.fingerprint === fingerprint, "storage-replay");
        return Object.freeze({ id, namespace, account: owner, kind, at, delta: counters(), duplicate: true });
      }
      const item = ["store", "drop"].includes(kind) && this.#sql(
        "SELECT account,bytes FROM storage_items WHERE namespace=? AND object=?", namespace, object)[0];
      if (upload) check(!item && kind === "store", "storage-upload");
      if (kind === "store" && !upload)
        check(!this.#sql("SELECT 1 FROM storage_uploads WHERE namespace=? AND object=?", namespace, object).length,
          "storage-upload");
      if (kind === "store" && item) check(item.bytes === bytes, "storage-size");
      const account = kind === "drop" && item ? item.account : owner;
      const stored = kind === "store" && !item ? bytes : kind === "drop" && item?.bytes ? -item.bytes : 0;
      const delta = counters(stored, kind === "egress" ? bytes : 0, Number(kind === "replica"), Number(kind === "pin"));
      const namespaceUsage = this.#usage("namespace", namespace, at, true);
      const accountUsage = this.#usage("account", account, at, true);
      for (const prior of [namespaceUsage, accountUsage]) {
        for (const key of Object.keys(delta)) check(natural(prior[key] + delta[key]), "storage-overflow");
      }
      if (pending || !["drop", "egress"].includes(kind)) {
        const request = Object.freeze({
          id, namespace, account, kind, bytes, at, delta, namespaceUsage, accountUsage,
          ...(upload === "finish" && { completing: true }),
        });
        admissions.set(request, { usage: this, storage: this.#storage });
        try { check(typeof admit === "function" && admit(request) === true, "storage-denied"); }
        finally { admissions.delete(request); }
        check(this.#publisher(namespace) === owner, "storage-publisher");
      }
      if (upload === "start") {
        const expires = at + 900_000;
        check(natural(expires));
        this.#sql("INSERT INTO storage_uploads VALUES(?,?,?,?,?,?)", id, namespace, object, account, bytes, expires);
        return expires;
      }
      this.#sql("INSERT INTO storage_receipts(id,fingerprint) VALUES(?,?)", id, fingerprint);
      if (kind === "store" && !item)
        this.#sql("INSERT INTO storage_items VALUES(?,?,?,?)", namespace, object, account, bytes);
      if (kind === "drop" && item)
        this.#sql("DELETE FROM storage_items WHERE namespace=? AND object=?", namespace, object);
      if (stored > 0) this.#sql(`INSERT INTO storage_gauges VALUES(?,?,?)
        ON CONFLICT(namespace,account) DO UPDATE SET bytes=bytes+excluded.bytes`, namespace, account, stored);
      if (stored < 0) {
        this.#sql("UPDATE storage_gauges SET bytes=bytes+? WHERE namespace=? AND account=?", stored, namespace, account);
        this.#sql("DELETE FROM storage_gauges WHERE namespace=? AND account=? AND bytes=0", namespace, account);
      }
      if (kind === "egress" || kind === "replica" || kind === "pin")
        this.#sql("INSERT INTO storage_events VALUES(?,?,?,?,?,?,?)", id, namespace, account, at, kind, bytes, +pending);
      this.prune();
      return Object.freeze({ id, namespace, account, kind, at, delta, duplicate: false });
    });
  }

  // Store/drop observations correspond to one logical graph object held by
  // one namespace. A physical dedupe hit does not grant another namespace
  // free storage. Removing an object debits its original publishing account.
  apply(input, admit, meter) {
    const result = this.#record(input, admit, false);
    if (!result.duplicate && meter) publish(meter, { storage: result.delta });
    return result;
  }

  // The trusted host verifies persisted content before atomically
  // committing the descriptor. Reserve before requesting any bytes.
  beginUpload({ id, namespace, object, bytes }, admit) {
    const event = { id, namespace, object, bytes, kind: "store" };
    const expires = this.#record(event, admit, false, "start");
    return Object.freeze({ expires, finish: (commit, meter) => {
      const result = this.#record(event, commit, false, "finish");
      publish(meter, { storage: result.delta });
      return result.id;
    } });
  }

  // For direct graph puts the host has verified both descriptor and
  // payload. Never infer storage usage from a client Content-Length.
  store({ id, namespace, object, file, bytes }, admit, meter) {
    check(file?.kind === "file" && descriptor(file) === object && bytes instanceof Uint8Array &&
      file.size === bytes.byteLength && file.hash === digest(bytes), "storage-object");
    return this.apply({ id, namespace, kind: "store", object, bytes: bytes.byteLength }, admit, meter);
  }

  // A host can retry the terminal #32474 byte observation after a restart.
  // Pending transfers remain conservatively charged for the whole window.
  reconcile({ id, namespace, bytes }) {
    check(graph(id) && graph(namespace) && natural(bytes));
    const completion = stamp([namespace, bytes]);
    return this.#storage.transactionSync(() => {
      const receipt = this.#sql("SELECT completion FROM storage_receipts WHERE id=?", id)[0];
      check(receipt, "storage-reservation");
      if (receipt.completion !== null) {
        check(receipt.completion === completion, "storage-replay");
        return false;
      }
      const row = this.#sql("SELECT * FROM storage_events WHERE id=? AND namespace=? AND pending=1", id, namespace)[0];
      check(row?.kind === "egress", "storage-reservation");
      const at = this.#clock();
      const previous = row.at > at - this.#window ? row.bytes : 0;
      for (const [key, value] of [["account", row.account], ["namespace", namespace]])
        check(natural(this.#usage(key, value, at, true).egressBytes - previous + bytes), "storage-overflow");
      this.#sql("UPDATE storage_events SET at=?,bytes=?,pending=0 WHERE id=?", at, bytes, id);
      this.#sql("UPDATE storage_receipts SET completion=? WHERE id=?", completion, id);
      return true;
    });
  }

  // Reserve before sending, then give deliverTransfer this observer and
  // its hard byte budget. Actual bytes count even after an interrupted
  // transfer or telemetry outage. No estimate is a terminal measurement.
  meter({ id, namespace, bytes, meter }, admit) {
    check(typeof meter?.observe === "function");
    this.#record({ id, namespace, bytes, kind: "egress" }, admit, true);
    return Object.freeze({
      budget: Object.freeze({ bandwidthBytes: bytes }),
      observe: raw => {
        try {
          const actual = raw.decision.actualBytes;
          if (!this.reconcile({ id, namespace, bytes: actual })) return actual <= bytes;
          return publish(meter, { ...raw, storage: counters(0, actual) }) && actual <= bytes;
        } catch { return false; }
      },
    });
  }
}
