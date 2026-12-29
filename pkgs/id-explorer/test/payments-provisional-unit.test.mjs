import assert from "node:assert/strict";
import test from "node:test";
import { makeSuperWorldCtx } from "./e2e-teamwork/helpers/doubles.mjs";
import { AppBindings } from "../src/payments/app-bindings.mjs";
import { boundApp } from "../src/payments/app-policy.mjs";
import { paymentAuthority, paymentTokenHash } from "../src/payments/authority.mjs";
import { CurrencyLedger } from "../src/payments/currency-ledger.mjs";
import { createCurrencyLibrary } from "../src/payments/currency-library.mjs";
import { cloudflareLedger } from "../src/payments/ledger-core.mjs";
import { verifyProvisionalPolicy } from "../src/payments/provisional-policy.mjs";
import { commitment, hex, sign, verifies } from "../src/payments/signing.mjs";
import { proposal, signer } from "./payments/conformance.mjs";

const provisional = "credits-p", currency = "credits";
const id = value => commitment("fixture", value);
const app = id("shop"), world = id("world"), namespace = id("operator"), path = ["shop"];
const direct = who => ({ mode: "direct", signer: who.id, principal: who.id });
const chain = async (who, grant) => [{ grant, signature: await sign(who.key, "grant", grant) }];
const denied = /Currency request denied/;
const move = (idempotency_key, extra = {}) => ({ unit: provisional, idempotency_key, amount: "3",
  valid_until: Date.now() + 120_000, ...extra });

async function fixture(t) {
  const [owner, authority, library, buyer, peer, publisher, shop, other] =
    await Promise.all(Array.from({ length: 8 }, signer));
  const pin = { namespace, owner: owner.id, provisional, currency };
  const record = { ...pin, label: "Pending credits", currencyLabel: "Credits", transferable: false,
    windows: { steam: 7 * 86_400_000 }, trusted: [{ app, purposes: ["gear", "compute"] }] };
  const policy = await verifyProvisionalPolicy({ record,
    signature: await sign(owner.key, "provisional-policy", record) }, pin);
  const approval = { confirmed: true, commerce: true };
  const source = { policy, confirmed: op => approval.confirmed && op.to === buyer.id && op.amount === "30",
    commerce: op => approval.commerce && op.kind === "charge" && op.from === buyer.id };
  const config = { issuer: owner.id, operator: owner.id, operator_capability: "admin",
    authority: authority.id, library: library.id, require_app_bindings: true, revocation: "operator" };
  const actors = new Map(), tokens = new Map();
  const env = {
    LEDGER_UNITS: {
      [provisional]: { ...config, transferable: false, provisional_policy: policy.id },
      [currency]: { ...config, transferable: true },
    },
    PAYMENT_CALLERS: {}, PROVISIONAL_UNITS: { [provisional]: source },
    LEDGER_SIGNER: hex(await crypto.subtle.exportKey("pkcs8", authority.key)),
    LEDGER: { idFromName: name => name,
      get: name => ({ fetch: (url, init) => actors.get(name).fetch(new Request(url, init)) }) },
  };
  const expires = Date.now() + 300_000;
  for (const unit of [provisional, currency]) {
    const { ctx, db } = makeSuperWorldCtx();
    t.after(() => db.close());
    ctx.id = unit;
    ctx.storage.getAlarm = async () => 1;
    actors.set(unit, new CurrencyLedger(ctx, env));
    for (const who of [owner, buyer, shop]) {
      const token = "idp_" + hex(crypto.getRandomValues(new Uint8Array(32)));
      const scopes = ["account", "submit"];
      const access = who === owner ? { role: "admin" } : { role: "library",
        chain: await chain(who, { unit, id: "access", parent: null, issuer: who.id, delegate: library.id,
          path: ["payments"], kinds: scopes, depth: 0, valid_until: expires }) };
      tokens.set(unit + who.id, token);
      env.PAYMENT_CALLERS[await paymentTokenHash(token)] =
        { ...access, unit, account: who.id, scopes, expires, revoked: false };
    }
  }
  const registry = new AppBindings(actors.get(provisional).storage, {
    operator: owner.id, publisher: ns => ns === namespace ? publisher.id : null });
  env.APP_BINDINGS = registry;
  for (const [name, treasury] of [[app, shop], [id("other-shop"), other]]) {
    const registration = { action: "bind", app: name, namespace, world, path, publisher: publisher.id,
      key: treasury.id, version: 1, custody: "self-hosted", previous: null, at: Date.now() };
    await registry.commit({ record: registration, signature: await sign(publisher.key, "app-binding", registration) });
  }
  const capability = (kind, who, name = app) => chain(who, { issuer: who.id, delegate: name, unit: provisional,
    id: "shop-" + kind, parent: null, app: name, world, path, kinds: [kind], depth: 0,
    per_tx: "10", total: "20", valid_until: expires });
  const spend = await capability("charge", buyer);
  const grant = await capability("grant", publisher);
  const { app: api, wallet } = createCurrencyLibrary({
    env, user: () => buyer.id, app: () => boundApp(registry, app), policy: unit => env.LEDGER_UNITS[unit],
    capability: ({ kind }) => kind === "charge" ? spend : grant,
    token: ({ unit, account }) => tokens.get(unit + account),
    signApp: (_, key, domain, body) => {
      assert.equal(key, shop.id);
      return sign(shop.key, domain, body);
    },
    confirm: (account, intent) => sign([buyer, peer].find(who => who.id === account).key, "intent", intent),
  });
  const bare = { kind: "issuance", from: "issuance", to: buyer.id, amount: "30", actor: direct(owner) };
  const purchase = { ...bare, kind: "purchase-issuance", purchase_id: id("purchase"),
    method: "steam", policy_id: policy.id };
  function worker(unit, caller, submitted) {
    return paymentAuthority(new Request("https://test.invalid/payments/" + unit + "/submit", {
      method: "POST", headers: { authorization: "Bearer " + tokens.get(unit + caller.id),
        "content-type": "application/json" }, body: JSON.stringify(submitted),
    }), env);
  }
  async function issue(unit, op) {
    const submitted = await proposal(unit, "issue", [op], [owner]);
    const response = await worker(unit, owner, submitted);
    assert.equal(response.status, 200);
    const result = await response.json();
    assert.equal(result.status, "settled", result.reason);
    const { signature, ops, reversed_by, ...receipt } = result;
    assert.deepEqual(ops, [op]);
    assert.ok(await verifies(authority.id, signature, "outputs", receipt));
    return { submitted, result };
  }
  const balance = unit => wallet.balance.readOwn({ unit });
  const ledger = cloudflareLedger(env, provisional);
  return { worker, source, approval, api, balance, ledger, trueLedger: cloudflareLedger(env, currency),
    actor: actors.get(provisional), issue, bare, purchase, buyer, peer, owner, shop, other, capability, grant, spend };
}

