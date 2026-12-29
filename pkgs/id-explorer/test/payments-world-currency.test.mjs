import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import test from "node:test";
import { getGraphBlobRange, graphResponse } from "../src/graph.mjs";
import { resolveName } from "../src/graph-names.mjs";
import { NamespaceAuthority, operatorClaim } from "../src/namespace-registry.mjs";
import { AppBindings } from "../src/payments/app-bindings.mjs";
import { boundApp, shopPayment } from "../src/payments/app-policy.mjs";
import { paymentAuthority, paymentTokenHash } from "../src/payments/authority.mjs";
import { CurrencyLedger } from "../src/payments/currency-ledger.mjs";
import { createCurrencyLibrary } from "../src/payments/currency-library.mjs";
import { CurrencyRegistry } from "../src/payments/currency-registry.mjs";
import { publishCurrency } from "../src/payments/publish-currency.mjs";
import { readCurrency, readCurrencySupply, readPaymentCurrency } from "../src/payments/read-currency.mjs";
import { circulation, openRegisteredUnit, unitSettings } from "../src/payments/registered-unit.mjs";
import { commitment, hex, sign, verifies } from "../src/payments/signing.mjs";
import { catalogDb } from "./catalog-db.mjs";
import { makeD1Adapter, makeR2Mock, makeSuperWorldCtx } from "./e2e-teamwork/helpers/doubles.mjs";
import { proposal, signer } from "./payments/conformance.mjs";

