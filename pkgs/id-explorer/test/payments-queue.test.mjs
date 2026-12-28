import assert from "node:assert/strict";
import test from "node:test";
import { setTimeout as delay } from "node:timers/promises";
import { makeSuperWorldCtx } from "./e2e-teamwork/helpers/doubles.mjs";
import { proposal, signer } from "./payments/conformance.mjs";
import { paymentAuthority, paymentTokenHash } from "../src/payments/authority.mjs";
import { CurrencyLedger } from "../src/payments/currency-ledger.mjs";
import { cloudflareLedger } from "../src/payments/ledger-core.mjs";
import { commitment, hex, sign, verifies } from "../src/payments/signing.mjs";

const unit = "token";
const direct = key => ({ mode: "direct", signer: key.id, principal: key.id });

async function fixture(t, receipt_ms = 60_000) {
  const { ctx, db, setExecHook } = makeSuperWorldCtx();
  t.after(() => db.close());
  const [admin, buyer, shop, owner, outsider, authority, library] =
    await Promise.all(Array.from({ length: 7 }, signer));
  const policy = { authority: authority.id, issuer: admin.id, operator: admin.id, operator_capability: "admin-1",
    library: library.id, world_owners: [owner.id], receipt_ms, revoked_grants: [], disabled_keys: [] };
  let object, alarm = null;
  ctx.id = unit;
  ctx.storage.getAlarm = async () => alarm;
  ctx.storage.setAlarm = async at => { alarm = at; };
  const env = {
    PAYMENT_CALLERS: {}, LEDGER_UNITS: { [unit]: policy },
    LEDGER_SIGNER: hex(await crypto.subtle.exportKey("pkcs8", authority.key)),
    LEDGER: { idFromName: id => id, get: () => ({ fetch: (url, init) => object.fetch(new Request(url, init)) }) },
  };
  const restart = () => { object = new CurrencyLedger(ctx, env); };
  restart();
  const ledger = cloudflareLedger(env, unit);
  for (const user of [admin, buyer, shop, owner, outsider]) {
    user.token = "idp_" + hex(crypto.getRandomValues(new Uint8Array(32)));
    const expires = Date.now() + 300_000;
    const scopes = ["queue", "escalate", "escalations", "after", "contest"];
    const grant = { issuer: user.id, delegate: library.id, unit, id: "read-" + user.id, kinds: scopes,
      path: ["payments"], parent: null, depth: 0, valid_until: expires };
    user.caller = { account: user.id, unit, expires, revoked: false, scopes, ...(user === admin ? { role: "admin" } :
      { role: "library", chain: [{ grant, signature: await sign(user.key, "grant", grant) }] }) };
    env.PAYMENT_CALLERS[await paymentTokenHash(user.token)] = user.caller;
  }
  async function call(user, path, body, status = 200) {
    const headers = { "content-type": "application/json" };
    if (user) headers.authorization = "Bearer " + user.token;
    const result = await paymentAuthority(new Request("https://test.invalid/payments/" + unit + "/" + path, {
      method: body === undefined ? "GET" : "POST", headers,
      body: body === undefined ? undefined : JSON.stringify(body),
    }), env);
    assert.equal(result.headers.get("cache-control"), "private, no-store");
    assert.equal(result.status, status, path + " returned " + result.status);
    return result.json();
  }
  async function proof(user, action, tx, nonce, fields = {}) {
    const record = { unit, tx_id: tx.tx_id, digest: tx.digest, account: user.id, idempotency_key: nonce,
      valid_until: Date.now() + 300_000, ...fields };
    return { record, signature: await sign(user.key, action, record) };
  }
  async function submit(nonce, ops, keys) {
    const tx = await ledger.submit(await proposal(unit, nonce, ops, keys));
    assert.equal(tx.status, "settled", tx.reason);
    const result = await ledger.verify(tx.tx_id);
    return { tx_id: tx.tx_id, digest: result.digest, deadline: result.policy.deadline };
  }
  const sale = nonce => submit(nonce, [
    { kind: "transfer", from: buyer.id, to: shop.id, amount: "3", actor: direct(buyer) },
  ], [buyer, shop]);
  const mint = await submit("mint", [
    { kind: "issuance", from: "issuance", to: buyer.id, amount: "30", actor: direct(admin) },
  ], [admin]);
  return { admin, buyer, shop, owner, outsider, authority, policy, ledger, restart, call, submit, mint, sale, proof,
    setExecHook };
}

