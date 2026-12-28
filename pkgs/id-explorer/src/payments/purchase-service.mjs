// Private authority orchestration. Neither a browser return nor a method
// report authorizes issuance. Both only trigger an adapter status check.
import { PURCHASE_NOTICE } from "../../player/isolation/purchase-view.mjs";
import { isProvisionalPolicy, provisionalWindow } from "./provisional-policy.mjs";
import { commitment, verifies } from "./signing.mjs";
import { amountOf, identifier, publicKey, requireLedger } from "./stage.mjs";

const graph = id => typeof id === "string" && /^content\/raw-blake3-256\.[a-f0-9]{64}$/.test(id);
const time = t => Number.isSafeInteger(t) && t >= 0 && !Object.is(t, -0);
const check = ok => requireLedger(ok, "purchase-unavailable");
const fields = ["buyer", "method", "sku", "idempotency_key", "valid_until"];
const terms = [...fields, "unit", "amount", "price", "currency", "minor_units", "label", "policy_id", "notice"];
const purchaseId = record => commitment("purchase-intent", record);
const key = (prefix, id) => prefix + "-" + id.split(".").at(-1);
const equal = (a, b) => commitment("purchase-compare", a) === commitment("purchase-compare", b);

function exact(input, names) {
  check(input && Object.getPrototypeOf(input) === Object.prototype && Reflect.ownKeys(input).length === names.length);
  return Object.freeze(Object.fromEntries(names.map(name => {
    const d = Object.getOwnPropertyDescriptor(input, name);
    check(d?.enumerable && Object.hasOwn(d, "value"));
    return [name, d.value];
  })));
}

function intentFor(row) {
  const { sku, amount, price, currency, minor_units } = row.record;
  return Object.freeze({ purchase_id: row.id, buyer: row.buyer, sku, amount, price, currency, minor_units });
}

function issuance(row, owner) {
  return Object.freeze({ kind: "purchase-issuance", from: "issuance", to: row.buyer,
    amount: row.record.amount, method: row.method, purchase_id: row.id, policy_id: row.record.policy_id,
    actor: Object.freeze({ mode: "direct", signer: owner, principal: owner }) });
}

function receipt(row, redirect = false) {
  const status = row.state === "starting" ? "pending" :
    row.state === "reconciling" ? (row.tx_id ? "issued" : "confirmed") : row.state;
  return Object.freeze({ purchase_id: row.id, status, ...(redirect && row.state === "pending" && { url: row.url }),
    ...(row.tx_id && { tx_id: row.tx_id }), ...(row.reversal && { reversal_tx_id: row.reversal }) });
}

export class PurchaseService {
  #storage; #registry; #policy; #methods; #catalog; #authority; #issue; #issued; #reverse; #now;
  #recording;
  #pending = new Map();
  #polling = new Map();

