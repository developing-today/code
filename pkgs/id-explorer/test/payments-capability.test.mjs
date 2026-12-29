import assert from "node:assert/strict";
import test from "node:test";
import { makeSuperWorldCtx } from "./e2e-teamwork/helpers/doubles.mjs";
import { proposal, signer } from "./payments/conformance.mjs";
import { CurrencyLedger } from "../src/payments/currency-ledger.mjs";
import { commitment, evaluateCapability, hex, sign, verifyParties } from "../src/payments/signing.mjs";

const unit = "platform", now = 1234;
const link = async (key, grant) => ({ grant, signature: await sign(key.key, "grant", grant) });
const direct = key => ({ mode: "direct", signer: key.id, principal: key.id });

async function fixture() {
  const [user, appKey, controller, shop] = await Promise.all(Array.from({ length: 4 }, signer));
  const app = { id: commitment("app", "game"), world: commitment("world", "space"), key: appKey.id,
    path: ["shop", "gear"] };
  const binding = { app: app.id, world: app.world, path: app.path };
  const policy = { apps: { [app.key]: controller.id }, bindings: { [app.key]: binding },
    rate_type: "fixed", transferable: true, revoked_grants: [], disabled_keys: [],
    capabilities: { [user.id]: { [app.key]: ["trade-1", "member"] } } };
  function issue(kind, options = {}, issuer = kind === "grant" ? controller : user) {
    return link(issuer, { issuer: issuer.id, delegate: app.id, id: "scope", parent: null,
      unit, app: app.id, world: app.world, path: ["shop"], kinds: [kind], valid_until: now + 1000,
      depth: 1, ...(kind === "balance.read" ? {} : { per_tx: "100", total: "120" }), ...options });
  }
  const evaluate = (chain, fields = {}) => evaluateCapability({ chain, app, unit, now, policy,
    kind: "charge", account: user.id, amount: "4", to: app.key, ...fields });
  const intent = (chain, amounts, keys = [appKey], changes = {}) => {
    const actor = { mode: "delegated", signer: app.key, principal: user.id,
      capability_id: chain.at(-1).grant.id, chain_hash: commitment("chain", chain) };
    return proposal(unit, "call", amounts.map(amount => ({ kind: "charge", actor, from: user.id,
      to: app.key, amount, path: app.path, ...changes })), keys, { chains: [chain] });
  };
  return { app, appKey, controller, shop, user, binding, policy, evaluate, issue, intent };
}

test("#32554 signed standing, per-charge and hybrid approvals bind the entire ordered intent", async () => {
  const { policy, user, appKey, issue, evaluate, intent } = await fixture();
  const standing = [await issue("charge")];
  assert.equal((await evaluate(standing)).approval, false);
  await verifyParties(await intent(standing, ["4"]), policy, now);
  const always = [await issue("charge", { conditions: [{ approval: "always" }] })];
  assert.equal((await evaluate(always)).approval, true);
  await assert.rejects(verifyParties(await intent(always, ["4"]), policy, now), /approval-required/);
  const hybrid = [await issue("charge", { conditions: [{ approval: { above: "5" } }] })];
  assert.equal((await evaluate(hybrid, { amount: "5" })).approval, false);
  assert.equal((await evaluate(hybrid, { amount: "6" })).approval, true);
  await verifyParties(await intent(hybrid, ["2", "3"]), policy, now);
  await assert.rejects(verifyParties(await intent(hybrid, ["3", "3"]), policy, now), /approval-required/);
  const accepted = await intent(hybrid, ["3", "3"], [appKey, user]);
  await verifyParties(accepted, policy, now);
  const altered = await intent(hybrid, ["3", "4"]);
  altered.signatures.push(accepted.signatures[1]);
  await assert.rejects(verifyParties(altered, policy, now), /bad-signature/);
  const large = "9007199254740993";
  const exact = [await issue("charge", { per_tx: large, total: large,
    conditions: [{ approval: { above: "9007199254740992" } }] })];
  assert.equal((await evaluate(exact, { amount: large })).approval, true);
});

