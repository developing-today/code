import assert from "node:assert/strict";
import test from "node:test";
import { makeSuperWorldCtx } from "./e2e-teamwork/helpers/doubles.mjs";
import { createCurrencyLibrary } from "../src/payments/currency-library.mjs";
import { paymentTokenHash } from "../src/payments/authority.mjs";
import { CurrencyLedger } from "../src/payments/currency-ledger.mjs";
import { cloudflareLedger } from "../src/payments/ledger-core.mjs";
import { commitment, hex, sign, verifies } from "../src/payments/signing.mjs";
import { proposal, signer } from "./payments/conformance.mjs";

const unit = "main", provisional = "other-registry-unit";
const refused = /^Error: Currency request denied$/;
const request = (idempotency_key, fields = {}) =>
  ({ unit, idempotency_key, valid_until: Date.now() + 240_000, ...fields });
const signed = async (key, grant) => [{ grant, signature: await sign(key.key, "grant", grant) }];

async function fixture(t) {
  const [alice, bob, treasury, controller, authority, library] = await Promise.all(Array.from({ length: 6 }, signer));
  const app = { id: commitment("app", "shop"), key: treasury.id, world: commitment("world", "shop-world"),
    path: ["world", "shop"], active: true };
  const callers = {}, units = {}, actors = new Map(), credentials = new Map();
  const env = {
    PAYMENT_CALLERS: callers, LEDGER_UNITS: units,
    LEDGER_SIGNER: hex(await crypto.subtle.exportKey("pkcs8", authority.key)),
    LEDGER: { idFromName: name => name,
      get: name => ({ fetch: (url, init) => actors.get(name).fetch(new Request(url, init)) }) },
  };
  const expires = Date.now() + 300_000;
  for (const currency of [unit, provisional]) {
    const { ctx, db } = makeSuperWorldCtx();
    t.after(() => db.close());
    ctx.id = currency;
    ctx.storage.getAlarm = async () => 1;
    actors.set(currency, new CurrencyLedger(ctx, env));
    units[currency] = {
      operator: controller.id, issuer: controller.id, library: library.id, authority: authority.id,
      disabled_keys: [], revoked_grants: [], apps: { [treasury.id]: controller.id },
      bindings: { [treasury.id]: { app: app.id, world: app.world, path: [...app.path] } },
      transferable: currency !== provisional, rate_type: "fixed",
    };
    for (const user of [alice, bob, treasury]) {
      const token = "idp_" + hex(crypto.getRandomValues(new Uint8Array(32)));
      const scopes = ["account", "submit"];
      const chain = await signed(user, { unit: currency, parent: null, issuer: user.id, delegate: library.id,
        path: ["payments"], kinds: scopes, id: "access-" + user.id, depth: 0, valid_until: expires });
      credentials.set(currency + user.id, token);
      callers[await paymentTokenHash(token)] = { unit: currency, account: user.id, scopes, chain,
        role: "library", revoked: false, expires };
    }
    const amount = currency === unit ? "60" : "8";
    const op = { kind: "issuance", from: "issuance", to: alice.id, amount,
      actor: { mode: "direct", signer: controller.id, principal: controller.id } };
    const funded = await cloudflareLedger(env, currency).submit(await proposal(currency, "fund",
      [op, { ...op, amount: "7", to: treasury.id }], [controller]));
    assert.equal(funded.status, "settled");
  }
  const grants = new Map(), prompts = [], appCalls = [];
  async function authorize(kind, owner = alice, extra = {}) {
    const issuer = kind === "grant" ? controller : owner;
    const account = kind === "grant" ? treasury.id : owner.id;
    const grant = { issuer: issuer.id, delegate: app.id, app: app.id, world: app.world, path: [...app.path],
      id: "access-" + kind, kinds: [kind], unit, depth: 0, parent: null, valid_until: expires,
      ...(kind !== "balance.read" && { total: "100", per_tx: "75" }), ...extra };
    const chain = await signed(issuer, grant);
    grants.set(grant.unit + account + kind, chain);
    return chain;
  }
  const host = {
    env, app: () => app, policy: currency => units[currency], user: () => alice.id,
    capability: input => grants.get(input.unit + input.account + input.kind),
    token: input => credentials.get(input.unit + input.account),
    async signApp(id, key, domain, value) {
      appCalls.push({ id, key, domain, value });
      return sign(treasury.key, domain, value);
    },
    async confirm(account, intent, context) {
      prompts.push({ account, intent, context });
      const user = [alice, bob].find(person => person.id === account);
      return user && sign(user.key, "intent", intent);
    },
  };
  const api = createCurrencyLibrary(host);
  return { alice, bob, treasury, controller, authorize, host, units, credentials, prompts, appCalls, binding: app,
    ledger: cloudflareLedger(env, unit), ...api };
}

