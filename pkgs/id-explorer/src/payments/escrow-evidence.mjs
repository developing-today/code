// #32540. The escrow host appends facts against one funded order.
// Only a verified delivery with an authority timestamp starts the
// confirmation timer. Different orders can share the same terms.
import { graphRecord } from "../namespace-registry.mjs";
import { activeAppEscrow } from "./app-escrow.mjs";
import { isEscrowTerms } from "./escrow-terms.mjs";
import { commitment, verifies } from "./signing.mjs";
import { amountOf, identifier, publicKey, requireLedger } from "./stage.mjs";

const schema = "id.escrow-evidence/v1";
const snapshots = new WeakMap();
const graph = id => typeof id === "string" && /^content\/raw-blake3-256\.[0-9a-f]{64}$/.test(id);
const epoch = value => Number.isSafeInteger(value) && value >= 0 && !Object.is(value, -0);
const check = ok => requireLedger(ok, "escrow-evidence-unavailable");
const same = (a, b) => commitment("escrow-field", a) === commitment("escrow-field", b);
const signatureHex = value => typeof value === "string" && /^[a-f0-9]{128}$/.test(value);

export function isEscrowEvidence(snapshot) {
  try { return snapshots.get(snapshot)?.() === true; } catch { return false; }
}

function field(input, name) {
  const d = Object.getOwnPropertyDescriptor(input, name);
  check(d?.enumerable && Object.hasOwn(d, "value"));
  return d.value;
}

function exact(input, names) {
  check(input && Object.getPrototypeOf(input) === Object.prototype && Reflect.ownKeys(input).length === names.length);
  return Object.freeze(Object.fromEntries(names.map(name => [name, field(input, name)])));
}

function capture(input) {
  const { record, signature } = exact(input, ["record", "signature"]);
  const names = ["agreement", "order", "milestone", "actor", "action", "proof", "previous", "nonce", "at"];
  if (field(record, "action") === "decide") names.push("release", "refund");
  const r = exact(record, names);
  check(graph(r.agreement) && graph(r.order) && publicKey(r.actor) && identifier(r.nonce) && epoch(r.at) &&
    (r.previous === null || graph(r.previous)) && signatureHex(signature));
  check(["deliver", "confirm", "refund", "dispute", "decide"].includes(r.action));
  check(["dispute", "decide"].includes(r.action) ? r.milestone === null : identifier(r.milestone));
  check(r.action === "refund" ? r.proof === null : graph(r.proof));
  if (r.action === "decide") {
    check(names.length === 11);
    amountOf(r.release, true);
    amountOf(r.refund, true);
  } else check(names.length === 9);
  return Object.freeze({ record: r, signature });
}

function packed({ record, signature, authority, at, held, attestation }) {
  return graphRecord({ schema, record, signature, authority, at, held, attestation });
}

function envelope(stamp, attestation) {
  check(signatureHex(attestation));
  const body = { ...stamp, attestation };
  return Object.freeze({ id: packed(body).id, ...body });
}

function initial(terms) {
  return { agreement: terms.id, order: terms.order, head: null, actions: [], delivery: [], confirmation: [],
    refund: [], dispute: null, disputed: false, decision: null };
}

function remaining(terms, held) {
  check(Array.isArray(held) && held.length > 0 && held.length <= terms.milestones.length);
  const rows = terms.milestones.filter(m => held.includes(m.name));
  check(rows.length === held.length && rows.every((m, i) => m.name === held[i]));
  return rows.reduce((sum, m) => sum + amountOf(m.amount), 0n);
}

