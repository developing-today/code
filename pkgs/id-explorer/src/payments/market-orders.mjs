// #32539. Accept a live, signed offer once. Each later actor signs the
// exact predecessor and the graph evidence justifying the next state.
// The host verifies payments, deliveries and decisions in the commit lane.
import { descriptor, digest } from "../../graph/pack.mjs";
import { isMarketOffer, marketRecord, verifyMarketAcceptance } from "./market-listings.mjs";
import { commitment, verifies } from "./signing.mjs";
import { amountOf, identifier, publicKey, requireLedger } from "./stage.mjs";

const schema = "id.market-order/v1", eventSchema = "id.market-order-event/v1";
const snapshots = new WeakMap();
export const isMarketOrder = order => snapshots.has(order);
const graph = id => typeof id === "string" && /^content\/raw-blake3-256\.[a-f0-9]{64}$/.test(id);
const epoch = n => Number.isSafeInteger(n) && n >= 0 && !Object.is(n, -0);
const check = ok => requireLedger(ok, "bad-market-order");
const utf8 = new TextEncoder();

function exact(input, fields) {
  check(input && Object.getPrototypeOf(input) === Object.prototype && Reflect.ownKeys(input).length === fields.length);
  return Object.fromEntries(fields.map(name => {
    const d = Object.getOwnPropertyDescriptor(input, name);
    check(d?.enumerable && Object.hasOwn(d, "value"));
    return [name, d.value];
  }));
}

function freeze(data) {
  if (data && typeof data === "object" && !Object.isFrozen(data)) {
    for (const value of Object.values(data)) freeze(value);
    Object.freeze(data);
  }
  return data;
}

function pack(body) {
  const bytes = utf8.encode(JSON.stringify(body));
  const file = { kind: "file", format: "record", label: body.schema, hash: digest(bytes),
    size: bytes.length, sources: [] };
  return { id: descriptor(file), file, bytes };
}

export function feeFor(amount, { bps, flat }) {
  check(Number.isSafeInteger(bps) && bps >= 0 && bps <= 10000);
  const price = amountOf(amount);
  const fee = price * BigInt(bps) / 10000n + amountOf(flat, true);
  check(fee <= price);
  return String(fee);
}

// Both seller and holder commit to these exact graph objects. The
// wallet reconstructs this ID independently before signing the debit.
export function marketOpening(operator, offer, acceptance) {
  const copy = ({ id, record, signature }) => ({ id, record, signature });
  return { schema, operator, offer: copy(offer),
    listing: offer.record.listing === null ? null : copy(offer.listing), acceptance };
}

function opened(id, body) {
  const { offer, listing, acceptance } = body;
  const { buyer, seller, namespace, unit, amount, valid_until } = offer.record;
  const item = listing?.record ?? offer.record;
  const { at, fees } = acceptance.record;
  check(body.schema === schema && offer.id === acceptance.record.offer &&
    (listing?.id ?? null) === offer.record.listing && item.seller === seller && item.namespace === namespace);
  return { id, head: id, state: "open", buyer, seller, namespace, unit, amount, at, valid_until,
    offer_id: offer.id, listing_id: listing?.id ?? offer.id, listing, terms: item.terms,
    objects: item.objects ?? [], good: item.good, purpose: item.purpose,
    fulfilment: item.fulfilment ?? "off-graph", classification: item.classification,
    fee: feeFor(amount, fees), fees, updated: at, funding: null, delivery: null,
    settlement: null, dispute: null, refund: null, resume: null };
}

function advance(order, id, record, operator) {
  const { actor, action, at, evidence } = record;
  const { buyer, seller, state, funding, fulfilment, valid_until } = order;
  const admin = actor === operator;
  const party = actor === seller || actor === buyer;
  const instant = fulfilment === "instant-digital";
  check(record.order === order.id && record.previous === order.head && at >= order.updated);
  const next = { ...order, head: id, updated: at };
  switch (action) {
    case "cancel":
      check(state === "open" && (party || (admin && at >= valid_until)));
      return { ...next, state: "cancelled" };
    case "fund":
      // at is the independently verified transaction time. An acknowledgment
      // can arrive late, but the actual posting must precede expiry.
      check(state === "open" && (actor === buyer || admin) && at < valid_until);
      return { ...next, state: "funded", funding: evidence };
    case "deliver":
      check(state === "funded" && (actor === seller || admin));
      return { ...next, state: "delivered", delivery: evidence };
    case "resolve":
      // The outer default or a signed case can dispose of the money
      // without claiming delivery or fabricating a digital entitlement.
      check(!instant && state === "funded" && admin && !order.delivery);
      return { ...next, state: "completed", settlement: evidence };
    case "complete":
      check((state === "delivered" && (actor === buyer || admin)) || (state === "disputed" && admin));
      if (instant) check(order.delivery && evidence === funding);
      return { ...next, state: "completed", settlement: evidence, resume: null };
    case "dispute":
      check((party || (admin && !instant)) && ["funded", "delivered", "completed"].includes(state));
      return { ...next, state: "disputed", dispute: evidence, resume: state };
    case "dismiss":
      check(state === "disputed" && admin);
      return { ...next, state: order.resume, resume: null };
    case "refund":
      check((state === "disputed" && admin) ||
        (!instant && ["funded", "delivered"].includes(state) && (admin || actor === seller)));
      return { ...next, state: "refunded", refund: evidence, resume: null };
    default: check(false);
  }
}

