import { openApp, publisherApp } from "./payments-private-app-fixture.mjs";
import { buildSyntheticRocWasmBytes } from "./roc-wasm-fixture.mjs";
import { conditionWallet } from "../player/isolation/condition-wallet.mjs";
import { paymentScope } from "../player/isolation/currency-scope.mjs";
import { escalationState } from "../player/isolation/escalation.mjs";
import { descriptor, digest } from "../graph/pack.mjs";
import { createLaunchPolicy } from "../player/isolation/launch.mjs";
import { standingJournal } from "../player/isolation/standing-journal.mjs";
import { appGenesis } from "../src/payments/app-admission.mjs";
import { verifies } from "../src/payments/signing.mjs";
import assert from "node:assert/strict";
import test from "node:test";
import { execFileSync } from "node:child_process";
import { fixture } from "./connected-listing-fixture.mjs";
import { identityFixture } from "./release-identity-fixture.mjs";
import { owner } from "./release-fixture.mjs";
import { makeSuperWorldCtx } from "./e2e-teamwork/helpers/doubles.mjs";
import { proposal, signer } from "./payments/conformance.mjs";
import { verifyAppTransaction } from "../src/payments/app-policy.mjs";
import { paymentTokenHash } from "../src/payments/authority.mjs";
import { CurrencyLedger } from "../src/payments/currency-ledger.mjs";
import { cloudflareLedger } from "../src/payments/ledger-core.mjs";
import { releaseCurrency, releaseCurrencyEffects } from "../src/payments/release-currency.mjs";
import { commitment, hex, sign } from "../src/payments/signing.mjs";

const unit = "platform", refused = /Currency request denied/;
const charge = key => ({ unit, amount: "3", idempotency_key: key, valid_until: Date.now() + 45_000 });
const link = async (user, grant) => [{ grant, signature: await sign(user.key, "grant", grant) }];

async function setup(t, options) {
  const f = await identityFixture(t, await fixture(t, "reviewed", true, options));
  const broker = await f.admit(), { binding, release: appRelease } = broker;
  const { service, release } = await f.open({ appRelease });
  const { ctx, db } = makeSuperWorldCtx();
  t.after(() => db.close());
  ctx.id = unit;
  ctx.storage.getAlarm = async () => 1;
  const [operator, user, authority, library] = await Promise.all(Array.from({ length: 4 }, signer));
  const expires = Date.now() + 180_000;
  const policy = { authority: authority.id, issuer: operator.id, operator: operator.id,
    operator_capability: "admin", library: library.id, require_app_bindings: true,
    transferable: true, revoked_grants: [] };
  const scopes = ["submit", "account"];
  const chain = await link(user, { unit, id: "session", issuer: user.id, delegate: library.id,
    path: ["payments"], parent: null, depth: 0, kinds: scopes, valid_until: expires });
  const token = "idp_" + hex(crypto.getRandomValues(new Uint8Array(32)));
  const calls = [];
  const env = {
    APP_BINDINGS: f.registry,
    PAYMENT_CALLERS: { [await paymentTokenHash(token)]: { role: "library", account: user.id,
      unit, scopes, chain, revoked: false, expires } },
    LEDGER_UNITS: { [unit]: policy },
    LEDGER_SIGNER: hex(await crypto.subtle.exportKey("pkcs8", authority.key)),
    LEDGER: { idFromName: name => name, get: () => ({ fetch(url, init) {
      const message = JSON.parse(init.body);
      if (message.op === "submit") calls.push(message.value);
      return actor.fetch(new Request(url, init));
    } }) },
  };
  const actor = new CurrencyLedger(ctx, env);
  const ledger = cloudflareLedger(env, unit);
  const issue = { kind: "issuance", from: "issuance", to: user.id, amount: "30",
    actor: { mode: "direct", signer: operator.id, principal: operator.id } };
  assert.equal((await ledger.submit(await proposal(unit, "issue", [issue], [operator]))).status, "settled");
  const { app, world, path } = binding;
  const scope = { unit, app, world, path: [...path], parent: null, depth: 0,
    issuer: user.id, delegate: app, valid_until: expires };
  const grants = new Map();
  const wallet = { account: user.id };
  const host = { env, policy: () => policy, walletFor: reader => reader === owner ? wallet.account : null,
    token: ({ account }) => account === user.id ? token : null,
    capability: ({ kind }) => grants.get(kind),
    app: () => assert.fail("host-selected app"),
    user: () => assert.fail("host-selected user"),
    signApp: () => assert.fail("alternate signer") };
  const api = await releaseCurrency(service, broker, host);
  const spend = await link(user, { ...scope, id: "shop", kinds: ["charge"], per_tx: "4", total: "5" });
  return { ...f, runtimeHost: f.host, broker, service, release, host, user, operator, authority, ledger, api,
    calls, grants, wallet, spend, scope, binding };
}

