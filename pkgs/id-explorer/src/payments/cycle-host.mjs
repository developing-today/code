// #32579. One durable decision, one signed row per currency. Proposals
// remain inert until the decision commits with the attempt. Once decided,
// reads and writes pause until every unit has applied its part.
import { appPolicy } from "./app-policy.mjs";
import { bundleAccess } from "./bundle-admission.mjs";
import { verifyObject } from "./bundle-terms.mjs";
import { cycleId, cycleIntent, joinedContract, verifyContractProof } from "./contract-proof.mjs";
import { ContractStages, stagePlan } from "./contract-stages.mjs";
import { ContractBook, isContractOrder } from "./contract-terms.mjs";
import { CycleDecisions } from "./cycle-decision.mjs";
import { deliverCycle } from "./cycle-delivery.mjs";
import { cycleUnits } from "./cycle-legs.mjs";
import { receiptPolicy } from "./evidence.mjs";
import { exchangeAccess, exchangeVisible } from "./exchange.mjs";
import { commitment } from "./signing.mjs";
import { LedgerError, requireLedger } from "./stage.mjs";

const check = ok => requireLedger(ok, "cycle-unavailable");
const pin = write => commitment("cycle-write", write);
const pending = "cycle:pending";

function prepareUnit(ledger, contract, step, all, decisions) {
  const { unit } = ledger;
  const { order, at } = step;
  const intent = cycleIntent(contract, order.terms, all, unit);
  const proposal = { intent, contract_proof: JSON.stringify(order.proof) };
  exchangeAccess(ledger, intent);
  const previous = ledger.tip().tip;
  const admission = appPolicy(ledger.env, unit, { proposal }, at);
  const { policy } = admission;
  const access = bundleAccess(ledger, policy);
  check(ledger.env.CYCLE === decisions && policy.authority === ledger.policy.authority &&
    policy.currency_id === ledger.policy.currency_id && access.unused(intent));
  const { caller, idempotency_key: nonce, submission_id, ops } = intent;
  const intent_hash = commitment("intent", intent);
  const tx_id = commitment("transaction", { unit, caller, nonce, intentHash: intent_hash });
  const active = () => {
    exchangeVisible(ledger);
    return ledger.env.CYCLE === decisions && ledger.tip().tip === previous &&
      admission.current() && access.unused(intent);
  };
  const cash = [], opened = new Map();
  const permitted = op => access.current(op.kind === "hold" || op.kind === "release" ?
    { ...op, kind: "transfer" } : op);
  let staged = { accounts: new Map(), holds: new Map(), outputs: [], reversed: new Set() };
  let index = 0;
  return {
    unit, proposal, tx_id, active,
    current: () => active() && index === ops.length && ops.every(permitted) && staged.addressesCurrent?.() !== false,
    async next(origin = contract.id) {
      const op = ops[index++];
      check(permitted(op));
      if (op.kind === "object-transfer") {
        check(await access.provenance(op) === true);
        verifyObject(op, await access.object(op));
        return;
      }
      if (op.kind === "hold") opened.set(op.hold_id, origin);
      // Only these parties signed both this reservation and its release.
      // Existing market, exchange and unrelated holds stay operator-only.
      if (op.kind === "release" && !opened.has(op.hold_id)) {
        check(ledger.load("cycle-hold:" + op.hold_id) === origin && ledger.hold(op.hold_id)?.custodian === op.from);
        opened.set(op.hold_id, origin);
      }
      cash.push(op);
      staged = ledger.stagePayments(cash, at, policy.fees, tx_id);
    },
    async sign(id) {
      const objects = ops.filter(op => op.kind === "object-transfer")
        .map(({ object, hash, provenance, from, to }) => ({ object, hash, provenance, from, to }));
      const proposal_hash = commitment("proposal", proposal);
      const result = await ledger.record("outputs", { tx_id, submission_id, intent_hash, at, status: "settled",
        reason: null, outputs: staged.outputs, bundle: { id: intent_hash, objects }, contract, cycle: id,
        currency_id: policy.currency_id, registry_head: policy.registry_head, proposal_hash,
        receipt: receiptPolicy(ops, at, policy) });
      const tx = { ...result.record, signature: result.signature, ops };
      const journal = await ledger.prepareJournal(tx, result, proposal_hash, staged);
      await ledger.schedule(at);
      const write = { previous, accounts: [...staged.accounts], holds: [...staged.holds], origins: [...opened], tx, journal, proposal };
      const hash = pin(write);
      check(active());
      ledger.save(pending, { id, hash, write });
      return { unit, tx_id, hash, digest: commitment("outputs", result.record) };
    },
  };
}