test("#32538 silence leaves a durable per-party queue until signed or contested", async t => {
  const { admin, buyer, shop, owner, outsider, authority, ledger, call, sale, proof, restart } = await fixture(t, 1);
  const tx = await sale("purchase");
  await delay(Math.max(1, tx.deadline - Date.now() + 1));
  const [item] = (await call(shop, "queue")).items;
  assert.equal(item.tx_id, tx.tx_id);
  assert.equal(item.digest, tx.digest);
  assert.equal(item.state, "absent");
  assert.deepEqual(item.escalations, []);
  const request = await proof(shop, "escalate", tx, "help", { target: "both" });
  const [event, replay] = await Promise.all([call(shop, "escalate", request), call(shop, "escalate", request)]);
  assert.deepEqual(replay, event);
  assert.ok(await verifies(authority.id, event.signature, "event", event.record));
  assert.equal(event.hash, commitment("entry", { record: event.record, signature: event.signature }));
  assert.deepEqual(event.record.detail.record, request.record);
  assert.ok(await verifies(shop.id, event.record.detail.signature, "escalate", request.record));
  restart();
  assert.deepEqual((await call(shop, "queue")).items, [{ ...item, escalations: [
    { id: event.hash, at: event.record.at, target: "both" },
  ] }]);
  assert.deepEqual((await call(admin, "escalations")).items, [event]);
  assert.deepEqual((await call(owner, "escalations")).items, [event]);
  assert.deepEqual((await call(outsider, "queue")).items, []);
  const buyerQueue = (await call(buyer, "queue")).items.find(row => row.tx_id === tx.tx_id);
  assert.deepEqual(buyerQueue.escalations, []);
  const published = await call(null, "verify/" + encodeURIComponent(tx.tx_id));
  assert.equal(JSON.stringify(published).includes(event.hash), false);
  assert.equal(JSON.stringify(published).includes(owner.id), false);
  assert.deepEqual(published.appeals, []);
  const receipt = await call(shop, "after", await proof(shop, "after", tx, "late"));
  assert.equal(receipt.record.detail.late, true);
  assert.deepEqual((await call(shop, "queue")).items, []);
  assert.deepEqual((await call(admin, "escalations")).items, []);
  assert.deepEqual((await call(owner, "escalations")).items, []);
  assert.deepEqual(await call(shop, "escalate", request), event);
  await call(shop, "escalate", await proof(shop, "escalate", tx, "closed", { target: "site" }), 400);
  assert.deepEqual((await call(buyer, "queue")).items.at(-1), buyerQueue);
  await call(buyer, "contest", await proof(buyer, "contest", tx, "object", { rationale: "incorrect" }));
  restart();
  assert.equal((await call(buyer, "queue")).items.some(row => row.tx_id === tx.tx_id), false);
  assert.deepEqual((await ledger.log(0, 100)).filter(row => row.record.state === "escalate"), [event]);
});

