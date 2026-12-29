// #32540. Private host for the reference LedgerCore participant. The
// payment lane owns every hold and its settlement progress. Signed graph
// events authorize actions but never serve as a second balance sheet.
import { activeAppEscrow } from "./app-escrow.mjs";
import { escrowReturn } from "./escrow-return.mjs";
import { escrowAudit } from "./escrow-audit.mjs";
import { EscrowEvidence } from "./escrow-evidence.mjs";
import { escrowFundable, escrowResolution, verifyEscrowTerms } from "./escrow-terms.mjs";
import { cloudflareLedger } from "./ledger-core.mjs";
import { registeredPolicy } from "./registered-unit.mjs";
import { commitment, verifies } from "./signing.mjs";
import { identifier, requireLedger } from "./stage.mjs";

const check = ok => requireLedger(ok, "escrow-unavailable");
const key = id => "order-escrow:" + id;
const same = (a, b) => commitment("escrow-check", a) === commitment("escrow-check", b);
const nonce = data => "marketesc-" + commitment("escrow-post", data).split(".").at(-1);
const links = order => ({ order_id: order.id, ...(order.listing && { listing_id: order.listing_id }) });

function reserve(order, terms, request) {
  check(identifier(request));
  const { unit, buyer, seller, amount } = order;
  const actor = { mode: "direct", signer: buyer, principal: buyer };
  return { unit, caller: buyer, idempotency_key: request, submission_id: nonce([terms.id, request]),
    valid_until: Math.min(terms.valid_until, terms.deliver_by, terms.expires),
    ops: [{ kind: "hold", actor, from: buyer, to: seller, amount, ...links(order), hold_id: terms.hold_id,
      conditions: terms.id, expires: terms.expires, on_expiry: terms.on_expiry, custodian: "escrow" }] };
}

function charge(terms, settled, step) {
  if (step.kind !== "release" || step.reason === "expiry") return "0";
  const previous = settled.filter(item => item.kind === "release" && item.reason !== "expiry");
  const paid = previous.reduce((sum, item) => sum + BigInt(item.amount), BigInt(step.amount));
  const total = BigInt(terms.fees.flat) + paid * BigInt(terms.fees.bps) / 10000n;
  const charged = previous.reduce((sum, item) => sum + BigInt(item.fee), 0n);
  return String((total > paid ? paid : total) - charged);
}

function closing(order, terms, saved, step, policy, tip) {
  const { operator, operator_capability } = policy;
  const actor = { mode: "direct", signer: operator, principal: operator, capability_id: operator_capability };
  const id = nonce([terms.id, saved.funding, step, tip]);
  return { unit: order.unit, caller: operator, idempotency_key: id, submission_id: id,
    valid_until: Number.MAX_SAFE_INTEGER, ops: [{ kind: step.kind, actor, from: order.buyer,
      to: step.kind === "release" ? order.seller : order.buyer, amount: step.amount,
      hold_id: terms.hold_id, ...links(order), rationale: step.reason, fee: charge(terms, saved.settled, step) }] };
}

