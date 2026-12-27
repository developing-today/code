import assert from "node:assert/strict";
import test from "node:test";
import { makeSuperWorldCtx } from "./e2e-teamwork/helpers/doubles.mjs";
import { CaseRouting } from "../src/payments/case-routing.mjs";
import { CurrencyRegistry } from "../src/payments/currency-registry.mjs";
import { unitSettings } from "../src/payments/registered-unit.mjs";
import { AppBindings } from "../src/payments/app-bindings.mjs";
import { boundApp, verifyAppTransaction } from "../src/payments/app-policy.mjs";
import { paymentAuthority, paymentTokenHash } from "../src/payments/authority.mjs";
import { createCurrencyLibrary } from "../src/payments/currency-library.mjs";
import { CurrencyLedger } from "../src/payments/currency-ledger.mjs";
import { cloudflareLedger } from "../src/payments/ledger-core.mjs";
import { commitment, hex, sign, verifies } from "../src/payments/signing.mjs";
import { proposal, signer } from "./payments/conformance.mjs";

const unit = "platform";
const denied = /Currency request denied/;
const link = async (key, grant) => [{ grant, signature: await sign(key.key, "grant", grant) }];
const request = (idempotency_key, amount = "3") => ({ unit, amount, idempotency_key, valid_until: Date.now() + 120_000 });

async function fixture(t, routed = false) {
  const at = Date.now();
  t.mock.method(Date, "now", () => at);
  const { ctx, db } = makeSuperWorldCtx();
  t.after(() => db.close());
  ctx.id = unit;
  ctx.storage.getAlarm = async () => 1;
  const [operator, publisher, user, peer, old, next, authority, library] =
    await Promise.all(Array.from({ length: 8 }, signer));
  const app = commitment("app", "payments"), namespace = commitment("namespace", "acme");
  const world = commitment("world", "game"), path = ["game", "shop"];
  const policy = { authority: authority.id, issuer: operator.id, operator: operator.id, operator_capability: "admin",
    library: library.id, require_app_bindings: true, transferable: true, revoked_grants: [] };
  const trusted = { owner: publisher.id };
  const registry = new AppBindings(ctx.storage, { operator: operator.id,
    publisher: (ns, id) => ns === namespace && id === app ? trusted.owner : null });
  async function commit(action) {
    const previous = registry.head(app)?.id ?? null;
    const record = { action, app, previous, at };
    if (["bind", "rotate"].includes(action)) Object.assign(record, { namespace, world, path,
      publisher: publisher.id, key: action === "bind" ? old.id : next.id,
      version: action === "bind" ? 1 : 2, custody: "self-hosted" });
    else record.rationale = "review";
    const key = ["bind", "rotate", "appeal", "revoke"].includes(action) ? publisher : operator;
    return registry.commit({ record, signature: await sign(key.key, "app-binding", record) });
  }
  const initial = await commit("bind");
  const submissions = [];
  const callers = {}, tokens = new Map();
  for (const person of [user, old, next]) {
    const token = "idp_" + hex(crypto.getRandomValues(new Uint8Array(32)));
    tokens.set(person.id, token);
    const scopes = ["submit", "account", "after"];
    const chain = await link(person, { unit, id: "session", issuer: person.id, delegate: library.id,
      path: ["payments"], parent: null, depth: 0, kinds: scopes, valid_until: at + 300_000 });
    callers[await paymentTokenHash(token)] = { role: "library", account: person.id, unit, scopes, chain,
      revoked: false, expires: at + 300_000 };
  }
  const env = { APP_BINDINGS: registry, PAYMENT_CALLERS: callers,
    LEDGER_UNITS: { [unit]: policy }, LEDGER_SIGNER: hex(await crypto.subtle.exportKey("pkcs8", authority.key)),
    LEDGER: { idFromName: name => name, get: () => ({ fetch: (url, init) => {
      const message = JSON.parse(init.body);
      if (message.op === "submit") submissions.push(message.value);
      return actor.fetch(new Request(url, init));
    } }) } };
  if (routed) {
    const currencies = new CurrencyRegistry(ctx.storage, { namespace, operator: operator.id, platform: unit,
      treasury: () => null });
    const record = { namespace, unit, kind: "platform", issuer: operator.id, world: null, at,
      label: "Credits", platform_functions: true, transferable: true, revocation: "operator",
      accepts: [unit], provisional_policy: null, rate_type: "fixed" };
    await currencies.register({ record, signature: await sign(operator.key, "currency-registration", record),
      issuerSignature: null });
    env.CURRENCY_REGISTRY = currencies;
    env.LEDGER_UNITS[unit] = unitSettings(currencies, unit, { ...policy, world_owners: [publisher.id] });
    env.CASE_ROUTING = new CaseRouting(ctx.storage, { registry: currencies, operator: operator.id,
      administrator: (id, key) => id === world && key === publisher.id, ledger: () => actor });
  }
  const actor = new CurrencyLedger(ctx, env);
  const ledger = cloudflareLedger(env, unit);
  const issue = { kind: "issuance", from: "issuance", to: user.id, amount: "30",
    actor: { mode: "direct", signer: operator.id, principal: operator.id } };
  assert.equal((await ledger.submit(await proposal(unit, "issue", [issue], [operator]))).status, "settled");
  const cap = { unit, app, world, path, parent: null, depth: 0, issuer: user.id, delegate: app,
    valid_until: at + 300_000 };
  const spend = await link(user, { ...cap, id: "shop", kinds: ["charge"], per_tx: "6", total: "8" });
  const balance = await link(user, { ...cap, id: "read", kinds: ["balance.read"] });
  const host = { env, policy: () => env.LEDGER_UNITS[unit], user: () => user.id, app: () => boundApp(registry, app),
    token: ({ account }) => tokens.get(account),
    capability: ({ kind }) => kind === "balance.read" ? balance : spend,
    signApp: (id, key, domain, body) => {
      assert.equal(id, app);
      return sign([old, next].find(pair => pair.id === key).key, domain, body);
    },
    confirm: (id, intent) => sign([user, peer].find(pair => pair.id === id).key, "intent", intent),
  };
  const { app: api } = createCurrencyLibrary(host);
  async function last() {
    const entry = (await ledger.log(0, 100)).at(-1);
    return { tx: await ledger.transaction(entry.record.tx_id), proposal: submissions.at(-1) };
  }
  async function worker(account, route, body) {
    const req = new Request("https://test.invalid/payments/" + unit + "/" + route, {
      method: body ? "POST" : "GET", headers: { authorization: "Bearer " + tokens.get(account),
        "content-type": "application/json" }, body: body ? JSON.stringify(body) : undefined,
    });
    return paymentAuthority(req, env);
  }
  return { api, host, registry, actor, ledger, authority, old, next, user, peer, trusted, app,
    initial, commit, last, worker, spend, policy };
}

