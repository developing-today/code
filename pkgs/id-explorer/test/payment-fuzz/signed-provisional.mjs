// #32971. Drive the hosted checkout with the existing isolated provider
// double. Exchange and return decisions consume the actual signed trace.
import { AppBindings } from "../../src/payments/app-bindings.mjs";
import { ExchangeDecision } from "../../src/payments/exchange-decision.mjs";
import { ExchangeSettlement } from "../../src/payments/exchange.mjs";
import { authorizeOwnerExchange } from "../../src/payments/owner-exchange.mjs";
import { commitment, sign } from "../../src/payments/signing.mjs";
import { proposal, signer } from "../payments/conformance.mjs";

export const app = commitment("simulation", "merchant");
const world = commitment("simulation", "world"), path = ["gear"];

async function charge({ env, actors, owner, buyer, ledger, policy }, shop, amount) {
  const { unit } = ledger;
  const registry = new AppBindings(actors.get(unit).storage, {
    operator: owner.id, publisher: ns => ns === policy.namespace ? owner.id : null });
  const record = { action: "bind", app, namespace: policy.namespace, world, path,
    publisher: owner.id, key: shop.id, version: 1, custody: "self-hosted", previous: null, at: Date.now() };
  await registry.commit({ record, signature: await sign(owner.key, "app-binding", record) });
  env.APP_BINDINGS = registry;
  const grant = { issuer: buyer.id, delegate: app, unit, id: "spend", parent: null, app, world, path,
    kinds: ["charge"], depth: 0, per_tx: amount, total: amount, valid_until: Date.now() + 300_000 };
  const chain = [{ grant, signature: await sign(buyer.key, "grant", grant) }];
  const result = [];
  for (const purpose of ["compute", "gear"]) {
    const op = { kind: "charge", purpose, from: buyer.id, to: shop.id, amount, fee: "0", path,
      actor: { mode: "delegated", principal: buyer.id, signer: shop.id,
        capability_id: grant.id, chain_hash: commitment("chain", chain) } };
    const tx = await ledger.submit(await proposal(unit, purpose, [op], [shop], { chains: [chain] }));
    result.push(tx.status === "failed" && tx.reason === "provisional-not-accepted" ? "denied" : tx.status);
  }
  return result;
}

async function settlement(f, order) {
  const { env, actors, owner, buyer, authority, journal } = f;
  const coordinator = await signer();
  const decisions = new ExchangeDecision(journal, { authority: coordinator.id,
    sign: (domain, body) => sign(coordinator.key, domain, body),
    unitAuthority: name => actors.has(name) ? authority.id : null });
  env.EXCHANGE = { authority: coordinator.id, decisions };
  const exchange = new ExchangeSettlement({ decisions, authority: coordinator.id,
    ledger: name => actors.get(name),
    sign(key, domain, body) {
      if (key !== owner.id && key !== buyer.id) throw Error("unknown exchange signer");
      return sign(key === owner.id ? owner.key : buyer.key, domain, body);
    } });
  const decision = await exchange.settle(order);
  const replay = await exchange.settle(order);
  return [decision.record.action, decisions.complete(order.id) &&
    replay.signature === decision.signature ? "complete" : "missing"];
}

export async function provisional(input, f, reopen, advance) {
  const { owner, buyer, ledger, currency, registry, policy, state, windowMs } = f;
  const shop = await signer();
  const { purchase_id } = await f.begin();
  state.status = "Approved";
  const paid = await f.host.service.returned(purchase_id, buyer.id);
  const journal = [paid.status], { unit } = ledger;
  const converting = input.scenario === "convert";
  if (!converting) journal.push(...await charge(f, shop, input.delta));

  await reopen(unit);
  const host = f.restart(), { trace } = await host.history();
  const issued = trace.byPurchase(purchase_id);
  host.projection.trace = trace;
  advance(issued.at + windowMs - 1);
  const amount = converting ? input.amount : String(BigInt(input.amount) - BigInt(input.delta));
  const record = { desk: currency.unit, issuer: owner.id, buyer: buyer.id, offer: null,
    idempotency_key: "convert", give: { unit: currency.unit, amount, funding: "issuance" },
    take: { unit, amount }, purchase_id, issuance: issued.recording, policy_id: policy.id,
    valid_until: Date.now() + 300_000 };
  const exchange = { record, issuerSignature: await sign(owner.key, "currency-exchange", record),
    buyerSignature: await sign(buyer.key, "currency-exchange", record) };
  const admit = () => authorizeOwnerExchange(exchange, { registry, policy, trace });
  try { await admit(); journal.push("accepted"); }
  catch (error) {
    if (error.message !== "bad-owner-exchange") throw error;
    journal.push("early");
  }
  if (converting) {
    advance(issued.at + windowMs);
    journal.push(...await settlement(f, await admit()));
  } else {
    state.status = "Chargedback";
    const returned = await host.service.refresh(purchase_id);
    await reopen(unit);
    const replay = await f.restart().service.refresh(purchase_id);
    journal.push(returned.status, returned.reversal_tx_id === replay.reversal_tx_id ? replay.status : "missing");
  }
  const balances = await Promise.all([[ledger, buyer.id], [ledger, shop.id], [ledger, "revoked"],
    [currency, buyer.id], [ledger, "escrow"], [currency, "escrow"]]
    .map(async ([book, id]) => {
      const account = await book.account(id);
      return id === "escrow" ? account.held : account.available;
    }));
  return { balances, counters: [], journal };
}
