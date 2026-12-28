import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import { getGraphBlobRange } from "../../src/graph.mjs";
import { resolveName } from "../../src/graph-names.mjs";
import { NamespaceAuthority, operatorClaim } from "../../src/namespace-registry.mjs";
import { CurrencyLedger } from "../../src/payments/currency-ledger.mjs";
import { CurrencyRegistry } from "../../src/payments/currency-registry.mjs";
import { verifyProvisionalPolicy } from "../../src/payments/provisional-policy.mjs";
import { openRegisteredUnit, unitSettings } from "../../src/payments/registered-unit.mjs";
import { hex, sign } from "../../src/payments/signing.mjs";
import { catalogDb } from "../catalog-db.mjs";
import { makeD1Adapter, makeR2Mock, makeSuperWorldCtx } from "../e2e-teamwork/helpers/doubles.mjs";
import { signer } from "./conformance.mjs";

import { purchaseHost } from "../../src/payments/purchase-host.mjs";
import { createSteamMethod } from "../../src/payments/steam-method.mjs";

const unit = "credits-p", trueUnit = "credits", windowMs = 7 * 86_400_000;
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

export async function purchaseFixture(t, { amount = "30", trusted = [], windows = {}, commerce = () => false,
  journalFile } = {}) {
  const now = Date.now();
  const [owner, authority, buyer] = await Promise.all(Array.from({ length: 3 }, signer));
  const sqlite = new DatabaseSync(":memory:"), catalog = catalogDb(), journal = catalogDb(journalFile);
  t.after(() => { sqlite.close(); catalog.close(); journal.close(); });
  const names = new NamespaceAuthority(catalog), actors = new Map();
  const { genesis, proof } = await names.primary("u-" + owner.id);
  const namespace = genesis.id;
  const registry = new CurrencyRegistry(catalog, { namespace, operator: owner.id,
    platform: trueUnit, treasury: () => null });
  const pin = { namespace, owner: owner.id, provisional: unit, currency: trueUnit };
  const policyRecord = { ...pin, label: "Pending credits", currencyLabel: "Credits", transferable: false,
    windows: { steam: windowMs, ...windows }, trusted };
  const policy = await verifyProvisionalPolicy({ record: policyRecord,
    signature: await sign(owner.key, "provisional-policy", policyRecord) }, pin);
  const env = {
    CURRENCY_REGISTRY: registry, LEDGER_UNITS: {}, PROVISIONAL_UNITS: {},
    LEDGER_SIGNER: hex(await crypto.subtle.exportKey("pkcs8", authority.key)),
    LEDGER: { idFromName: name => name,
      get: name => ({ fetch: (url, init) => actors.get(name).fetch(new Request(url, init)) }) },
    GRAPH: graphDb(sqlite), GRAPH_BLOBS: makeR2Mock(),
    STORE: { idFromName: name => name,
      get: () => ({ fetch: (url, init) => operatorClaim(new Request(url, init), env, names) }) },
  };
  for (const name of [trueUnit, unit]) {
    const main = name === trueUnit;
    const record = { namespace, unit: name, issuer: owner.id, world: null, at: now,
      label: main ? policy.currencyLabel : policy.label, kind: main ? "platform" : "provisional",
      transferable: main, platform_functions: main, revocation: "operator", rate_type: "fixed",
      accepts: main ? [trueUnit] : [], provisional_policy: main ? null : policy.id };
    await registry.register({ record, signature: await sign(owner.key, "currency-registration", record),
      issuerSignature: null });
    env.LEDGER_UNITS[name] = unitSettings(registry, name, { authority: authority.id, operator_capability: "admin" });
    const { ctx, db } = makeSuperWorldCtx();
    t.after(() => db.close());
    ctx.id = name;
    ctx.storage.getAlarm = async () => 1;
    ctx.storage.setAlarm = async () => {};
    actors.set(name, new CurrencyLedger(ctx, env));
  }
  const ledger = await openRegisteredUnit(env, unit), currency = await openRegisteredUnit(env, trueUnit);
  async function object(id) {
    const row = sqlite.prepare("SELECT body FROM objects WHERE id=?").get(id);
    assert.ok(row);
    const { stream } = await getGraphBlobRange(env.GRAPH, env.GRAPH_BLOBS, id);
    return { id, file: JSON.parse(row.body), bytes: new Uint8Array(await new Response(stream).arrayBuffer()) };
  }
  async function resolve(name) {
    const binding = await resolveName(env.GRAPH, name, null, { check: (ok, why) => assert.ok(ok, why) });
    assert.equal(binding.namespaceId, namespace);
    assert.equal(binding.claimId, proof.id);
    const { bytes } = await object(binding.target);
    return { ...JSON.parse(new TextDecoder().decode(bytes)), binding };
  }
  // The only substituted service is the external publisher API. No
  // request leaves the fixture, including the authenticated return path.
  const state = { status: "Init", captures: 0, url: "https://store.steampowered.com/checkout/test/" };
  const product = { amount, price: "299", currency: "USD", minor_units: 2,
    itemId: 121, description: "Test credits" };
  const steamId = "76561198000001123", transid = "18446744073709551598";
  const steam = createSteamMethod({ storage: journal, appId: 212, publisherKey: "a".repeat(32),
    returnUrl: "https://example.test/purchases", catalog: sku => sku === "pack" && product,
    buyer: id => id === buyer.id && { steamId, ip: "192.0.2.43" },
    async fetch(url, init) {
      const transid = state.transid ?? "18446744073709551598";
      const endpoint = new URL(url);
      assert.equal(endpoint.origin, "https://partner.steam-api.com");
      const fields = new URLSearchParams(init.body ?? endpoint.search);
      const orderid = fields.get("orderid");
      const ok = params => Response.json({ response: { result: "OK", params } });
      switch (endpoint.pathname.split("/")[2]) {
        case "GetUserInfo": return ok({ currency: product.currency, status: "Active" });
        case "InitTxn":
          assert.equal(fields.get("amount[0]"), "299");
          state.orderid = orderid;
          return ok({ orderid, transid, steamurl: state.url });
        case "QueryTxn":
          await state.onQuery?.();
          if (state.queryError) throw Error("query unavailable");
          assert.equal(orderid, state.orderid);
          return ok({ orderid, transid, steamid: steamId, currency: product.currency, status: state.status,
            items: [{ itemid: product.itemId, qty: 1, amount: 275, vat: 24, itemstatus: state.status }] });
        case "GetReport":
          (state.since ??= []).push(fields.get("time"));
          if (state.reportError) throw Error("report unavailable");
          return ok({ count: 1, orders: [{ orderid: state.orderid, transid, time: state.report }] });
        case "FinalizeTxn":
          assert.equal(state.status, "Approved");
          state.status = "Succeeded";
          state.captures++;
          return ok({ orderid, transid });
        default: assert.fail("unexpected method call");
      }
    },
  });
  const hostOptions = () => ({ env, policy, methods: { steam },
    catalog: (method, sku) => method === "steam" && sku === "pack" && product,
    async sign(key, domain, record) {
      assert.equal(key, owner.id);
      return sign(owner.key, domain, record);
    },
    object, resolve, commerce, entitlements: row => state.entitlements?.(row) ?? [] });
  const restart = () => {
    const host = purchaseHost(journal, hostOptions());
    env.PROVISIONAL_UNITS[unit] = host.projection;
    return host;
  };
  const host = restart();
  async function begin() {
    const record = host.service.quote({ buyer: buyer.id, method: "steam", sku: "pack",
      idempotency_key: "first", valid_until: Date.now() + 300_000 });
    return host.service.start({ record, signature: await sign(buyer.key, "purchase-intent", record) });
  }
  return { state, host, hostOptions, restart, begin, steam, buyer, owner, ledger, currency, journal, object,
    authority, steamId, transid, windowMs, env, actors, names, policy, registry, catalog, resolve };
}
