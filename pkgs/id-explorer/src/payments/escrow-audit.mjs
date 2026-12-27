// #32540. A checkpoint pins the complete journal prefix, including non-
// marketplace reservations sharing this pool. Replay the authority's signed
// postings separately from the hold lifecycle in the published graph legs.
import { graphId } from "./evidence.mjs";
import { checkedRecord, verifyPrefix } from "./issuance-trace.mjs";
import { commitment } from "./signing.mjs";
import { amountOf, identifier, publicKey, requireLedger } from "./stage.mjs";

const audits = new WeakSet();
export const isEscrowAudit = value => audits.has(value);
const check = ok => requireLedger(ok, "inconsistent-escrow-evidence");
const same = (a, b) => commitment("escrow-field", a) === commitment("escrow-field", b);
const actions = new Set(["hold", "release", "refund"]);
const reasons = new Set(["voluntary", "delivery", "confirmation", "timeout", "non-delivery", "expiry", "decision"]);
const min = (a, b) => a < b ? a : b;

function due(market, paid) {
  const { bps, flat } = market.fees;
  check(Number.isInteger(bps) && bps >= 0 && bps <= 10_000);
  return min(paid, amountOf(flat, true) + paid * BigInt(bps) / 10_000n);
}

function conditions(leg, result, operator) {
  const { market, escrow, currency_id } = result;
  if (!escrow) {
    check(!market && leg.order_id === undefined && leg.listing_id === undefined &&
      !/^escrow-[a-f0-9]{64}$/.test(leg.hold_id));
    return null;
  }
  const { order, listing, buyer, seller, amount, fee } = market;
  const { terms, agreement, expires, on_expiry, hold_id, evidence, reason, milestone } = escrow;
  check(graphId(terms) && graphId(order) && graphId(currency_id) && order === leg.order_id &&
    (listing === null || graphId(listing)) && listing === (leg.listing_id ?? null) &&
    agreement === commitment("escrow-agreement", { order, terms }) &&
    hold_id === "escrow-" + agreement.split(".").at(-1) && hold_id === leg.hold_id &&
    publicKey(buyer) && buyer === leg.from && publicKey(seller) && seller !== buyer &&
    leg.actor.mode === "direct" && leg.actor.signer === (leg.kind === "hold" ? buyer : operator) &&
    leg.to === (leg.kind === "refund" ? buyer : seller) &&
    Number.isSafeInteger(expires) && ["release", "refund"].includes(on_expiry) &&
    fee === String(due(market, amountOf(amount))));
  if (leg.kind === "hold") {
    check(leg.amount === amount && result.at < expires && [evidence, reason, milestone].every(x => x === null));
  } else {
    check(graphId(evidence) && reasons.has(reason) && identifier(milestone) &&
      (!["expiry", "non-delivery"].includes(reason) || evidence === agreement) &&
      (reason !== "expiry" || (leg.kind === on_expiry && result.at >= expires)) &&
      (reason !== "voluntary" && reason !== "non-delivery" || leg.kind === "refund") &&
      (!["confirmation", "delivery", "timeout"].includes(reason) || leg.kind === "release"));
  }
  return { terms, agreement, expires, on_expiry, currency_id,
    market: Object.freeze({ ...market, fees: Object.freeze({ ...market.fees }) }) };
}