function apply(state, event, terms, operator) {
  const { record, id, at, held } = event;
  const { action, actor, milestone, proof } = record;
  const prior = state.actions.at(-1);
  check(state.head === record.previous && state.order === record.order && state.agreement === record.agreement &&
    epoch(at) && terms.at <= record.at && record.at <= at &&
    (!prior || (at >= prior.at && held.every(name => prior.held.includes(name)))));
  const balance = remaining(terms, held);
  check(!state.decision && state.disputed === (action === "decide"));
  if (state.disputed) check(same(held, prior.held));
  const fact = { id, milestone, at };
  if (milestone !== null) {
    check(held.includes(milestone) && !state.refund.some(row => row.milestone === milestone));
    const delivered = state.delivery.find(row => row.milestone === milestone);
    if (action === "deliver") {
      check(actor === terms.seller && !delivered && at < terms.deliver_by && at < terms.expires &&
        !state.delivery.some(row => row.proof === proof));
      state.delivery.push(Object.freeze({ ...fact, proof }));
    } else if (action === "confirm") {
      check(actor === terms.buyer && delivered?.id === proof && at < terms.expires &&
        !state.confirmation.some(row => row.milestone === milestone));
      state.confirmation.push(Object.freeze({ ...fact, delivery: proof }));
    } else {
      // Until release actually commits, the beneficiary may waive even
      // a confirmed payment. A pending dispute still locks both sides.
      check(action === "refund" && actor === terms.seller);
      state.refund.push(Object.freeze(fact));
    }
  } else {
    check(actor === operator);
    if (action === "dispute") {
      state.dispute = proof;
      state.disputed = true;
    } else {
      const { release, refund } = record;
      check(action === "decide" && state.dispute && proof !== state.dispute &&
        amountOf(release, true) + amountOf(refund, true) === balance);
      state.decision = Object.freeze({ id, at, proof, release, refund, case_id: state.dispute });
      state.disputed = false;
    }
  }
  state.actions.push(event);
  state.head = id;
}

export class EscrowEvidence {
  #storage; #terms; #open; #verify; #authority; #sign; #operator; #now;