function reference(order) {
  check(isContractOrder(order) && order.current());
  return { id: order.contract, order: order.id, attempt: order.attempt, position: order.index, epoch: order.epoch,
    action: order.action, actors: order.actors, unbounded: order.terms.unbounded };
}

async function prepare(step, ledgers, decisions, trust) {
  const { stages, orders, at } = step;
  const contract = orders ? joinedContract(orders.map(reference)) : reference(step.order);
  if (orders) {
    const ends = orders.map(o => o.terms.expires).filter(n => n !== null);
    const terms = { unit: step.unit, expires: ends.length ? Math.min(...ends) : null };
    const proof = { components: orders.map(o => o.proof) };
    check(new TextEncoder().encode(JSON.stringify(proof)).length <= 768 * 1024);
    step = { ...step, order: { terms, proof } };
  }
  const id = cycleId(contract);
  check(!decisions.decision(id));
  const all = stages.flatMap(s => s.ops);
  const units = cycleUnits(all, step.unit);
  const parts = new Map();
  for (const unit of units.keys()) {
    const part = prepareUnit(ledgers.get(unit), contract, step, all, decisions);
    await verifyContractProof(part.proposal, contract, at, id);
    parts.set(unit, part);
  }
  const rows = [...parts.values()];
  const current = () => rows.every(part => part.active());
  for (const [index, stage] of stages.entries()) {
    if (!step.check(index)) return { failure: "condition", index, reason: "condition-unmet", current };
    try {
      for (const op of stage.ops) await parts.get(op.unit ?? step.unit).next(stage.origin);
    } catch (error) {
      if (!(error instanceof LedgerError)) throw error;
      return { failure: "leg", index, reason: error.message, current };
    }
  }
  const outputs = [];
  for (const part of rows) outputs.push(await part.sign(id));
  const transactions = outputs.map(({ unit, tx_id, hash }) => ({ unit, tx_id, hash }));
  const digest = commitment("cycle-outputs", outputs.map(({ unit, tx_id, digest }) => ({ unit, tx_id, digest })));
  const submission_id = rows[0].proposal.intent.submission_id;
  return {
    transaction: id, digest,
    current: () => rows.every(part => part.current()) && transactions.every(({ unit, hash }) => {
      const saved = ledgers.get(unit).load(pending);
      return saved?.id === id && saved.hash === hash && pin(saved.write) === hash;
    }),
    commit: () => decisions.commit({ id, contract: contract.id, submission_id, digest, transactions },
      contract.components?.map(c => c.id)),
    deliver: () => deliverCycle(decisions.decision(id), ledgers, decisions, trust.afterApply),
  };
}

// Lock in a stable order. Validation and delivery retain signed leg order.
export function cycleContracts(storage, trust) {
  const decisions = new CycleDecisions(storage);
  const running = new Map();
  const stages = new ContractStages(storage, { rate: trust.rate, now: trust.now,
    prepare: step => prepare(step, running.get(step.contract), decisions, trust) });
  const book = new ContractBook(storage, { ...trust, inFlight: id => stages.inFlight(id),
    totals: id => stages.totals(id), execute: order => enter(order.contract, order),
    join: orders => enter(orders[0].contract, null, orders) });

  async function enter(id, order, orders) {
    const ids = orders ? orders.map(item => item.contract) : [id];
    const pendingFor = () => new Map(ids.flatMap(key => decisions.pending(key).map(d => [d.id, d])));
    const required = ids.flatMap(key => {
      const { terms } = book.head(key);
      const plan = stagePlan(terms.template, { platformRate: () => true });
      return plan.flatMap(step => step.stages.flatMap(leaf => leaf.ops.map(op => op.unit ?? terms.unit)));
    });
    for (const d of pendingFor().values()) required.push(...d.transactions.map(t => t.unit));
    const units = [...new Set(required)].sort();
    const ledgers = new Map();
    async function acquire(index) {
      if (index < units.length) {
        const unit = units[index];
        const ledger = await trust.ledger(unit);
        check(ledger && ledger.env.CYCLE === decisions && ![...ledgers.values()].includes(ledger));
        return ledger.serial(async () => {
          await ledger.open(unit);
          ledgers.set(unit, ledger);
          return acquire(index + 1);
        });
      }
      check(!running.has(id));
      running.set(id, ledgers);
      try {
        for (const decision of pendingFor().values())
          await deliverCycle(decision, ledgers, decisions, trust.afterApply);
        if (orders) return await stages.joined(orders);
        const state = book.head(id);
        if (!order && state.running && !state.execution.length) return state;
        return await (order ? stages.run(order, book) : stages.recover(book, id));
      } finally { running.delete(id); }
    }
    return acquire(0);
  }
  return Object.freeze({ book, decisions, stages, recover: id => enter(id) });
}