test("#32555 rotation preserves app-scoped spending limits and same-millisecond signed history", async t => {
  const f = await fixture(t);
  assert.equal(await f.api.charge(request("one")), "success");
  const before = await f.last();
  assert.equal(before.tx.app_bindings[0].binding_id, f.initial.id);
  assert.equal(before.tx.proposal_hash, commitment("proposal", before.proposal));
  assert.equal(await verifyAppTransaction(f.registry, before, f.authority.id), true);
  const rotated = await f.commit("rotate");
  assert.equal(rotated.at, before.tx.at);
  assert.equal((await f.worker(f.old.id, "account")).status, 403);
  assert.equal((await f.worker(f.user.id, "submit", before.proposal)).status, 403);
  assert.equal(await verifyAppTransaction(f.registry, before, f.authority.id), true);
  assert.equal(await f.api.charge(request("two", "5")), "success");
  const after = await f.last();
  assert.equal(after.tx.app_bindings[0].binding_id, rotated.id);
  assert.equal(after.tx.app_bindings[0].key, f.next.id);
  assert.deepEqual(after.proposal.chains, [f.spend]);
  assert.equal(before.tx.ops[0].actor.chain_hash, after.tx.ops[0].actor.chain_hash);
  await assert.rejects(f.api.charge(request("over", "1")), denied);
  assert.equal((await f.ledger.account(f.user.id)).available, "22");
  assert.equal(await verifyAppTransaction(f.registry, after, f.authority.id), true);
  await f.commit("revoke");
  await assert.rejects(f.api.charge(request("rejected", "1")), denied);
  await assert.rejects(f.api.balance.read({ unit, account: f.user.id }), denied);
  assert.equal(await verifyAppTransaction(f.registry, after, f.authority.id), true);
  assert.equal(await verifyAppTransaction(f.registry, before, f.authority.id), true);
  const forged = structuredClone(before);
  forged.tx.app_bindings[0].binding_id = rotated.id;
  assert.equal(await verifyAppTransaction(f.registry, forged, f.authority.id), false);
  assert.equal(await verifyAppTransaction(f.registry, { ...before, proposal: after.proposal }, f.authority.id), false);
});