  constructor(storage, { registry, policy, methods, catalog, authority, issue, issued, reverse, recording, now = Date.now }) {
    check(isProvisionalPolicy(policy) && publicKey(authority) &&
      [catalog, issue, issued, reverse, now].every(f => typeof f === "function") &&
      (recording === undefined || typeof recording === "function"));
    this.#storage = storage;
    this.#registry = registry;
    this.#policy = policy;
    this.#methods = methods;
    this.#catalog = catalog;
    this.#authority = authority;
    this.#issue = issue;
    this.#issued = issued;
    this.#recording = recording;
    this.#reverse = reverse;
    this.#now = now;
    this.#sql(`CREATE TABLE IF NOT EXISTS hosted_purchases(
      id TEXT PRIMARY KEY, buyer TEXT NOT NULL, nonce TEXT NOT NULL, method TEXT NOT NULL,
      terms TEXT NOT NULL, signature TEXT NOT NULL, state TEXT NOT NULL, reference TEXT, url TEXT,
      tx_id TEXT UNIQUE, issued_at INTEGER, reversal TEXT UNIQUE, reason TEXT,
      UNIQUE(buyer,nonce), UNIQUE(method,reference))`);
    // The purchase ID commits to the buyer, signed terms, method and
    // policy. Keep the authority's first observation across retries even
    // when it has to recover a lost issuance acknowledgement afterwards.
    this.#sql(`CREATE TABLE IF NOT EXISTS hosted_reversals(
      id TEXT PRIMARY KEY REFERENCES hosted_purchases(id), reason TEXT NOT NULL,
      confirmed_at INTEGER NOT NULL, issuance TEXT UNIQUE)`);
    this.#sql(`CREATE TRIGGER IF NOT EXISTS immutable_return_time BEFORE UPDATE ON hosted_reversals
      WHEN OLD.id!=NEW.id OR OLD.reason!=NEW.reason OR OLD.confirmed_at!=NEW.confirmed_at OR OLD.issuance IS NOT NULL
      BEGIN SELECT RAISE(ABORT,'immutable provider confirmation'); END`);
    this.#sql(`CREATE TRIGGER IF NOT EXISTS keep_return_time BEFORE DELETE ON hosted_reversals
      BEGIN SELECT RAISE(ABORT,'immutable provider confirmation'); END`);
    this.#sql(`CREATE TABLE IF NOT EXISTS purchase_reports(
      method TEXT PRIMARY KEY, cursor TEXT NOT NULL, scanned INTEGER NOT NULL)`);
    this.#sql(`CREATE TABLE IF NOT EXISTS purchase_checks(
      seq INTEGER PRIMARY KEY AUTOINCREMENT, method TEXT NOT NULL, id TEXT NOT NULL UNIQUE)`);
    this.#sql("CREATE INDEX IF NOT EXISTS purchase_check_order ON purchase_checks(method,seq)");
    this.#sql("CREATE INDEX IF NOT EXISTS purchase_by_method ON hosted_purchases(method)");
    this.#sql(`CREATE TRIGGER IF NOT EXISTS immutable_purchase BEFORE UPDATE ON hosted_purchases
      WHEN OLD.id!=NEW.id OR OLD.buyer!=NEW.buyer OR OLD.nonce!=NEW.nonce OR OLD.method!=NEW.method OR
        OLD.terms!=NEW.terms OR OLD.signature!=NEW.signature OR
        (OLD.reference IS NOT NULL AND OLD.reference IS NOT NEW.reference) OR
        (OLD.tx_id IS NOT NULL AND (OLD.tx_id IS NOT NEW.tx_id OR OLD.issued_at IS NOT NEW.issued_at))
      BEGIN SELECT RAISE(ABORT,'immutable purchase'); END`);
    this.#sql(`CREATE TRIGGER IF NOT EXISTS keep_purchase BEFORE DELETE ON hosted_purchases
      BEGIN SELECT RAISE(ABORT,'immutable purchase'); END`);
  }

  #sql(sql, ...args) { return this.#storage.sql.exec(sql, ...args).toArray(); }
  #read(id) {
    check(graph(id));
    const row = this.#sql(`SELECT p.*,r.confirmed_at,r.issuance,r.reason AS confirmed_reason
      FROM hosted_purchases p LEFT JOIN hosted_reversals r ON r.id=p.id WHERE p.id=?`, id)[0];
    if (!row) return null;
    const record = exact(JSON.parse(row.terms), terms);
    check(purchaseId(record) === id && record.buyer === row.buyer && record.method === row.method &&
      record.idempotency_key === row.nonce && record.notice === PURCHASE_NOTICE &&
      record.policy_id === this.#policy.id && record.unit === this.#policy.provisional &&
      (row.confirmed_at === null || row.confirmed_reason === row.reason));
    return { ...row, record };
  }

  #advance(row, state, changes = {}) {
    // Check the predecessor on every durable transition. A superseded
    // callback cannot restore an earlier approval or reuse a reference.
    const set = Object.keys(changes).map(name => ", " + name + "=?").join("");
    const changed = this.#sql("UPDATE hosted_purchases SET state=?" + set + " WHERE id=? AND state=? RETURNING id",
      state, ...Object.values(changes), row.id, row.state);
    check(changed.length === 1);
    return this.#read(row.id);
  }

  #method(name) {
    check(identifier(name) && Object.hasOwn(this.#policy.windows, name) && Object.hasOwn(this.#methods, name));
    const adapter = this.#methods[name];
    check(adapter?.name === name && typeof adapter.begin === "function" && typeof adapter.check === "function");
    return adapter;
  }

  #unit() {
    const policy = this.#policy, registry = this.#registry;
    const main = registry.resolve(policy.currency), paired = registry.resolve(policy.provisional);
    check(main?.kind === "platform" && paired?.kind === "provisional" && !paired.transferable &&
      paired.provisional_policy === policy.id && paired.label === policy.label &&
      main.label === policy.currencyLabel && [main, paired].every(row =>
        row.namespace === policy.namespace && row.issuer === policy.owner &&
        registry.policy(row.unit)?.operator === policy.owner));
    return paired;
  }

  quote(input) {
    const query = exact(input, fields);
    const { buyer, method, sku, idempotency_key, valid_until } = query;
    const now = this.#now();
    check(publicKey(buyer) && identifier(sku) && identifier(idempotency_key) &&
      time(now) && time(valid_until) && now < valid_until && valid_until <= 8_640_000_000_000_000);
    this.#method(method);
    const token = this.#unit();
    let product;
    try { product = this.#catalog(method, sku); } catch { check(false); }
    const { amount, price, currency, minor_units } = product ?? {};
    amountOf(amount);
    amountOf(price);
    check(typeof currency === "string" && /^[A-Z]{3}$/.test(currency) &&
      Number.isInteger(minor_units) && minor_units >= 0 && minor_units <= 6);
    return Object.freeze({ ...query, unit: token.unit, amount, price, currency, minor_units, label: token.label,
      policy_id: this.#policy.id, notice: PURCHASE_NOTICE });
  }

  #current(record) {
    const query = Object.fromEntries(fields.map(key => [key, record[key]]));
    check(purchaseId(record) === purchaseId(this.quote(query)));
  }

  // The same buyer can have multiple outstanding purchases. Only callbacks
  // for the same ID wait for one another. Durable state and deterministic
  // adapter and ledger keys handle a restart between any two awaits.
  async #run(id, fn) {
    check(graph(id));
    const result = (this.#pending.get(id) ?? Promise.resolve()).then(fn, fn);
    this.#pending.set(id, result);
    try { return await result; }
    catch { check(false); } // No provider errors, URLs or references in caller errors.
    finally { if (this.#pending.get(id) === result) this.#pending.delete(id); }
  }

  async start(input, current = () => true) {
    const signed = exact(input, ["record", "signature"]), record = exact(signed.record, terms);
    const { signature } = signed;
    check(terms.every(name => typeof record[name] === (["valid_until", "minor_units"].includes(name) ?
      "number" : "string")) && publicKey(record.buyer) && typeof signature === "string");
    const id = purchaseId(record);
    return this.#run(id, async () => {
      check(await verifies(record.buyer, signature, "purchase-intent", record) && current() === true);
      let row = this.#read(id);
      if (!row) {
        this.#current(record);
        this.#sql(`INSERT INTO hosted_purchases(id,buyer,nonce,method,terms,signature,state)
          VALUES(?,?,?,?,?,?,'starting')`, id, record.buyer, record.idempotency_key, record.method,
        JSON.stringify(record), signature);
        row = this.#read(id);
      }
      if (!["starting", "pending"].includes(row.state)) return receipt(row);
      this.#current(record);
      if (row.state === "starting") {
        const { url, reference } = await this.#method(row.method).begin(intentFor(row));
        check(typeof url === "string" && url.length <= 4096 && typeof reference === "string" &&
          /^[!-~]{1,256}$/.test(reference));
        const parsed = new URL(url);
        check(parsed.protocol === "https:" && !parsed.username && !parsed.password);
        row = this.#advance(row, "pending", { url, reference });
        this.#current(record);
      }
      return receipt(row, true);
    });
  }

  status(id, buyer) {
    if (!graph(id) || !publicKey(buyer)) return null;
    const row = this.#read(id);
    return row?.buyer === buyer ? receipt(row) : null;
  }

  // Reloads recover the buyer's signed terms without disclosing the
  // signature or a provider reference. Only the pending, current offer
  // can still prove an exact one-shot navigation target.
  async review(id, buyer) {
    const row = this.#read(id);
    check(row && publicKey(buyer) && row.buyer === buyer &&
      await verifies(buyer, row.signature, "purchase-intent", row.record));
    return row.record;
  }

  destination(id, buyer) {
    const row = this.#read(id);
    check(row && publicKey(buyer) && row.buyer === buyer && row.state === "pending");
    this.#current(row.record);
    check(this.#method(row.method).validatesURL(row.url, id) === true);
    return row.url;
  }

  // Passed unbound to the private ledger. The final synchronous checks
  // share a serial authority projection with the ledger's commit guard.
  confirmed = (op, intent) => {
    try {
      const row = this.#read(op.purchase_id);
      if (row?.state !== "confirmed" || !equal(op, issuance(row, this.#policy.owner))) return false;
      if (intent === undefined) return true;
      return intent.unit === row.record.unit && intent.caller === this.#policy.owner &&
        intent.idempotency_key === key("purchase", row.id) && intent.valid_until === Number.MAX_SAFE_INTEGER &&
        equal(intent.ops, [op]);
    } catch { return false; }
  };

  #confirmedAt(row) {
    const at = row.confirmed_at;
    check(row.reference && graph(row.tx_id) && time(at) && at <= this.#now() &&
      ["chargeback", "refund", "fraud"].includes(row.reason) &&
      provisionalWindow(this.#policy, row.method, row.issued_at, at).reversible);
    return at;
  }

  // Historical reads retain the confirmation after completion. Only the
  // reversing state can still authorize a new compensation posting.
  reversalTime = (id, recording) => {
    try {
      const row = this.#read(id);
      if (!graph(recording) || row?.issuance !== recording ||
          !["reversing", "reversed"].includes(row.state)) return null;
      return this.#confirmedAt(row);
    } catch { return null; }
  };

  reversed = (id, recording) => {
    try {
      const row = this.#read(id);
      if (row?.state !== "reversing" || !graph(recording)) return false;
      if (row.issuance) return this.reversalTime(id, recording) !== null;
      // Legacy adapters that rely on the ledger's exact trace comparison
      // cannot authorize a deferred debit without a recording pin.
      return !this.#recording && this.#confirmedAt(row) <= this.#now() &&
        provisionalWindow(this.#policy, row.method, row.issued_at, this.#now()).reversible;
    } catch { return false; }
  };

  // The exchange also checks the method's age and the ledger's live tip.
  // An out-of-window reversal stays issued and cannot strand the balance.
  exchangeable = id => {
    try {
      const row = this.#read(id);
      return row?.state === "issued" && !!row.reference && graph(row.tx_id) && time(row.issued_at) &&
        (row.confirmed_at === null ||
          provisionalWindow(this.#policy, row.method, row.issued_at, row.confirmed_at).exchangeable);
    } catch { return false; }
  };

  async #verify(row, result, reversing = false) {
    const { signature, ops, reversed_by, ...record } = structuredClone(result);
    const { unit, authority, tx_id, at, status, intent_hash, submission_id, outputs } = record;
    const caller = this.#policy.owner;
    const nonce = reversing ? submission_id : key("purchase", row.id);
    const intent = { unit, caller, idempotency_key: nonce, valid_until: Number.MAX_SAFE_INTEGER, submission_id, ops };
    check(status === "settled" && unit === this.#policy.provisional && authority === this.#authority &&
      identifier(submission_id) && time(at) && at <= this.#now() &&
      intent_hash === commitment("intent", intent) &&
      tx_id === commitment("transaction", { unit, caller, nonce, intentHash: intent_hash }) &&
      await verifies(authority, signature, "outputs", record));
    if (!reversing) {
      check(equal(ops, [issuance(row, caller)]) && equal(outputs, [
        { kind: "purchase-issuance", account: "issuance", balance: "available", amount: "-" + row.record.amount },
        { kind: "purchase-issuance", account: row.buyer, balance: "available", amount: row.record.amount },
      ]));
    } else {
      // The trusted reverse hook drains the complete trace, including
      // bounded batches, and returns the signed final step.
      check(Array.isArray(ops) && ops.length > 0 && ops.length <= 64 && this.#confirmedAt(row) <= at &&
        (row.issuance ? row.issuance === ops[0].issuance :
          !this.#recording && provisionalWindow(this.#policy, row.method, row.issued_at, at).reversible));
      let total = 0n;
      const lines = [];
      for (const op of ops) {
        check(op.kind === "revocation" && op.purchase_id === row.id && graph(op.issuance) &&
          op.issuance === ops[0].issuance && (publicKey(op.from) || op.from === "fees") && op.to === "revoked" &&
          op.actor.mode === "direct" && op.actor.signer === caller && op.actor.principal === caller);
        total += amountOf(op.amount);
        lines.push({ kind: op.kind, account: op.from, balance: "available", amount: "-" + op.amount },
          { kind: op.kind, account: "revoked", balance: "available", amount: op.amount });
      }
      check(total <= amountOf(row.record.amount) && equal(lines, outputs));
    }
    return { tx_id, at };
  }

  #queue(method, id) {
    this.#sql("INSERT OR IGNORE INTO purchase_checks(method,id) VALUES(?,?)", method, id);
  }

  // The host timestamps the authenticated result. A method with a private
  // outcome cache joins this transaction before returning across an await.
  // A restart can see either all of the observation and work or none of it.
  #observeReversal(row, adapter, save) {
    const confirmedAt = this.#now();
    check(time(confirmedAt) && adapter === this.#method(row.method));
    return this.#storage.transactionSync(() => {
      const reason = save();
      check(["chargeback", "refund", "fraud"].includes(reason));
      if (row.state === "pending") return this.#advance(row, "failed", { reason, url: null });
      this.#sql("INSERT INTO hosted_reversals(id,reason,confirmed_at) VALUES(?,?,?)", row.id, reason, confirmedAt);
      if (row.state === "issued" &&
          !provisionalWindow(this.#policy, row.method, row.issued_at, confirmedAt).reversible)
        return this.#advance(row, "issued", { reason });
      this.#queue(row.method, row.id);
      return this.#advance(row, "reconciling", { reason });
    });
  }

  async #check(id, buyer, current) {
    let row = this.#read(id);
    check(row && (buyer === undefined || row.buyer === buyer) &&
      await verifies(row.buyer, row.signature, "purchase-intent", row.record));
    if (["failed", "reversed"].includes(row.state) || (row.state === "issued" && row.reason)) return receipt(row);
    check(row.reference);
    const recover = row.state === "confirmed";
    if (!["reconciling", "reversing"].includes(row.state)) {
      const adapter = this.#method(row.method);
      // The redirect authorizes at most this capture. A response may arrive
      // after expiry or a price change. Recheck again at the adapter's
      // actual finalization point, without blocking an already paid receipt.
      const canCapture = () => {
        try {
          this.#current(row.record);
          return this.#read(id).state === "pending" && current() === true;
        } catch { return false; }
      };
      const returned = buyer !== undefined && row.state === "pending" && canCapture();
      const flags = returned ? { returned: true, canCapture } : {};
      let checking = true, observed, result;
      const observe = (storage, save) => {
        check(checking && !observed && storage === this.#storage && typeof save === "function");
        observed = this.#observeReversal(row, adapter, save);
        return observed.reason;
      };
      try { result = await adapter.check(intentFor(row), row.reference, flags, observe); }
      finally { checking = false; }
      const { status, reason } = result;
      check(!observed || (status === "reversed" && observed.reason === reason));
      if (status === "pending") return receipt(row);
      if (status === "failed") {
        check(row.state === "pending");
        return receipt(this.#advance(row, "failed", { url: null }));
      }
      if (status === "reversed") {
        // Methods without a durable cache report the outcome directly.
        row = observed ?? this.#observeReversal(row, adapter, () => reason);
        if (row.state !== "reconciling") return receipt(row);
      } else {
        check(status === "confirmed");
        if (row.state === "issued") return receipt(row);
        if (row.state === "pending") row = this.#advance(row, "confirmed", { url: null });
      }
    }

    if (row.state === "confirmed") {
      this.#unit();
      const existing = recover ? await this.#issued(id) : null;
      const tx = existing ?? await this.#issue(issuance(row, this.#policy.owner), key("purchase", id));
      const { tx_id, at } = await this.#verify(row, tx);
      return receipt(this.#advance(row, "issued", { tx_id, issued_at: at }));
    }

    if (row.state === "reconciling") {
      // An issue acknowledgment may have been lost. Disable fresh issuance
      // before looking it up. Never mint just to compensate a reversal.
      if (!row.tx_id) {
        const tx = await this.#issued(id);
        if (tx === null) return receipt(this.#advance(row, "failed"));
        const { tx_id, at } = await this.#verify(row, tx);
        row = this.#advance(row, "reconciling", { tx_id, issued_at: at });
      }
      const window = provisionalWindow(this.#policy, row.method, row.issued_at, row.confirmed_at);
      if (!window.reversible) return receipt(this.#advance(row, "issued"));
      const recording = this.#recording && await this.#recording(id, row.tx_id);
      check(!this.#recording || graph(recording));
      row = this.#storage.transactionSync(() => {
        if (recording) this.#sql("UPDATE hosted_reversals SET issuance=? WHERE id=?", recording, id);
        return this.#advance(row, "reversing");
      });
    }
    check(row.state === "reversing");
    this.#confirmedAt(row);
    check(!this.#recording || graph(row.issuance));
    const result = await this.#reverse(id, key("reverse", id));
    const { tx_id } = await this.#verify(row, result, true);
    return receipt(this.#advance(row, "reversed", { reversal: tx_id }));
  }

  returned(id, buyer, current = () => true) {
    return this.#run(id, () => {
      check(publicKey(buyer) && current() === true);
      return this.#check(id, buyer, current);
    });
  }

  refresh(id) { return this.#run(id, () => this.#check(id)); }

  // Private alarm entry. A report points to work, never to a payment
  // outcome. Bounded round-robin polling also covers browser abandonment,
  // an ambiguous capture response, or an incomplete provider report.
  async reconcile(method, since, limit = 16) {
    const adapter = this.#method(method);
    const timestamp = s => typeof s === "string" && /^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\dZ$/.test(s) &&
      Number.isFinite(Date.parse(s)) && new Date(s).toISOString() === s.slice(0, -1) + ".000Z";
    check(timestamp(since) && Number.isSafeInteger(limit) && limit > 0 && limit <= 64);
    if (this.#polling.has(method)) return this.#polling.get(method);
    const run = this.#poll(adapter, method, since, limit, timestamp);
    this.#polling.set(method, run);
    try { return await run; }
    finally { if (this.#polling.get(method) === run) this.#polling.delete(method); }
  }

  async #poll(adapter, method, since, limit, timestamp) {
    this.#sql("INSERT OR IGNORE INTO purchase_reports VALUES(?,?,0)", method, since);
    const head = () => this.#sql("SELECT cursor,scanned FROM purchase_reports WHERE method=?", method)[0];
    const { cursor } = head();
    let next = cursor, ids = [], unavailable = false;
    if (typeof adapter.report === "function") {
      try {
        const report = structuredClone(await adapter.report(cursor));
        check(timestamp(report.next) && report.next >= cursor && Array.isArray(report.purchases) &&
          report.purchases.length <= 1000 && report.purchases.every(graph));
        ids = report.purchases;
        next = report.next;
      } catch { unavailable = true; }
    }
    const queue = id => this.#queue(method, id);
    const pending = row => row.reference && row.method === method &&
      (["pending", "confirmed", "reconciling", "reversing"].includes(row.state) ||
        (row.state === "issued" && !row.reason &&
          provisionalWindow(this.#policy, method, row.issued_at, this.#now()).reversible));
    this.#storage.transactionSync(() => {
      const checkpoint = head();
      check(checkpoint.cursor === cursor);
      for (const id of new Set(ids)) {
        const row = this.#sql("SELECT * FROM hosted_purchases WHERE id=? AND method=?", id, method)[0];
        if (row && pending(row)) queue(id);
      }
      const rows = this.#sql("SELECT rowid,* FROM hosted_purchases WHERE method=? AND rowid>? ORDER BY rowid LIMIT ?",
        method, checkpoint.scanned, limit);
      for (const row of rows) if (pending(row)) queue(row.id);
      this.#sql("UPDATE purchase_reports SET cursor=?,scanned=? WHERE method=?",
        next, rows.length < limit ? 0 : rows.at(-1).rowid, method);
    });
    let checked = 0, failed = 0;
    const batch = this.#sql("SELECT seq,id FROM purchase_checks WHERE method=? ORDER BY seq LIMIT ?", method, limit);
    for (const { seq, id } of batch) {
      let retry = false;
      try {
        if (pending(this.#read(id))) { await this.refresh(id); checked++; }
      } catch { retry = true; failed++; }
      // A crash before deletion simply replays the idempotent check.
      // A failing ID moves behind other work and cannot block its peers.
      this.#storage.transactionSync(() => {
        this.#sql("DELETE FROM purchase_checks WHERE seq=? AND id=?", seq, id);
        if (retry) queue(id);
      });
    }
    return Object.freeze({ checked, failed, unavailable });
  }
}