const platform = "platform-credit", unit = "world-credit";
const id = value => commitment("world-test", value);
const world = id("world"), app = id("app"), path = ["shop"];
const direct = who => ({ mode: "direct", principal: who.id, signer: who.id });
const chain = async (who, grant) => [{ grant, signature: await sign(who.key, "grant", grant) }];
const denied = /Currency request denied/;
const move = (idempotency_key, amount) => ({ unit, amount, idempotency_key, valid_until: Date.now() + 120_000 });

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
  const [operator, treasury, authority, library, buyer, shop] = await Promise.all(Array.from({ length: 6 }, signer));
  const sqlite = new DatabaseSync(":memory:"), catalog = catalogDb();
  t.after(() => { sqlite.close(); catalog.close(); });
  const names = new NamespaceAuthority(catalog);
  const primary = await names.primary("u-" + operator.id);
  const namespace = primary.genesis.id;
  const publisher = (await names.primary("u-" + treasury.id)).genesis.id;
  let controller = treasury.id;
  const registry = new CurrencyRegistry(catalog, { platform, namespace, operator: operator.id,
    treasury: key => key === world ? controller : null });

  async function register(name, issuer, label) {
    const local = name === unit;
    const record = { namespace, unit: name, label, issuer: issuer.id, at: Date.now(),
      kind: local ? "world" : "platform", world: local ? world : null, transferable: true,
      platform_functions: !local, revocation: local ? "none" : "operator", rate_type: "fixed",
      accepts: local ? [unit, platform] : [platform], provisional_policy: null };
    return registry.register({ record, signature: await sign(operator.key, "currency-registration", record),
      issuerSignature: local ? await sign(issuer.key, "currency-issuer", record) : null });
  }
  const root = await register(platform, operator, "Platform credits");
  const record = await register(unit, treasury, "World credits");
  async function control(action, who) {
    const record = { namespace, unit, action, previous: registry.head(unit).head,
      rationale: action + "-reason", at: Date.now() };
    return registry.control({ record, signature: await sign(who.key, "currency-control", record) });
  }
  const settings = { authority: authority.id, operator_capability: "admin", library: library.id,
    require_app_bindings: true };
  const actors = new Map(), tokens = new Map();
  const env = {
    CURRENCY_REGISTRY: registry,
    LEDGER_UNITS: { [unit]: unitSettings(registry, unit, { ...settings, issuance_capability: "mint-world" }),
      [platform]: unitSettings(registry, platform, settings) },
    LEDGER_SIGNER: hex(await crypto.subtle.exportKey("pkcs8", authority.key)),
    LEDGER: { idFromName: name => name,
      get: name => ({ fetch: (url, init) => actors.get(name).fetch(new Request(url, init)) }) },
    PAYMENT_CALLERS: {}, GRAPH: graphDb(sqlite), GRAPH_BLOBS: makeR2Mock(),
    STORE: { idFromName: name => name,
      get: () => ({ fetch: (url, init) => operatorClaim(new Request(url, init), env, names) }) },
  };
  const expires = Date.now() + 300_000;
  for (const name of [unit, platform]) {
    const { ctx, db } = makeSuperWorldCtx();
    t.after(() => db.close());
    ctx.id = name;
    ctx.storage.getAlarm = async () => 1;
    ctx.storage.setAlarm = async () => {};
    actors.set(name, new CurrencyLedger(ctx, env));
    for (const who of [operator, treasury, buyer, shop]) {
      const token = "idp_" + hex(crypto.getRandomValues(new Uint8Array(32)));
      const scopes = ["account", "submit"];
      const access = who === operator ? { role: "admin" } :
        who === treasury ? { role: "admin", capability_id: "mint-world" } : { role: "library",
          chain: await chain(who, { unit: name, id: "access", issuer: who.id, delegate: library.id,
            parent: null, path: ["payments"], kinds: scopes, depth: 0, valid_until: expires }) };
      tokens.set(name + who.id, token);
      env.PAYMENT_CALLERS[await paymentTokenHash(token)] =
        { ...access, unit: name, account: who.id, scopes, expires, revoked: false };
    }
  }
  const actor = actors.get(unit);
  env.APP_BINDINGS = new AppBindings(actor.storage, {
    operator: operator.id, publisher: ns => ns === publisher ? treasury.id : null });
  const binding = { action: "bind", app, world, namespace: publisher, path, publisher: treasury.id,
    key: shop.id, version: 1, custody: "self-hosted", previous: null, at: Date.now() };
  await env.APP_BINDINGS.commit({ record: binding, signature: await sign(treasury.key, "app-binding", binding) });
  const ledger = await openRegisteredUnit(env, unit);
  const main = await openRegisteredUnit(env, platform);
  const scope = (kind, who, name) => chain(who, { issuer: who.id, delegate: app, unit: name, id: "shop-" + kind,
    parent: null, app, world, path, kinds: [kind], depth: 0, per_tx: "10", total: "10", valid_until: expires });
  const spend = await scope("charge", buyer, unit), award = await scope("grant", treasury, platform);
  const { app: api, wallet } = createCurrencyLibrary({
    env, user: () => buyer.id, app: () => boundApp(env.APP_BINDINGS, app), policy: name => env.LEDGER_UNITS[name],
    capability: ({ kind }) => kind === "charge" ? spend : award,
    token: ({ unit, account }) => tokens.get(unit + account),
    signApp: (_, key, domain, body) => {
      assert.equal(key, shop.id);
      return sign(shop.key, domain, body);
    },
  });
  function request(name, who, body, tokenUnit = name) {
    const token = tokens.get(tokenUnit + who.id);
    return paymentAuthority(new Request("https://test.invalid/payments/" + name + (body ? "/submit" : "/account"), {
      method: body ? "POST" : "GET", headers: { authorization: "Bearer " + token, "content-type": "application/json" },
      body: body ? JSON.stringify(body) : undefined,
    }), env);
  }
  const issue = (name, nonce, who, to, amount) => proposal(name, nonce,
    [{ kind: "issuance", from: "issuance", to: to.id, amount, actor: direct(who) }], [who]);
  async function mint(name, who, to, amount) {
    const response = await request(name, who, await issue(name, "mint", who, to, amount));
    assert.equal(response.status, 200);
    const { signature, ops, ...receipt } = await response.json();
    assert.equal(receipt.status, "settled", receipt.reason);
    assert.ok(await verifies(authority.id, signature, "outputs", receipt));
    assert.equal(receipt.currency_id, registry.head(name).id);
    assert.equal(receipt.registry_head, registry.head(name).head);
    return receipt;
  }
  async function resolve(name) {
    const binding = await resolveName(env.GRAPH, name, null, { check: (ok, why) => assert.ok(ok, why) });
    assert.equal(binding.namespaceId, namespace);
    assert.equal(binding.claimId, primary.proof.id);
    const { stream } = await getGraphBlobRange(env.GRAPH, env.GRAPH_BLOBS, binding.target);
    return { ...await new Response(stream).json(), binding };
  }
  return { env, root, record, registry, control, ledger, main, actor, buyer, operator, treasury, shop,
    catalog, home: primary.claim.event.home,
    api, request, issue, mint, resolve, balance: name => wallet.balance.readOwn({ unit: name }),
    replaceTreasury: () => { controller = null; } };
}

async function refused(response, reason) {
  assert.equal(response.status, 200);
  const failure = await response.json();
  assert.equal(failure.status, "failed");
  assert.equal(failure.reason, reason);
  assert.deepEqual(failure.outputs, []);
}