async function refuse(ledger, ...inputs) {
  const result = await ledger.submit(await proposal(provisional, ...inputs));
  assert.equal(result.status, "failed", inputs[0]);
  assert.deepEqual(result.outputs, []);
  return result.reason;
}

test("#32556 only a confirmed, signed, single purchase can issue once to the ordinary provisional unit", async t => {
  const f = await fixture(t);
  const { purchase, bare, owner, buyer, ledger, approval } = f;
  await f.issue(currency, bare);
  await refuse(ledger, "bare", [bare], [owner]);
  approval.confirmed = false;
  await refuse(ledger, "unconfirmed", [purchase], [owner]);
  approval.confirmed = true;
  await refuse(ledger, "other-buyer", [{ ...purchase, to: f.peer.id }], [owner]);
  await refuse(ledger, "wrong-policy", [{ ...purchase, policy_id: id("fake") }], [owner]);
  await refuse(ledger, "wrong-method", [{ ...purchase, method: "unregistered" }], [owner]);
  const unauthorized = { ...purchase, actor: direct(buyer) };
  assert.equal((await f.worker(provisional, buyer,
    await proposal(provisional, "attempt", [unauthorized], [buyer]))).status, 403);
  await refuse(ledger, "other-issuer", [unauthorized], [buyer]);
  await refuse(ledger, "batch", [purchase, { ...purchase, purchase_id: id("second") }], [owner]);
  assert.equal((await ledger.account("issuance")).available, "0");
  const { submitted, result } = await f.issue(provisional, purchase);
  assert.deepEqual(await ledger.submit(submitted), result);
  assert.equal(await refuse(ledger, "new-nonce", [purchase], [owner]), "duplicate-purchase");
  assert.equal((await ledger.account("issuance")).available, "-30");
  assert.deepEqual(await f.balance(provisional), { unit: provisional, available: "30", held: "0" });
  assert.deepEqual(await f.balance(currency), { unit: currency, available: "30", held: "0" });
  assert.equal((await f.trueLedger.submit(await proposal(currency, "wrong-unit", [purchase], [owner]))).status,
    "failed");
  assert.equal((await f.trueLedger.account("issuance")).available, "-30");
});

