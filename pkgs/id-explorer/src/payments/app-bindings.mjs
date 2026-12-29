// #32555. A trusted admission authority resolves the namespace's signer
// for this app. Only signed public data enters this append-only log.
import { descriptor, digest } from "../../graph/pack.mjs";
import { verifies } from "./signing.mjs";
import { identifier, publicKey, requireLedger } from "./stage.mjs";

const utf8 = new TextEncoder();
const schema = "id.app-binding/v1";
const graphId = id => typeof id === "string" && /^content\/raw-blake3-256\.[0-9a-f]{64}$/.test(id);
const time = at => Number.isSafeInteger(at) && at >= 0 && !Object.is(at, -0);
const bindingFields = ["app", "namespace", "world", "path", "publisher", "key", "version", "custody"];
const controls = ["suspend", "revoke", "appeal", "reinstate", "deny"];
const operatorActions = ["suspend", "reinstate", "deny"];
const registration = action => action === "bind" || action === "rotate";
const requireShape = ok => requireLedger(ok, "bad-binding");
// Local wakeups only. Every action still checks the authoritative head.
// A reader and writer may use different facades on the same storage lane.
const watchers = new WeakMap();

function field(value, name) {
  const d = Object.getOwnPropertyDescriptor(value, name);
  requireShape(d?.enumerable && Object.hasOwn(d, "value"));
  return d.value;
}

function exact(value, keys) {
  requireShape(value && Object.getPrototypeOf(value) === Object.prototype &&
    Reflect.ownKeys(value).length === keys.length);
  return Object.fromEntries(keys.map(name => [name, field(value, name)]));
}

// Capture inert canonical data before the first await. Do not validate a
// caller-controlled object and then insert a second reading of its fields.
function snapshot(input) {
  const { record, signature } = exact(input, ["record", "signature"]);
  requireShape(record && typeof record === "object" && typeof signature === "string" &&
    /^[0-9a-f]{128}$/.test(signature));
  const action = field(record, "action");
  const binding = registration(action);
  const r = exact(record, ["action", ...(binding ? bindingFields : ["app", "rationale"]), "previous", "at"]);
  requireShape(graphId(r.app) && time(r.at) &&
    (action === "bind" ? r.previous === null : graphId(r.previous)));
  if (binding) {
    requireShape(graphId(r.namespace) && graphId(r.world) && publicKey(r.publisher) &&
      publicKey(r.key) && r.publisher !== r.key && Number.isSafeInteger(r.version) && r.version > 0 &&
      ["hosted", "self-hosted"].includes(r.custody));
    requireShape(Array.isArray(r.path) && Object.getPrototypeOf(r.path) === Array.prototype &&
      r.path.length <= 128 && Reflect.ownKeys(r.path).length === r.path.length + 1);
    const path = Array.from({ length: r.path.length }, (_, i) => field(r.path, i));
    requireShape(path.every(s => identifier(s) && s !== "." && s !== "..") && path.join("/").length <= 256);
    r.path = Object.freeze(path);
  } else requireShape(controls.includes(action) && identifier(r.rationale));
  return { record: Object.freeze(r), signature };
}

function transition(prior, record) {
  const { action, previous } = record;
  requireLedger((prior?.id ?? null) === previous && (action === "bind") === !prior, "stale-binding");
  requireLedger(prior?.status !== "revoked", "binding-revoked");
  if (registration(action)) {
    requireLedger(record.version === (prior?.version ?? 0) + 1, "wrong-key-version");
    if (prior) requireLedger(prior.status === "active" && prior.namespace === record.namespace &&
      prior.publisher === record.publisher && prior.world === record.world &&
      prior.path.join("/") === record.path.join("/"), "wrong-rotation");
    return "active";
  }
  if (action === "revoke") return "revoked";
  if (action === "suspend") {
    requireLedger(prior.status === "active", "not-active");
    return "suspended";
  }
  requireLedger(prior.status === "suspended", "not-suspended");
  if (action === "appeal") requireLedger(prior.action === "suspend", "bad-appeal");
  if (action === "deny") requireLedger(prior.action === "appeal", "bad-appeal");
  return action === "reinstate" ? "active" : "suspended";
}