test("oracle: only the registered treasury issues world credit and only the operator issues platform credit", async t => {
  const { env, registry, root, record, ledger, main, buyer, operator, treasury, shop,
    api, request, issue, mint, resolve, balance, replaceTreasury } = await fixture(t);
  assert.equal(record.issuer, treasury.id);
  assert.equal(record.revocation, "none");
  assert.equal(registry.accepts(platform, unit), false);
  assert.equal(registry.accepts(unit, platform), true);
  assert.throws(() => unitSettings(registry, unit, { ...env.LEDGER_UNITS[unit], issuer: operator.id }));
  assert.throws(() => unitSettings(registry, unit, { ...env.LEDGER_UNITS[unit], revocation: "operator" }));
  for (const account of [ledger, main]) {
    for (const id of ["issuance", "revoked", "fees", "escrow"]) {
      const row = await account.account(id);
      assert.equal(row.type, id);
      assert.equal(row.available, "0");
      assert.equal(row.held, "0");
    }
  }

  // Neither a bearer provisioned for another unit nor a unit-specific
  // bearer without an issuer appointment authorizes the treasury to mint.
  const cross = await issue(platform, "world-mints-platform", treasury, buyer, "100");
  assert.equal((await request(platform, treasury, cross, unit)).status, 403);
  assert.equal((await request(platform, treasury, cross)).status, 403);
  assert.equal((await main.submit(cross)).reason, "issuer-only");
  await refused(await request(unit, operator, await issue(unit, "operator-mints-world", operator, buyer, "100")),
    "issuer-only");
  assert.equal((await request(unit, treasury)).status, 403);
  assert.equal((await ledger.account("issuance")).available, "0");
  assert.equal((await main.account("issuance")).available, "0");

  await mint(unit, treasury, buyer, "25");
  assert.deepEqual(await balance(unit), { unit, available: "25", held: "0" });
  assert.equal(await api.charge(move("buy", "7")), "success");
  assert.equal((await balance(unit)).available, "18");
  assert.equal((await ledger.account(shop.id)).available, "7");
  const revoke = who => proposal(unit, "revoke-" + who.id, [{ kind: "revocation", from: buyer.id,
    to: "revoked", amount: "2", actor: { ...direct(who), admin_id: who.id, capability_id: "admin" } }], [who]);
  assert.equal((await request(unit, treasury, await revoke(treasury))).status, 403);
  await refused(await request(unit, operator, await revoke(operator)), "revocation-disabled");
  assert.equal((await ledger.account("revoked")).available, "0");
  assert.equal((await balance(unit)).available, "18");

  // Platform rewards come out of the shop's funded treasury. The world
  // cannot mint the shortfall and its local balance is separate.
  const reward = key => api.grant({ ...move(key, "4"), unit: platform, to: buyer.id });
  assert.equal(await reward("unfunded"), "insufficient-funds");
  await mint(platform, operator, shop, "5");
  assert.equal(await reward("funded"), "success");
  assert.equal((await main.account(shop.id)).available, "1");
  assert.equal((await balance(platform)).available, "4");
  assert.equal((await ledger.account(shop.id)).available, "7");

  for (const [name, currency, registration, amount] of [[unit, ledger, record, "25"], [platform, main, root, "5"]]) {
    const checkpoint = await currency.checkpoint();
    assert.equal(checkpoint.binding.namespaceId, registration.namespace);
    assert.equal((await currency.account("issuance")).available, "-" + amount);
    assert.deepEqual(await circulation(env, name, checkpoint, resolve), { unit: name, currency_id: registration.id,
      checkpoint: checkpoint.binding.target, issued: amount, revoked: "0", escrow: "0", circulating: amount });
    const forged = structuredClone(checkpoint);
    forged.record.issuance = "-1000";
    await assert.rejects(circulation(env, name, forged, resolve));
    for (const field of ["target", "namespaceId"]) {
      const substituted = structuredClone(checkpoint);
      substituted.binding[field] = id("substitute");
      await assert.rejects(circulation(env, name, substituted, async () => substituted));
    }
  }
  replaceTreasury();
  assert.equal(registry.resolve(unit), null);
  const retired = await issue(unit, "old-treasury", treasury, buyer, "3");
  assert.equal((await request(unit, treasury, retired)).status, 403);
  assert.equal((await ledger.account("issuance")).available, "-25");
});

