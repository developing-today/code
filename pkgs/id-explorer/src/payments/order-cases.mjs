// #32541. Private, append-only case records. The order ID addresses the
// dispute, the filing ID links to routing and evidence. There is no public
// read path for party submissions or case files.
import { graphRecord } from "../namespace-registry.mjs";
import { graphId } from "./evidence.mjs";
import { isMarketOrder } from "./market-orders.mjs";
import { commitment, verifies } from "./signing.mjs";
import { amountOf, identifier, publicKey, requireLedger } from "./stage.mjs";

const windowMs = 14 * 86_400_000;
const check = ok => requireLedger(ok, "order-case-unavailable");
const epoch = at => Number.isSafeInteger(at) && at >= 0 && !Object.is(at, -0);
const hex = sig => typeof sig === "string" && /^[0-9a-f]{128}$/.test(sig);
const same = (a, b) => commitment("case-field", a) === commitment("case-field", b);
const fields = {
  file: ["ground", "evidence"], screen: ["accepted", "rationale"], evidence: ["evidence"],
  extend: ["rationale"], decide: ["release", "refund", "rationale"], appeal: ["evidence"], finalize: [],
};

function field(input, name) {
  const d = Object.getOwnPropertyDescriptor(input, name);
  check(d?.enumerable && Object.hasOwn(d, "value"));
  return d.value;
}

function exact(input, names) {
  check(input && Object.getPrototypeOf(input) === Object.prototype && Reflect.ownKeys(input).length === names.length);
  return Object.freeze(Object.fromEntries(names.map(key => [key, field(input, key)])));
}

function capture(input) {
  const { record, signature } = exact(input, ["record", "signature"]);
  const action = field(record, "action");
  check(typeof action === "string" && Object.hasOwn(fields, action));
  const r = exact(record, ["order", "actor", "nonce", "previous", "at", "action", ...fields[action]]);
  check(graphId(r.order) && publicKey(r.actor) && identifier(r.nonce) && hex(signature) && epoch(r.at) &&
    (action === "file" ? r.previous === null : graphId(r.previous)));
  if (action === "file") check(identifier(r.ground));
  if (action === "screen") check(typeof r.accepted === "boolean");
  if (Object.hasOwn(r, "rationale")) check(typeof r.rationale === "string" &&
    r.rationale.length <= 2048 && r.rationale.trim() && !/[\p{Cc}\p{Cs}]/u.test(r.rationale));
  if (Object.hasOwn(r, "evidence")) check(graphId(r.evidence));
  return { record: r, signature };
}

function exposureOf(order, input) {
  const { remaining, entitlements } = exact(input, ["remaining", "entitlements"]);
  check(amountOf(remaining) <= amountOf(order.amount) && Array.isArray(entitlements) &&
    Object.getPrototypeOf(entitlements) === Array.prototype &&
    Reflect.ownKeys(entitlements).length === entitlements.length + 1);
  const instant = order.fulfilment === "instant-digital";
  check(instant ? remaining === order.amount && entitlements.length === order.objects.length &&
    entitlements.length > 0 : entitlements.length === 0);
  const ids = Array.from({ length: entitlements.length }, (_, i) => field(entitlements, i));
  check(ids.every(graphId) && new Set(ids).size === ids.length);
  return Object.freeze({ remaining, entitlements: Object.freeze(ids.sort()) });
}

function envelope(stamp, attestation) {
  check(hex(attestation));
  const data = { ...stamp, attestation };
  const id = graphRecord({ schema: "id.order-case/v1", ...data }).id;
  return Object.freeze({ id, ...data });
}