test("#32555 private publisher rotation preserves wallet consent and retires stale currency calls", async t => {
  const f = await setup(t);
  const app = await publisherApp(t, f, { currency: f.host });
  assert.equal(app.binding, f.binding.id);
  const { service } = await openApp(t, f, app);
  const api = await service.currency();
  await assert.rejects(api.charge(charge("no-permission")), refused);
  f.grants.set("charge", f.spend);
  const next = await app.rotate();
  assert.ok(service.signal.aborted);
  await assert.rejects(api.charge(charge("stale-key")), refused);
  const fresh = await publisherApp(t, f, { currency: f.host });
  assert.equal(fresh.binding, next.id);
  const connected = await openApp(t, f, fresh);
  const current = await connected.service.currency();
  assert.equal(await current.charge(charge("renewed")), "success");
  assert.equal((await f.ledger.account(next.key)).available, "3");
  assert.equal((await f.ledger.account(f.user.id)).available, "27");
  const submission = f.calls.find(p => p.intent.idempotency_key === "renewed");
  const signed = f.custody.log(f.id).find(row => row.key === next.key && row.domain === "intent");
  assert.ok(await f.custody.verify(signed, submission.intent));
  const lookup = { unit, account: f.user.id };
  await assert.rejects(current.balance.read(lookup), refused);
  f.grants.set("balance.read", await link(f.user, { ...f.scope, id: "read", kinds: ["balance.read"] }));
  assert.deepEqual(await current.balance.read(lookup), { unit, available: "27", held: "0" });
  assert.ok(f.custody.log(f.id).some(row => row.key === next.key && row.domain === "currency-call"));
  await f.transition("suspend");
  await assert.rejects(current.balance.read(lookup), refused);
  await assert.rejects(current.charge(charge("suspended")), refused);
  assert.ok(await f.custody.verify(signed, submission.intent));
  assert.equal((await f.ledger.account(f.user.id)).available, "27");
});

test("a connected app uses its admitted key and a separate wallet grant on the ledger", async t => {
  const f = await setup(t);
  const { api, grants, user, ledger, binding, calls } = f;
  assert.deepEqual(Object.keys(api).sort(), ["balance", "charge", "escrow", "grant", "purchase", "quote", "transfer"]);
  assert.deepEqual(Object.keys(api.balance), ["read"]);
  assert.ok((await f.release.run({ actions: [{ op: "view" }] })).ok);
  await assert.rejects(api.charge(charge("no-grant")), refused);
  grants.set("charge", f.spend);
  assert.equal(await api.charge(charge("shop")), "success");
  await assert.rejects(api.charge(charge("over-cap")), refused);
  assert.equal((await ledger.account(user.id)).available, "27");
  assert.equal((await ledger.account(binding.key)).available, "3");
  const lookup = { unit, account: user.id };
  await assert.rejects(api.balance.read(lookup), refused);
  grants.set("balance.read", await link(user, { ...f.scope, id: "read", kinds: ["balance.read"] }));
  assert.deepEqual(await api.balance.read(lookup), { unit, available: "27", held: "0" });
  // The rejected over-cap attempt may also have a log entry. Select
  // the settled debit by its signed submission rather than log position.
  const submission = calls.find(p => p.intent.idempotency_key === "shop");
  const intentHash = commitment("intent", submission.intent);
  const tx = await ledger.transaction(commitment("transaction", {
    unit, caller: user.id, nonce: "shop", intentHash,
  }));
  assert.equal(tx.status, "settled");
  assert.equal(tx.app_bindings[0].binding_id, binding.id);
  const evidence = { tx, proposal: submission };
  await f.transition("revoke");
  assert.ok(f.service.signal.aborted);
  await assert.rejects(api.balance.read(lookup), refused);
  assert.equal(await verifyAppTransaction(f.registry, evidence, f.authority.id), true);
});