  constructor(storage, { terms, open, verify, authority, sign, operator, now = Date.now }) {
    check(publicKey(authority) && (operator === undefined || publicKey(operator)) &&
      [terms, open, verify, sign, now].every(fn => typeof fn === "function"));
    this.#storage = storage;
    this.#terms = terms;
    this.#open = open;
    this.#verify = verify;
    this.#authority = authority;
    this.#operator = operator;
    this.#sign = sign;
    this.#now = now;
    this.#sql(`CREATE TABLE IF NOT EXISTS escrow_evidence (
      order_id TEXT NOT NULL, position INTEGER NOT NULL, id TEXT NOT NULL UNIQUE, actor TEXT NOT NULL,
      nonce TEXT NOT NULL, data TEXT NOT NULL, PRIMARY KEY(order_id,position), UNIQUE(order_id,actor,nonce))`);
    for (const op of ["UPDATE", "DELETE"]) this.#sql(`CREATE TRIGGER IF NOT EXISTS keep_escrow_evidence_${op}
      BEFORE ${op} ON escrow_evidence BEGIN SELECT RAISE(ABORT,'immutable escrow evidence'); END`);
  }

  #sql(query, ...args) { return this.#storage.sql.exec(query, ...args).toArray(); }

  #agreement(order) {
    check(graph(order));
    const terms = this.#terms(order);
    check(isEscrowTerms(terms) && terms.order === order && publicKey(this.#operator ?? terms.operator) &&
      (this.#operator === undefined || !terms.operator || this.#operator === terms.operator));
    return terms;
  }

  #restore(terms) {
    const state = initial(terms);
    // Per milestone, at most one delivery, one confirmation and one
    // voluntary refund. The sole case and final decision are order-wide.
    const rows = this.#sql("SELECT * FROM escrow_evidence WHERE order_id=? ORDER BY position LIMIT ?",
      terms.order, 3 * terms.milestones.length + 3);
    check(rows.length < 3 * terms.milestones.length + 3);
    for (const row of rows) {
      const value = JSON.parse(row.data);
      const { record, signature } = capture({ record: value.record, signature: value.signature });
      const { authority, at, held, attestation } = value;
      check(row.position === state.actions.length + 1 && row.actor === record.actor &&
        row.nonce === record.nonce && authority === this.#authority);
      const event = envelope({ record, signature, authority, at, held: Object.freeze(held) }, attestation);
      check(row.id === event.id && row.data === JSON.stringify(event));
      apply(state, event, terms, this.#operator ?? terms.operator);
    }
    return state;
  }

  snapshot(order) {
    const state = this.#restore(this.#agreement(order));
    for (const array of [state.actions, state.delivery, state.confirmation, state.refund]) Object.freeze(array);
    const current = () => (this.#sql(
      "SELECT id FROM escrow_evidence WHERE order_id=? ORDER BY position DESC LIMIT 1", order)[0]?.id ?? null) === state.head;
    snapshots.set(state, current);
    Object.defineProperty(state, "current", { value: current });
    return Object.freeze(state);
  }

  deliverable(order, milestone) {
    const terms = this.#agreement(order);
    return terms.milestones.some(row => row.name === milestone) && this.#open(terms, milestone) === true;
  }

  history(order, after = 0, limit = 100) {
    check(epoch(after) && epoch(limit) && limit > 0 && limit <= 100);
    return Object.freeze(this.snapshot(order).actions.slice(after, after + limit));
  }

  object(id) {
    check(graph(id));
    const row = this.#sql("SELECT order_id,position FROM escrow_evidence WHERE id=?", id)[0];
    if (!row) return null;
    const event = this.snapshot(row.order_id).actions[row.position - 1];
    check(event.id === id);
    return packed(event);
  }

  async verify(order) {
    try {
      const state = this.snapshot(order);
      for (const { id, attestation, ...stamp } of state.actions) {
        if (!await verifies(stamp.record.actor, stamp.signature, "escrow-evidence", stamp.record) ||
            !await verifies(this.#authority, attestation, "escrow-attestation", stamp)) return false;
      }
      return isEscrowEvidence(state);
    } catch { return false; }
  }

  #inspect(terms, record) {
    const at = this.#now();
    check(epoch(at) && record.at <= at && terms.id === record.agreement);
    check(activeAppEscrow(this, record.nonce, record));
    const held = [];
    for (const { name } of terms.milestones) {
      const active = this.#open(terms, name, record.action);
      check(typeof active === "boolean");
      if (active) held.push(name);
    }
    if (["deliver", "dispute", "decide"].includes(record.action)) check(this.#verify(terms, record) === true);
    return { at, held: Object.freeze(held) };
  }

  async commit(input) {
    const { record, signature } = capture(input);
    const { actor, order, nonce } = record;
    check(await verifies(actor, signature, "escrow-evidence", record));
    const retry = state => {
      const prior = state.actions.find(row => row.record.actor === actor && row.record.nonce === nonce);
      if (prior) requireLedger(same(record, prior.record) && signature === prior.signature, "escrow-nonce-conflict");
      return prior;
    };
    const terms = this.#agreement(order);
    const state = this.#restore(terms);
    const existing = retry(state);
    if (existing) return existing;
    const stamp = Object.freeze({ record, signature, authority: this.#authority, ...this.#inspect(terms, record) });
    // Validate the entire transition before requesting a host signature.
    apply(state, stamp, terms, this.#operator ?? terms.operator);
    const attestation = await this.#sign("escrow-attestation", stamp);
    check(await verifies(this.#authority, attestation, "escrow-attestation", stamp));
    const event = envelope(stamp, attestation);
    return this.#storage.transactionSync(() => {
      const live = this.#agreement(order);
      const latest = this.#restore(live);
      const duplicate = retry(latest);
      if (duplicate) return duplicate;
      const { at, held } = this.#inspect(live, record);
      check(at >= stamp.at && same(stamp.held, held));
      // Delivery cannot be backdated by delaying the authority signature.
      if (record.action === "deliver") check(at < live.deliver_by && at < live.expires);
      if (record.action === "confirm") check(at < live.expires);
      apply(latest, event, live, this.#operator ?? live.operator);
      this.#sql(`INSERT INTO escrow_evidence(order_id,position,id,actor,nonce,data)
        VALUES(?,?,?,?,?,?)`, order, latest.actions.length, event.id, actor, nonce, JSON.stringify(event));
      return event;
    });
  }
}