test("#32538 queue and audience scopes, exact links, rotation and atomic retries", async t => {
  const { admin, buyer, shop, owner, outsider, policy, ledger, call, sale, proof, setExecHook } = await fixture(t);
  const tx = await sale("sale");
  await call(null, "queue", undefined, 401);
  await call(shop, "queue?account=" + buyer.id, undefined, 400);
  await call(shop, "queue?limit=0", undefined, 400);
  await call(shop, "escalations", undefined, 403);
  const originalScopes = shop.caller.scopes;
  shop.caller.scopes = ["after", "contest"];
  await call(shop, "queue", undefined, 403);
  shop.caller.scopes = originalScopes;
  const request = await proof(shop, "escalate", tx, "help", { target: "site" });
  await call(buyer, "escalate", request, 403);
  await call(shop, "escalate", { ...request, signature: "0".repeat(128) }, 400);
  await call(outsider, "escalate", await proof(outsider, "escalate", tx, "help", { target: "world" }), 400);
  for (const override of [{ target: "any" }, { valid_until: 1 }, { digest: commitment("outputs", {}) },
    { reason: "sensitive text" }])
    await call(shop, "escalate", await proof(shop, "escalate", tx, "help", { target: "site", ...override }), 400);
  policy.revoked_grants.push(shop.caller.chain[0].grant.id);
  await call(shop, "queue", undefined, 403);
  await call(shop, "escalate", request, 403);
  policy.revoked_grants.length = 0;
  const before = await ledger.log(0, 100);
  setExecHook(sql => { if (sql.startsWith("INSERT INTO ledger_escalation")) throw Error("index failure"); });
  await call(shop, "escalate", request, 503);
  setExecHook(null);
  assert.deepEqual(await ledger.log(0, 100), before);
  const first = await call(shop, "escalate", request);
  assert.deepEqual((await call(owner, "escalations")).items, []);
  assert.deepEqual((await call(admin, "escalations")).items, [first]);
  await call(shop, "after", await proof(shop, "after", tx, "help"), 400);
  await call(shop, "escalate", await proof(shop, "escalate", tx, "help", { target: "world" }), 400);
  await call(shop, "escalate", await proof(shop, "escalate", tx, "again", { target: "site" }), 400);
  const other = await proof(shop, "escalate", tx, "more", { target: "world" });
  policy.world_owners = [];
  await call(shop, "escalate", other, 400);
  policy.world_owners = [owner.id];
  const second = await call(shop, "escalate", other);
  assert.deepEqual((await call(admin, "escalations")).items, [first]);
  assert.deepEqual((await call(owner, "escalations")).items, [second]);
  policy.world_owners = [outsider.id];
  await call(owner, "escalations", undefined, 403);
  assert.deepEqual((await call(outsider, "escalations")).items, []);
  assert.equal((await call(shop, "queue")).items[0].escalations.length, 2);
  await call(shop, "contest", await proof(shop, "contest", tx, "object", { rationale: "dispute" }));
  assert.deepEqual((await call(admin, "escalations")).items, []);
});

test("#32538 pagination omits failures and unilateral actions, Class B closes on valid phase evidence", async t => {
  const { buyer, shop, admin, call, sale, mint, submit, ledger, proof, policy } = await fixture(t);
  const original = await sale("first");
  const failed = await ledger.submit(await proposal(unit, "forged", [
    { kind: "transfer", from: buyer.id, to: shop.id, amount: "4", actor: direct(buyer) },
  ], [buyer]));
  assert.equal(failed.status, "failed");
  const phase = await submit("hold", [{ kind: "hold", from: buyer.id, to: shop.id, actor: direct(buyer),
    amount: "3", custodian: "escrow", hold_id: "hold", conditions: "private-terms",
    expires: Date.now() + 300_000, on_expiry: "refund" }], [buyer]);
  const blocked = await submit("freeze", [{ kind: "freeze", from: shop.id, rationale: "review",
    actor: { ...direct(admin), admin_id: admin.id, capability_id: policy.operator_capability } }], [admin]);
  const page = await call(shop, "queue?limit=1");
  assert.deepEqual(page.items.map(item => item.tx_id), [original.tx_id]);
  assert.ok(page.next);
  const tail = await call(shop, "queue?after=" + page.next);
  assert.equal(tail.next, null);
  assert.deepEqual(tail.items.map(item => item.tx_id), [phase.tx_id]);
  assert.equal(tail.items[0].class, "B");
  assert.equal(tail.items[0].state, "pending");
  assert.equal(JSON.stringify(tail).includes("private-terms"), false);
  await call(shop, "escalate", await proof(shop, "escalate", blocked, "no", { target: "site" }), 400);
  await call(shop, "after", await proof(shop, "after", phase, "confirm"), 400);
  await call(shop, "after", await proof(shop, "after", phase, "confirm",
    { next_intent: commitment("intent", { step: 2 }) }));
  assert.deepEqual((await call(shop, "queue")).items.map(item => item.tx_id), [original.tx_id]);
  await call(buyer, "after", await proof(buyer, "after", mint, "mint-receipt"));
  assert.deepEqual((await call(buyer, "queue?limit=1")).items.map(item => item.tx_id), [original.tx_id]);
});