test("#32555 a suspension between signing and SQLite commit cannot debit or consume the grant", async t => {
  const f = await fixture(t);
  const schedule = f.actor.schedule.bind(f.actor);
  f.actor.schedule = async at => {
    f.actor.schedule = schedule;
    await f.commit("suspend");
    await schedule(at);
  };
  await assert.rejects(f.api.charge(request("raced", "6")), denied);
  const { tx } = await f.last();
  assert.equal(tx.status, "failed");
  assert.equal(tx.reason, "app-binding-changed");
  assert.deepEqual(tx.outputs, []);
  assert.equal((await f.ledger.account(f.user.id)).available, "30");
  assert.equal((await f.ledger.account(f.old.id)).available, "0");
  await assert.rejects(f.api.transfer({ ...request("suspended"), to: f.peer.id }), denied);
  await f.commit("appeal");
  await assert.rejects(f.api.balance.read({ unit, account: f.user.id }), denied);
  await f.commit("reinstate");
  assert.equal(await f.api.charge(request("restored", "6")), "success");
  assert.equal((await f.ledger.account(f.user.id)).available, "24");
});

test("#32555 direct parties do not bypass revocation of the proposing app", async t => {
  const f = await fixture(t);
  const move = { ...request("transfer"), to: f.peer.id };
  assert.equal(await f.api.transfer(move), "success");
  const prior = await f.last();
  assert.equal(prior.tx.app_bindings[0].binding_id, f.initial.id);
  assert.equal(await verifyAppTransaction(f.registry, prior, f.authority.id), true);
  const confirm = f.host.confirm;
  f.host.confirm = async (...args) => {
    const signature = await confirm(...args);
    if (args[0] === f.peer.id) await f.commit("revoke");
    return signature;
  };
  await assert.rejects(f.api.transfer({ ...move, idempotency_key: "revoked" }), denied);
  assert.equal((await f.ledger.account(f.peer.id)).available, "3");
  assert.equal(await verifyAppTransaction(f.registry, prior, f.authority.id), true);
});

test("#32555 current publisher and required registry are checked even with an old static app map", async t => {
  const f = await fixture(t);
  const read = { unit, account: f.user.id };
  assert.equal((await f.api.balance.read(read)).available, "30");
  f.policy.apps = { [f.old.id]: f.trusted.owner };
  f.policy.bindings = { [f.old.id]: { app: f.app, world: f.initial.world, path: f.initial.path } };
  const owner = f.trusted.owner;
  f.trusted.owner = null;
  await assert.rejects(f.api.balance.read(read), denied);
  f.trusted.owner = owner;
  const cached = boundApp(f.registry, f.app);
  f.host.app = () => cached;
  f.host.env.APP_BINDINGS = undefined;
  await assert.rejects(f.api.charge(request("offline")), denied);
  assert.equal((await f.worker(f.old.id, "account")).status, 403);
  assert.equal((await f.ledger.account(f.user.id)).available, "30");
});

test("#32555 app evidence and escalation recheck at commit, then remain verifiable after revocation", async t => {
  const f = await fixture(t, true);
  await f.api.charge(request("pay"));
  const { tx } = await f.last();
  const result = await f.ledger.verify(tx.tx_id);
  const record = { unit, tx_id: tx.tx_id, account: f.old.id, digest: result.digest,
    idempotency_key: "receipt", valid_until: Date.now() + 120_000 };
  const after = { record, signature: await sign(f.old.key, "after", record) };
  const direct = { ...record, idempotency_key: "direct", target: "site" };
  await assert.rejects(f.ledger.escalate({ record: direct, signature: await sign(f.old.key, "escalate", direct) }),
    /bad-request/);
  const flag = { ...record, idempotency_key: "flag", target: "world" };
  const escalate = { record: flag, signature: await sign(f.old.key, "escalate", flag) };
  const schedule = f.actor.schedule.bind(f.actor);
  for (const [action, proof] of [["escalate", escalate], ["after", after]]) {
    f.actor.schedule = async at => {
      f.actor.schedule = schedule;
      await f.commit("suspend");
      await schedule(at);
    };
    await assert.rejects(f.ledger[action](proof), /bad-request/);
    await f.commit("reinstate");
    const queue = await f.ledger.queue(f.old.id);
    assert.equal(queue.items.length, 1);
    assert.deepEqual(queue.items[0].escalations, []);
  }
  const raised = await f.ledger.escalate(escalate);
  assert.equal(raised.record.detail.site, null);
  assert.equal(raised.record.detail.world_id, commitment("world", "game"));
  const event = await f.ledger.after(after);
  assert.equal(event.record.detail.app_bindings[0].binding_id, f.registry.head(f.app).id);
  await f.commit("revoke");
  const current = await f.ledger.verify(tx.tx_id);
  assert.equal(current.receipts.find(row => row.account === f.old.id).evidence.hash, event.hash);
  assert.ok(await verifies(f.authority.id, event.signature, "event", event.record));
  assert.ok(await verifies(f.old.id, event.record.detail.signature, "after", event.record.detail.record));
});