test("the reader, active wallet and original service must still match", async t => {
  const f = await setup(t);
  const other = await f.admit();
  const waiting = f.pair({ appRelease: f.broker.release });
  await assert.rejects(releaseCurrency(waiting.service, f.broker, f.host));
  waiting.service.disconnect();
  await assert.rejects(releaseCurrency(f.service, other, f.host));
  await assert.rejects(releaseCurrency(f.service, { ...f.broker }, f.host));
  await assert.rejects(releaseCurrency((await f.open()).service, f.broker, f.host));
  f.grants.set("charge", f.spend);
  f.wallet.account = f.operator.id;
  await assert.rejects(f.api.charge(charge("switched")), refused);
  f.wallet.account = f.user.id;
  f.db.sql.exec("DELETE FROM web_sessions WHERE hash=?", f.session);
  await assert.rejects(f.api.charge(charge("signed-out")), refused);
  assert.ok(f.service.signal.aborted);
  assert.equal((await f.ledger.account(f.user.id)).available, "30");
});

test("a disconnect while the wallet is resolving a capability prevents submission", async t => {
  const f = await setup(t);
  const api = await releaseCurrency(f.service, f.broker, {
    ...f.host, capability() { f.service.disconnect(); return f.spend; },
  });
  await assert.rejects(api.charge(charge("cancelled")), refused);
  assert.equal((await f.ledger.account(f.user.id)).available, "30");
  assert.equal(f.registry.resolve(f.id).id, f.binding.id);
});

const spendKey = "currency.charge/platform", balanceKey = "currency.balance.read/platform";
const pin = "c".repeat(64);
function requested({ app, namespace, name }, approval = "standing", purpose, rate) {
  const world = digest(new TextEncoder().encode("world"));
  const base = { currency: unit, app: appGenesis(namespace, world, app).id, world,
    path: name.split("/"), expires: Date.now() + 180000 };
  return { libraries: [{ id: "id.currency", sha256: pin }], priv: {
    askedFor: [{ ...base, op: "currency.charge", per_tx: "9", total: "50", approval,
      ...(purpose !== undefined && { purpose }), ...rate },
      { ...base, op: "currency.balance.read" }], canAskFor: [], noAdditional: true,
  } };
}

async function connectedWallet(t, f, { select = [spendKey], duration = "default",
  caps = { per_tx: "4", total: "5" }, retain, privateKey = f.user.key, confirm } = {}) {
  const shutdown = new AbortController();
  t.after(() => shutdown.abort());
  const account = f.user.id;
  const publicKey = await crypto.subtle.importKey("raw", Buffer.from(account, "hex"), "Ed25519", false, ["verify"]);
  const keys = { publicKey, privateKey: f.user.key };
  const evidence = [], prompts = [], decisions = [];
  const journal = standingJournal({ storage: f.db, provider: "issuer", user: account, keys,
    signal: shutdown.signal, active: user => user === account });
  const policy = createLaunchPolicy({ user: account, keys, journal,
    prompt(model) {
      prompts.push(model);
      return { selected: select, duration, ...(select.includes(spendKey) && { uses: { [spendKey]: caps } }) };
    },
    append(proof) { decisions.push(JSON.parse(proof.record)); return true; },
  });
  const { service, release } = await f.open({ appRelease: f.broker.release,
    runtime: { launchPolicy: policy, grants: new Set([spendKey, balanceKey]), signal: shutdown.signal } });
  const api = await releaseCurrency(service, f.broker, {
    ...f.host, confirm, capability: () => assert.fail("alternate grant"),
    permissions: { policy, privateKey, retain(item) { evidence.push(item); return retain ? retain(item) : item.id; } },
  });
  const run = () => release.run({ actions: [{ op: "view" }] });
  return { api, run, release, prompts, decisions, policy, evidence, stop: () => shutdown.abort() };
}
const spending = (t, approval) => setup(t, { privileges: ids => requested(ids, approval),
  pins: [["id.currency", pin]] });

