// #32557. The decision service is trusted private infrastructure. Each
// unit still serializes its own balance updates. A decided exchange is
// unavailable to readers until BOTH ledgers report the same outcome.
import { isExchangeOrder as marketOrder } from "./currency-desk.mjs";
import { isOwnerExchange } from "./owner-exchange.mjs";
import { registeredPolicy } from "./registered-unit.mjs";
import { commitment, verifies } from "./signing.mjs";
import { publicKey, requireLedger } from "./stage.mjs";

const executions = new WeakSet();
const isExchangeOrder = (order, opts) => marketOrder(order, opts) || isOwnerExchange(order, opts);
const check = condition => requireLedger(condition, "exchange-unavailable");
const holdId = (id, side) => "fx-" + side + "-" + id.split(".").at(-1);
const direct = id => ({ mode: "direct", signer: id, principal: id });
const storedKey = (id, side) => "exchange:" + holdId(id, side);
const validSide = side => side === "give" || side === "take";

export function exchangeVisible(ledger) {
  // The per-currency projection can lag a durable batch decision after
  // a crash. No client, payment or checkpoint may observe half a cycle.
  const cycle = ledger.load("cycle:pending");
  if (cycle) {
    const service = ledger.env.CYCLE;
    check(service && (!service.decision(cycle.id) || service.complete(cycle.id)));
  }
  const lock = ledger.load("exchange:pending");
  if (!lock) return;
  const service = ledger.env.EXCHANGE;
  check(service && lock.authority === service.authority);
  if (!service.decisions.decision(lock.order)) return;
  check(service.decisions.complete(lock.order));
}

export function exchangeAccess(ledger, intent, ticket) {
  if (ticket) {
    check(executions.has(ticket) && ticket.ledger === ledger && ticket.intent === intent && ticket.current());
    return;
  }
  exchangeVisible(ledger);
  const reserved = /^fx-(give|take)-/;
  check(!reserved.test(intent.submission_id) && !reserved.test(intent.idempotency_key));
  for (const op of intent.ops)
    check(op?.kind !== "conversion" && op?.exchange_id === undefined && op?.minted === undefined &&
      !reserved.test(op?.hold_id) && !String(op?.conditions ?? "").startsWith("id.fx/v1/"));
}

async function propose(ledger, sign, caller, ops, nonce, valid_until, guard) {
  const intent = { unit: ledger.unit, caller, idempotency_key: nonce, submission_id: nonce, valid_until, ops };
  const signature = await sign(caller, "intent", structuredClone(intent));
  check(await verifies(caller, signature, "intent", intent));
  const ticket = Object.freeze({ ledger, intent, ...guard });
  executions.add(ticket);
  try {
    const tx = await ledger.submit({ intent, signatures: [{ signer: caller, signature }] }, false, ticket);
    check(tx.status === "settled");
    return tx;
  } finally { executions.delete(ticket); }
}

export class ExchangeSettlement {
  #decisions; #ledger; #sign; #authority;
  constructor({ decisions, ledger, sign, authority }) {
    check(publicKey(authority) && typeof sign === "function" && typeof ledger === "function");
    this.#decisions = decisions;
    this.#ledger = ledger;
    this.#sign = sign;
    this.#authority = authority;
  }
  async #unit(unit, fn) {
    const ledger = await this.#ledger(unit);
    return ledger.serial(async () => {
      await ledger.open(unit);
      const access = ledger.env.EXCHANGE;
      check(access?.decisions === this.#decisions && access.authority === this.#authority);
      return fn(ledger);
    });
  }