export class MarketOrders {
  #storage; #operator; #fees; #active; #authorize; #now;

  constructor(storage, { operator, fees, active, authorize, now = Date.now }) {
    check(publicKey(operator) && [fees, active, authorize, now].every(fn => typeof fn === "function"));
    this.#storage = storage;
    this.#operator = operator;
    this.#fees = fees;
    this.#active = active;
    this.#authorize = authorize;
    this.#now = now;
    this.#sql(`CREATE TABLE IF NOT EXISTS market_orders (
      id TEXT PRIMARY KEY, offer TEXT NOT NULL UNIQUE, actor TEXT NOT NULL, nonce TEXT NOT NULL,
      data TEXT NOT NULL, UNIQUE(actor, nonce))`);
    this.#sql(`CREATE TABLE IF NOT EXISTS market_order_events (
      seq INTEGER PRIMARY KEY, id TEXT NOT NULL UNIQUE, root TEXT NOT NULL REFERENCES market_orders(id),
      previous TEXT NOT NULL UNIQUE, action TEXT NOT NULL, evidence TEXT NOT NULL, data TEXT NOT NULL)`);
    this.#sql("CREATE INDEX IF NOT EXISTS market_order_history ON market_order_events(root,seq)");
    this.#sql(`CREATE UNIQUE INDEX IF NOT EXISTS market_order_evidence
      ON market_order_events(action,evidence) WHERE action IN ('fund','deliver','refund')`);
    for (const table of ["market_orders", "market_order_events"])
      for (const op of ["UPDATE", "DELETE"]) this.#sql(`CREATE TRIGGER IF NOT EXISTS keep_${table}_${op}
        BEFORE ${op} ON ${table} BEGIN SELECT RAISE(ABORT,'immutable order'); END`);
  }

  #sql(q, ...args) { return this.#storage.sql.exec(q, ...args).toArray(); }

  #unpack(row) {
    const body = JSON.parse(row.data);
    check(pack(body).id === row.id);
    if (body.schema === schema) {
      check(body.operator === this.#operator && row.offer === body.offer.id &&
        row.actor === body.acceptance.record.actor && row.nonce === body.acceptance.record.nonce);
    } else check(body.schema === eventSchema && row.root === body.record.order &&
      row.previous === body.record.previous && row.action === body.record.action && row.evidence === body.record.evidence);
    return body;
  }

  head(id) {
    check(graph(id));
    const row = this.#sql("SELECT * FROM market_orders WHERE id=?", id)[0];
    if (!row) return null;
    let order = opened(id, this.#unpack(row));
    for (const event of this.#sql("SELECT * FROM market_order_events WHERE root=? ORDER BY seq", id))
      order = advance(order, event.id, this.#unpack(event).record, this.#operator);
    snapshots.set(order, this);
    return freeze(order);
  }

  byOffer(id) {
    check(graph(id));
    const row = this.#sql("SELECT id FROM market_orders WHERE offer=?", id)[0];
    return row ? this.head(row.id) : null;
  }

  // Verify the historical signatures without reapplying today's listing,
  // currency, fee or expiry policy. The immutable hash chain selects every
  // event and the counterparties' original signed terms.
  async verify(id) {
    try {
      const order = this.head(id);
      if (!order) return false;
      const { listing, offer, acceptance } = this.#unpack(this.#sql("SELECT * FROM market_orders WHERE id=?", id)[0]);
      if (listing) check(marketRecord("listing", listing).id === listing.id &&
        listing.record.unit === order.unit && offer.record.valid_until <= listing.record.valid_until &&
        await verifies(order.seller, listing.signature, "market-listing", listing.record));
      check(marketRecord("offer", offer).id === offer.id &&
        await verifies(offer.record.actor, offer.signature, "market-offer", offer.record));
      check(acceptance.record.actor === (offer.record.actor === order.buyer ? order.seller : order.buyer) &&
        offer.record.at <= order.at && order.at < order.valid_until &&
        await verifies(acceptance.record.actor, acceptance.signature, "market-accept", acceptance.record));
      let after = 0;
      for (;;) {
        const events = this.history(id, after);
        for (const { record, signature, seq } of events) {
          check(await verifies(record.actor, signature, "market-order", record));
          after = seq;
        }
        if (events.length < 100) break;
      }
      return this.current(order);
    } catch { return false; }
  }

  current(order) {
    return snapshots.get(order) === this && this.head(order.id)?.head === order.head;
  }

  canFund(order) {
    if (!this.current(order) || order.state !== "open") return false;
    const now = this.#now();
    return epoch(now) && order.at <= now && now < order.valid_until && this.#active(order) === true;
  }

  async open(offer, input, current = () => true) {
    check(isMarketOffer(offer));
    const signed = exact(input, ["record", "signature"]);
    const r = exact(signed.record, ["offer", "actor", "nonce", "at", "fees"]);
    r.fees = exact(r.fees, ["bps", "flat"]);
    check(r.offer === offer.id && publicKey(r.actor) && identifier(r.nonce) && epoch(r.at) &&
      typeof signed.signature === "string");
    feeFor(offer.record.amount, r.fees);
    const captured = freeze({ record: r, signature: signed.signature });
    const retry = () => {
      const row = this.#sql("SELECT * FROM market_orders WHERE offer=?", offer.id)[0];
      if (!row) return null;
      requireLedger(commitment("market-ack", this.#unpack(row).acceptance) === commitment("market-ack", captured),
        "offer-already-accepted");
      return this.head(row.id);
    };
    const existing = retry();
    if (existing) return existing;
    const acceptance = await verifyMarketAcceptance(offer, captured, this.#now());
    const body = marketOpening(this.#operator, offer, acceptance);
    const { id } = pack(body);
    return this.#storage.transactionSync(() => {
      const concurrent = retry();
      if (concurrent) return concurrent;
      const now = this.#now();
      check(current() === true && epoch(now) && r.at <= now && offer.record.at <= r.at && now < offer.record.valid_until &&
        offer.current() === true && r.actor === (offer.record.actor === offer.record.buyer ?
          offer.record.seller : offer.record.buyer));
      const policy = this.#fees(offer.record.unit);
      check(policy?.bps === r.fees.bps && policy?.flat === r.fees.flat);
      requireLedger(!this.#sql("SELECT 1 FROM market_orders WHERE actor=? AND nonce=?", r.actor, r.nonce).length,
        "order-nonce-conflict");
      this.#sql("INSERT INTO market_orders(id,offer,actor,nonce,data) VALUES(?,?,?,?,?)",
        id, offer.id, r.actor, r.nonce, JSON.stringify(body));
      return this.head(id);
    });
  }

  async commit(input) {
    const signed = exact(input, ["record", "signature"]);
    const record = Object.freeze(exact(signed.record, ["order", "previous", "action", "actor", "evidence", "at"]));
    const { order, previous, action, actor, evidence, at } = record;
    const { signature } = signed;
    check(graph(order) && graph(previous) && identifier(action) && publicKey(actor) && graph(evidence) &&
      epoch(at) && await verifies(actor, signature, "market-order", record));
    const body = { schema: eventSchema, record, signature };
    const { id } = pack(body);
    return this.#storage.transactionSync(() => {
      const current = this.head(order);
      check(current);
      if (this.#sql("SELECT 1 FROM market_order_events WHERE id=?", id).length) return current;
      requireLedger(current.head === previous, "stale-market-order");
      const now = this.#now();
      check(epoch(now) && at <= now);
      advance(current, id, record, this.#operator);
      // Synchronous host checks bind the evidence to this order. Require
      // an exact settled amount/fee or an escrow hold for funding. Cancel
      // must also prove there is no posted but unacknowledged payment.
      check(this.#authorize(current, record) === true);
      this.#sql("INSERT INTO market_order_events(id,root,previous,action,evidence,data) VALUES(?,?,?,?,?,?)",
        id, order, previous, action, evidence, JSON.stringify(body));
      return this.head(order);
    });
  }

  history(id, after = 0, limit = 100) {
    check(graph(id) && epoch(after) && Number.isSafeInteger(limit) && limit > 0 && limit <= 100);
    return freeze(this.#sql("SELECT * FROM market_order_events WHERE root=? AND seq>? ORDER BY seq LIMIT ?",
      id, after, limit).map(row => ({ id: row.id, seq: row.seq, ...this.#unpack(row) })));
  }

  provenance(id) {
    check(graph(id));
    const row = this.#sql("SELECT * FROM market_orders WHERE id=?", id)[0] ??
      this.#sql("SELECT * FROM market_order_events WHERE id=?", id)[0];
    return row ? pack(this.#unpack(row)) : null;
  }
}