test("a signed launch mints the same limited Meadowcap across wallets and never supplies balance access", async t => {
  const f = await spending(t);
  const first = await connectedWallet(t, f);
  await assert.rejects(first.api.charge(charge("early")), refused);
  assert.ok((await first.run()).ok);
  assert.match(first.prompts[0].limits[spendKey], /9 per charge.*50 in total/);
  assert.match(first.prompts[0].limits[balanceKey], /Balance only/);
  assert.equal(first.decisions[0].decision, "narrow");
  assert.equal(await first.api.charge(charge("actual")), "success");
  assert.equal(first.evidence.length, 1);
  const [{ id, file, bytes }] = first.evidence;
  assert.equal(descriptor(file), id);
  assert.equal(file.hash, digest(bytes));
  const { link } = JSON.parse(new TextDecoder().decode(bytes));
  assert.equal(await verifies(f.user.id, link.signature, "grant", link.grant), true);
  assert.equal(link.grant.delegate, f.binding.app);
  assert.deepEqual(link.grant.path, f.binding.path);
  assert.deepEqual([link.grant.per_tx, link.grant.total], ["4", "5"]);
  const submission = f.calls.find(p => p.intent.idempotency_key === "actual");
  assert.deepEqual(submission.chains, [[link]]);
  assert.equal(submission.intent.ops[0].actor.capability_id, link.grant.id);
  await assert.rejects(first.api.balance.read({ unit, account: f.user.id }), refused);
  first.stop();
  const next = await connectedWallet(t, f);
  assert.ok((await next.run()).ok);
  assert.deepEqual(next.prompts, []);
  await assert.rejects(next.api.charge(charge("over-total")), refused);
  assert.deepEqual(next.evidence[0].bytes, bytes);
  assert.equal(await next.api.charge({ ...charge("exact"), amount: "2" }), "success");
  assert.equal((await f.ledger.account(f.user.id)).available, "25");
  assert.equal((await f.ledger.account(f.binding.key)).available, "5");
});

test("balance-only approval is independent and withdrawal invalidates the library immediately", async t => {
  const f = await spending(t);
  const view = await connectedWallet(t, f, { select: [balanceKey] });
  assert.ok((await view.run()).ok);
  const query = { unit, account: f.user.id };
  assert.equal((await view.api.balance.read(query)).available, "30");
  await assert.rejects(view.api.charge(charge("no-spend")), refused);
  const [grant] = view.policy.list();
  assert.ok(await view.policy.revoke(grant.publisher, grant.app, grant.id));
  await assert.rejects(view.api.balance.read(query), refused);
  assert.equal(view.decisions.at(-1).decision, "revoke");
});

test("a hybrid approval uses an independent per-charge signature over the threshold", async t => {
  const f = await spending(t, "2"), calls = [];
  const session = await connectedWallet(t, f, { confirm: async (account, intent) => {
    assert.equal(account, f.user.id);
    calls.push(intent);
    return sign(f.user.key, "intent", intent);
  } });
  assert.ok((await session.run()).ok);
  assert.equal(await session.api.charge({ ...charge("small"), amount: "2" }), "success");
  assert.deepEqual(calls, []);
  assert.equal(await session.api.charge(charge("large")), "success");
  assert.equal(calls.length, 1);
  assert.equal(calls[0].ops[0].amount, "3");
});

test("refused signing, missing custody or revocation during storage leaves the ledger alone", async t => {
  for (const reason of ["signer", "storage", "revoke", "once", "deny"]) {
    const f = await spending(t);
    const view = await connectedWallet(t, f, {
      ...(reason === "once" && { duration: "once" }),
      ...(reason === "deny" && { select: [] }),
      ...(reason === "signer" && { privateKey: f.operator.key }),
      async retain(item) {
        if (reason === "revoke") {
          const [grant] = view.policy.list();
          await view.policy.revoke(grant.publisher, grant.app, grant.id);
        }
        return reason === "storage" ? null : item.id;
      },
    });
    assert.ok((await view.run()).ok);
    await assert.rejects(view.api.charge(charge(reason)), refused);
    assert.equal((await f.ledger.account(f.user.id)).available, "30");
  }
});

