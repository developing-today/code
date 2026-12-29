// #32557. The namespace signer admits a currency. A world treasury must
// independently consent to every field of its registration. This registry
// names LedgerCore units and signers, never balances or exchange rates.
import { descriptor, digest } from "../../graph/pack.mjs";
import { verifies } from "./signing.mjs";
import { identifier, publicKey, requireLedger } from "./stage.mjs";

const utf8 = new TextEncoder();
const registration = "id.currency-registration/v1";
const control = "id.currency-control/v1";
const graph = s => typeof s === "string" && /^content\/raw-blake3-256\.[0-9a-f]{64}$/.test(s);
const unitName = s => identifier(s) && ![".", "..", "__proto__", "constructor", "prototype"].includes(s);
const clock = at => Number.isSafeInteger(at) && at >= 0 && !Object.is(at, -0);
const check = ok => requireLedger(ok, "bad-currency-record");

function field(input, key) {
  const d = Object.getOwnPropertyDescriptor(input, key);
  check(d?.enumerable && Object.hasOwn(d, "value"));
  return d.value;
}

function exact(input, keys) {
  check(input && Object.getPrototypeOf(input) === Object.prototype && Reflect.ownKeys(input).length === keys.length);
  return Object.fromEntries(keys.map(key => [key, field(input, key)]));
}

function capture(input, anchor) {
  const record = exact(input, ["namespace", "unit", "kind", "world", "issuer", "label", "transferable",
    "platform_functions", "revocation", "accepts", "provisional_policy", "rate_type", "at"]);
  const { unit, kind, issuer, label, accepts, world, revocation, provisional_policy } = record;
  check(record.namespace === anchor.namespace && unitName(unit) && publicKey(issuer) && clock(record.at) &&
    identifier(record.rate_type) && typeof record.transferable === "boolean" &&
    typeof record.platform_functions === "boolean" && typeof label === "string" && label.length > 0 &&
    label.length <= 128 && label.trim() === label && !/[\p{Cc}\p{Cs}\p{Zl}\p{Zp}]/u.test(label) &&
    utf8.encode(label).length <= 128);
  check(Array.isArray(accepts) && Object.getPrototypeOf(accepts) === Array.prototype &&
    accepts.length <= 4096 && Reflect.ownKeys(accepts).length === accepts.length + 1);
  record.accepts = Object.freeze(Array.from({ length: accepts.length }, (_, i) => field(accepts, i)));
  check(record.accepts.every(unitName) && new Set(record.accepts).size === accepts.length);
  check((unit === anchor.platform) === (kind === "platform"));
  if (kind === "world") {
    check(graph(world) && issuer !== anchor.operator && revocation === "none" &&
      !record.platform_functions && provisional_policy === null);
  } else {
    check(world === null && issuer === anchor.operator && revocation === "operator");
    if (kind === "platform") {
      check(provisional_policy === null && record.platform_functions &&
        accepts.length === 1 && record.accepts[0] === unit);
    } else {
      // Commerce with this unit additionally requires the purpose-bound
      // owner policy. It never opts the unit into a currency desk.
      check(kind === "provisional" && !record.transferable && graph(provisional_policy) && !accepts.length);
    }
  }
  return Object.freeze(record);
}

// Keep catalog admission and independent graph replay on the same wire
// shape, signer checks and control transitions.
export async function verifiedRegistration(input, anchor) {
  const { record, signature, issuerSignature } = exact(input, ["record", "signature", "issuerSignature"]);
  const row = capture(record, anchor), signer = anchor.operator;
  check(await verifies(signer, signature, "currency-registration", row));
  if (row.kind === "world") check(await verifies(row.issuer, issuerSignature, "currency-issuer", row));
  else check(issuerSignature === null);
  return { schema: registration, record: row, signer, signature, issuerSignature };
}

export function currencyControl(record, namespace) {
  const row = Object.freeze(exact(record, ["namespace", "unit", "action", "previous", "rationale", "at"]));
  check(row.namespace === namespace && unitName(row.unit) && graph(row.previous) &&
    ["freeze", "appeal", "deny", "lift"].includes(row.action) && identifier(row.rationale) && clock(row.at));
  return row;
}

