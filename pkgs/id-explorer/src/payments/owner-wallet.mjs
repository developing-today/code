// #32556. A separate, explicit holder exchange after hosted issuance.
// No timer converts balances. A wake may finish only an admitted order.
import { graphId } from "./evidence.mjs";
import { ExchangeSettlement } from "./exchange.mjs";
import { authorizeOwnerExchange } from "./owner-exchange.mjs";
import { ownerHoldIntent } from "./owner-wallet-intent.mjs";
import { provisionalWindow } from "./provisional-policy.mjs";
import { commitment, verifies } from "./signing.mjs";
import { publicKey, requireLedger } from "./stage.mjs";

const check = ok => requireLedger(ok, "owner-exchange-unavailable");
const orderId = record => commitment("currency-exchange", record);

export function ownerWallet(storage, host, options, { ledger, approve, lifetime }) {
  const { env, policy, sign, now = Date.now } = options;
  const { service } = host, registry = env.CURRENCY_REGISTRY;
  const { authority, decisions } = env.EXCHANGE;
  check(publicKey(authority) && typeof ledger === "function" && typeof approve === "function" &&
    Number.isSafeInteger(lifetime) && lifetime > 0 &&
    (typeof host.ownerOrder === "function" || typeof options.exchange === "function"));
  const sql = (query, ...args) => storage.sql.exec(query, ...args).toArray();
  sql(`CREATE TABLE IF NOT EXISTS wallet_exchanges(
    purchase TEXT PRIMARY KEY, buyer TEXT NOT NULL, order_id TEXT UNIQUE NOT NULL, terms TEXT NOT NULL,
    state TEXT NOT NULL, attempts INTEGER NOT NULL DEFAULT 0)`);
  sql("CREATE INDEX IF NOT EXISTS wallet_recovery ON wallet_exchanges(state,attempts)");
  const active = new Map();
  async function serial(purchase, fn) {
    check(graphId(purchase));
    const run = (active.get(purchase) ?? Promise.resolve()).then(fn, fn);
    active.set(purchase, run);
    try { return await run; }
    finally { if (active.get(purchase) === run) active.delete(purchase); }
  }
  function row(purchase) {
    const saved = sql("SELECT * FROM wallet_exchanges WHERE purchase=?", purchase)[0];
    if (!saved) return null;
    const record = JSON.parse(saved.terms);
    check(orderId(record) === saved.order_id && record.purchase_id === purchase && record.buyer === saved.buyer &&
      record.policy_id === policy.id && record.issuer === policy.owner && record.give.unit === policy.currency &&
      record.take.unit === policy.provisional);
    return { ...saved, record };
  }
  function display({ record, state, order_id }) {
    return { state, order_id, record, currencyLabel: policy.currencyLabel };
  }
  function live(purchase, buyer, current) {
    check(current() === true && buyer !== policy.owner && service.status(purchase, buyer)?.status === "issued" &&
      service.exchangeable(purchase) && env.EXCHANGE?.decisions === decisions && env.EXCHANGE.authority === authority &&
      registry.resolve(policy.currency)?.label === policy.currencyLabel &&
      registry.resolve(policy.provisional)?.provisional_policy === policy.id);
  }

  function review(purchase, buyer, current) {
    return serial(purchase, async () => {
      const prior = row(purchase);
      check(current() === true && (!prior || prior.buyer === buyer));
      if (prior?.state === "settling") return display(prior);
      if (prior?.state === "released" &&
          (await service.review(purchase, buyer)).amount === prior.record.take.amount) return display(prior);
      live(purchase, buyer, current);
      const { trace } = await host.history();
      const source = trace.byPurchase(purchase);
      live(purchase, buyer, current);
      check(source?.buyer === buyer && source.policy_id === policy.id &&
        source.tx_id === service.status(purchase, buyer).tx_id);
      const at = now();
      const balance = trace.plan(purchase).balances.find(item => item.account === buyer);
      if (!balance && prior?.state === "released") return display(prior);
      if (!balance || !provisionalWindow(policy, source.method, source.at, at).exchangeable)
        return { state: "unavailable" };
      if (prior?.state === "offered" && prior.record.valid_until > at &&
          prior.record.issuance === source.recording && prior.record.take.amount === balance.amount)
        return display(prior);
      const valid_until = at + lifetime;
      check(Number.isSafeInteger(valid_until) && valid_until <= 8_640_000_000_000_000);
      const token = commitment("wallet-exchange", { purchase, valid_until, previous: prior?.order_id ?? null });
      const record = { desk: policy.currency, issuer: policy.owner, buyer, offer: null,
        idempotency_key: "owner-" + token.slice(-64), valid_until,
        give: { unit: policy.currency, amount: balance.amount, funding: "issuance" },
        take: { unit: policy.provisional, amount: balance.amount }, purchase_id: purchase,
        issuance: source.recording, policy_id: policy.id };
      sql(`INSERT INTO wallet_exchanges(purchase,buyer,order_id,terms,state) VALUES(?,?,?,?,'offered')
        ON CONFLICT(purchase) DO UPDATE SET order_id=excluded.order_id,terms=excluded.terms,
        state='offered',attempts=0 WHERE state IN ('offered','refunded','released')`,
        purchase, buyer, orderId(record), JSON.stringify(record));
      return display(row(purchase));
    });
  }

  function settlement(holder) {
    return new ExchangeSettlement({ decisions, authority, ledger,
      sign(key, domain, intent) {
        check(domain === "intent");
        if (key === policy.owner) return sign(key, domain, intent);
        check(holder && key === holder.buyer && holder.current() === true &&
          commitment("intent", intent) === commitment("intent", ownerHoldIntent(holder.record)));
        return holder.signature;
      } });
  }
  function complete(saved, decision) {
    const { order_id } = saved;
    check(decisions.complete(order_id) && decisions.decision(order_id)?.signature === decision.signature &&
      decision.record.order === order_id && decision.record.authority === authority);
    const state = decision.record.action === "release" ? "released" : "refunded";
    check(sql("UPDATE wallet_exchanges SET state=? WHERE order_id=? AND state='settling' RETURNING order_id",
      state, order_id).length === 1);
    return display({ ...saved, state });
  }

  function accept(input, buyer, current) {
    check(input && Object.keys(input).length === 4 && graphId(input.order_id));
    const { purchase_id, order_id, buyerSignature, holdSignature } = input;
    return serial(purchase_id, async () => {
      const saved = row(purchase_id);
      check(saved?.buyer === buyer && saved.order_id === order_id && current() === true);
      const { record } = saved;
      check(await verifies(buyer, buyerSignature, "currency-exchange", record) &&
        await verifies(buyer, holdSignature, "intent", ownerHoldIntent(record)) && current() === true);
      if (saved.state !== "offered") return display(saved);
      live(purchase_id, buyer, current);
      check(now() < record.valid_until);
      // A marketplace payment may have moved this purchase since
      // review. Never ask the owner to approve a stale amount. Replay
      // again after owner approval before admitting the reservation.
      const { trace: quoted } = await host.history();
      check(quoted.byPurchase(purchase_id)?.recording === record.issuance &&
        quoted.plan(purchase_id).balances.find(item => item.account === buyer)?.amount === record.take.amount &&
        now() < record.valid_until);
      live(purchase_id, buyer, current);
      const issuerSignature = await approve(structuredClone(record), buyerSignature);
      live(purchase_id, buyer, current);
      const signed = { record, issuerSignature, buyerSignature };
      let order;
      if (host.ownerOrder) order = await host.ownerOrder(signed);
      else {
        // Hosts with an independent conversion verifier still admit
        // against the very same authenticated prefix and live tip.
        const { trace } = await host.history();
        order = await authorizeOwnerExchange(signed, { registry, policy, trace, now });
        host.projection.trace = trace;
      }
      live(purchase_id, buyer, current);
      check(order.id === order_id);
      await decisions.begin(order);
      live(purchase_id, buyer, current);
      check(sql("UPDATE wallet_exchanges SET state='settling' WHERE order_id=? AND state='offered' RETURNING order_id",
        order_id).length === 1);
      const exchange = settlement({ buyer, current, record, signature: holdSignature });
      return complete(saved, await exchange.settle(order));
    });
  }

  async function recover() {
    const pending = sql("SELECT purchase FROM wallet_exchanges WHERE state='settling' ORDER BY attempts,rowid LIMIT 1")[0];
    if (!pending) return;
    return serial(pending.purchase, async () => {
      const saved = row(pending.purchase);
      if (saved?.state !== "settling") return;
      const { order_id } = saved;
      sql("UPDATE wallet_exchanges SET attempts=attempts+1 WHERE order_id=?", order_id);
      // A lost decision acknowledgement must never switch release to
      // refund. Without a winning decision only an unwind is permitted.
      check(env.EXCHANGE?.decisions === decisions && env.EXCHANGE.authority === authority);
      const decision = decisions.decision(order_id) ?? await decisions.decide(order_id, [], "refund");
      const exchange = settlement();
      await exchange.apply(order_id, policy.currency, "give");
      await exchange.apply(order_id, policy.provisional, "take");
      complete(saved, decision);
    });
  }
  return { review, accept, recover };
}