async function midrun(t, { read = false, marker = false, action = "once", repeat = false,
  cap = "currency.charge", budget, caps, purpose, actual, rate, fail = false } = {}) {
  const op = read ? "currency.balance.read" : "currency.charge";
  const request = { id: "ask", cap: "permission.request",
    args: { scope: { op, currency: unit }, maxUses: 2, expires: Date.now() + 45_000 } };
  const call = { id: "call", cap: read ? op : cap, args: read ? { unit } : charge("worker") };
  if (actual !== undefined) call.args.purpose = actual;
  const requests = [request, call];
  if (repeat) requests.push({ id: "again", cap: op, args: charge("second") });
  const bytes = buildSyntheticRocWasmBytes({}, { wants: "{}", wantsAfterSteps: 2,
    afterUpdateWants: JSON.stringify({ requests }) });
  const f = await setup(t, { bytes, pins: [["id.currency", pin]], privileges(ids) {
    const { priv, libraries } = requested(ids, "standing", purpose, rate);
    return { libraries, priv: { askedFor: [], canAskFor: priv.askedFor, noAdditional: marker } };
  } });
  const events = [], decisions = [], grants = [];
  const account = f.user.id;
  const publicKey = await crypto.subtle.importKey("raw", Buffer.from(account, "hex"), "Ed25519", false, ["verify"]);
  const keys = { publicKey, privateKey: f.user.key };
  const policy = createLaunchPolicy({ user: account, keys, append: () => true,
    prompt(model) { assert.deepEqual(model.added, []); return { selected: [] }; } });
  let handler;
  const { service, release } = await f.open({ appRelease: f.broker.release,
    runtime: { launchPolicy: policy, grants: new Set([spendKey, balanceKey]),
      budget: { ...f.runtime.budget, ...budget },
      escalation: { appKey: f.binding.key, state: escalationState(),
        pause() { events.push("pause"); return () => events.push("resume"); },
        prompt(model) {
          events.push(model.requests[0].scope);
          return [{ action, ...(caps && { caps }) }];
        },
        retain(item) { decisions.push(item); return item.id; },
        currency: effect => handler(effect),
      } } });
  handler = releaseCurrencyEffects(service, f.broker, {
    ...f.host, permissions: { privateKey: keys.privateKey,
      retain(item) { grants.push(item); if (fail) service.disconnect(); return item.id; } },
  });
  const step = { op: "touch", participant: 1, text: "shop" };
  const run = overrides => release.run({ actions: [step, step, { op: "effects" }, { op: "effects" },
    { op: "records" }], ...overrides });
  return { ...f, run, events, decisions, issued: grants,
    balance: async () => (await f.ledger.account(account)).available };
}

test("an admitted Worker requests one charge, signs through the host and cannot pay on replay", async t => {
  const f = await midrun(t, { caps: { per_tx: "3", total: "4" } });
  const result = await f.run();
  assert.equal(result.ok, true, result.reason);
  assert.equal(result.metering.effects, 2);
  assert.equal(await f.balance(), "27");
  assert.equal(f.events[0], "pause");
  assert.equal(f.events[1].app, f.binding.app);
  assert.equal(f.events[1].per_tx, "9");
  assert.equal(f.events.at(-1), "resume");
  assert.equal(f.decisions.length, 1);
  const proof = JSON.parse(new TextDecoder().decode(f.issued[0].bytes));
  assert.equal(proof.decision, f.decisions[0].id);
  assert.equal(proof.link.grant.delegate, f.binding.app);
  assert.deepEqual([proof.link.grant.per_tx, proof.link.grant.total], ["3", "4"]);
  const proposal = f.calls.find(call => call.intent.idempotency_key === "worker");
  assert.deepEqual(proposal.chains, [[proof.link]]);
  assert.equal((await f.run({ replay: [] })).ok, false);
  assert.equal(f.decisions.length, 1);
  assert.equal(await f.balance(), "27");
});

test("a second operation requires remaining consent and is charged separately", async t => {
  for (const action of ["once", "session"]) {
    const f = await midrun(t, { repeat: true, action });
    const result = await f.run();
    assert.equal(result.ok, action === "session", result.reason);
    assert.equal(await f.balance(), action === "once" ? "27" : "24");
  }
});

test("balance reads use the authenticated account and consume no spend permission", async t => {
  const f = await midrun(t, { read: true });
  const result = await f.run();
  assert.equal(result.ok, true, result.reason);
  assert.equal(result.metering.effects, 2);
  assert.equal(await f.balance(), "30");
  const proof = JSON.parse(new TextDecoder().decode(f.issued[0].bytes));
  assert.deepEqual(proof.link.grant.kinds, ["balance.read"]);
  assert.equal(proof.link.grant.per_tx, undefined);
});

test("blocked, refused, mismatched, cancelled and over-budget effects cannot settle", async t => {
  for (const options of [{ marker: true }, { action: "deny" }, { action: "standing" },
    { caps: { per_tx: "2", total: "4" } }, { caps: { per_tx: "12", total: "50" } },
    { cap: "currency.balance.read" }, { fail: true }, { budget: { outputBytes: 1 } }, { budget: { effects: 1 } }]) {
    const f = await midrun(t, options);
    if (options.fail) await assert.rejects(f.run(), /release-unavailable/);
    else assert.equal((await f.run()).ok, false, JSON.stringify(options));
    assert.equal(await f.balance(), "30");
    if (options.marker) assert.deepEqual(f.events, []);
  }
});