test("#32554 Worker-backed charge returns only settlement or insufficiency, with durable scope and caps", async t => {
  const { app, alice, treasury, authorize, ledger, prompts } = await fixture(t);
  assert.deepEqual(Object.keys(app).sort(), ["balance", "charge", "escrow", "grant", "purchase", "quote", "transfer"]);
  assert.ok(Object.isFrozen(app));
  const charge = request("debit", { amount: "6", purpose: "item-42" });
  await assert.rejects(app.charge(charge), refused);
  const chain = await authorize("charge", alice, { total: "10", per_tx: "8" });
  assert.deepEqual(await Promise.all([app.charge(charge), app.charge(charge)]), ["success", "success"]);
  assert.equal(prompts.length, 0);
  assert.equal((await ledger.account(alice.id)).available, "54");
  assert.equal((await ledger.account(treasury.id)).available, "13");
  const result = await ledger.transaction((await ledger.log()).at(-1).record.tx_id);
  assert.deepEqual(result.ops[0].actor, { mode: "delegated", principal: alice.id, signer: treasury.id,
    capability_id: chain[0].grant.id, chain_hash: commitment("chain", chain) });
  await assert.rejects(app.charge(request("over", { amount: "5" })), refused);
  await assert.rejects(app.charge({ ...charge, from: alice.id }), refused);
  await assert.rejects(app.charge({ ...charge, to: treasury.id }), refused);
  await authorize("charge", alice, { id: "other" });
  assert.equal(await app.charge(request("low", { amount: "55" })), "insufficient-funds");
  assert.equal((await ledger.account(alice.id)).available, "54");
});

test("#32554 per-call, hybrid and revoked approval never use an app-supplied principal signature", async t => {
  const { alice, app, host, ledger, units, prompts, authorize } = await fixture(t);
  await authorize("charge", alice, { conditions: [{ approval: { above: "5" } }] });
  assert.equal(await app.charge(request("low", { amount: "5" })), "success");
  assert.equal(prompts.length, 0);
  assert.equal(await app.charge(request("high", { amount: "6" })), "success");
  assert.deepEqual(prompts.map(p => p.account), [alice.id]);
  assert.equal(prompts[0].context.role, "payer");
  const chain = await authorize("charge", alice, { id: "every", conditions: [{ approval: "always" }] });
  const small = request("again", { amount: "1" });
  await assert.rejects(app.charge({ ...small, signature: "0".repeat(128) }), refused);
  assert.equal(await app.charge(small), "success");
  assert.equal(prompts.length, 2);
  const accept = host.confirm;
  host.confirm = async (...args) => {
    const signature = await accept(...args);
    units[unit].revoked_grants.push(chain[0].grant.id);
    return signature;
  };
  await assert.rejects(app.charge(request("withdrawn", { amount: "1" })), refused);
  assert.equal((await ledger.account(alice.id)).available, "48");
});

test("#32554 treasury grants debit only the bound app, and key suspension or a missing caller stops requests", async t => {
  const { alice, bob, app, host, units, authorize, ledger, treasury } = await fixture(t);
  await authorize("grant", alice, { per_tx: "4", total: "5" });
  const grant = request("award", { amount: "4", to: bob.id });
  await assert.rejects(app.grant({ ...grant, from: alice.id }), refused);
  assert.equal(await app.grant(grant), "success");
  assert.equal((await ledger.account(bob.id)).available, "4");
  assert.equal((await ledger.account(treasury.id)).available, "3");
  await assert.rejects(app.grant({ ...grant, amount: "2", idempotency_key: "over" }), refused);
  const last = { ...grant, amount: "1", idempotency_key: "last" };
  units[unit].disabled_keys.push(treasury.id);
  await assert.rejects(app.grant(last), refused);
  units[unit].disabled_keys.length = 0;
  const raw = await host.token({ unit, account: treasury.id });
  const credential = host.env.PAYMENT_CALLERS[await paymentTokenHash(raw)];
  credential.revoked = true;
  await assert.rejects(app.grant(last), refused);
  credential.revoked = false;
  assert.equal(await app.grant(last), "success");
  assert.equal((await ledger.account(treasury.id)).available, "2");
  assert.equal((await ledger.account(alice.id)).available, "60");
});

