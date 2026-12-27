import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import test from "node:test";
import { getGraphBlobRange } from "../src/graph.mjs";
import { resolveName } from "../src/graph-names.mjs";
import { NamespaceAuthority, operatorClaim } from "../src/namespace-registry.mjs";
import { AppBindings } from "../src/payments/app-bindings.mjs";
import { CurrencyLedger } from "../src/payments/currency-ledger.mjs";
import { entitlementRevocation, entitlementRevoked, verifyEntitlementRevocation }
  from "../src/payments/entitlement-revocations.mjs";
import { issuanceTrace } from "../src/payments/issuance-trace.mjs";
import { cloudflareLedger } from "../src/payments/ledger-core.mjs";
import { verifyProvisionalPolicy } from "../src/payments/provisional-policy.mjs";
import { reversalOps } from "../src/payments/provisional-reversal.mjs";
import { commitment, hex, sign } from "../src/payments/signing.mjs";
import { catalogDb } from "./catalog-db.mjs";
import { makeD1Adapter, makeR2Mock, makeSuperWorldCtx } from "./e2e-teamwork/helpers/doubles.mjs";
import { proposal, signer } from "./payments/conformance.mjs";

const unit = "credits-p", trueUnit = "credits", windowMs = 7 * 86_400_000;
const id = value => commitment("cascade-fixture", value);
const app = id("shop"), world = id("world"), namespace = id("owner"), path = ["shop"];
const purchase_id = id("purchase"), entitlement_id = id("gear");

// Repeated D1 positional parameters (?1) are named parameters in node:sqlite.
function graphDb(sqlite) {
  const d1 = makeD1Adapter(sqlite);
  return { ...d1, prepare(sql) {
    const order = [];
    const plain = sql.replace(/\?(\d+)/g, (_, n) => { order.push(Number(n) - 1); return "?"; });
    if (!order.length) return d1.prepare(sql);
    return { bind: (...args) => d1.prepare(plain).bind(...order.map(i => args[i])) };
  } };
}