test("#32554 conditional caps overlap and verified ancestors always constrain their delegates", async () => {
  const { app, shop, issue, intent, policy, evaluate } = await fixture();
  const root = await issue("charge", { delegate: shop.id, conditions: [
    { when: { field: "currency", is: unit }, per_tx: "8", total: "15" },
    { when: { all: [{ field: "path", like: "shop/**" }, { field: "rateType", is: "fixed" }] },
      per_tx: "6", total: "9" },
    { when: { field: "currency", is: "other" }, per_tx: "0" },
  ] });
  const leaf = await issue("charge", { id: "gear", depth: 0, path: app.path,
    parent: commitment("grant", root.grant) }, shop);
  const chain = [root, leaf];
  const usage = await verifyParties(await intent(chain, ["4", "2"]), policy, now);
  assert.equal(usage.size, 4);
  for (const [index, cap] of [[0, 15n], [1, 9n]])
    assert.deepEqual(usage.get(commitment("condition", { grant: commitment("grant", root.grant), index })),
      { amount: 6n, cap });
  await assert.rejects(verifyParties(await intent(chain, ["4", "3"]), policy, now), /transaction-cap/);
  await assert.rejects(evaluate(chain, { amount: "7" }), /transaction-cap/);
  policy.revoked_grants.push(root.grant.id);
  await assert.rejects(evaluate(chain), /bad-grant/);
});

test("#32554 only live trusted facts satisfy positive and negative capability conditions", async () => {
  const { app, user, policy, issue, intent, evaluate } = await fixture();
  const conditions = [{ require: { all: [
    { field: "capabilities", is: "member" }, { field: "capabilities", like: "trade-*" },
    { not: { field: "capabilities", like: "suspended-*" } },
    { any: [{ field: "purpose", is: "cosmetic" }, { field: "purpose", is: "gear" }] },
    { field: "amount", lte: "5" }, { field: "world", is: app.world },
    { not: { field: "rateType", is: "floating" } },
  ] } }];
  const chain = [await issue("charge", { conditions })];
  const call = () => evaluate(chain, { purpose: "gear" });
  await call();
  await verifyParties(await intent(chain, ["4"], undefined, { purpose: "gear" }), policy, now);
  await assert.rejects(evaluate(chain), /capability-condition/);
  await assert.rejects(evaluate(chain, { purpose: "cash" }), /capability-condition/);
  policy.capabilities[user.id][app.key].push("suspended-1");
  await assert.rejects(call(), /capability-condition/);
  policy.revoked_grants.push("suspended-1");
  await call();
  delete policy.rate_type;
  await assert.rejects(call(), /capability-condition/);
  policy.rate_type = "fixed";
  delete policy.capabilities;
  await assert.rejects(call(), /capability-condition/);
  for (const invalid of [{ deny: false }, { require: { field: "unknown", is: "x" } }, { approval: "maybe" }]) {
    const bad = [await issue("charge", { conditions: [invalid] })];
    await assert.rejects(evaluate(bad), /bad-condition|bad-approval/);
  }
});

test("#32554 app identity survives key rotation, never wrong scope or a retired binding", async () => {
  const { policy, app, binding, controller, issue, intent, evaluate, shop } = await fixture();
  const chain = [await issue("charge")];
  const old = await intent(chain, ["4"]);
  await verifyParties(old, policy, now);
  await assert.rejects(evaluate(chain, { to: shop.id }), /bad-destination/);
  await assert.rejects(evaluate(chain, { app: { ...app, path: ["shop"] } }), /wrong-app-scope/);
  await assert.rejects(evaluate(chain, { unit: "different" }), /bad-grant/);
  await assert.rejects(evaluate(chain, { now: now + 1000 }), /bad-grant/);
  await assert.rejects(evaluate([await issue("charge", { world: app.id })]), /wrong-app-scope/);
  const replacement = await signer();
  policy.bindings[replacement.id] = binding;
  policy.apps[replacement.id] = controller.id;
  delete policy.bindings[app.key];
  await assert.rejects(verifyParties(old, policy, now), /unbound-app/);
  const current = await evaluate(chain, { app: { ...app, key: replacement.id }, to: replacement.id });
  assert.equal(current.actor.signer, replacement.id);
  assert.equal(current.actor.chain_hash, old.intent.ops[0].actor.chain_hash);
  const rotated = await intent(chain, ["4"], [replacement], { actor: current.actor, to: replacement.id });
  await verifyParties(rotated, policy, now);
  policy.disabled_keys.push(replacement.id);
  await assert.rejects(verifyParties(rotated, policy, now), /bad-signature/);
});