test("#32554 balance.readOwn stays in the wallet and app access is wallet and currency specific", async t => {
  const { app, wallet, host, alice, bob, units, authorize } = await fixture(t);
  assert.equal(app.balance.readOwn, undefined);
  assert.equal(wallet.balance.read, undefined);
  assert.deepEqual(await wallet.balance.readOwn({ unit }), { unit, available: "60", held: "0" });
  assert.deepEqual(await wallet.balance.readOwn({ unit: provisional }), { unit: provisional, available: "8", held: "0" });
  await assert.rejects(wallet.balance.readOwn({ unit, account: bob.id }), refused);
  await authorize("charge");
  const read = { unit, account: alice.id };
  await assert.rejects(app.balance.read(read), refused);
  const chain = await authorize("balance.read");
  assert.deepEqual(await app.balance.read(read), { unit, available: "60", held: "0" });
  await assert.rejects(app.balance.read({ ...read, unit: provisional }), refused);
  await assert.rejects(app.balance.read({ unit, account: bob.id }), refused);
  host.capability = () => chain;
  await assert.rejects(app.charge(request("wrong-scope", { amount: "1" })), refused);
  units[unit].revoked_grants.push(chain[0].grant.id);
  await assert.rejects(app.balance.read(read), refused);
  assert.equal((await wallet.balance.readOwn({ unit })).available, "60");
});

test("#32554 only trusted two-party consent can execute a transfer in a transferable currency", async t => {
  const { alice, bob, app, appCalls, host, ledger, prompts, units, binding, treasury } = await fixture(t);
  const move = request("tip", { to: bob.id, amount: "3" });
  await assert.rejects(app.transfer({ ...move, unit: provisional }), refused);
  await assert.rejects(app.transfer({ ...move, confirm: true }), refused);
  assert.deepEqual(prompts, []);
  const realConsent = host.confirm;
  host.confirm = (id, intent, context) => id === bob.id ? null : realConsent(id, intent, context);
  await assert.rejects(app.transfer(move), refused);
  host.confirm = (id, intent, context) => realConsent(alice.id, intent, context);
  await assert.rejects(app.transfer(move), refused);
  assert.equal((await ledger.account(bob.id)).available, "0");
  prompts.length = appCalls.length = 0;
  host.confirm = realConsent;
  assert.equal(await app.transfer(move), "success");
  assert.deepEqual(prompts.map(p => [p.account, p.context.role]), [[alice.id, "sender"], [bob.id, "recipient"]]);
  assert.deepEqual(prompts[0].intent, prompts[1].intent);
  assert.equal(appCalls[0].domain, "proposal");
  assert.equal(prompts[0].context.proposal.signer, treasury.id);
  assert.ok(await verifies(treasury.id, prompts[0].context.proposal.signature, "proposal", prompts[0].intent));
  assert.deepEqual(prompts[0].intent.ops[0].proposal, { app: binding.id, key: binding.key, world: binding.world });
  assert.equal((await ledger.account(bob.id)).available, "3");
  assert.equal((await ledger.account(alice.id)).available, "57");
  host.confirm = async (...args) => {
    const signature = await realConsent(...args);
    if (args[0] === bob.id) units[unit].transferable = false;
    return signature;
  };
  await assert.rejects(app.transfer({ ...move, idempotency_key: "stale" }), refused);
  assert.equal((await ledger.account(bob.id)).available, "3");
});

test("#32554 caller identity and key custody never flow back through adapter errors or stale reads", async t => {
  const { app, host, binding, alice, authorize, credentials } = await fixture(t);
  await authorize("charge");
  await authorize("balance.read");
  const charge = request("pay", { amount: "2" });
  const token = host.token;
  host.token = () => { throw Error(credentials.get(unit + alice.id) + " balance=60"); };
  await assert.rejects(app.charge(charge), refused);
  host.token = token;
  const signApp = host.signApp;
  host.signApp = async () => "0".repeat(128);
  await assert.rejects(app.charge(charge), refused);
  host.signApp = async (...args) => {
    const signature = await signApp(...args);
    binding.active = false;
    return signature;
  };
  await assert.rejects(app.balance.read({ unit, account: alice.id }), refused);
  await assert.rejects(app.charge(charge), refused);
  binding.active = true;
  binding.world = commitment("world", "unrelated");
  await assert.rejects(app.charge(charge), refused);
  let invoked = false;
  await assert.rejects(app.charge({ ...charge, get amount() { invoked = true; return "1"; } }), refused);
  assert.equal(invoked, false);
});