function replay() {
  const rows = new Map(), byOrder = new Map();
  let pooled = 0n;
  function append({ record, result, id }) {
    const { legs, postings, tx_id, at, digest, operator } = record;
    const resolutions = legs.filter(leg => actions.has(leg.kind) ||
      (leg.kind === "conversion" && leg.hold_id !== undefined));
    if (result.escrow) check(legs.length === 1 && resolutions.length === 1 &&
      postings.length === (legs[0].kind === "release" ? 3 : 2));
    // Ignore unrelated available-balance entries, except the itemized fee
    // on an escrow release. Any other movement of held or pooled funds is
    // unexplained and invalidates the whole proof.
    const lines = postings.filter(line => actions.has(line.kind) || line.balance === "held" ||
      line.account === "escrow" || (line.kind === "conversion" && resolutions.some(x => x.kind === "conversion")) ||
      (result.escrow && line.kind === "fee"));
    for (const line of lines) {
      if (line.account !== "escrow") continue;
      check(line.balance === "held");
      pooled += BigInt(line.amount);
      check(pooled >= 0n);
    }
    let cursor = 0;
    function line(kind, account, amount, balance = "available") {
      const row = lines[cursor++];
      check(row?.kind === kind && row.account === account && row.amount === String(amount) && row.balance === balance);
    }
    for (const leg of resolutions) {
      const { kind, from, to, hold_id } = leg;
      const n = amountOf(leg.amount), fee = amountOf(leg.fee ?? "0", true);
      check(identifier(hold_id) && publicKey(from));
      const agreement = conditions(leg, result, operator);
      let row = rows.get(hold_id);
      if (kind === "hold") {
        check(!row && publicKey(to) && from !== to && !fee);
        line(kind, from, -n);
        const custodian = lines[cursor]?.account;
        check(custodian === "escrow" || (custodian === from && !agreement && !leg.purchase_id));
        line(kind, custodian, n, "held");
        const first = legs[0];
        const minted = legs.length === 2 && first.kind === "issuance" && first.from === "issuance" &&
          first.to === from && first.amount === leg.amount && custodian === "escrow";
        row = { hold_id, from, to, custodian, funding: tx_id, settlement: null, amount: leg.amount,
          order_id: leg.order_id ?? null, agreement: null, terms: null, ...agreement,
          remaining: n, released: 0n, refunded: 0n, converted: 0n, fee: 0n, chargeable: 0n,
          entries: [], minted, purchase: leg.purchase_id, issuance: leg.issuance, exchange: leg.exchange_id };
        if (agreement) {
          check(!byOrder.has(row.order_id));
          byOrder.set(row.order_id, row);
        }
        rows.set(hold_id, row);
      } else {
        check(row && row.from === from && row.remaining >= n &&
          row.agreement === (agreement?.agreement ?? null));
        if (agreement) {
          check(same(row.market, agreement.market) && row.currency_id === agreement.currency_id &&
            row.expires === agreement.expires && row.on_expiry === agreement.on_expiry);
          const { reason, milestone, evidence } = result.escrow;
          const previous = row.entries.at(-1);
          if (previous.reason === "decision") check(reason === "decision" && evidence === previous.evidence);
          if (row.entries.some(item => item.milestone === milestone)) {
            // A case may split one milestone into consecutive release
            // and refund postings, both referencing the same decision.
            check(previous.milestone === milestone && previous.kind === "release" &&
              previous.reason === "decision" && kind === "refund");
          }
        }
        if (kind === "release") {
          check(!row.purchase && to === row.to);
          row.released += n;
          if (agreement && result.escrow.reason !== "expiry") row.chargeable += n;
          const expected = agreement ? due(row.market, row.chargeable) - row.fee : 0n;
          check(fee === expected && fee <= n);
          row.fee += fee;
        } else if (kind === "refund") {
          check(!fee && (to === from || (to === "issuance" && row.minted)));
          row.refunded += n;
        } else {
          check(!agreement && !fee && row.purchase && row.purchase === leg.purchase_id &&
            row.issuance === leg.issuance && row.exchange === leg.exchange_id && to === "revoked" &&
            n === row.remaining && n === amountOf(row.amount));
          row.converted += n;
        }
        line(kind, row.custodian, -n, "held");
        line(kind, to, n - fee);
        if (kind === "release" && agreement) line("fee", "fees", fee);
        row.remaining -= n;
        if (!row.remaining) row.settlement = tx_id;
      }
      const { reason = null, evidence = null, milestone = null } = result.escrow ?? {};
      row.entries.push(Object.freeze({ kind, tx_id, at, digest, recording: id,
        amount: leg.amount, fee: String(fee), reason, evidence, milestone }));
    }
    check(cursor === lines.length);
  }

  function finish(checkpoint) {
    let open = 0, sum = 0n;
    for (const row of rows.values()) {
      check(row.remaining + row.released + row.refunded + row.converted === amountOf(row.amount));
      if (row.remaining && row.custodian === "escrow") {
        open++;
        sum += row.remaining;
      }
      row.state = row.remaining ? "open" : "closed";
      for (const key of ["remaining", "released", "refunded", "converted", "fee"]) row[key] = String(row[key]);
      for (const key of ["minted", "purchase", "issuance", "exchange", "chargeable"]) delete row[key];
      Object.freeze(row.entries);
      Object.freeze(row);
    }
    check(pooled === sum && checkpoint.record.escrow === String(sum));
    return { pooled: String(pooled), open, holds: Object.freeze([...rows.values()]),
      order: id => byOrder.get(id) ?? null, hold: id => rows.get(id) ?? null };
  }
  return { append, finish };
}

// As for #32556 the caller anchors the operator namespace and resolves
// signed graph files and receipts. This is a historical proof of one exact
// head. A service making a new spend must still check its live sequencer.
export async function escrowAudit(options) {
  const { unit, operator, authority, resolve, lookup } = options;
  check(identifier(unit) && publicKey(operator) && publicKey(authority) &&
    typeof resolve === "function" && typeof lookup === "function");
  const { checkpoint, journal, recordings } = structuredClone({
    checkpoint: options.checkpoint, journal: options.journal, recordings: options.recordings,
  });
  check(Array.isArray(journal) && Array.isArray(recordings));
  const trust = { unit, operator, authority, resolve, lookup, checkpoint, journal };
  const settled = await verifyPrefix(trust);
  const objects = new Map(recordings.map(object => [object.id, object]));
  check(settled.size === recordings.length && objects.size === settled.size);
  const ledger = replay();
  for (const event of settled.values()) ledger.append(await checkedRecord(trust, event, objects));
  const { tip, count } = checkpoint.record;
  const audit = Object.freeze({ unit, operator, authority, tip, count, checkpoint: checkpoint.binding.target,
    ...ledger.finish(checkpoint) });
  audits.add(audit);
  return audit;
}