test("#32570 signed launch requires the exact charge purpose alongside the approval threshold", async t => {
  const purpose = "tool:pickaxe";
  const f = await setup(t, { privileges: ids => requested(ids, "2", purpose), pins: [["id.currency", pin]] });
  const confirmations = [];
  const first = await connectedWallet(t, f, { confirm: async (account, intent) => {
    confirmations.push(intent.ops[0].purpose);
    return sign(f.user.key, "intent", intent);
  } });
  assert.ok((await first.run()).ok);
  assert.match(first.prompts[0].limits[spendKey], /Only for tool:pickaxe/);
  assert.equal(first.decisions[0].declared.bounds[spendKey].purpose, purpose);
  await assert.rejects(first.api.charge(charge("missing")), refused);
  await assert.rejects(first.api.charge({ ...charge("wrong"), purpose: "tool:shovel" }), refused);
  assert.equal((await f.ledger.account(f.user.id)).available, "30");
  assert.deepEqual(confirmations, []);
  assert.equal(await first.api.charge({ ...charge("valid"), purpose }), "success");
  const { link } = JSON.parse(new TextDecoder().decode(first.evidence[0].bytes));
  assert.deepEqual(link.grant.conditions, [
    { approval: { above: "2" } }, { require: { field: "purpose", is: purpose } },
  ]);
  assert.deepEqual(confirmations, [purpose]);
  assert.equal((await f.ledger.account(f.user.id)).available, "27");
  first.stop();
  const second = await connectedWallet(t, f);
  assert.ok((await second.run()).ok);
  assert.deepEqual(second.prompts, []);
  await assert.rejects(second.api.charge({ ...charge("attempt"), amount: "2", purpose: "Tool:pickaxe" }), refused);
  assert.equal(await second.api.charge({ ...charge("remaining"), amount: "2", purpose }), "success");
  assert.equal((await f.ledger.account(f.user.id)).available, "25");
});

test("#32571 mid-run charge permission binds an exact purpose, including on a single-use request", async t => {
  for (const actual of [undefined, "other", "gear"]) {
    const f = await midrun(t, { purpose: "gear", actual });
    const result = await f.run();
    assert.equal(f.events[1].purpose, "gear");
    assert.equal(result.ok, actual === "gear");
    assert.equal(await f.balance(), actual === "gear" ? "27" : "30");
  }
});

test("#32570 signed charge rate survives an independently opened authenticated wallet", async t => {
  const rate = { rateLimit: 1, rateWindowMs: 8640000000000000 };
  const f = await setup(t, { privileges: ids => requested(ids, "standing", "gear", rate),
    pins: [["id.currency", pin]] });
  const first = await connectedWallet(t, f);
  assert.ok((await first.run()).ok);
  assert.match(first.prompts[0].limits[spendKey], /Charge limit 1 per fixed 8640000000000000 ms window/);
  const scope = first.decisions[0].declared.bounds[spendKey];
  assert.equal(scope.rateWindowMs, rate.rateWindowMs);
  assert.equal(paymentScope(scope).rateLimit, 1);
  for (const field of ["rateLimit", "rateWindowMs"]) {
    const partial = { ...scope };
    delete partial[field];
    assert.throws(() => paymentScope(partial), /capability/);
    for (const bad of [0, -1, 1.5, "1", 2 ** 53, null])
      assert.throws(() => paymentScope({ ...scope, [field]: bad }), /capability/);
  }
  assert.equal(await first.api.charge({ ...charge("gear"), purpose: "gear" }), "success");
  const { link } = JSON.parse(new TextDecoder().decode(first.evidence[0].bytes));
  assert.deepEqual(link.grant.conditions, [{ require: { field: "purpose", is: "gear" } }, rate]);
  first.stop();
  const second = await connectedWallet(t, f);
  assert.ok((await second.run()).ok);
  assert.deepEqual(second.prompts, []);
  await assert.rejects(second.api.charge({ ...charge("again"), amount: "2", purpose: "gear" }), refused);
  assert.deepEqual(second.evidence[0].bytes, first.evidence[0].bytes);
  assert.equal((await f.ledger.account(f.user.id)).available, "27");
});

test("#32571 a session permitting two uses still obeys its signed charge rate", async t => {
  const rate = { rateLimit: 1, rateWindowMs: 8640000000000000 };
  const f = await midrun(t, { action: "session", repeat: true, rate });
  const result = await f.run();
  assert.equal(result.ok, false);
  assert.equal(f.events[1].rateLimit, 1);
  const { link } = JSON.parse(new TextDecoder().decode(f.issued[0].bytes));
  assert.deepEqual(link.grant.conditions, [rate]);
  assert.equal(await f.balance(), "27");
});