test("#32554 balance, purchase and treasury have independent grant roots and rights", async () => {
  const { app, appKey, user, shop, policy, issue, intent, evaluate } = await fixture();
  const read = [await issue("balance.read")];
  const details = { kind: "balance.read", amount: undefined, to: undefined };
  assert.equal((await evaluate(read, details)).approval, false);
  await assert.rejects(evaluate(read, { ...details, account: shop.id }), /bad-grant/);
  await assert.rejects(evaluate([await issue("charge")], details), /bad-grant/);
  await assert.rejects(evaluate([await issue("balance.read", { kinds: ["balance.read", "charge"] })], details),
    /bad-grant/);
  await assert.rejects(verifyParties(await intent(read, ["1"]), policy, now), /bad-grant/);
  const treasury = [await issue("grant")];
  const spend = { kind: "grant", account: app.key, to: shop.id };
  const { actor } = await evaluate(treasury, spend);
  assert.equal(actor.mode, "app-self");
  await verifyParties(await intent(treasury, ["4"], [appKey],
    { kind: "grant", actor, from: app.key, to: shop.id }), policy, now);
  await assert.rejects(evaluate(treasury, { ...spend, account: user.id }), /wrong-principal/);
  await assert.rejects(evaluate([await issue("grant", {}, user)], spend), /bad-grant/);
  const purchase = [await issue("purchase", { conditions: [{ approval: "always" }] })];
  assert.equal((await evaluate(purchase, { kind: "purchase", to: shop.id })).approval, true);
  policy.revoked_grants.push("scope");
  await assert.rejects(evaluate(read, details), /bad-grant/);
  await assert.rejects(evaluate(treasury, spend), /bad-grant/);
});

test("#32554 the app proposes a transferable currency, both principals consent", async () => {
  const { app, appKey, user, shop, policy } = await fixture();
  const op = { kind: "transfer", from: user.id, to: shop.id, amount: "2", actor: direct(user),
    proposal: { app: app.id, world: app.world, key: app.key } };
  const request = await proposal(unit, "p2p", [op], [user, shop]);
  await assert.rejects(verifyParties(request, policy, now), /bad-proposal/);
  request.proposals = [{ signer: app.key, signature: await sign(appKey.key, "proposal", request.intent) }];
  await verifyParties(request, policy, now);
  await assert.rejects(verifyParties({ ...request, signatures: request.signatures.slice(0, 1) }, policy, now),
    /transfer-consent/);
  await assert.rejects(verifyParties(request, { ...policy, transferable: false }, now), /non-transferable/);
  request.proposals[0].signature = await sign(appKey.key, "intent", request.intent);
  await assert.rejects(verifyParties(request, policy, now), /bad-proposal/);
});

async function fundedLedger(t, { controller, user, policy }) {
  const authority = await signer();
  const { ctx, db } = makeSuperWorldCtx();
  t.after(() => db.close());
  ctx.id = unit;
  ctx.storage.getAlarm = async () => 1;
  const env = {
    LEDGER_SIGNER: hex(await crypto.subtle.exportKey("pkcs8", authority.key)),
    LEDGER_UNITS: { [unit]: { ...policy, issuer: controller.id, operator: controller.id, authority: authority.id } },
    LEDGER: { idFromName: id => id },
  };
  const ledger = new CurrencyLedger(ctx, env);
  await ledger.open(unit);
  const funds = await proposal(unit, "fund", [{ kind: "issuance", from: "issuance", to: user.id,
    amount: "20", actor: direct(controller) }], [controller]);
  assert.equal((await ledger.submit(funds)).status, "settled");
  return { ledger, restart: async () => {
    const next = new CurrencyLedger(ctx, env);
    await next.open(unit);
    return next;
  } };
}

test("#32554 matching cumulative caps commit with the payment and survive ledger restart", async t => {
  const f = await fixture();
  const { app, appKey, user, issue, evaluate } = f;
  let { ledger, restart } = await fundedLedger(t, f);
  const chain = [await issue("charge", { valid_until: Date.now() + 300_000, conditions: [
    { total: "9" }, { when: { field: "purpose", is: "gear" }, total: "5" },
  ] })];
  const { actor } = await evaluate(chain, { purpose: "gear" });
  const charge = (nonce, purpose, amount) => proposal(unit, nonce, [{ kind: "charge", from: user.id,
    to: app.key, amount, path: app.path, actor, purpose }], [appKey], { chains: [chain] });
  const first = await charge("one", "gear", "4");
  const original = await ledger.submit(first);
  assert.equal(original.status, "settled");
  ledger = await restart();
  assert.deepEqual(await ledger.submit(first), original);
  assert.equal((await ledger.submit(await charge("two", "gear", "2"))).reason, "cumulative-cap");
  assert.equal((await ledger.submit(await charge("three", "gear", "1"))).status, "settled");
  assert.equal((await ledger.submit(await charge("four", "ticket", "4"))).status, "settled");
  assert.equal((await ledger.submit(await charge("five", "ticket", "1"))).reason, "cumulative-cap");
  assert.equal(ledger.account(app.key).available, "9");
  assert.equal(ledger.account(user.id).available, "11");
});