async function fixture(t) {
  let now = Date.now();
  t.mock.method(Date, "now", () => now);
  const [owner, authority, buyer, publisher, shop] = await Promise.all(Array.from({ length: 5 }, signer));
  const pin = { namespace, owner: owner.id, provisional: unit, currency: trueUnit };
  const record = { ...pin, label: "Pending credits", currencyLabel: "Credits", transferable: false,
    windows: { steam: windowMs }, trusted: [{ app, purposes: ["gear"] }] };
  const policy = await verifyProvisionalPolicy({ record,
    signature: await sign(owner.key, "provisional-policy", record) }, pin);
  const service = { policy,
    confirmed: op => op.purchase_id === purchase_id && op.to === buyer.id && op.amount === "30",
    commerce: op => op.kind === "charge" && op.from === buyer.id && op.purpose === "gear",
    reversed: purchase => purchase === purchase_id };
  const config = { issuer: owner.id, operator: owner.id, operator_capability: "admin",
    authority: authority.id, require_app_bindings: true, revocation: "operator" };
  const sqlite = new DatabaseSync(":memory:"), catalog = catalogDb();
  t.after(() => { sqlite.close(); catalog.close(); });
  const names = new NamespaceAuthority(catalog), actors = new Map();
  const env = {
    LEDGER_UNITS: {
      [unit]: { ...config, transferable: false, provisional_policy: policy.id, fees: { bps: 0, flat: "1" } },
      [trueUnit]: { ...config, transferable: true },
    },
    LEDGER_SIGNER: hex(await crypto.subtle.exportKey("pkcs8", authority.key)),
    PROVISIONAL_UNITS: { [unit]: service },
    LEDGER: { idFromName: name => name,
      get: name => ({ fetch: (url, init) => actors.get(name).fetch(new Request(url, init)) }) },
    GRAPH: graphDb(sqlite), GRAPH_BLOBS: makeR2Mock(),
    STORE: { idFromName: name => name,
      get: () => ({ fetch: (url, init) => operatorClaim(new Request(url, init), env, names) }) },
  };
  for (const name of [unit, trueUnit]) {
    const { ctx, db } = makeSuperWorldCtx();
    t.after(() => db.close());
    ctx.id = name;
    ctx.storage.getAlarm = async () => 1;
    ctx.storage.setAlarm = async () => {};
    actors.set(name, new CurrencyLedger(ctx, env));
  }
  const actor = actors.get(unit);
  env.APP_BINDINGS = new AppBindings(actor.storage, {
    operator: owner.id, publisher: ns => ns === namespace ? publisher.id : null });
  const binding = { action: "bind", app, namespace, world, path, publisher: publisher.id,
    key: shop.id, version: 1, custody: "self-hosted", previous: null, at: now };
  await env.APP_BINDINGS.commit({ record: binding, signature: await sign(publisher.key, "app-binding", binding) });

  const ledger = cloudflareLedger(env, unit), currency = cloudflareLedger(env, trueUnit);
  const issue = { kind: "issuance", from: "issuance", to: buyer.id, amount: "17",
    actor: { mode: "direct", principal: owner.id, signer: owner.id } };
  const minted = await currency.submit(await proposal(trueUnit, "mint", [issue], [owner]));
  assert.equal(minted.status, "settled");
  const untouched = await currency.log(0, 100);
  const purchase = { ...issue, kind: "purchase-issuance", purchase_id, amount: "30",
    method: "steam", policy_id: policy.id };
  const issued = await ledger.submit(await proposal(unit, "buy", [purchase], [owner]));
  assert.equal(issued.status, "settled");
  const grant = { issuer: buyer.id, delegate: app, unit, id: "spend", parent: null, app, world, path,
    kinds: ["charge"], depth: 0, per_tx: "20", total: "20", valid_until: now + 300_000 };
  const chain = [{ grant, signature: await sign(buyer.key, "grant", grant) }];
  const charge = { kind: "charge", purpose: "gear", from: buyer.id, to: shop.id, amount: "10", fee: "1", path,
    actor: { mode: "delegated", principal: buyer.id, signer: shop.id,
      capability_id: grant.id, chain_hash: commitment("chain", chain) } };
  let sale;
  async function spend() {
    now++;
    sale = await ledger.submit(await proposal(unit, "gear", [charge], [shop], { chains: [chain] }));
    assert.equal(sale.status, "settled");
    return sale;
  }

  // Read back both inline and R2-backed objects, including earlier anchors.
  async function object(id) {
    const row = sqlite.prepare("SELECT body FROM objects WHERE id=?").get(id);
    assert.ok(row);
    const { stream } = await getGraphBlobRange(env.GRAPH, env.GRAPH_BLOBS, id);
    return { id, file: JSON.parse(row.body), bytes: new Uint8Array(await new Response(stream).arrayBuffer()) };
  }
  async function resolve(name) {
    const binding = await resolveName(env.GRAPH, name, null, { check: (ok, why) => assert.ok(ok, why) });
    const { bytes } = await object(binding.target);
    return { ...JSON.parse(new TextDecoder().decode(bytes)), binding };
  }
  async function trace() {
    const checkpoint = await ledger.checkpoint(), journal = await ledger.log(0, 100);
    const recordings = [];
    for (const { record } of journal) {
      if (record.state !== "settled") continue;
      const proof = await ledger.verify(record.tx_id);
      recordings.push(await object(proof.recording));
    }
    const index = await issuanceTrace({ unit, trueUnit, authority: authority.id, operator: owner.id,
      checkpoint, journal, recordings, resolve, lookup: (name, tx) => cloudflareLedger(env, name).verify(tx),
      // The merchant supplies the entitlement for the signed sale. No app
      // request can nominate an arbitrary entitlement for withdrawal.
      entitlements: async ({ tx_id }) => tx_id === sale?.tx_id && !await entitlementRevoked(actor, entitlement_id)
        ? [entitlement_id] : [] });
    assert.deepEqual({ count: index.count, tip: index.tip }, { ...actor.tip() });
    assert.equal(index.checkpoint, checkpoint.binding.target);
    assert.equal(index.byPurchase(purchase_id).tx_id, issued.tx_id);
    service.trace = index;
    return index;
  }
  function reverse(nonce) {
    return proposal(unit, nonce, reversalOps(service.trace, purchase_id, actor.policy), [owner]);
  }
  async function checkBalances(reversed) {
    for (const [account, before, after] of [[buyer.id, "20", "0"], [shop.id, "9", "0"], ["fees", "1", "0"],
      ["revoked", "0", "30"], ["escrow", "0", "0"], ["issuance", "-30", "-30"]]) {
      const row = await ledger.account(account);
      assert.equal(row.available, reversed ? after : before, account);
      assert.equal(row.held, "0");
    }
    assert.equal((await currency.account(buyer.id)).available, "17");
    assert.deepEqual(await currency.log(0, 100), untouched);
    assert.equal(await entitlementRevoked(actor, entitlement_id), reversed);
  }
  return { ledger, actor, buyer, shop, authority, spend, trace, reverse, checkBalances,
    expire: () => { now = issued.at + windowMs; } };
}