  async prepare(order, side) {
    check(validSide(side) && isExchangeOrder(order) && order.current());
    await this.#decisions.begin(order);
    const { id, record } = order;
    const owner = isOwnerExchange(order), converting = owner && side === "take";
    // A signed request alone cannot reserve the platform mint. Only
    // the provisional participant can attest the live purchase hold.
    if (owner && side === "give") {
      await this.#unit(record.take.unit, async ledger => {
        const saved = ledger.load(storedKey(id, "take"));
        const hold = ledger.hold(holdId(id, "take"));
        check(saved?.prepared && !saved.completed && saved.exchange_id === id &&
          saved.purchase_id === record.purchase_id && saved.issuance === record.issuance &&
          ledger.load("exchange:pending")?.order === id && hold?.state === "open" &&
          hold.remaining === record.take.amount && hold.owner === record.buyer &&
          hold.beneficiary === record.issuer && hold.conditions === "id.fx/v1/" + id);
      });
    }
    const { unit, amount, funding } = record[side];
    const from = side === "give" ? record.issuer : record.buyer;
    const to = side === "give" ? record.buyer : record.issuer;
    const hold_id = holdId(id, side), slot = storedKey(id, side);
    return this.#unit(unit, async ledger => {
      const previous = ledger.load(slot);
      const certify = tx_id => ledger.record("exchange-prepared", { order: id, side, hold_id, tx_id });
      const current = () => order.current() && !this.#decisions.decision(id);
      check(current());
      if (previous) {
        check(previous.prepared && !previous.completed);
        return certify(previous.prepared);
      }
      exchangeVisible(ledger);
      const lock = ledger.load("exchange:pending");
      check(!lock || this.#decisions.complete(lock.order));
      const policy = registeredPolicy(ledger.env, unit, true);
      check(policy.currency_id && !ledger.hold(hold_id) && from !== to);
      const available = () => {
        if (!current()) return false;
        if (!converting) return !policy.provisional_policy && policy.transferable === true;
        // The complete record chain authorized only the named amount at
        // this exact head. A concurrent sale invalidates this reservation.
        const { trace } = order, tip = ledger.tip();
        const service = ledger.env.PROVISIONAL_UNITS?.[unit];
        return isOwnerExchange(order, { funded: true }) && service?.policy?.id === record.policy_id &&
          policy.provisional_policy === record.policy_id && service.trace === trace &&
          (service.exchangeable === undefined ? service.reversalTime === undefined :
            service.exchangeable(record.purchase_id) === true) &&
          trace.unit === unit && trace.authority === policy.authority && trace.operator === policy.operator &&
          trace.count === tip.count && trace.tip === tip.tip && !ledger.env.APP_BINDINGS?.byKey(from);
      };
      check(available());
      const actor = direct(from), ops = [];
      if (funding === "issuance") {
        // Only an independently authorized purchase exchange may use
        // the platform mint. A canceled mint returns to issuance.
        check(side === "give" && unit === record.desk && policy.issuer === from &&
          (owner ? from === policy.operator : from !== policy.operator));
        ops.push({ kind: "issuance", from: "issuance", to: from, amount, actor });
      }
      const backing = funding === "issuance" ? { minted: true } : {};
      const conversion = converting ? { purchase_id: record.purchase_id, issuance: record.issuance,
        exchange_id: id } : {};
      ops.push({ kind: "hold", from, to, amount, actor, hold_id, custodian: "escrow",
        ...backing, ...conversion, conditions: "id.fx/v1/" + id, expires: record.valid_until, on_expiry: "refund" });
      const tx = await propose(ledger, this.#sign, from, ops, hold_id, record.valid_until, {
        current: available, converting,
        commit: tx_id => {
          ledger.save("exchange:pending", { order: id, authority: this.#authority });
          ledger.save(slot, { prepared: tx_id, order: id, side, unit, from, to, amount, hold_id,
            ...backing, ...conversion, ...(converting && { target_unit: record.give.unit }) });
        },
      });
      return certify(tx.tx_id);
    });
  }

  async apply(id, unit, side) {
    check(validSide(side));
    const proof = this.#decisions.decision(id);
    const decision = proof?.record;
    check(decision?.order === id && decision.authority === this.#authority &&
      await verifies(this.#authority, proof.signature, "exchange-decision", decision));
    const { action } = decision;
    check(["release", "refund"].includes(action));
    const hold_id = holdId(id, side), slot = storedKey(id, side);
    const receipt = await this.#unit(unit, async ledger => {
      const saved = ledger.load(slot);
      const certify = tx_id => ledger.record("exchange-applied", { order: id, side, hold_id, action, tx_id });
      if (!saved) {
        check(action === "refund" && !ledger.hold(hold_id));
        return certify(null);
      }
      if (saved.completed) {
        check(saved.action === action);
        return certify(saved.completed);
      }
      const { from, to, amount } = saved;
      const hold = ledger.hold(hold_id);
      check(hold?.state === "open" && hold.owner === from && hold.beneficiary === to &&
        hold.remaining === amount && hold.custodian === "escrow" && hold.conditions === "id.fx/v1/" + id &&
        (action === "refund" || decision.at < hold.expires));
      const policy = registeredPolicy(ledger.env, unit, true);
      const actor = { ...direct(policy.operator), capability_id: policy.operator_capability };
      const converting = saved.exchange_id === id;
      const op = converting && action === "release" ?
        { kind: "conversion", hold_id, from, to: "revoked", amount, actor, rationale: "owner-exchange",
          purchase_id: saved.purchase_id, issuance: saved.issuance, exchange_id: id, target_unit: saved.target_unit } :
        { kind: action, hold_id, from, to: action === "release" ? to : saved.minted ? "issuance" : from, amount,
          actor, rationale: "joint-exchange" };
      // Authorize only this full closing leg at the time of the irrevocable
      // decision. A delayed release cannot turn into a unilateral refund.
      const tx = await propose(ledger, this.#sign, policy.operator, [op],
        hold_id + "-" + action, Number.MAX_SAFE_INTEGER, {
          at: decision.at, converting,
          current: () => this.#decisions.decision(id)?.signature === proof.signature &&
            ledger.load("exchange:pending")?.order === id,
          commit: tx_id => ledger.save(slot, { ...saved, action, completed: tx_id, decision: proof }),
        });
      return certify(tx.tx_id);
    });
    await this.#decisions.acknowledge(receipt);
    return receipt;
  }

  // Trusted coordinator recovery only. After a crash, complete the
  // durable decision or refund both sides if none was made. Never use
  // invalidated terms as authority for a new release.
  async recoverListing(id) {
    const units = await this.#decisions.listedUnits(id);
    const final = this.#decisions.decision(id) ?? await this.#decisions.decide(id, [], "refund");
    for (const side of ["give", "take"]) await this.apply(id, units[side], side);
    check(this.#decisions.complete(id));
    return final;
  }

  async settle(order) {
    check(isExchangeOrder(order));
    const { id, record } = order;
    let final = this.#decisions.decision(id);
    if (!final) {
      await this.#decisions.begin(order);
      const proofs = [];
      try {
        for (const side of ["take", "give"]) proofs.push(await this.prepare(order, side));
        final = await this.#decisions.decide(id, proofs, "release");
      } catch {
        // A lost response may hide an already durable release. Re-read
        // before trying a refund; the coordinator never changes a winner.
        final = this.#decisions.decision(id) ?? await this.#decisions.decide(id, proofs, "refund");
      }
    }
    for (const side of ["give", "take"]) await this.apply(id, record[side].unit, side);
    check(this.#decisions.complete(id));
    return final;
  }
}