export function checkTransition(row, current, previousAt) {
  requireLedger(current.head === row.previous, "stale-currency-control");
  check(previousAt <= row.at && (row.action === "freeze") === (current.status === "active"));
  if (row.action === "appeal") check(!current.appeal_id);
  if (row.action === "deny") check(current.appeal_id);
}

function pack(body) {
  const bytes = utf8.encode(JSON.stringify(body));
  const file = { kind: "file", format: "record", label: body.schema, hash: digest(bytes),
    size: bytes.length, sources: [] };
  return { id: descriptor(file), file, bytes };
}

function event(row) {
  if (!row) return null;
  const body = JSON.parse(row.data);
  const r = body.record;
  check(pack(body).id === row.id && r.unit === row.unit &&
    (body.schema === registration ? row.action === "register" && row.previous === null :
      body.schema === control && r.action === row.action && r.previous === row.previous));
  if (r.accepts) Object.freeze(r.accepts);
  Object.freeze(r);
  return Object.freeze({ ...body, id: row.id, seq: row.seq });
}

export class CurrencyRegistry {
  #storage; #anchor; #treasury; #mayAppeal; #now;

  constructor(storage, { namespace, operator, platform, treasury, mayAppeal, now = Date.now }) {
    check(graph(namespace) && publicKey(operator) && unitName(platform) && typeof now === "function" &&
      typeof treasury === "function" && (mayAppeal === undefined || typeof mayAppeal === "function"));
    this.#storage = storage;
    this.#anchor = Object.freeze({ namespace, operator, platform });
    this.#treasury = treasury;
    this.#mayAppeal = mayAppeal;
    this.#now = now;
    this.#sql(`CREATE TABLE IF NOT EXISTS currency_anchor (
      singleton INTEGER PRIMARY KEY CHECK(singleton=1), namespace TEXT NOT NULL,
      operator TEXT NOT NULL, platform TEXT NOT NULL)`);
    this.#sql(`CREATE TABLE IF NOT EXISTS currency_registry (
      seq INTEGER PRIMARY KEY, unit TEXT NOT NULL, id TEXT NOT NULL UNIQUE,
      previous TEXT UNIQUE REFERENCES currency_registry(id), action TEXT NOT NULL, data TEXT NOT NULL)`);
    this.#sql("CREATE UNIQUE INDEX IF NOT EXISTS currency_registration ON currency_registry(unit) WHERE action='register'");
    this.#sql("CREATE INDEX IF NOT EXISTS currency_history ON currency_registry(unit,seq)");
    this.#sql("CREATE INDEX IF NOT EXISTS currency_actions ON currency_registry(unit,action,seq)");
    for (const table of ["currency_registry", "currency_anchor"])
      for (const op of ["UPDATE", "DELETE"]) this.#sql(`CREATE TRIGGER IF NOT EXISTS keep_${table}_${op}
        BEFORE ${op} ON ${table} BEGIN SELECT RAISE(ABORT,'immutable currency registry'); END`);
    this.#sql("INSERT OR IGNORE INTO currency_anchor VALUES(1,?,?,?)", namespace, operator, platform);
    const saved = this.#sql("SELECT * FROM currency_anchor WHERE singleton=1")[0];
    check(saved.namespace === namespace && saved.operator === operator && saved.platform === platform);
  }

  #sql(query, ...params) { return this.#storage.sql.exec(query, ...params).toArray(); }
  #latest(unit, action) {
    return event(this.#sql("SELECT * FROM currency_registry WHERE unit=?" + (action ? " AND action=?" : "") +
      " ORDER BY seq DESC LIMIT 1", unit, ...(action ? [action] : []))[0]);
  }

  #append(body) {
    const { record } = body;
    const now = this.#now();
    check(clock(now) && now >= record.at);
    this.#sql("INSERT INTO currency_registry(unit,id,previous,action,data) VALUES(?,?,?,?,?)",
      record.unit, pack(body).id, record.previous ?? null, record.action ?? "register", JSON.stringify(body));
    return this.head(record.unit);
  }

  async register(input) {
    const body = await verifiedRegistration(input, this.#anchor);
    const row = body.record;
    return this.#storage.transactionSync(() => {
      const prior = this.head(row.unit);
      if (prior) {
        requireLedger(prior.id === pack(body).id, "currency-already-registered");
        return prior;
      }
      if (row.kind === "world") check(this.#treasury(row.world) === row.issuer);
      if (row.kind === "provisional") check(this.resolve(this.#anchor.platform));
      return this.#append(body);
    });
  }

  head(unit) {
    check(unitName(unit));
    const first = this.#latest(unit, "register");
    if (!first) return null;
    const last = this.#latest(unit);
    const action = last.record.action;
    const frozen = action === "freeze" || action === "appeal" || action === "deny";
    const freeze = frozen ? this.#latest(unit, "freeze") : null;
    check(!frozen || freeze);
    return Object.freeze({ ...first.record, id: first.id, head: last.id, status: frozen ? "frozen" : "active",
      freeze_id: freeze?.id ?? null, appeal_id: action === "appeal" ? last.id : null });
  }

  resolve(unit) {
    const row = this.head(unit);
    return row?.status === "active" &&
      (row.kind !== "world" || this.#treasury(row.world) === row.issuer) ? row : null;
  }

  policy(unit, { includeFrozen = false } = {}) {
    const row = includeFrozen === true ? this.head(unit) : this.resolve(unit);
    if (!row || (includeFrozen === true && row.kind === "world" && this.#treasury(row.world) !== row.issuer))
      return null;
    return Object.freeze({ issuer: row.issuer, operator: this.#anchor.operator,
      transferable: row.transferable, revocation: row.revocation, rate_type: row.rate_type,
      currency_id: row.id, registry_head: row.head, currency_frozen: row.status === "frozen",
      ...(row.provisional_policy && { provisional_policy: row.provisional_policy }) });
  }

  accepts(unit, paymentUnit) {
    const receiver = this.resolve(unit), payment = this.resolve(paymentUnit);
    return !!receiver && !!payment && payment.kind !== "provisional" && receiver.accepts.includes(paymentUnit);
  }

  async control(input) {
    const keys = ["record", "signature"];
    if (input && Object.hasOwn(input, "appellant")) keys.push("appellant");
    const { record, signature, appellant } = exact(input, keys);
    const row = currencyControl(record, this.#anchor.namespace);
    const { unit, action } = row;
    const prior = this.head(unit);
    check(prior && (keys.length === 2 || (action === "appeal" && publicKey(appellant))));
    const signer = action === "appeal" ? appellant ?? prior.issuer : this.#anchor.operator;
    const allowed = () => signer === prior.issuer || this.#mayAppeal?.(unit, signer) === true;
    if (action === "appeal") check(allowed());
    check(await verifies(signer, signature, "currency-control", row));
    const body = { schema: control, record: row, signer, signature };
    return this.#storage.transactionSync(() => {
      const current = this.head(unit);
      if (current.head === pack(body).id) return current;
      checkTransition(row, current, this.#latest(unit).record.at);
      if (action === "appeal") check(allowed());
      return this.#append(body);
    });
  }

  history(unit, after = 0, limit = 100) {
    check(unitName(unit) && Number.isSafeInteger(after) && after >= 0 && Number.isSafeInteger(limit) &&
      limit > 0 && limit <= 100);
    return Object.freeze(this.#sql("SELECT * FROM currency_registry WHERE unit=? AND seq>? ORDER BY seq LIMIT ?",
      unit, after, limit).map(event));
  }

  // A graph binding is the durable publication cursor. Only a named
  // predecessor in this unit's immutable history can advance it.
  successors(unit, previous, limit) {
    if (previous === null) return this.history(unit, 0, limit);
    check(graph(previous) && unitName(unit));
    const prior = event(this.#sql("SELECT * FROM currency_registry WHERE unit=? AND id=?", unit, previous)[0]);
    check(prior);
    return this.history(unit, prior.seq, limit);
  }

  provenance(id) {
    check(graph(id));
    const row = this.#sql("SELECT * FROM currency_registry WHERE id=?", id)[0];
    if (!row) return null;
    event(row);
    return pack(JSON.parse(row.data));
  }
}
