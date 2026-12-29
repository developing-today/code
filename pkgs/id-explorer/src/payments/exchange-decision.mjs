// #32557. Only the decision read from the coordinator's immutable journal
// authorizes participants. A proposed signature is private until the same
// transaction that selects the one terminal outcome has committed.
import { isExchangeOrder as marketOrder } from "./currency-desk.mjs";
import { isOwnerExchange } from "./owner-exchange.mjs";
import { commitment, verifies } from "./signing.mjs";
import { identifier, publicKey, requireLedger } from "./stage.mjs";

const isExchangeOrder = (order, opts) => marketOrder(order, opts) || isOwnerExchange(order, opts);
const graph = id => typeof id === "string" && /^content\/raw-blake3-256\.[0-9a-f]{64}$/.test(id);
const clock = value => Number.isSafeInteger(value) && value >= 0 && !Object.is(value, -0);
const check = ok => requireLedger(ok, "bad-exchange-decision");

function field(value, name) {
  const d = Object.getOwnPropertyDescriptor(value, name);
  check(d?.enumerable && Object.hasOwn(d, "value"));
  return d.value;
}

function exact(value, keys) {
  check(value && Object.getPrototypeOf(value) === Object.prototype && Reflect.ownKeys(value).length === keys.length);
  return Object.freeze(Object.fromEntries(keys.map(name => [name, field(value, name)])));
}

// The two proofs may arrive in either order. Snapshot both before the
// first verification, so a caller cannot substitute a side while we yield.
function capture(proofs, order, id, applied = false) {
  check(Array.isArray(proofs) && Object.getPrototypeOf(proofs) === Array.prototype &&
    proofs.length <= 2 && Reflect.ownKeys(proofs).length === proofs.length + 1);
  const sides = new Set(), txs = new Set();
  return Array.from({ length: proofs.length }, (_, i) => {
    const proof = exact(field(proofs, i), ["record", "signature"]);
    const record = exact(proof.record, ["order", "unit", "side", "hold_id", "tx_id", "authority",
      ...(applied ? ["action"] : [])]);
    const { side, tx_id } = record;
    check(record.order === id && ["give", "take"].includes(side) && !sides.has(side) &&
      record.unit === order[side].unit && record.hold_id === "fx-" + side + "-" + id.split(".").at(-1) &&
      (graph(tx_id) || (applied && record.action === "refund" && tx_id === null)) &&
      !txs.has(tx_id) && publicKey(record.authority) && typeof proof.signature === "string");
    sides.add(side);
    txs.add(tx_id);
    return { record, signature: proof.signature };
  });
}

export class ExchangeDecision {
  #storage; #authority; #sign; #now; #unitAuthority;
  // A restored row proves which order was admitted, not that release is
  // still authorized. Only a fresh begin() restores the live verifier.
  #live = new Map();