test("#32570 signed charge rate is inherited and counts all matching intent legs", async () => {
  const { app, policy, shop, issue, evaluate, intent } = await fixture();
  const rate = { rateLimit: 2, rateWindowMs: 60000 };
  const root = await issue("charge", { delegate: shop.id, conditions: [
    { ...rate, total: "9", when: { field: "currency", is: unit } },
    { ...rate, rateLimit: 1, when: { field: "currency", is: "other" } },
  ] });
  const leaf = await issue("charge", { id: "tools", depth: 0, path: app.path,
    parent: commitment("grant", root.grant) }, shop);
  const chain = [root, leaf];
  const usage = await verifyParties(await intent(chain, ["4", "3"]), policy, now);
  const grant = commitment("grant", root.grant);
  assert.deepEqual(usage.get(commitment("condition", { grant, index: 0 })), { amount: 7n, cap: 9n });
  assert.deepEqual(usage.get(commitment("condition", { grant, index: "rate:0" })),
    { amount: 2n, cap: 2n, rateWindowMs: 60000 });
  await assert.rejects(verifyParties(await intent(chain, ["1", "2", "3"]), policy, now), /charge-rate-limit/);
  for (const bad of [{ rateLimit: 2 }, { rateWindowMs: 1 }, { ...rate, rateLimit: "2" },
    { ...rate, rateLimit: 0 }, { ...rate, rateWindowMs: -1 }]) {
    const invalid = await issue("charge", { conditions: [bad] });
    await assert.rejects(evaluate([invalid]), /bad-condition/);
  }
  for (const bad of [{ ...rate, rateWindowMs: 1.5 }, { ...rate, rateLimit: 2 ** 53 }])
    await assert.rejects(issue("charge", { conditions: [bad] }), /bad-scalar/);
  const invalid = await issue("balance.read", { conditions: [rate] });
  await assert.rejects(evaluate([invalid], { kind: "balance.read", amount: undefined, to: undefined }), /bad-condition/);
});

test("#32570 charge windows commit only on settlement and survive restarts and retries", async t => {
  const f = await fixture();
  const { app, appKey, user, issue, evaluate } = f;
  const boundary = Math.floor(Date.now() / 60000) * 60000 + 60000;
  let at = boundary - 1;
  t.mock.method(Date, "now", () => at);
  let { ledger, restart } = await fundedLedger(t, f);
  const chain = [await issue("charge", { valid_until: at + 300000, conditions: [
    { rateLimit: 2, rateWindowMs: 60000 },
  ] })];
  const { actor } = await evaluate(chain, { now: at });
  const charge = (nonce, amount) => proposal(unit, nonce, [{ kind: "charge", from: user.id,
    to: app.key, amount, path: app.path, actor }], [appKey], { chains: [chain] });
  assert.equal((await ledger.submit(await charge("empty", "21"))).reason, "insufficient-funds");
  const first = await charge("first", "2");
  const settled = await ledger.submit(first);
  assert.equal(settled.status, "settled");
  ledger = await restart();
  assert.deepEqual(await ledger.submit(first), settled);
  const calls = await Promise.all(["second", "third"].map(nonce => charge(nonce, "3")));
  const results = await Promise.all(calls.map(call => ledger.serial(() => ledger.submit(call))));
  assert.equal(results[0].status, "settled");
  assert.equal(results[1].reason, "charge-rate-limit");
  at = boundary;
  assert.equal((await ledger.submit(await charge("reset", "5"))).status, "settled");
  at--;
  assert.equal((await ledger.submit(await charge("backwards", "1"))).reason, "charge-rate-limit");
  at++;
  assert.equal((await ledger.submit(await charge("second-slot", "1"))).status, "settled");
  assert.equal((await ledger.submit(await charge("limit", "1"))).reason, "charge-rate-limit");
  assert.equal(ledger.account(app.key).available, "11");
  assert.equal(ledger.account(user.id).available, "9");
});