async function walletPlayer(t, { display, read = false, later = false, duration = "once",
  fail, selected = [read ? balanceKey : spendKey] } = {}) {
  const op = read ? "currency.balance.read" : "currency.charge";
  const requests = [{ id: "do", cap: op, args: read ? { unit } : { ...charge("worker-launch"), purpose: "gear" } }];
  if (later) requests.unshift({ id: "ask", cap: "permission.request",
    args: { scope: { op, currency: unit }, maxUses: 1, expires: Date.now() + 45_000 } });
  const bytes = buildSyntheticRocWasmBytes({}, { wants: "{}", wantsAfterSteps: 2,
    afterUpdateWants: JSON.stringify({ requests }) });
  const f = await setup(t, { bytes, pins: [["id.currency", pin]], privileges(ids) {
    const { priv, libraries } = requested(ids, "standing", "gear");
    return { libraries, priv: later ? { askedFor: [], canAskFor: priv.askedFor, noAdditional: false } : priv };
  } });
  const publicKey = await crypto.subtle.importKey("raw", Buffer.from(f.user.id, "hex"), "Ed25519", false, ["verify"]);
  const prompts = [], asks = [], records = [], signed = [];
  const stop = new AbortController();
  t.after(() => stop.abort());
  const wallet = await conditionWallet({ user: owner, keys: { publicKey, privateKey: f.user.key },
    signal: stop.signal,
    store: { read: () => undefined },
    denialStore: { read: () => null, append: (key, item) => item.id },
    standing: { storage: f.db, provider: "issuer", active: actor => actor === owner },
    append(item) { signed.push(JSON.parse(item.record)); return true; },
    prompt(model) {
      prompts.push(model);
      return { selected: later ? [] : selected, duration, ...(!later && selected.includes(spendKey) &&
        { uses: { [spendKey]: { per_tx: "3", total: "5" } } }) };
    },
  });
  const currency = { ...f.host, capability: () => assert.fail("alternate grant"), permissions: {
    privateKey: fail === "key" ? f.operator.key : f.user.key,
    retain(item) {
      records.push(item);
      if (fail === "switch") f.wallet.account = f.operator.id;
      return fail === "storage" ? null : item.id;
    },
  } };
  let admitted;
  const app = await publisherApp(t, f, { currency, harness(reader, identity) {
    admitted = identity;
    return { wallet, runtime: { ...f.runtime, grants: new Set([balanceKey, spendKey]),
      escalation: { pause: () => () => {}, ...(display ? { display } :
        { prompt(model) { asks.push(model); return [{ action: "once" }]; } }), retain: item => item.id } } };
  } });
  const player = await app.openPlayer(f.request);
  t.after(player.disconnect);
  const step = { op: "touch", participant: 1, text: "shop" };
  const run = overrides => player.run({ actions: [step, step, { op: "effects" }, { op: "records" }], ...overrides });
  return { ...f, bytes, run, prompts, signed, asks, records, admitted, balance: async () => (await f.ledger.account(f.user.id)).available };
}

test("#32570 one-run approvals pay through the private Worker without another permission prompt", async t => {
  const f = await walletPlayer(t);
  const result = await f.run();
  assert.ok(result.ok, result.reason);
  assert.equal(result.grant, "once");
  assert.equal(result.metering.effects, 1);
  assert.equal(await f.balance(), "27");
  assert.deepEqual(f.asks, []);
  assert.equal(f.prompts.length, 1);
  const { link } = JSON.parse(new TextDecoder().decode(f.records[0].bytes));
  assert.equal(await verifies(f.user.id, link.signature, "grant", link.grant), true);
  assert.equal(link.grant.per_tx, "3");
  assert.equal(link.grant.total, "5");
  assert.deepEqual(link.grant.conditions, [{ require: { field: "purpose", is: "gear" } }]);
  assert.equal(f.signed[0].user, owner);
  assert.equal(f.signed[0].once, true);
  assert.equal((await f.run({ replay: [] })).ok, false);
  assert.equal(await f.balance(), "27");
});

test("#32570 a launch balance read works independently and an unchanged grant carries on reopen", async t => {
  const f = await walletPlayer(t, { read: true, duration: "default" });
  for (let i = 0; i < 2; i++) {
    const result = await f.run();
    assert.ok(result.ok, result.reason);
    assert.equal(result.grant, "standing");
    assert.equal(await f.balance(), "30");
  }
  assert.deepEqual(f.asks, []);
  assert.equal(f.prompts.length, 1);
  assert.equal(f.records.length, 2);
  assert.deepEqual(f.records[1].bytes, f.records[0].bytes);
  const { link } = JSON.parse(new TextDecoder().decode(f.records[0].bytes));
  assert.deepEqual(link.grant.kinds, ["balance.read"]);
  assert.equal(link.grant.per_tx, undefined);
});