  constructor(storage, { authority, sign, now = Date.now, unitAuthority }) {
    check(publicKey(authority) && typeof sign === "function" && typeof now === "function" &&
      typeof unitAuthority === "function");
    this.#storage = storage;
    this.#authority = authority;
    this.#sign = sign;
    this.#now = now;
    this.#unitAuthority = unitAuthority;
    this.#sql(`CREATE TABLE IF NOT EXISTS exchange_orders (
      id TEXT PRIMARY KEY, authority TEXT NOT NULL, admitted INTEGER NOT NULL, data TEXT NOT NULL)`);
    this.#sql(`CREATE TABLE IF NOT EXISTS exchange_nonces (
      party TEXT NOT NULL, nonce TEXT NOT NULL, id TEXT NOT NULL REFERENCES exchange_orders(id),
      PRIMARY KEY(party,nonce))`);
    this.#sql(`CREATE TABLE IF NOT EXISTS exchange_decisions (
      id TEXT PRIMARY KEY REFERENCES exchange_orders(id), digest TEXT NOT NULL, proof TEXT NOT NULL,
      prepared TEXT NOT NULL)`);
    this.#sql(`CREATE TABLE IF NOT EXISTS exchange_applied (
      id TEXT NOT NULL REFERENCES exchange_decisions(id), side TEXT NOT NULL,
      digest TEXT NOT NULL, proof TEXT NOT NULL, PRIMARY KEY(id,side))`);
    for (const table of ["exchange_orders", "exchange_nonces", "exchange_decisions", "exchange_applied"])
      for (const op of ["DELETE", "UPDATE"]) this.#sql(`CREATE TRIGGER IF NOT EXISTS keep_${table}_${op}
        BEFORE ${op} ON ${table} BEGIN SELECT RAISE(ABORT,'immutable exchange'); END`);
  }

  #sql(query, ...args) { return this.#storage.sql.exec(query, ...args).toArray(); }

  #read(id) {
    const row = this.#sql("SELECT * FROM exchange_orders WHERE id=?", id)[0];
    if (!row) return null;
    const { record } = JSON.parse(row.data);
    check(row.authority === this.#authority && clock(row.admitted) && commitment("currency-exchange", record) === id);
    return { record, admitted: row.admitted };
  }

  // Recovery reads the pinned units of a previously admitted currency
  // listing. No fresh quote, mutable name, or caller-selected destination
  // can choose a ledger during reconciliation.
  async listedUnits(id) {
    check(graph(id));
    const entry = this.#read(id);
    check(entry && graph(entry.record.listing) && graph(entry.record.offer));
    const { record } = entry;
    const { issuerSignature, buyerSignature } =
      JSON.parse(this.#sql("SELECT data FROM exchange_orders WHERE id=?", id)[0].data);
    check(await verifies(record.issuer, issuerSignature, "currency-exchange", record) &&
      await verifies(record.buyer, buyerSignature, "currency-exchange", record));
    return Object.freeze({ take: record.take.unit, give: record.give.unit });
  }

  decision(id) {
    check(graph(id));
    const row = this.#sql("SELECT * FROM exchange_decisions WHERE id=?", id)[0];
    if (!row) return null;
    const { record, signature } = JSON.parse(row.proof);
    const prepared = JSON.parse(row.prepared);
    check(record.order === id && record.authority === this.#authority &&
      row.digest === commitment("exchange-journal", { record, signature, prepared }));
    this.#live.delete(id);
    return Object.freeze({ record: Object.freeze(record), signature });
  }

  async begin(order) {
    check(isExchangeOrder(order));
    const { id, record, issuerSignature, buyerSignature } = order;
    check(id === commitment("currency-exchange", record) && publicKey(record.issuer) && publicKey(record.buyer) &&
      record.issuer !== record.buyer && identifier(record.idempotency_key) && clock(record.valid_until));
    this.#storage.transactionSync(() => {
      const prior = this.#read(id);
      if (prior && this.decision(id)) return;
      const now = this.#now();
      check(clock(now) && now < record.valid_until && order.current() === true);
      if (prior) {
        check(prior.admitted <= now);
        return;
      }
      // A restart may revalidate without checking funds held by a
      // participant. A brand-new order always needs the initial funds check.
      check(isExchangeOrder(order, { funded: true }));
      const data = JSON.stringify({ record, issuerSignature, buyerSignature });
      this.#sql("INSERT INTO exchange_orders(id,authority,admitted,data) VALUES(?,?,?,?)",
        id, this.#authority, now, data);
      for (const party of [record.issuer, record.buyer]) {
        const nonce = record.idempotency_key;
        requireLedger(!this.#sql("SELECT 1 FROM exchange_nonces WHERE party=? AND nonce=?", party, nonce).length,
          "exchange-nonce-conflict");
        this.#sql("INSERT INTO exchange_nonces(party,nonce,id) VALUES(?,?,?)", party, nonce, id);
      }
    });
    if (!this.decision(id)) this.#live.set(id, order);
    return id;
  }

  #current(id, proofs) {
    const order = this.#live.get(id);
    check(order?.current() === true && proofs.length === 2);
  }

  #trusted(proofs) {
    for (const { record } of proofs) check(this.#unitAuthority(record.unit) === record.authority);
  }

  async decide(id, proofs = [], action) {
    check(graph(id) && [undefined, "release", "refund"].includes(action));
    const decided = this.decision(id);
    if (decided) return decided;
    const order = this.#read(id);
    check(order);
    const prepared = capture(proofs, order.record, id);
    this.#trusted(prepared);
    for (const { record, signature } of prepared)
      check(await verifies(record.authority, signature, "exchange-prepared", record));

    // Expiry during an asynchronous signing operation can change the
    // proposed outcome to refund once. A concurrent committed decision
    // always takes precedence over any candidate, including on restart.
    for (;;) {
      const existing = this.decision(id);
      if (existing) return existing;
      const at = this.#now();
      check(clock(at) && at >= order.admitted);
      if (at >= order.record.valid_until) action = "refund";
      check(action !== undefined);
      if (action === "release") this.#current(id, prepared);
      this.#trusted(prepared);
      const record = Object.freeze({ order: id, action, at, authority: this.#authority });
      const signature = await this.#sign("exchange-decision", record);
      check(await verifies(this.#authority, signature, "exchange-decision", record));
      const result = this.#storage.transactionSync(() => {
        const winner = this.decision(id);
        if (winner) return winner;
        const now = this.#now();
        check(clock(now) && now >= at);
        if (action === "release" && now >= order.record.valid_until) return null;
        if (action === "release") this.#current(id, prepared);
        this.#trusted(prepared);
        const digest = commitment("exchange-journal", { record, signature, prepared });
        this.#sql("INSERT INTO exchange_decisions(id,digest,proof,prepared) VALUES(?,?,?,?)",
          id, digest, JSON.stringify({ record, signature }), JSON.stringify(prepared));
        return this.decision(id);
      });
      if (result) return result;
      action = "refund";
    }
  }

  #applied(id, side) {
    const row = this.#sql("SELECT * FROM exchange_applied WHERE id=? AND side=?", id, side)[0];
    if (!row) return null;
    const proof = JSON.parse(row.proof);
    check(proof.record.order === id && proof.record.side === side &&
      row.digest === commitment("exchange-applied-proof", proof));
    return proof;
  }

  async acknowledge(input) {
    const id = field(field(input, "record"), "order");
    const decision = this.decision(id);
    check(decision);
    const [proof] = capture([input], this.#read(id).record, id, true);
    const { record, signature } = proof;
    check(record.action === decision.record.action);
    if (record.tx_id === null) {
      const row = this.#sql("SELECT prepared FROM exchange_decisions WHERE id=?", id)[0];
      check(!JSON.parse(row.prepared).some(item => item.record.side === record.side));
    }
    this.#trusted([proof]);
    check(await verifies(record.authority, signature, "exchange-applied", record));
    return this.#storage.transactionSync(() => {
      this.#trusted([proof]);
      const saved = this.#applied(id, record.side);
      const digest = commitment("exchange-applied-proof", proof);
      if (saved) check(commitment("exchange-applied-proof", saved) === digest);
      else {
        const other = this.#applied(id, record.side === "give" ? "take" : "give");
        check(record.tx_id === null || record.tx_id !== other?.record.tx_id);
        this.#sql("INSERT INTO exchange_applied(id,side,digest,proof) VALUES(?,?,?,?)",
          id, record.side, digest, JSON.stringify(proof));
      }
      return this.complete(id);
    });
  }

  // Private recovery only. A durable decision is not a completed
  // exchange. Reauthenticate the original parties, both reservations and
  // both application receipts before presenting a release to a reader.
  async completedRelease(id) {
    const decision = this.decision(id);
    if (decision?.record.action !== "release" || !this.complete(id)) return null;
    const { record, admitted } = this.#read(id);
    const { issuerSignature, buyerSignature } =
      JSON.parse(this.#sql("SELECT data FROM exchange_orders WHERE id=?", id)[0].data);
    const { prepared } = this.#sql("SELECT prepared FROM exchange_decisions WHERE id=?", id)[0];
    const holds = capture(JSON.parse(prepared), record, id);
    const applied = capture([this.#applied(id, "take"), this.#applied(id, "give")], record, id, true);
    check(holds.length === 2 && clock(decision.record.at) && decision.record.at >= admitted &&
      decision.record.at < record.valid_until && applied.every(row => row.record.action === "release"));
    this.#trusted([...holds, ...applied]);
    check(await verifies(record.issuer, issuerSignature, "currency-exchange", record) &&
      await verifies(record.buyer, buyerSignature, "currency-exchange", record) &&
      await verifies(this.#authority, decision.signature, "exchange-decision", decision.record));
    for (const proof of holds)
      check(await verifies(proof.record.authority, proof.signature, "exchange-prepared", proof.record));
    for (const proof of applied)
      check(await verifies(proof.record.authority, proof.signature, "exchange-applied", proof.record));
    this.#trusted([...holds, ...applied]);
    // Keep the order nonce and the parties' private admission proofs
    // inside the coordinator. Return only the settlement pins.
    const [take, give] = applied;
    const { buyer, issuer, purchase_id, issuance, policy_id } = record;
    return { proof: { decision, take, give },
      terms: { buyer, issuer, purchase_id, issuance, policy_id,
        take: record.take.amount, give: record.give.amount } };
  }

  complete(id) {
    const decision = this.decision(id);
    return !!decision && ["give", "take"].every(side =>
      this.#applied(id, side)?.record.action === decision.record.action);
  }
}