test("oracle: a freeze before SQLite commit preserves funds, reads and cap until appeal and lift", async t => {
  const { env, actor, registry, control, ledger, buyer, operator, treasury, shop,
    api, request, issue, mint, resolve, balance } = await fixture(t);
  await mint(unit, treasury, buyer, "20");
  const schedule = actor.schedule.bind(actor);
  let frozen;
  actor.schedule = async at => {
    actor.schedule = schedule;
    frozen = await control("freeze", operator);
    await schedule(at);
  };
  await assert.rejects(api.charge(move("raced", "10")), denied);
  assert.equal(frozen.status, "frozen");
  assert.equal(frozen.freeze_id, frozen.head);
  assert.equal(registry.resolve(unit), null);
  assert.equal((await balance(unit)).available, "20");
  assert.equal((await ledger.account(shop.id)).available, "0");
  const blocked = await issue(unit, "blocked", treasury, buyer, "1");
  assert.equal((await request(unit, treasury, blocked)).status, 403);
  assert.equal((await ledger.submit(blocked)).reason, "currency-frozen");
  await assert.rejects(api.charge(move("frozen", "1")), denied);
  const checkpoint = await ledger.checkpoint();
  assert.equal((await circulation(env, unit, checkpoint, resolve)).circulating, "20");
  const appealed = await control("appeal", treasury);
  assert.equal(appealed.freeze_id, frozen.head);
  assert.equal(appealed.appeal_id, appealed.head);
  await assert.rejects(api.charge(move("appealing", "1")), denied);
  await assert.rejects(control("lift", treasury));
  const lifted = await control("lift", operator);
  assert.equal(lifted.status, "active");
  assert.equal(lifted.id, frozen.id);
  assert.equal(await api.charge(move("resumed", "10")), "success");
  assert.equal((await balance(unit)).available, "10");
  assert.equal((await ledger.account(shop.id)).available, "10");
  assert.equal((await ledger.account("issuance")).available, "-20");
  const history = registry.history(unit);
  assert.deepEqual(history.map(row => row.id), [lifted.id, frozen.head, appealed.head, lifted.head]);
  assert.equal(history[2].signer, treasury.id);
  const settled = (await ledger.log(0, 100)).filter(row => row.record.state === "settled");
  assert.equal(settled.length, 2);
  const last = await ledger.verify(settled.at(-1).record.tx_id);
  assert.equal(last.record.registry_head, lifted.head);
  assert.equal(last.record.currency_id, lifted.id);
});

test("oracle: a world mint and a later transaction independently resolve the signed registry chain", async t => {
  const { env, catalog, home, operator, treasury, mint, buyer, control, ledger, api, record, replaceTreasury } = await fixture(t);
  const original = await mint(unit, treasury, buyer, "25");
  // Deliberately withhold all private bindings, including the registry, from the graph reader.
  const graph = { GRAPH: env.GRAPH, GRAPH_BLOBS: env.GRAPH_BLOBS };
  async function get(query) {
    const url = "https://example.test/try/graph/api?" + new URLSearchParams(query);
    const response = await graphResponse(new Request(url), graph);
    assert.equal(response.status, 200);
    return response;
  }
  const reader = { operator: operator.id, home, platform, unit,
    treasury: id => id === world ? treasury.id : null,
    resolveName: async name => (await get({ name })).json(),
    readBlob: async blob => new Uint8Array(await (await get({ blob })).arrayBuffer()) };
  const pins = ({ currency_id, registry_head }) => ({ ...reader, currency_id, registry_head });
  const publish = limit => publishCurrency(catalog, env, unit, limit);
  const first = await publish();
  assert.equal(first.pending, false);
  assert.deepEqual((await readCurrency(pins(original))).published, record);
  await assert.rejects(readCurrency({ ...pins(original), treasury: () => operator.id }));
  const frozen = await control("freeze", operator);
  const challenged = await control("appeal", treasury);
  const resumed = await control("lift", operator);
  assert.equal(await api.charge(move("purchased", "7")), "success");
  const entry = (await ledger.log(0, 100)).findLast(row => row.record.state === "settled");
  const current = (await ledger.verify(entry.record.tx_id)).record;
  assert.equal(current.registry_head, resumed.head);
  // A partially published chain cannot satisfy a pin from a newer payment.
  const partial = await publish(1);
  assert.equal(partial.pending, true);
  assert.equal(partial.binding.target, frozen.head);
  await assert.rejects(readCurrency(pins(current)));
  const last = await publish(2);
  assert.equal(last.pending, false);
  assert.deepEqual(await publish(), last);
  assert.deepEqual((await readCurrency(pins(current))).published, resumed);
  await assert.rejects(readCurrency(pins(original)));
  async function lookup(currency, tx) {
    const request = new Request("https://example.test/payments/" + currency + "/verify/" + encodeURIComponent(tx));
    const result = await paymentAuthority(request, env);
    assert.equal(result.status, 200);
    return result.json();
  }
  const receipt = { ...reader, lookup, authority: env.LEDGER_UNITS[unit].authority, tx_id: original.tx_id };
  const prior = await readPaymentCurrency(receipt);
  await assert.rejects(readPaymentCurrency({ ...receipt, authority: operator.id }));
  await assert.rejects(readPaymentCurrency({ ...receipt, lookup: () => lookup(unit, current.tx_id) }));
  const forged = await lookup(unit, original.tx_id);
  forged.record.registry_head = resumed.head;
  forged.digest = commitment("outputs", forged.record);
  await assert.rejects(readPaymentCurrency({ ...receipt, lookup: () => forged }));
  assert.deepEqual(prior.requested, record);
  assert.deepEqual(prior.published, resumed);
  const appeal = await readCurrency({ ...pins(original), mode: "receipt", registry_head: challenged.head });
  assert.deepEqual(appeal.requested, challenged);
  const history = await (await get({ name: last.binding.name, history: "1" })).json();
  assert.deepEqual(history.items.map(item => item.target), [resumed.head, challenged.head, frozen.head, record.id]);
  assert.ok(history.items.every(item => item.currencyRegistry && item.namespaceId === record.namespace));
  assert.equal((await ledger.account(buyer.id)).available, "18");
  const checkpoint = await ledger.checkpoint();
  const supply = { ...pins(current), authority: receipt.authority, count: checkpoint.record.count };
  assert.deepEqual(await readCurrencySupply(supply), { unit, currency_id: record.id,
    checkpoint: checkpoint.binding.target, issued: "25", circulating: "25", revoked: "0", escrow: "0" });
  await assert.rejects(readCurrencySupply({ ...supply, authority: operator.id }));
  await assert.rejects(readCurrencySupply({ ...supply, resolveName: async name => name === checkpoint.binding.name ?
    { ...checkpoint.binding, ledgerCheckpoint: true, claimId: record.id } : reader.resolveName(name) }));
  await assert.rejects(readCurrencySupply({ ...supply, readBlob: async id => id === checkpoint.binding.target ?
    reader.readBlob(record.id) : reader.readBlob(id) }));
  replaceTreasury();
  await assert.rejects(publish());
});