test("#32554 marketplace and escrow adapters receive signed proposals and never supply a balance", async t => {
  const { app, alice, bob, host, treasury, authorize, prompts, ledger } = await fixture(t);
  const listing_id = commitment("listing", 1), quote_id = commitment("quote", 1);
  const order_id = commitment("order", 1), request_id = commitment("escrow", 1);
  const quote = { unit, listing_id, quote_id, seller: bob.id, amount: "3", valid_until: Date.now() + 280_000 };
  const buy = request("buy", { quote_id, mode: "direct" });
  await assert.rejects(app.quote({ unit, listing_id }), refused);
  await assert.rejects(app.purchase(buy), refused);
  await assert.rejects(app.escrow.open(request("open", { order_id })), refused);
  const orders = [], actions = [];
  const receive = async ({ request, signer, signature }) => {
    assert.equal(signer, treasury.id);
    assert.ok(await verifies(treasury.id, signature, "currency-call", request));
    assert.equal(request.account, alice.id);
    actions.push(request.kind);
    return { request_id, balance: "private" };
  };
  // Boundary fixtures return only request IDs. These do not perform an
  // escrow operation, debit a wallet or award an entitlement.
  host.marketplace = {
    async quote(signed) { await receive(signed); return { ...quote, private: true }; },
    resolve: () => quote,
    async purchase(order) { orders.push(order); return { order_id, private: true }; },
  };
  host.escrow = { open: receive, refund: receive, release: receive };
  assert.deepEqual(await app.quote({ unit, listing_id }), quote);
  assert.deepEqual(await app.purchase(buy), { order_id });
  assert.deepEqual(prompts.map(p => p.account), [alice.id]);
  assert.ok(await verifies(alice.id, orders[0].signatures[0].signature, "intent", orders[0].intent));
  const delegated = { ...buy, mode: "delegated", idempotency_key: "delegated" };
  await assert.rejects(app.purchase(delegated), refused);
  await authorize("purchase", alice, { per_tx: "2" });
  await assert.rejects(app.purchase(delegated), refused);
  const chain = await authorize("purchase");
  assert.deepEqual(await app.purchase(delegated), { order_id });
  assert.equal(prompts.length, 1);
  assert.deepEqual(orders[1].chains, [chain]);
  assert.equal(orders[1].intent.ops[0].actor.mode, "delegated");
  assert.ok(await verifies(treasury.id, orders[1].signatures[0].signature, "intent", orders[1].intent));
  for (const action of ["open", "refund", "release"]) {
    assert.deepEqual(await app.escrow[action](request(action, { order_id })), { request_id });
  }
  assert.deepEqual(actions, ["quote", "escrow.open", "escrow.refund", "escrow.release"]);
  assert.equal((await ledger.account(alice.id)).available, "60");
});
test("#34629 oracle: no quote field can drift between payer choice and order dispatch", async t => {
  const { app, host, alice, bob, treasury, authorize, units, binding } = await fixture(t);
  const listing_id = commitment("listing", "original"), quote_id = commitment("quote", "original");
  const valid_until = Date.now() + 270_000;
  const original = { unit, quote_id, listing_id, seller: bob.id, amount: "4", valid_until };
  let orders = 0;
  host.marketplace = { purchase() { orders++; return { order_id: commitment("order", orders) }; } };
  const chain = await authorize("purchase", alice, { conditions: [{ approval: { above: "3" } }] });
  for (const mode of ["direct", "delegated"]) {
    for (const [key, value] of Object.entries({
      unit: "other", quote_id: listing_id, listing_id: quote_id, seller: treasury.id,
      amount: "5", valid_until: valid_until + 1,
    })) {
      let reads = 0;
      host.marketplace.resolve = () => ++reads === 1 ? original : { ...original, [key]: value };
      await assert.rejects(app.purchase(request(mode + "-" + key, { quote_id, mode })), refused);
      assert.equal(reads, 2);
    }
  }
  host.marketplace.resolve = () => original;
  const approve = host.confirm;
  host.confirm = async (...args) => {
    const proof = await approve(...args);
    units[unit].revoked_grants.push(chain[0].grant.id);
    return proof;
  };
  await assert.rejects(app.purchase(request("withdrawn", { quote_id, mode: "delegated" })), refused);
  host.confirm = async (...args) => {
    const proof = await approve(...args);
    binding.active = false;
    return proof;
  };
  await assert.rejects(app.purchase(request("unavailable", { quote_id, mode: "direct" })), refused);
  assert.equal(orders, 0);
});
