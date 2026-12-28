// #32543. Private catalog authority. The host supplies synchronous, current
// lookups: publisher(namespace) returns its user or group principal, operator()
// the active Ed25519 public key, and access(session, account, namespace) an
// authenticated "operator" or "publisher" for that exact scope (else null).
// A null namespace asks for account access. Both null asks for default-policy
// administration. Never take any of these assertions from the request body.
import { validPersonID } from "./linked-ids.mjs";
import { commitment, verifies } from "./payments/signing.mjs";
import { isStorageAdmission } from "./storage-usage.mjs";

const minute = 60_000;
const key = value => typeof value === "string" && /^[a-f0-9]{64}$/.test(value);
const graph = value => typeof value === "string" && /^content\/raw-blake3-256\.[a-f0-9]{64}$/.test(value);
const principal = value => validPersonID(value) ||
  (typeof value === "string" && value.startsWith("group:") && graph(value.slice(6)));
const natural = n => Number.isSafeInteger(n) && n >= 0 && !Object.is(n, -0);
const resources = ["storedBytes", "egressBytes", "replicaRequests", "pinRequests"];

function check(ok) {
  if (!ok) throw Object.assign(new Error("Storage allowance unavailable"), { code: "storage-allowance" });
}

function exact(input, fields) {
  check(input && Object.getPrototypeOf(input) === Object.prototype && Reflect.ownKeys(input).length === fields.length);
  return Object.fromEntries(fields.map(name => {
    const d = Object.getOwnPropertyDescriptor(input, name);
    check(d?.enumerable && Object.hasOwn(d, "value"));
    return [name, d.value];
  }));
}

function capture(input) {
  const { record, signature } = exact(input, ["record", "signature"]);
  const r = exact(record, ["actor", "account", "previous", "at", "limits"]);
  check(key(r.actor) && (r.account === null || principal(r.account)) && natural(r.at) &&
    (r.previous === null || graph(r.previous)) && typeof signature === "string" && /^[0-9a-f]{128}$/.test(signature));
  if (r.limits === null) check(r.account !== null && r.previous !== null);
  else {
    r.limits = Object.freeze(exact(r.limits, [...resources, "requestsPerMinute", "uploadsPerMinute"]));
    check(Object.values(r.limits).every(natural));
  }
  const signed = { record: Object.freeze(r), signature };
  return Object.freeze({ id: commitment("storage-allowance", signed), ...signed });
}

export class StorageAllowances {
  #storage; #usage; #publisher; #operator; #access; #now;