test("oracle: chargeback follows signed issuance through the buyer, app, fee and entitlement", async t => {
  const { ledger, actor, buyer, shop, authority, spend, trace, reverse, checkBalances } = await fixture(t);
  const first = await trace();
  const stale = await reverse("old-head");
  const sale = await spend();
  const rejected = await ledger.submit(stale);
  assert.equal(rejected.status, "failed");
  assert.equal(rejected.reason, "bad-reversal-trace");
  assert.deepEqual(rejected.outputs, []);
  await checkBalances(false);

  const index = await trace();
  assert.notEqual(first.tip, index.tip);
  const plan = index.plan(purchase_id), issuance = first.byPurchase(purchase_id).recording;
  assert.equal(plan.issuance, issuance);
  assert.deepEqual(Object.fromEntries(plan.balances.map(line => [line.account, line.amount])),
    { [buyer.id]: "20", [shop.id]: "9", fees: "1" });
  const recording = (await ledger.verify(sale.tx_id)).recording;
  assert.deepEqual(plan.entitlements, [{ id: entitlement_id, recording, issuance, purchase_id }]);
  const submitted = await reverse("reverse");
  const reversal = await ledger.submit(submitted);
  assert.equal(reversal.status, "settled");
  const head = actor.tip();
  assert.deepEqual(await ledger.submit(submitted), reversal);
  assert.deepEqual(actor.tip(), head);
  await checkBalances(true);

  const graph = await entitlementRevocation(actor, entitlement_id);
  const expected = { unit, authority: authority.id, entitlement_id, purchase_id, recording, issuance,
    tx_id: reversal.tx_id, digest: (await ledger.verify(reversal.tx_id)).digest };
  const evidence = await verifyEntitlementRevocation(graph, expected);
  assert.equal(evidence.kind, "entitlement-revocation");
  assert.equal(evidence.at, reversal.at);
  const corrupted = structuredClone(graph);
  corrupted.bytes[0] ^= 1;
  await assert.rejects(verifyEntitlementRevocation(corrupted, expected));

  // Verify the new checkpoint and all prior signed settlements again.
  const final = (await trace()).plan(purchase_id);
  assert.equal(final.revoked, "30");
  assert.equal(final.exchanged, "0");
  assert.deepEqual(final.balances, []);
  assert.deepEqual(final.entitlements, []);
  assert.throws(() => reverse("extra"));
});

test("oracle: a fresh signed reversal at the method deadline leaves the charge and entitlement intact", async t => {
  const { ledger, actor, spend, trace, reverse, checkBalances, expire } = await fixture(t);
  await spend();
  await trace();
  expire();
  const denied = await ledger.submit(await reverse("too-late"));
  assert.equal(denied.status, "failed");
  assert.equal(denied.reason, "bad-reversal-trace");
  assert.deepEqual(denied.outputs, []);
  assert.equal(await entitlementRevocation(actor, entitlement_id), null);
  await checkBalances(false);
});
