// #32556. Rebuild an index from an authenticated, complete journal prefix.
// No attribution is persisted as a balance. All arithmetic below is local
// to this replay, in integer units of exactly one provisional currency.
import { descriptor, digest } from "../../graph/pack.mjs";
import { graphId } from "./evidence.mjs";
import { verifyRecording } from "./recording.mjs";
import { commitment, verifies } from "./signing.mjs";
import { amountOf, identifier, publicKey } from "./stage.mjs";

const traces = new WeakSet();
export const isIssuanceTrace = index => traces.has(index);

function check(condition) {
  if (!condition) throw Error("Incomplete or inconsistent issuance evidence");
}

const compare = (a, b) => a < b ? -1 : a > b ? 1 : 0;
const sum = parts => [...parts.values()].reduce((n, x) => n + x, 0n);
const decimal = amount => amount.toString();
const immutable = rows => Object.freeze(rows.map(row => Object.freeze(row)));

function add(parts, origin, delta) {
  const next = (parts.get(origin) ?? 0n) + delta;
  check(next >= 0n);
  if (next) parts.set(origin, next);
  else parts.delete(origin);
}

function merge(into, parts) {
  for (const [origin, amount] of parts) add(into, origin, amount);
}

// Ordinary holdings are fungible. For an untagged payment, distribute its
// exact integer debit proportionally to the sources then present. Largest
// remainder wins rounding ties in canonical recording / purchase ID order.
// A targeted exchange or revocation can only consume its named source.
function take(parts, amount, origin) {
  check(amount >= 0n);
  if (!amount) return new Map();
  if (origin) {
    add(parts, origin, -amount);
    return new Map([[origin, amount]]);
  }
  const total = sum(parts);
  check(total >= amount);
  const split = [...parts].map(([source, weight]) => ({
    source, amount: weight * amount / total, remainder: weight * amount % total,
  }));
  split.sort((a, b) => compare(b.remainder, a.remainder) ||
    compare(a.source.recording, b.source.recording) || compare(a.source.purchase_id, b.source.purchase_id));
  let left = amount - split.reduce((n, item) => n + item.amount, 0n);
  const taken = new Map();
  for (const item of split) {
    const n = item.amount + (left > 0n ? 1n : 0n);
    if (left > 0n) left--;
    add(parts, item.source, -n);
    if (n) taken.set(item.source, n);
  }
  check(left === 0n && sum(taken) === amount);
  return taken;
}

// Reverse the original split where it is still present. If the recipient
// already spent some proceeds, the signed compensation draws replacement
// funds from their current balance. Never count both as the old proceeds.
function compensate(from, to, previous) {
  let rest = sum(previous);
  for (const [origin, expected] of previous) {
    const held = from.get(origin) ?? 0n;
    const matching = held < expected ? held : expected;
    merge(to, take(from, matching, origin));
    rest -= matching;
  }
  merge(to, take(from, rest));
}

export async function verifyPrefix({ unit, operator, authority, checkpoint, journal, resolve }) {
  const { record, signature, binding } = checkpoint;
  const name = "u-" + operator + "/ledger/" + commitment("unit", unit).split(".").at(-1) + "/" + record.count;
  check(record.unit === unit && record.operator === operator && record.authority === authority &&
    Number.isSafeInteger(record.count) && record.count > 0 && record.count === journal.length &&
    binding.name === name && graphId(binding.namespaceId) && graphId(binding.claimId) &&
    await verifies(authority, signature, "checkpoint", record));
  const bytes = new TextEncoder().encode(JSON.stringify({ record, signature }));
  const target = descriptor({ kind: "file", format: "record", label: "id.ledger/checkpoint/v1",
    hash: digest(bytes), size: bytes.length, sources: [] });
  const live = await resolve(name);
  check(target === binding.target && live?.binding?.target === target && live.binding.name === name &&
    live.binding.namespaceId === binding.namespaceId && live.binding.claimId === binding.claimId &&
    live.signature === signature && commitment("checkpoint", live.record) === commitment("checkpoint", record));
  let previous = null;
  const settled = new Map();
  for (const [i, event] of journal.entries()) {
    const { record: row, signature: proof, hash } = event;
    check(row.seq === i + 1 && row.previous === previous && row.unit === unit && row.authority === authority &&
      hash === commitment("entry", { record: row, signature: proof }) && await verifies(authority, proof, "event", row));
    if (row.state === "settled") {
      check(graphId(row.tx_id) && !settled.has(row.tx_id));
      settled.set(row.tx_id, event);
    }
    previous = hash;
  }
  check(previous === record.tip);
  return settled;
}