test("a platform-only shop refuses world credit before signing and at the commit boundary", async t => {
  const { env, actor, ledger, mint, treasury, buyer, shop, api, balance } = await fixture(t);
  await mint(unit, treasury, buyer, "20");
  // The map identifies a receiving store. The app does not supply it.
  env.WORLD_STORE_UNITS = { [world]: platform };
  await assert.rejects(api.charge(move("platform-only", "4")), denied);
  assert.equal((await balance(unit)).available, "20");
  assert.equal((await ledger.account(shop.id)).available, "0");
  env.WORLD_STORE_UNITS[world] = "missing";
  await assert.rejects(api.charge(move("missing", "4")), denied);
  env.WORLD_STORE_UNITS[world] = unit;
  const schedule = actor.schedule.bind(actor);
  let raced = false;
  actor.schedule = async at => {
    actor.schedule = schedule;
    raced = true;
    env.WORLD_STORE_UNITS[world] = platform;
    await schedule(at);
  };
  await assert.rejects(api.charge(move("switched", "4")), denied);
  assert.equal(raced, true);
  assert.equal((await balance(unit)).available, "20");
  assert.equal((await ledger.account(shop.id)).available, "0");
  env.WORLD_STORE_UNITS[world] = unit;
  assert.equal(await api.charge(move("local", "10")), "success");
  assert.equal((await balance(unit)).available, "10");
  assert.equal((await ledger.account(shop.id)).available, "10");
});

test("shop policy uses the pinned world and actual registry identity, independent of display labels", async t => {
  const { env, registry, root, record, control, operator } = await fixture(t);
  const other = id("other-world");
  assert.equal(shopPayment(env, other, platform), root.id);
  assert.throws(() => shopPayment(env, other, unit));
  assert.equal(shopPayment(env, world, unit), record.id);
  env.WORLD_STORE_UNITS = { [other]: unit, [world]: unit };
  assert.throws(() => shopPayment(env, other, unit));
  assert.throws(() => shopPayment(env, other, platform));
  assert.equal(shopPayment(env, world, platform), record.id);
  assert.equal(registry.accepts(unit, platform), true);
  await control("freeze", operator);
  assert.throws(() => shopPayment(env, world, platform));
  env.WORLD_STORE_UNITS[world] = platform;
  assert.equal(shopPayment(env, world, platform), root.id);
  assert.throws(() => shopPayment(env, world, unit));
  assert.throws(() => shopPayment({ ...env, CURRENCY_REGISTRY: null }, world, platform));
});