// Replay is deterministic. The authority clock sets all windows, and
// elapsed time alone can never release the case stop or move money.
function advance(order, prior, event) {
  const { id, record: r, authority, at, exposure } = event;
  const party = r.actor === order.buyer || r.actor === order.seller;
  check(publicKey(authority) && graphId(event.order_head) && epoch(at) && at >= r.at &&
    r.order === order.id && r.at >= (prior?.updated ?? order.at) && !prior?.final &&
    (prior?.head ?? null) === r.previous);
  const next = { ...prior, head: id, updated: at };
  if (r.action === "file") {
    check(!prior && party);
    return Object.freeze({ ...next, id, order: r.order, buyer: order.buyer, seller: order.seller,
      funding: order.funding, instant: order.fulfilment === "instant-digital", ...exposure,
      status: "filed", opened: null, blocked: false, deadline: null, extended: false, round: 0,
      decision: null, final: false });
  }
  check(prior && (["evidence", "appeal"].includes(r.action) ? party : r.actor === authority));
  const { status, deadline, round } = prior;
  if (r.action === "screen") {
    check(status === "filed" || status === "appealed");
    if (r.accepted) {
      check(amountOf(exposure.remaining) <= amountOf(prior.remaining) &&
        same(exposure.entitlements, prior.entitlements));
      Object.assign(next, exposure, { status: "evidence", opened: prior.opened ?? at, blocked: true,
        deadline: at + windowMs, extended: false });
    } else {
      // Declining an appeal leaves the first decision intact.
      Object.assign(next, { status: "decided", deadline: round ? null : at + windowMs, final: !!round });
    }
  } else if (r.action === "evidence") {
    check(status === "evidence" && at < deadline);
  } else if (r.action === "extend") {
    check(status === "evidence" && !prior.extended && at < deadline);
    next.deadline += windowMs;
    next.extended = true;
  } else if (r.action === "decide") {
    check(status === "evidence" && at >= deadline &&
      amountOf(r.release, true) + amountOf(r.refund, true) === amountOf(prior.remaining));
    // Instant orders have no held principal. Their only dispositions are
    // to preserve or rescind the entire entitlement, never to split cash.
    if (prior.instant) check(r.release === "0" || r.refund === "0");
    next.decision = Object.freeze({ id, release: r.release, refund: r.refund, rationale: r.rationale });
    next.status = "decided";
    // The initial decision stays under the case stop for a further
    // 14 days for new evidence. The operator finalizes after that window.
    next.deadline = round ? null : at + windowMs;
    next.final = !!round;
  } else if (r.action === "appeal") {
    check(!round && status === "decided" && at < deadline);
    Object.assign(next, { status: "appealed", round: 1, extended: false, deadline: null });
  } else {
    check(r.action === "finalize" && status === "decided" && !round && at >= deadline);
    next.final = true;
    next.deadline = null;
  }
  check(next.deadline === null || epoch(next.deadline));
  return Object.freeze(next);
}

export class OrderCases {
  #storage; #orders; #operator; #sign; #routes; #evidence; #newEvidence; #exposure; #now;