export async function checkedRecord({ unit, operator, authority, resolve, lookup, journal }, event, objects) {
  const { tx_id } = event.record;
  const current = structuredClone(await lookup(unit, tx_id));
  const object = objects.get(current?.recording);
  check(object && objects.delete(current.recording));
  const report = await verifyRecording(object, { unit, operator, authority, tx_id, resolve, lookup: () => current });
  check(report.verified && report.elements.outputs === "verified" && report.elements.amounts === "verified");
  const { record } = JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(object.bytes));
  check(record.settlement.seq === event.record.seq && record.settlement.hash === event.hash &&
    record.at === event.record.at && record.checkpoint.count <= journal.length &&
    record.checkpoint.tip === journal[record.checkpoint.count - 1]?.hash &&
    event.record.detail.result_hash === commitment("result", { record: current.record, signature: current.signature }));
  return { record, result: current.record, id: object.id };
}

function replay(unit, trueUnit, entitlements, exchange, treasury) {
  const purchases = new Map(), buyers = new Map(), accounts = new Map(), holds = new Map();
  const sales = new Map(), seenEntitlements = new Set(), exchanges = new Set();
  const retired = new Map(), exchanged = new Map(), entitlementLinks = new Map();
  const withdrawn = new Set();
  function wallet(id) {
    check(publicKey(id) || id === "fees");
    if (!accounts.has(id)) accounts.set(id, new Map());
    return accounts.get(id);
  }

  async function apply({ record, result, id }) {
    const { tx_id, postings, legs, at } = record;
    let pos = 0;
    const obligations = new Map();
    for (const item of result.obligations ?? []) {
      check(item.reason === "unreachable" && !obligations.has(item.reversal_of));
      obligations.set(item.reversal_of, item);
    }
    for (const [index, leg] of legs.entries()) {
      const { kind, purchase_id, hold_id } = leg;
      let { from, to } = leg;
      if (kind === "freeze") continue;
      const amount = amountOf(leg.amount);
      const line = (account, delta, balance = "available", type = kind) => {
        const output = postings[pos++];
        check(output?.account === account && output.kind === type && output.balance === balance &&
          output.amount === decimal(delta));
      };
      const context = { unit, tx_id, recording: id, index, leg: structuredClone(leg) };
      // Rotation changes the signer but the original treasury posting
      // address stays fixed. Require independent, historical binding proof
      // for any difference between an intent endpoint and a posting.
      const address = async (key, account) => {
        if (account !== key) check(publicKey(key) && publicKey(account) && typeof treasury === "function" &&
          await treasury({ ...context, key, account, at, bindings: structuredClone(result.app_bindings ?? []) }) === true);
        return account;
      };
      const capture = async parts => {
        const grants = await entitlements(context);
        check(Array.isArray(grants));
        const ids = new Set(grants);
        if (leg.entitlement_id) ids.add(leg.entitlement_id);
        for (const grant of ids) {
          check(graphId(grant) && !seenEntitlements.has(grant));
          seenEntitlements.add(grant);
          for (const origin of parts.keys()) {
            entitlementLinks.get(origin).push({ id: grant, recording: id,
              purchase_id: origin.purchase_id, issuance: origin.recording });
          }
        }
      };
      if (kind === "purchase-issuance") {
        check(from === "issuance" && publicKey(to) && graphId(purchase_id) && !purchases.has(purchase_id) &&
          identifier(leg.method) && graphId(leg.policy_id));
        to = await address(to, postings[pos + 1]?.account);
        line(from, -amount);
        line(to, amount);
        const origin = Object.freeze({ unit, purchase_id, buyer: to, amount: leg.amount, recording: id, tx_id, at,
          method: leg.method, policy_id: leg.policy_id });
        purchases.set(purchase_id, origin);
        if (!buyers.has(to)) buyers.set(to, []);
        buyers.get(to).push(origin);
        entitlementLinks.set(origin, []);
        add(wallet(to), origin, amount);
      } else if (["charge", "transfer", "grant", "marketplace-order"].includes(kind)) {
        const fee = amountOf(leg.fee ?? "0", true);
        from = await address(from, postings[pos]?.account);
        to = await address(to, postings[pos + 1]?.account);
        check(fee <= amount && publicKey(from) && publicKey(to) && from !== to);
        line(from, -amount);
        line(to, amount - fee);
        if (fee || postings[pos]?.kind === "fee") line("fees", fee, "available", "fee");
        const paid = take(wallet(from), amount);
        await capture(paid);
        const costs = take(paid, fee);
        merge(wallet(to), paid);
        merge(wallet("fees"), costs);
        if (legs.length === 1) sales.set(tx_id, { from, to, paid, costs, amount });
      } else if (kind === "hold") {
        check(hold_id && !holds.has(hold_id));
        from = await address(from, postings[pos]?.account);
        line(from, -amount);
        const custodian = postings[pos]?.account;
        check(custodian === from || custodian === "escrow");
        line(custodian, amount, "held");
        let origin;
        if (purchase_id !== undefined) {
          origin = purchases.get(purchase_id);
          check(origin && origin.recording === leg.issuance && custodian === "escrow" &&
            graphId(leg.exchange_id) && !exchanges.has(leg.exchange_id));
          // Reserve the exchange ID even if the hold is later refunded.
          exchanges.add(leg.exchange_id);
        }
        holds.set(hold_id, { from, to, custodian, parts: take(wallet(from), amount, origin),
          origin, holder: leg.from, exchange_id: leg.exchange_id, released: new Map() });
      } else if (kind === "release" || kind === "refund") {
        const hold = holds.get(hold_id);
        check(hold);
        if (hold.origin) check(kind === "refund" && amount === sum(hold.parts) &&
          from === hold.holder && to === hold.holder);
        await address(from, hold.from);
        to = await address(to, postings[pos + 1]?.account);
        await address(kind === "release" ? hold.to : hold.from, to);
        line(hold.custodian, -amount, "held");
        const cost = amountOf(leg.fee ?? "0", true);
        check(cost <= amount && (!cost || (kind === "release" && graphId(leg.order_id))));
        line(to, amount - cost);
        if (kind === "release" && graphId(leg.order_id)) line("fees", cost, "available", "fee");
        const delivered = take(hold.parts, amount);
        if (kind === "release") {
          // A grant earned by the final milestone depends on every
          // purchase used in this order, including earlier fee shares.
          merge(hold.released, delivered);
          await capture(leg.order_id ? hold.released : delivered);
          merge(wallet("fees"), take(delivered, cost));
        }
        merge(wallet(to), delivered);
      } else if (kind === "reversal") {
        const sale = sales.get(leg.reversal_of);
        check(sale && sale.amount === amount);
        from = await address(from, sale.to);
        to = await address(to, sale.from);
        sales.delete(leg.reversal_of);
        const debt = obligations.get(leg.reversal_of);
        if (debt) {
          check(debt.amount === leg.amount && debt.from === from && debt.to === to);
          obligations.delete(leg.reversal_of);
          continue;
        }
        line(to, amount);
        line(from, -sum(sale.paid));
        line("fees", -sum(sale.costs));
        compensate(wallet(from), wallet(to), sale.paid);
        compensate(wallet("fees"), wallet(to), sale.costs);
      } else if (kind === "conversion" || kind === "revocation") {
        check(to === "revoked");
        const origin = purchases.get(purchase_id);
        if (kind === "conversion" || purchase_id !== undefined || leg.issuance !== undefined)
          check(origin && origin.recording === leg.issuance);
        let moving;
        if (kind === "conversion" && hold_id !== undefined) {
          const hold = holds.get(hold_id);
          check(legs.length === 1 && hold?.origin === origin && hold.holder === from &&
            hold.exchange_id === leg.exchange_id && hold.custodian === "escrow" && sum(hold.parts) === amount);
          line("escrow", -amount, "held");
          moving = take(hold.parts, amount, origin);
        } else {
          if (kind === "conversion") check(!exchanges.has(leg.exchange_id));
          from = await address(from, postings[pos]?.account);
          line(from, -amount);
          moving = take(wallet(from), amount, origin);
        }
        line(to, amount);
        if (kind === "conversion") {
          check(leg.target_unit === trueUnit && graphId(leg.exchange_id) &&
            await exchange({ ...context, purchase_id, amount: leg.amount, issuance_tx: origin.tx_id }) === true);
          exchanges.add(leg.exchange_id);
          merge(exchanged, moving);
        } else {
          if (leg.entitlement_id) {
            check(origin && entitlementLinks.get(origin).some(row => row.id === leg.entitlement_id) &&
              !withdrawn.has(leg.entitlement_id));
            withdrawn.add(leg.entitlement_id);
          }
          merge(retired, moving);
        }
      } else check(false);
    }
    check(pos === postings.length && !obligations.size);
  }

  function plan(purchase_id) {
    const origin = purchases.get(purchase_id);
    check(origin);
    const balances = [], held = [];
    const removed = retired.get(origin) ?? 0n, converted = exchanged.get(origin) ?? 0n;
    let total = removed + converted;
    for (const [account, parts] of accounts) {
      const n = parts.get(origin);
      if (!n) continue;
      total += n;
      balances.push({ account, amount: decimal(n) });
    }
    for (const [hold_id, hold] of holds) {
      const n = hold.parts.get(origin);
      if (!n) continue;
      total += n;
      held.push({ account: hold.from, hold_id, amount: decimal(n) });
    }
    check(decimal(total) === origin.amount);
    return Object.freeze({ unit, purchase_id, issuance: origin.recording, amount: origin.amount,
      balances: immutable(balances.sort((a, b) => compare(a.account, b.account))),
      held: immutable(held), entitlements: immutable(entitlementLinks.get(origin).filter(row => !withdrawn.has(row.id))),
      exchanged: decimal(converted), revoked: decimal(removed) });
  }

  function reconcile(head) {
    const issued = [...purchases.values()].reduce((n, purchase) => n + amountOf(purchase.amount), 0n);
    let escrow = 0n;
    for (const hold of holds.values()) if (hold.custodian === "escrow") escrow += sum(hold.parts);
    check(head.issuance === decimal(-issued) && head.revoked === decimal(sum(retired) + sum(exchanged)) &&
      head.escrow === decimal(escrow));
  }
  return { apply, plan, reconcile, byPurchase: id => purchases.get(id) ?? null,
    byBuyer: account => Object.freeze([...(buyers.get(account) ?? [])]) };
}