export function marketEscrow(storage, { env, actor, market, operator, sign, verify, confirmationMs,
  object, resolve, now = Date.now }) {
  const { orders, grants } = market;
  const terms = new Map(), audits = new Map(), jobs = new Map();
  const participant = unit => {
    const book = actor(unit);
    check(book.env === env && book.ctx.id.toString() === env.LEDGER.idFromName(unit).toString());
    return book;
  };
  const read = order => participant(order.unit).load(key(order.id));
  const returning = (order, agreement) =>
    env.PROVISIONAL_UNITS?.[order.unit]?.returning?.(agreement.hold_id);
  function exposure(order) {
    const agreement = terms.get(order.id), saved = read(order);
    check(orders.current(order) && saved?.funding === order.funding && saved.agreement === agreement?.id &&
      !returning(order, agreement));
    const hold = participant(order.unit).hold(agreement.hold_id);
    check(hold?.order_id === order.id && hold.state === "open" && hold.conditions === agreement.id);
    return { remaining: hold.remaining, entitlements: [] };
  }
  const evidence = new EscrowEvidence(storage, { authority: operator, operator, sign, now,
    verify(agreement, event) {
      if (event.action === "deliver" || !env.MARKET_CASES) return verify(agreement, event);
      const stop = market.caseFor(agreement.order);
      if (!stop?.blocked || event.actor !== operator) return false;
      if (event.action === "dispute") return event.proof === stop.id;
      const decision = stop.decision;
      return event.action === "decide" && stop.final && event.proof === decision?.id &&
        event.release === decision.release && event.refund === decision.refund;
    },
    terms: id => terms.get(id),
    open(agreement, milestone, action) {
      const order = orders.head(agreement.order), saved = read(order);
      const stop = market.caseFor(order.id);
      if (stop?.blocked ? !["dispute", "decide"].includes(action) : returning(order, agreement)) return false;
      return !!saved && saved.agreement === agreement.id && ["funded", "delivered", "disputed"].includes(order.state)
        && !saved.settled.some(item => item.milestone === milestone);
    } });
  async function attach(id, signed) {
    const order = orders.head(id);
    check(order && await orders.verify(id));
    const agreement = await verifyEscrowTerms(order, signed, { registry: env.CURRENCY_REGISTRY, confirmationMs });
    check(agreement.operator === operator);
    terms.set(id, agreement);
    return agreement;
  }

  function proposed(order, agreement, request) {
    const book = participant(order.unit);
    const saved = read(order);
    if (!saved) {
      check(orders.canFund(order) && escrowFundable(agreement, now()) && !book.hold(agreement.hold_id));
      return { intent: reserve(order, agreement, request), step: null };
    }
    check(saved.agreement === agreement.id && order.funding === saved.funding &&
      ["funded", "delivered", "disputed"].includes(order.state));
    const hold = book.hold(agreement.hold_id);
    check(hold?.order_id === order.id && hold.conditions === agreement.id && hold.custodian === "escrow");
    const stop = market.caseFor(order.id);
    // Recheck the screened disposition at authorization and again in
    // the SQLite ledger transaction, even before its evidence is copied.
    if (stop?.blocked) {
      const snapshot = evidence.snapshot(order.id);
      if (!stop.final || !snapshot.decision || order.state !== "disputed") return null;
      check(order.dispute === stop.id && snapshot.dispute === stop.id &&
        snapshot.decision.proof === stop.decision.id &&
        snapshot.decision.release === stop.decision.release && snapshot.decision.refund === stop.decision.refund);
    }
    const purchase = !stop?.blocked && returning(order, agreement);
    const step = purchase ? escrowReturn(book, purchase, hold.hold_id, now()) :
      escrowResolution(agreement, { now: now(), remaining: hold.remaining,
        snapshot: evidence.snapshot(order.id), settled: saved.settled })[0];
    if (!step) return null;
    return { step, intent: closing(order, agreement, saved, step,
      registeredPolicy(env, order.unit, true), book.tip().tip) };
  }

  function admit(book, intent) {
    const id = intent.ops[0].order_id, order = orders.head(id);
    const agreement = terms.get(id);
    check(agreement && book === participant(order.unit) && order.unit === intent.unit &&
      !env.APP_BINDINGS?.byKey(order.buyer) && !env.APP_BINDINGS?.byKey(order.seller));
    const request = intent.idempotency_key;
    const expected = proposed(order, agreement, request);
    check(expected && same(intent, expected.intent) && activeAppEscrow(api, request, intent));
    const { step } = expected;
    const { buyer, seller, amount, fee, fees, purpose } = order;
    const record = { order: id, listing: order.listing ? order.listing_id : null, buyer, seller, amount, fee, fees, purpose };
    const escrow = { agreement: agreement.id, terms: order.terms, hold_id: agreement.hold_id,
      expires: agreement.expires, on_expiry: agreement.on_expiry, milestone: step?.milestone ?? null,
      evidence: step?.evidence ?? null, reason: step?.reason ?? null,
      ...(step?.reason === "purchase-reversal" && {
        purchase_id: step.purchase_id, exposure: step.exposure, checkpoint: step.checkpoint,
        ...(step.reversal_at !== undefined && { reversal_at: step.reversal_at }) }) };
    const current = () => {
      try {
        return env.MARKET_ESCROW === api && orders.current(order) && activeAppEscrow(api, request, intent) &&
          same(expected, proposed(order, agreement, request));
      } catch { return false; }
    };
    return { record, escrow, current, commit(tx_id) {
      if (!step) {
        book.save(key(id), { agreement: agreement.id, funding: tx_id, settled: [] });
        return;
      }
      const saved = read(order);
      saved.settled.push({ ...step, fee: intent.ops[0].fee, tx_id });
      book.save(key(id), saved);
    } };
  }

  async function verifyPool(unit) {
    const ledger = cloudflareLedger(env, unit), checkpoint = await ledger.checkpoint();
    check(checkpoint && checkpoint.record.operator === operator);
    const journal = [], recordings = [];
    while (journal.length < checkpoint.record.count) {
      const rows = await ledger.log(journal.length, Math.min(100, checkpoint.record.count - journal.length));
      check(rows.length);
      for (const event of rows) {
        journal.push(event);
        if (event.record.state === "settled") recordings.push(await object((await ledger.verify(event.record.tx_id)).recording));
      }
    }
    const audit = await escrowAudit({ unit, operator, authority: registeredPolicy(env, unit).authority,
      provisional: env.PROVISIONAL_UNITS?.[unit],
      checkpoint, journal, recordings, resolve, lookup: (name, id) => cloudflareLedger(env, name).verify(id) });
    if ((audits.get(unit)?.count ?? 0) < audit.count) audits.set(unit, audit);
    return audit;
  }

  function authorize(order, event) {
    const saved = read(order);
    if (event.action === "cancel") return !saved;
    const agreement = terms.get(order.id);
    if (!saved || saved.agreement !== agreement?.id || event.actor !== operator) return false;
    const book = participant(order.unit);
    const funding = book.transaction(saved.funding);
    if (event.action === "fund") return funding?.status === "settled" && event.at === funding.at &&
      event.evidence === saved.funding && funding.escrow.agreement === agreement.id;
    const stop = market.caseFor(order.id);
    if (event.action === "dispute") return stop?.blocked === true && stop.id === event.evidence &&
      stop.funding === saved.funding && evidence.snapshot(order.id).dispute === stop.id;
    if (event.action === "deliver") {
      if (stop?.blocked) return false;
      const { delivery } = evidence.snapshot(order.id);
      return delivery.length === agreement.milestones.length && event.evidence === delivery.at(-1).id &&
        event.at === delivery.at(-1).at;
    }
    const end = saved.settled.at(-1);
    if (book.hold(agreement.hold_id)?.remaining !== "0" || !end || event.evidence !== end.tx_id) return false;
    if (saved.settled.some(row => row.kind === "refund")) return event.action === "refund";
    if (order.state === "disputed") return event.action === "complete" && stop?.final &&
      end.reason === "decision" && end.evidence === stop.decision.id;
    if (!order.delivery) return event.action === "resolve" && saved.settled.some(row =>
      row.reason === "expiry" || row.reason === "decision");
    return event.action === "complete";
  }

  async function advance(order, action, proof, at) {
    const record = Object.freeze({ order: order.id, previous: order.head, actor: operator, action, evidence: proof, at });
    return orders.commit({ record, signature: await sign("market-order", record) });
  }
  async function applyCase(order, agreement, stop) {
    const { id } = order;
    const service = env.MARKET_CASES;
    check(await service.cases.verify(id) && service === env.MARKET_CASES &&
      service.routes.requireCase(order, stop.id) && market.caseFor(id).head === stop.head);
    async function append(action, proof, split) {
      const record = Object.freeze({ agreement: agreement.id, order: id, milestone: null, actor: operator,
        action, proof, previous: evidence.snapshot(id).head, nonce: nonce([action, proof]), at: now(), ...split });
      await evidence.commit({ record, signature: await sign("escrow-evidence", record) });
    }
    if (!evidence.snapshot(id).dispute) await append("dispute", stop.id);
    check(evidence.snapshot(id).dispute === stop.id);
    if (order.state !== "disputed") order = await advance(order, "dispute", stop.id, now());
    check(order.dispute === stop.id);
    if (stop.final && !evidence.snapshot(id).decision) {
      const { id: proof, release, refund } = stop.decision;
      await append("decide", proof, { release, refund });
    }
    return order;
  }
  async function drive(id, payment) {
    const agreement = terms.get(id);
    let order = orders.head(id);
    check(env.MARKET_ESCROW === api && env.MARKET_ORDERS === orders && agreement && order && await orders.verify(id));
    const ledger = cloudflareLedger(env, order.unit), book = participant(order.unit);
    async function submit(intent, signature) {
      const signer = intent.caller;
      check(await verifies(signer, signature, "intent", intent));
      const tx = await ledger.submit({ intent, signatures: [{ signer, signature }] });
      check(tx.status === "settled" && tx.escrow?.agreement === agreement.id);
    }
    if (!read(order)) {
      check(payment && escrowFundable(agreement, now()) && orders.canFund(order));
      await submit(reserve(order, agreement, payment.nonce), payment.signature);
    }
    const saved = read(order);
    check(saved.agreement === agreement.id);
    if (order.state === "open") {
      const tx = book.transaction(saved.funding);
      order = await advance(order, "fund", saved.funding, tx.at);
    }
    check(order.funding === saved.funding && await evidence.verify(id));
    const { delivery } = evidence.snapshot(id);
    const stop = market.caseFor(id);
    if (stop?.blocked && !["completed", "refunded"].includes(order.state))
      order = await applyCase(order, agreement, stop);
    if (order.state === "funded" && delivery.length === agreement.milestones.length) {
      const last = delivery.at(-1);
      order = await advance(order, "deliver", last.id, last.at);
    }
    // Never replay a stale proposal blindly. Recompute the outstanding
    // prefix after every posting, including recovery after lost replies.
    while (book.hold(agreement.hold_id).remaining !== "0") {
      const next = proposed(order, agreement);
      if (!next) break;
      await submit(next.intent, await sign("intent", structuredClone(next.intent)));
    }
    const audit = await verifyPool(order.unit);
    const proof = audit.order(id);
    check(proof?.funding === order.funding && proof.agreement === agreement.id);
    if (proof.state === "closed") {
      if (!["completed", "refunded"].includes(order.state)) {
        const action = proof.refunded !== "0" ? "refund" :
          order.delivery || order.state === "disputed" ? "complete" : "resolve";
        order = await advance(order, action, proof.settlement, now());
      }
      if (order.state === "completed" && order.delivery) await grants.issue(order.id);
    }
    return Object.freeze({ order, proof, audit });
  }
  async function settle(id, payment) {
    const signed = payment && structuredClone(payment);
    const run = () => drive(id, signed);
    const job = (jobs.get(id) ?? Promise.resolve()).then(run, run);
    jobs.set(id, job);
    try { return await job; }
    finally { if (job === jobs.get(id)) jobs.delete(id); }
  }
  async function unwind(purchase_id, hold_id, unit) {
    const book = participant(unit), hold = book.hold(hold_id);
    check(hold?.order_id && env.PROVISIONAL_UNITS[unit].returning(hold_id) === purchase_id);
    if (hold.remaining !== "0") escrowReturn(book, purchase_id, hold_id, now());
    const result = await settle(hold.order_id);
    const end = result.proof.entries.at(-1);
    check(result.order.unit === unit);
    if (end.reason === "decision") {
      const stop = market.caseFor(hold.order_id);
      check(stop?.final && stop.decision.id === end.evidence);
    } else check(end.reason === "purchase-reversal" && end.purchase_id === purchase_id);
    return result;
  }
  const api = Object.freeze({ evidence, attach, settle, admit, authorize, verifyPool, unwind, exposure, audit: unit => audits.get(unit),
    funding(id, request) {
      const agreement = terms.get(id), order = orders.head(id);
      check(!read(order) && orders.canFund(order) && escrowFundable(agreement, now()));
      return reserve(order, agreement, request);
    } });
  return api;
}