  constructor(storage, { orders, operator, sign, routes, evidence, newEvidence, exposure, now = Date.now }) {
    check(publicKey(operator) && typeof routes?.requireCase === "function" &&
      [sign, evidence, newEvidence, exposure, now].every(fn => typeof fn === "function"));
    this.#storage = storage;
    this.#orders = orders;
    this.#operator = operator;
    this.#sign = sign;
    this.#routes = routes;
    this.#evidence = evidence;
    this.#newEvidence = newEvidence;
    this.#exposure = exposure;
    this.#now = now;
    this.#sql(`CREATE TABLE IF NOT EXISTS order_case_events(
      order_id TEXT NOT NULL, seq INTEGER NOT NULL, id TEXT NOT NULL UNIQUE, actor TEXT NOT NULL,
      nonce TEXT NOT NULL, evidence TEXT, data TEXT NOT NULL, PRIMARY KEY(order_id,seq),
      UNIQUE(order_id,actor,nonce), UNIQUE(order_id,evidence))`);
    for (const op of ["UPDATE", "DELETE"]) this.#sql(`CREATE TRIGGER IF NOT EXISTS keep_order_cases_${op}
      BEFORE ${op} ON order_case_events BEGIN SELECT RAISE(ABORT,'immutable order case'); END`);
  }

  #sql(query, ...args) { return this.#storage.sql.exec(query, ...args).toArray(); }

  #order(id) {
    const order = this.#orders.head(id);
    check(isMarketOrder(order) && order.id === id && graphId(order.funding));
    return order;
  }

  #restore(order) {
    let state = null;
    const events = [];
    for (const row of this.#sql("SELECT * FROM order_case_events WHERE order_id=? ORDER BY seq", order.id)) {
      const data = JSON.parse(row.data);
      const signed = capture({ record: data.record, signature: data.signature });
      const { authority, at, order_head, attestation } = data;
      const exposure = exposureOf(order, data.exposure);
      const event = envelope({ ...signed, authority, at, order_head, exposure }, attestation);
      check(authority === this.#operator && row.seq === events.length + 1 && row.id === event.id &&
        row.actor === event.record.actor && row.nonce === event.record.nonce &&
        row.evidence === (event.record.evidence ?? null) && row.data === JSON.stringify(event));
      state = advance(order, state, event);
      events.push(event);
    }
    return { state, events };
  }

  // These two projections are for enforcement and world routing. An
  // operator inspecting a filing must use the routed history below.
  snapshot(id) {
    if (!graphId(id) || !this.#sql("SELECT 1 FROM order_case_events WHERE order_id=? LIMIT 1", id).length) return null;
    return this.#restore(this.#order(id)).state;
  }

  filing(id) {
    if (!graphId(id)) return null;
    const row = this.#sql("SELECT order_id FROM order_case_events WHERE id=? AND seq=1", id)[0];
    return row ? this.snapshot(row.order_id) : null;
  }

  history(id, after = 0, limit = 100) {
    check(epoch(after) && epoch(limit) && limit > 0 && limit <= 100);
    const order = this.#order(id);
    const { state, events } = this.#restore(order);
    check(state && this.#routes.requireCase(order, state.id) === true);
    return Object.freeze(events.slice(after, after + limit));
  }

  async verify(id) {
    try {
      const order = this.#order(id);
      const { state, events } = this.#restore(order);
      if (!state || !await this.#orders.verify(id)) return false;
      for (const { id: key, attestation, ...stamp } of events) {
        if (!graphId(key) || !await verifies(stamp.record.actor, stamp.signature, "order-case", stamp.record) ||
            !await verifies(this.#operator, attestation, "order-case-attestation", stamp)) return false;
      }
      return this.#orders.current(order) && this.snapshot(id)?.head === state.head;
    } catch { return false; }
  }

  #inspect(order, state, r, now) {
    check(epoch(now) && r.at <= now && (state?.head ?? null) === r.previous);
    if (["screen", "extend", "decide", "finalize"].includes(r.action)) {
      check(state && r.actor === this.#operator && this.#routes.requireCase(order, state.id) === true);
    }
    if (r.evidence) {
      check([order.buyer, order.seller].includes(r.actor) &&
        !this.#sql("SELECT 1 FROM order_case_events WHERE order_id=? AND evidence=?", order.id, r.evidence).length &&
        this.#evidence(order, r.actor, r.evidence) === true);
      if (r.action === "appeal") check(state && this.#newEvidence(state.id, r.evidence) === true);
    }
    // Unscreened filings do not stop a release. Pin the remaining amount
    // again on acceptance, including any intervening partial settlement.
    if (!state || (r.action === "screen" && r.accepted && !state.blocked)) {
      check(order.fulfilment === "instant-digital" ? order.state === "completed" &&
        graphId(order.delivery) && order.funding === order.settlement : ["funded", "delivered"].includes(order.state));
      return exposureOf(order, this.#exposure(order));
    }
    return Object.freeze({ remaining: state.remaining, entitlements: state.entitlements });
  }

  async commit(input) {
    const { record, signature } = capture(input);
    const { actor, order: id, nonce } = record;
    check(await verifies(actor, signature, "order-case", record));
    const order = this.#order(id);
    check(await this.#orders.verify(id) && this.#orders.current(order));
    const retry = events => {
      const previous = events.find(event => event.record.actor === actor && event.record.nonce === nonce);
      if (previous) check(previous.signature === signature && same(previous.record, record));
      return previous;
    };
    const { state, events } = this.#restore(order);
    const prior = retry(events);
    if (prior) return prior;
    const at = this.#now();
    const exposure = this.#inspect(order, state, record, at);
    const stamp = Object.freeze({ record, signature, authority: this.#operator, at, order_head: order.head, exposure });
    advance(order, state, stamp);
    const attestation = await this.#sign("order-case-attestation", stamp);
    check(await verifies(this.#operator, attestation, "order-case-attestation", stamp));
    const event = envelope(stamp, attestation);
    return this.#storage.transactionSync(() => {
      const latest = this.#restore(order);
      const duplicate = retry(latest.events);
      if (duplicate) return duplicate;
      const now = this.#now();
      check(now >= at && this.#orders.current(order) &&
        same(exposure, this.#inspect(order, latest.state, record, now)));
      // A delayed signature cannot admit evidence after the deadline.
      advance(order, latest.state, { ...event, at: now });
      this.#sql("INSERT INTO order_case_events VALUES(?,?,?,?,?,?,?)", id, latest.events.length + 1, event.id,
        actor, nonce, record.evidence ?? null, JSON.stringify(event));
      return event;
    });
  }
}
