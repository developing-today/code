// Exercise the real Worker/DO envelope over HTTP with independent caller
// keys. No private LedgerCore handle is exposed by the test entry point.
import assert from "node:assert/strict";
import { mkdtemp, rm } from "node:fs/promises";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { build } from "esbuild";
import { paymentTokenHash } from "../src/payments/authority.mjs";
import { commitment, hex, sign, verifies } from "../src/payments/signing.mjs";
import { proposal, signer } from "./payments/conformance.mjs";

const require = createRequire(import.meta.url);
const { Miniflare, convertV4MiniflareOptions } = createRequire(require.resolve("wrangler"))("miniflare");
const direct = ({ id }) => ({ mode: "direct", signer: id, principal: id });
const unit = "platform";

test("#32537 workerd serializes duplicate submissions, restart, contest, appeal and live withdrawal", async t => {
  const [authority, admin, library, alice, bob, stranger] = await Promise.all(Array.from({ length: 6 }, signer));
  const policy = { issuer: admin.id, operator: admin.id, admin_id: "operations-7", authority: authority.id,
    operator_capability: "review-1", library: library.id, revocation: "operator", revoked_grants: [] };
  const adminActor = { ...direct(admin), admin_id: policy.admin_id, capability_id: policy.operator_capability };
  const callers = {}, scopes = ["account", "statement", "hold-read", "submit", "after", "contest"];
  const expires = Date.now() + 300_000;
  for (const account of [admin, alice, bob, stranger]) {
    const token = "idp_" + hex(crypto.getRandomValues(new Uint8Array(32)));
    account.token = token;
    const grant = { unit, issuer: account.id, delegate: library.id, id: "read-" + account.id,
      valid_until: expires, parent: null, depth: 0, kinds: scopes, path: ["payments"] };
    const access = account === admin ? { role: "admin", scopes: [...scopes, "appeal"] } :
      { role: "library", scopes, chain: [{ grant, signature: await sign(account.key, "grant", grant) }] };
    callers[await paymentTokenHash(token)] = { unit, account: account.id, expires, revoked: false, ...access };
  }
  const secret = hex(await crypto.subtle.exportKey("pkcs8", authority.key));
  const { outputFiles } = await build({
    stdin: { resolveDir: fileURLToPath(new URL("../", import.meta.url)), contents: `
      export { CurrencyLedger } from "./src/payments/currency-ledger.mjs";
      export { default } from "./src/payments/authority.mjs";
    ` },
    bundle: true, format: "esm", write: false, external: ["node:*", "cloudflare:*"],
  });
  const path = await mkdtemp(join(tmpdir(), "id-payments-"));
  let worker;
  t.after(async () => {
    try { await worker?.dispose(); } finally { await rm(path, { recursive: true, force: true }); }
  });
  async function start() {
    await worker?.dispose();
    const options = { cf: {}, resourcePersistencePath: path, isolatedResourcePersistencePath: path,
      durableObjectsPersist: path, workers: [{
        name: "payment-authority", compatibilityDate: "2026-10-01", compatibilityFlags: ["nodejs_compat"],
        modules: [{ type: "ESModule", path: "authority.mjs", contents: outputFiles[0].text }],
        bindings: { LEDGER_UNITS: { [unit]: policy }, LEDGER_SIGNER: secret, PAYMENT_CALLERS: callers },
        durableObjects: { LEDGER: { className: "CurrencyLedger", useSQLite: true } },
      }] };
    worker = new Miniflare(convertV4MiniflareOptions ? convertV4MiniflareOptions(options) : options);
    await worker.ready;
  }
  async function call(who, path, value, status = 200) {
    const headers = { "content-type": "application/json" };
    if (who) headers.authorization = "Bearer " + who.token;
    const response = await worker.dispatchFetch("https://test.invalid/payments/" + unit + "/" + path, {
      method: value === undefined ? "GET" : "POST", headers, body: JSON.stringify(value),
    });
    const raw = await response.text();
    assert.equal(response.status, status, path + " returned HTTP " + response.status);
    assert.equal(response.headers.get("cache-control"), "private, no-store");
    for (const token of [alice.token, bob.token, admin.token, secret]) assert.ok(!raw.includes(token));
    return JSON.parse(raw);
  }
  const submit = async (who, nonce, op, keys = [who]) =>
    call(who, "submit", await proposal(unit, nonce, [op], keys));
  const verify = async tx => {
    const proof = await call(null, "verify/" + encodeURIComponent(tx.tx_id));
    assert.equal(proof.record.tx_id, tx.tx_id);
    assert.equal(proof.digest, commitment("outputs", proof.record));
    assert.ok(await verifies(authority.id, proof.signature, "outputs", proof.record));
    assert.ok(!("ops" in proof.record));
    return proof;
  };
  const evidence = async (who, type, proof, extra = {}) => {
    const record = { unit, account: who.id, tx_id: proof.record.tx_id, digest: proof.digest,
      valid_until: expires, idempotency_key: type + "-one", ...extra };
    return { record, signature: await sign(who.key, type, record) };
  };
  await start();
  await call(null, "statement", undefined, 401);
  const mint = { kind: "issuance", from: "issuance", to: alice.id, amount: "21", actor: direct(admin) };
  assert.equal((await submit(admin, "mint", mint)).status, "settled");
  const movement = { kind: "transfer", from: alice.id, to: bob.id, amount: "7", actor: direct(alice) };
  const payment = await proposal(unit, "pay", [movement], [alice, bob]);
  await call(stranger, "submit", payment, 403);
  const [sale, ...retries] = await Promise.all(Array.from({ length: 8 }, () => call(alice, "submit", payment)));
  assert.equal(sale.status, "settled");
  for (const retry of retries) assert.deepEqual(retry, sale);
  const original = await verify(sale);
  const signed = await evidence(alice, "after", original);
  const acknowledgment = await call(alice, "after", signed);
  assert.ok(await verifies(authority.id, acknowledgment.signature, "event", acknowledgment.record));
  const freezeOp = { kind: "freeze", from: alice.id, actor: adminActor, rationale: "review" };
  const freeze = await submit(admin, "freeze", freezeOp);
  assert.equal(freeze.status, "settled");
  const refusal = await submit(alice, "again", movement, [alice, bob]);
  assert.equal(refusal.reason, "frozen");
  await call(null, "verify/" + encodeURIComponent(refusal.tx_id), undefined, 404);
  await submit(admin, "credit", { ...mint, amount: "2" });
  const drain = await submit(admin, "drain", { kind: "revocation", from: alice.id, to: "revoked",
    amount: "3", freeze_id: freeze.tx_id, actor: adminActor });
  const revocation = await verify(drain);
  assert.equal(revocation.policy.class, "C");
  assert.equal(revocation.record.instruments[0].freeze_id, freeze.tx_id);
  const frozen = await verify(freeze);
  const contest = await call(alice, "contest", await evidence(alice, "contest", frozen, { rationale: "mistake" }));
  await start();
  assert.deepEqual(await call(alice, "after", signed), acknowledgment);
  const held = await call(alice, "account");
  assert.equal(held.frozen_by, freeze.tx_id);
  assert.equal(held.available, "13");
  assert.equal((await call(bob, "account")).available, "7");
  const decision = await evidence(admin, "appeal", frozen, { contest_id: contest.hash, admin_id: policy.admin_id,
    capability_id: policy.operator_capability, decision: "upheld", rationale: "resolved" });
  await call(bob, "appeal", decision, 403);
  await call(admin, "appeal", decision);
  assert.equal((await call(alice, "account")).frozen_by, undefined);
  const final = await verify(freeze);
  assert.deepEqual(final.record, frozen.record);
  assert.equal(final.contests.length, 1);
  assert.equal(final.appeals.length, 1);
  const page = await call(alice, "statement?limit=1");
  assert.equal(page.items.length, 1);
  const more = await call(alice, "statement?after=" + page.next);
  assert.equal(more.items.filter(item => item.tx_id === sale.tx_id).length, 1);
  assert.deepEqual(more.items.find(item => item.tx_id === sale.tx_id).counterparties, [bob.id]);
  assert.deepEqual((await call(stranger, "statement")).items, []);
  await call(stranger, "statement?account=" + alice.id, undefined, 400);
  policy.revoked_grants.push("read-" + alice.id, policy.operator_capability);
  await start();
  await call(alice, "statement", undefined, 403);
  await call(admin, "appeal", decision, 403);
  const restored = await verify(sale);
  assert.deepEqual(restored.record, original.record);
  assert.deepEqual(restored.receipts.find(row => row.account === alice.id).evidence, acknowledgment);
  assert.equal((await call(bob, "statement")).items.length, 1);
  t.diagnostic(JSON.stringify({ concurrentSubmissions: 8, settledTransfers: 1, restarts: 2,
    frozenCredits: 2, revoked: 3, finalAvailable: 13, appeals: 1, withdrawnCallers: 2 }));
});