// The caller supplies a trusted published head, full ordered journal and
// every settled graph object under that head. A reversal must separately
// check the owner's window and compare this exact head again at commit.
export async function issuanceTrace(options) {
  const { unit, trueUnit, operator, authority, resolve, lookup, entitlements, exchange, treasury } = options;
  check(identifier(unit) && identifier(trueUnit) && unit !== trueUnit && publicKey(operator) && publicKey(authority));
  const { checkpoint, journal, recordings } = structuredClone({
    checkpoint: options.checkpoint, journal: options.journal, recordings: options.recordings,
  });
  check(Array.isArray(journal) && Array.isArray(recordings));
  const trust = { unit, operator, authority, resolve, lookup, checkpoint, journal };
  const settled = await verifyPrefix(trust);
  check(settled.size === recordings.length);
  const objects = new Map(recordings.map(object => [object.id, object]));
  check(objects.size === settled.size);
  const index = replay(unit, trueUnit, entitlements, exchange, treasury);
  for (const event of settled.values()) await index.apply(await checkedRecord(trust, event, objects));
  index.reconcile(checkpoint.record);
  const { count, tip } = checkpoint.record;
  const result = Object.freeze({ unit, trueUnit, operator, authority, checkpoint: checkpoint.binding.target, count, tip,
    byPurchase: index.byPurchase, byBuyer: index.byBuyer, plan: index.plan });
  traces.add(result);
  return result;
}

// Unbranded replay arithmetic for historical escrow audits. Only the
// signed-prefix verifier above can produce a trace used for admission.
export { replay as createIssuanceReplay };