function graphRecord(data) {
  const bytes = utf8.encode(data);
  const file = { kind: "file", format: "record", label: schema, hash: digest(bytes), size: bytes.length,
    sources: [] };
  return { id: descriptor(file), file, bytes };
}

function unpack(row) {
  if (!row) return null;
  const { schema: type, record, signature, issuer, binding, status, at } = JSON.parse(row.data);
  requireLedger(type === schema && graphRecord(row.data).id === row.id && binding.app === row.app &&
    row.registered_key === (registration(record.action) ? binding.key : null) &&
    row.accepted === at && binding.publisher === row.publisher, "corrupt-binding");
  Object.freeze(binding.path);
  if (record.path) Object.freeze(record.path);
  return Object.freeze({ ...binding, id: row.id, seq: row.seq, at, status, action: record.action,
    issuer, record: Object.freeze(record), signature });
}

export class AppBindings {
  #storage;
  #operator;
  #publisher;
  #now;
  constructor(storage, { operator, publisher, now = Date.now }) {
    requireShape(publicKey(operator) && typeof publisher === "function" && typeof now === "function");
    this.#storage = storage;
    this.#operator = operator;
    this.#publisher = publisher;
    this.#now = now;
    const sql = storage.sql;
    sql.exec(`CREATE TABLE IF NOT EXISTS app_binding_log (
      seq INTEGER PRIMARY KEY, app TEXT NOT NULL, id TEXT UNIQUE NOT NULL,
      registered_key TEXT UNIQUE, publisher TEXT NOT NULL, accepted INTEGER NOT NULL, data TEXT NOT NULL)`);
    sql.exec("CREATE INDEX IF NOT EXISTS app_binding_history ON app_binding_log(app,seq)");
    sql.exec("CREATE INDEX IF NOT EXISTS app_binding_publishers ON app_binding_log(publisher)");
    sql.exec(`CREATE TRIGGER IF NOT EXISTS keep_app_binding BEFORE DELETE ON app_binding_log
      BEGIN SELECT RAISE(ABORT, 'immutable app binding'); END`);
    sql.exec(`CREATE TRIGGER IF NOT EXISTS immutable_app_binding BEFORE UPDATE ON app_binding_log
      BEGIN SELECT RAISE(ABORT, 'immutable app binding'); END`);
  }