test("#32570 only the selected launch scope, active account and trusted signer can pay", async t => {
  for (const options of [{ selected: [] }, { selected: [balanceKey] }, { fail: "storage" },
    { fail: "switch" }, { fail: "key" }]) {
    const f = await walletPlayer(t, options);
    assert.equal((await f.run()).ok, false, JSON.stringify(options));
    assert.deepEqual(f.asks, []);
    assert.equal(await f.balance(), "30");
  }
});

test("#32571 a connected reader can issue a mid-run receipt for its separately identified wallet", async t => {
  const f = await walletPlayer(t, { later: true });
  const result = await f.run();
  assert.ok(result.ok, result.reason);
  assert.equal(f.asks.length, 1);
  assert.equal(result.metering.effects, 2);
  assert.equal(await f.balance(), "27");
});

for (const cap of ["3", "2"]) {
  test(`#32571 Android reader honors a ${cap}-unit cap on a three-unit charge`, { timeout: 15000 }, async t => {
    const win = new EventTarget();
    win.top = win;
    win.location = new URL("https://appassets.androidplatform.net/try/player/?app=arcade&offline=1");
    const surface = { ownerDocument: { defaultView: win, body: { contains: el => el === surface } },
      style: { opacity: "1" }, inert: false, isConnected: true };
    let attached, shown, reply;
    const control = new MessageChannel();
    const display = { kind: "android", surface, admissionPort: control.port1 };
    t.after(() => control.port2.close());
    control.port2.onmessage = ({ data }) => {
      if (data === "cancel") return;
      const ticket = JSON.parse(data);
      attached = ticket;
      const { port1, port2 } = new MessageChannel();
      t.after(() => port2.close());
      port2.onmessage = event => {
        shown = JSON.parse(event.data);
        const compiled = process.env.ID_ANDROID_READER_CLASSPATH;
        // The optional Fleet run uses the same Java admission and prompt
        // classes Gradle just built. Only the WebView and touch are simulated.
        reply = compiled ? JSON.parse(execFileSync("java", ["-cp", compiled,
          "today.developing.id.launchpad.ReaderWire"], { timeout: 5000, encoding: "utf8",
          input: JSON.stringify({ ticket: data, page: win.location.href, marker: "id.permissions/v1/" + ticket.nonce,
            app: f.admitted.app, publisher: f.admitted.publisher, build: f.admitted.buildSha256,
            wasm: Buffer.from(f.bytes).toString("base64"), wire: event.data, cap }) })) :
          { id: shown.id, choices: [{ action: "once", maxUses: 1, expires: shown.requests[0].expires,
            caps: { per_tx: cap, total: cap } }] };
        port2.postMessage(JSON.stringify(reply));
      };
      win.receiver({ data: "id.permissions/v1/" + ticket.nonce, ports: [port1], source: null, isTrusted: true });
    };
    win.addEventListener = (name, listener, options) => {
      if (name === "message") win.receiver = listener;
      else EventTarget.prototype.addEventListener.call(win, name, listener, options);
    };
    const f = await walletPlayer(t, { later: true, display });
    assert.equal(attached, undefined);
    const result = await f.run();
    assert.equal(result.ok, cap === "3", result.reason);
    assert.equal(attached.slug, "arcade");
    assert.deepEqual(attached, { ...f.admitted, slug: "arcade", nonce: attached.nonce });
    assert.equal(shown.app, attached.app);
    assert.equal(shown.publisher, attached.publisher);
    assert.equal(shown.buildSha256, attached.buildSha256);
    assert.equal(shown.requests.length, 1);
    assert.equal(shown.later[0].payment.op, "currency.charge");
    assert.equal(reply.id, shown.id);
    assert.deepEqual(reply.choices[0].caps, { per_tx: cap, total: cap });
    assert.equal(await f.balance(), cap === "3" ? "27" : "30");
    assert.equal(f.records.length, 1);
    const { link } = JSON.parse(new TextDecoder().decode(f.records[0].bytes));
    assert.equal(await verifies(f.user.id, link.signature, "grant", link.grant), true);
    assert.equal(link.grant.per_tx, cap);
    assert.equal(link.grant.total, cap);
    assert.equal(surface.inert, false);
  });
}