function delegated(kind, principal, signer, to, links, purpose) {
  return { kind, from: principal.id, to: to.id, amount: "3", fee: "0", path, purpose,
    actor: { mode: kind === "grant" ? "app-self" : "delegated", principal: principal.id, signer: signer.id,
      capability_id: links[0].grant.id, chain_hash: commitment("chain", links) } };
}

test("#32556 signed commerce requires both policy and trusted approval, transfers stay isolated by unit", async t => {
  const f = await fixture(t);
  const { buyer, peer, shop, other, ledger, api, approval, grant, spend } = f;
  await f.issue(provisional, f.purchase);
  await f.issue(currency, f.bare);
  const charge = delegated("charge", buyer, shop, shop, spend, "gear");
  approval.commerce = false;
  await assert.rejects(api.charge(move("no-approval", { purpose: "gear" })), denied);
  assert.equal(await refuse(ledger, "signed-no-approval", [charge], [shop], { chains: [spend] }),
    "provisional-policy");
  approval.commerce = true;
  await assert.rejects(api.charge(move("no-purpose")), denied);
  await assert.rejects(api.charge(move("gift", { purpose: "gift" })), denied);
  await refuse(ledger, "signed-trade", [{ ...charge, purpose: "trade" }], [shop], { chains: [spend] });
  const untrusted = await f.capability("charge", buyer, id("other-shop"));
  assert.equal(await refuse(ledger, "wrong-app", [delegated("charge", buyer, other, other, untrusted, "gear")],
    [other], { chains: [untrusted] }), "provisional-not-accepted");
  assert.equal((await ledger.account(buyer.id)).available, "30");
  assert.equal(await api.charge(move("item", { purpose: "gear" })), "success");
  assert.equal(await api.charge(move("work", { purpose: "compute" })), "success");
  assert.equal((await ledger.account(shop.id)).available, "6");
  assert.equal((await ledger.account(other.id)).available, "0");
  await assert.rejects(api.transfer(move("transfer", { to: peer.id })), denied);
  await assert.rejects(api.grant(move("award", { to: peer.id })), denied);
  assert.equal(await refuse(ledger, "signed-grant", [delegated("grant", shop, shop, peer, grant, "gear")],
    [shop], { chains: [grant] }), "provisional-policy");
  const transfer = { kind: "transfer", actor: direct(buyer), from: buyer.id, to: peer.id, amount: "3" };
  await refuse(ledger, "co-signed", [transfer], [buyer, peer]);
  assert.deepEqual(await f.balance(provisional), { unit: provisional, available: "24", held: "0" });
  assert.equal((await ledger.account(shop.id)).available, "6");
  assert.equal((await ledger.account(peer.id)).available, "0");
  assert.deepEqual(await f.balance(currency), { unit: currency, available: "30", held: "0" });
  assert.equal(await api.transfer(move("true-credit", { unit: currency, to: peer.id })), "success");
  assert.equal((await f.trueLedger.account(peer.id)).available, "3");
  assert.deepEqual(await f.balance(currency), { unit: currency, available: "27", held: "0" });
  assert.deepEqual(await f.balance(provisional), { unit: provisional, available: "24", held: "0" });
});

test("#32556 withdrawal before SQLite commit denies both issuance and spending without consuming the purchase", async t => {
  const f = await fixture(t);
  const { actor, ledger, approval, source, purchase, api, buyer, owner, shop } = f;
  function withdrawOnCommit(key) {
    const schedule = actor.schedule.bind(actor);
    actor.schedule = async at => {
      actor.schedule = schedule;
      approval[key] = false;
      await schedule(at);
    };
  }
  withdrawOnCommit("confirmed");
  await refuse(ledger, "raced-issue", [purchase], [owner]);
  assert.equal(approval.confirmed, false);
  assert.equal((await ledger.account(buyer.id)).available, "0");
  approval.confirmed = true;
  await f.issue(provisional, purchase);
  withdrawOnCommit("commerce");
  await assert.rejects(api.charge(move("raced", { purpose: "gear" })), denied);
  assert.equal(approval.commerce, false);
  assert.equal((await ledger.account(shop.id)).available, "0");
  assert.equal((await ledger.account(buyer.id)).available, "30");
  approval.commerce = true;
  const original = source.policy;
  source.policy = structuredClone(original);
  await assert.rejects(api.charge(move("unverified", { purpose: "gear" })), denied);
  source.policy = original;
  assert.equal(await api.charge(move("restored", { purpose: "gear" })), "success");
  assert.equal((await ledger.account(shop.id)).available, "3");
  assert.equal((await ledger.account(buyer.id)).available, "27");
});