  #read(sql, ...args) {
    return this.#storage.sql.exec(sql, ...args).toArray()[0];
  }

  head(app) {
    requireShape(graphId(app));
    return unpack(this.#read("SELECT * FROM app_binding_log WHERE app=? ORDER BY seq DESC LIMIT 1", app));
  }

  // All live uses, including signing, secret release and currency calls,
  // honor suspension, revocation and withdrawal of namespace authority.
  resolve(app) {
    const current = this.head(app);
    return current?.status === "active" &&
      this.#publisher(current.namespace, app) === current.publisher ? current : null;
  }

  // This is an identity index, never a liveness check. Retired keys stay
  // attributable forever. A new action must go through resolve().
  byKey(key) {
    requireShape(publicKey(key));
    return unpack(this.#read("SELECT * FROM app_binding_log WHERE registered_key=?", key));
  }

  asOf(app, id) {
    requireShape(graphId(app) && graphId(id));
    return unpack(this.#read("SELECT * FROM app_binding_log WHERE app=? AND id=?", app, id));
  }

  // Evidence only. The caller authenticates both the act time and binding
  // ID in the signed receipt. A Worker can commit multiple transitions
  // within one millisecond. At that boundary the authenticated ID decides
  // which head witnessed this act. Live authorization always uses resolve.
  asOfTime(app, at, id) {
    requireShape(time(at));
    const snapshot = this.asOf(app, id);
    if (snapshot?.status !== "active" || at < snapshot.at) return null;
    const next = this.#read("SELECT accepted FROM app_binding_log WHERE app=? AND seq>? ORDER BY seq LIMIT 1",
      app, snapshot.seq);
    return next && at > next.accepted ? null : snapshot;
  }

  history(app, after = 0, limit = 100) {
    requireShape(graphId(app) && Number.isSafeInteger(after) && after >= 0 &&
      Number.isInteger(limit) && limit > 0 && limit <= 100);
    return Object.freeze(this.#storage.sql.exec(
      "SELECT * FROM app_binding_log WHERE app=? AND seq>? ORDER BY seq LIMIT ?", app, after, limit)
      .toArray().map(unpack));
  }

  provenance(id) {
    requireShape(graphId(id));
    const row = this.#read("SELECT * FROM app_binding_log WHERE id=?", id);
    return unpack(row) && graphRecord(row.data);
  }

  // One notification for the next committed transition of this app.
  // Remote subscribers additionally need their server withdrawal signal.
  watchBinding(app, invalidate) {
    requireShape(graphId(app) && typeof invalidate === "function");
    const storage = this.#storage.sql;
    let apps = watchers.get(storage);
    if (!apps) watchers.set(storage, apps = new Map());
    let listeners = apps.get(app);
    if (!listeners) apps.set(app, listeners = new Set());
    listeners.add(invalidate);
    return () => {
      listeners.delete(invalidate);
      if (!listeners.size && apps.get(app) === listeners) apps.delete(app);
    };
  }

  async commit(input, authorized = () => true) {
    const { record, signature } = snapshot(input);
    const { app, action } = record;
    const prior = this.head(app);
    if (prior?.signature === signature && JSON.stringify(record) === JSON.stringify(prior.record)) {
      requireLedger(authorized() === true, "binding-authorization-changed");
      return prior;
    }
    const status = transition(prior, record);
    const source = registration(action) ? record : prior;
    const binding = Object.fromEntries(bindingFields.map(key => [key, source[key]]));
    const issuer = operatorActions.includes(action) ? this.#operator : binding.publisher;
    requireLedger(await verifies(issuer, signature, "app-binding", record), "bad-binding-signature");
    // The publication guard reads namespace history in its own transaction.
    // Check it after signature verification with no await before the write.
    requireLedger(authorized() === true, "binding-authorization-changed");
    let inserted = false;
    const accepted = this.#storage.transactionSync(() => {
      // Another commit or a namespace transfer can land during verification.
      const current = this.head(app);
      if (current?.signature === signature && JSON.stringify(record) === JSON.stringify(current.record)) return current;
      requireLedger(current?.id === prior?.id, "stale-binding");
      const at = this.#now();
      requireLedger(time(at) && at >= record.at && at >= (prior?.at ?? 0), "bad-binding-time");
      if (registration(action)) {
        requireLedger(this.#publisher(binding.namespace, app) === binding.publisher, "wrong-publisher");
        requireLedger(binding.key !== this.#operator && !this.byKey(binding.key) && !this.byKey(binding.publisher) &&
          !this.#read("SELECT 1 FROM app_binding_log WHERE publisher=? LIMIT 1", binding.key), "key-in-use");
      }
      const data = JSON.stringify({ schema, record, signature, issuer, binding, status, at });
      const id = graphRecord(data).id;
      this.#storage.sql.exec(`INSERT INTO app_binding_log(app,id,registered_key,publisher,accepted,data)
        VALUES(?,?,?,?,?,?)`, app, id, registration(action) ? binding.key : null, binding.publisher, at, data);
      inserted = true;
      return this.head(app);
    });
    const apps = watchers.get(this.#storage.sql);
    const listeners = inserted && apps?.get(app);
    if (listeners) {
      // Detach before dispatch. Reentrancy cannot extend the current pass.
      // Never turn a committed transition into a failed response.
      apps.delete(app);
      for (const invalidate of [...listeners]) {
        try { Promise.resolve(invalidate()).catch(() => {}); } catch {}
      }
    }
    return accepted;
  }
}