  constructor(storage, { usage, publisher, operator, access, now = Date.now }) {
    check([publisher, operator, access, now].every(fn => typeof fn === "function") &&
      natural(usage?.windowMs) && usage.windowMs > 0);
    this.#storage = storage;
    this.#usage = usage;
    this.#publisher = publisher;
    this.#operator = operator;
    this.#access = access;
    this.#now = now;
    this.#sql(`CREATE TABLE IF NOT EXISTS storage_allowances(
      revision INTEGER PRIMARY KEY, scope TEXT NOT NULL, id TEXT UNIQUE NOT NULL, data TEXT NOT NULL)`);
    this.#sql("CREATE INDEX IF NOT EXISTS storage_policy_head ON storage_allowances(scope,revision DESC)");
    for (const action of ["UPDATE", "DELETE"]) this.#sql(`CREATE TRIGGER IF NOT EXISTS keep_allowances_${action}
      BEFORE ${action} ON storage_allowances BEGIN SELECT RAISE(ABORT,'immutable storage allowance'); END`);
    this.#sql(`CREATE TABLE IF NOT EXISTS storage_rate(
      id TEXT PRIMARY KEY, account TEXT NOT NULL, at INTEGER NOT NULL, upload INTEGER NOT NULL)`);
    this.#sql("CREATE INDEX IF NOT EXISTS storage_rate_owner ON storage_rate(account,at)");
    this.#sql("CREATE INDEX IF NOT EXISTS storage_rate_expiry ON storage_rate(at)");
  }

  #sql(q, ...args) { return this.#storage.sql.exec(q, ...args).toArray(); }

  #head(account) {
    check(account === null || principal(account));
    const row = this.#sql("SELECT * FROM storage_allowances WHERE scope=? ORDER BY revision DESC LIMIT 1",
      account ?? "default")[0];
    if (!row) return null;
    const value = capture(JSON.parse(row.data));
    check(value.id === row.id && value.record.account === account);
    return value;
  }

  head(session, account) {
    check((account === null || principal(account)) && this.#access(session, account, null) === "operator");
    return this.#head(account);
  }

  // A null account sets the default. A null limit set on an existing
  // override restores inheritance without erasing its replay protection.
  async configure(input, current = () => true) {
    const value = capture(input);
    const { record, signature } = value;
    const { actor, account, previous, at } = record;
    check(this.#operator() === actor && await verifies(actor, signature, "storage-allowance", record));
    return this.#storage.transactionSync(() => {
      const now = this.#now();
      // Signature verification yields. Check the host-bound approval,
      // session, scope and effective limits in the same turn as the write.
      check(current() === true && natural(now) && at <= now && this.#operator() === actor);
      const prior = this.#head(account);
      if (prior?.id === value.id) return prior;
      check((prior?.id ?? null) === previous && (!prior || prior.record.at <= at));
      if (account !== null) check(this.#head(null)?.record.actor === actor);
      this.#sql("INSERT INTO storage_allowances(scope,id,data) VALUES(?,?,?)",
        account ?? "default", value.id, JSON.stringify({ record, signature }));
      return value;
    });
  }

  #effective(account, at) {
    const operator = this.#operator();
    const defaults = this.#head(null), local = this.#head(account);
    // Fail closed on an absent or stale policy rather than granting an
    // implicit budget. An operator can inspect the old head to replace it.
    check(key(operator) && defaults?.record.actor === operator && defaults.record.at <= at &&
      (!local || (local.record.actor === operator && local.record.at <= at)));
    const active = local?.record.limits ? local : defaults;
    return { version: active.id, scope: active === defaults ? "default" : "account",
      limits: active.record.limits };
  }

  #rate(account, at) {
    const { requests, uploads } = this.#sql(`SELECT count(*) AS requests, coalesce(sum(upload),0) AS uploads
      FROM storage_rate WHERE account=? AND at>?`, account, at - minute)[0];
    check(natural(requests) && natural(uploads));
    return Object.freeze({ requests, uploads });
  }

  // StorageUsage alone mints this short-lived callback argument inside
  // the shared SQLite transaction. Downloads reserve their maximum first.
  // Deletions and terminal byte observations remain possible over quota.
  admit = event => {
    check(isStorageAdmission(this.#usage, this.#storage, event));
    const { id, account, namespace, at, delta, accountUsage, kind } = event;
    check(this.#publisher(namespace) === account && principal(account) && natural(at));
    const { limits } = this.#effective(account, at);
    const { requests, uploads } = this.#rate(account, at);
    const upload = kind === "store";
    if (!event.completing && (requests >= limits.requestsPerMinute ||
      (upload && uploads >= limits.uploadsPerMinute))) return false;
    for (const metric of resources) {
      if (delta[metric] > 0 && accountUsage[metric] + delta[metric] > limits[metric]) return false;
    }
    // Completion checks current signed capacity. The upload already
    // consumed its rate slot when the reservation was granted.
    if (!event.completing) this.#sql("INSERT INTO storage_rate VALUES(?,?,?,?)", id, account, at, +upload);
    this.#sql(`DELETE FROM storage_rate WHERE id IN (
      SELECT id FROM storage_rate WHERE at<=? ORDER BY at LIMIT 256)`, at - minute);
    return true;
  };

  #report(session, account, namespace) {
    check(principal(account));
    const role = this.#access(session, account, namespace);
    check((role === "operator" || role === "publisher") &&
      (namespace === null || this.#access(session, account, null) === role));
    const asOf = this.#now();
    check(natural(asOf));
    const policy = this.#effective(account, asOf);
    const accountUsage = this.#usage.account(account);
    // After a transfer the operator can still inspect the namespace's
    // full attribution. Publishers see only their own account's portion.
    const usage = namespace === null ? accountUsage :
      this.#usage.namespace(namespace, role === "operator" ? {} : { account });
    const rate = this.#rate(account, asOf);
    check((namespace === null || this.#publisher(namespace) === account) &&
      this.#access(session, account, namespace) === role);
    return Object.freeze({ account, namespace, usage, accountUsage, rate, asOf, windowMs: this.#usage.windowMs,
      ...policy });
  }

  account(session, account) { return this.#report(session, account, null); }

  namespace(session, namespace) {
    check(graph(namespace));
    return this.#report(session, this.#publisher(namespace), namespace);
  }
}
