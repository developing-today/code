// Browser wallet, real SQLite ledger and Ed25519 signer. No live wallet,
// persistent key material or provider requests.
import assert from "node:assert/strict";
import { build } from "esbuild";
import { chromium } from "playwright-core";
import { CurrencyLedger } from "../src/payments/currency-ledger.mjs";
import { cloudflareLedger } from "../src/payments/ledger-core.mjs";
import { setupPhaseSigner } from "../src/payments/phase-signer.mjs";
import { reviewPhase } from "../src/payments/phase-verify.mjs";
import { commitment, hex, sign, verifies } from "../src/payments/signing.mjs";
import { catalogDb } from "./catalog-db.mjs";
import { makeSuperWorldCtx } from "./e2e-teamwork/helpers/doubles.mjs";
import { proposal, signer } from "./payments/conformance.mjs";

const source = (await build({ entryPoints: ["src/payments/phase-view.mjs"],
  bundle: true, write: false, platform: "browser", format: "esm" })).outputFiles[0].text;
const { ctx, db } = makeSuperWorldCtx();
const prefs = catalogDb();
const [admin, authorityKey, alice, bob] = await Promise.all(Array.from({ length: 4 }, signer));
const unit = "credits", account = alice.id, authority = authorityKey.id;
const policy = { authority, issuer: admin.id, operator: admin.id, admin_id: "operator-1",
  operator_capability: "issue", revoked_grants: [], disabled_keys: [], receipt_ms: 60_000, revocation: "operator" };
const direct = p => ({ mode: "direct", principal: p.id, signer: p.id });
let ledger, alarm = null;
ctx.id = unit;
ctx.storage.getAlarm = async () => alarm;
ctx.storage.setAlarm = async at => { alarm = at; };
const env = { LEDGER_UNITS: { [unit]: policy },
  LEDGER_SIGNER: hex(await crypto.subtle.exportKey("pkcs8", authorityKey.key)),
  LEDGER: { idFromName: id => id, get: () => ({ fetch: (url, init) => ledger.fetch(new Request(url, init)) }) } };
ledger = new CurrencyLedger(ctx, env);
const service = cloudflareLedger(env, unit);
async function settle(nonce, op, parties) {
  const before = await proposal(unit, nonce, [op], parties);
  const tx = await service.submit(before);
  assert.equal(tx.status, "settled", tx.reason);
  return { proposal: before, tx_id: tx.tx_id };
}
await settle("mint", { kind: "issuance", from: "issuance", to: account, amount: "9007199254741993",
  actor: direct(admin) }, [admin]);
const pay = amount => ({ kind: "transfer", from: account, to: bob.id, amount, actor: direct(alice) });
const plain = await settle("plain", pay("9007199254740993"), [alice, bob]);
const mismatch = await settle("mismatch", pay("5"), [alice, bob]);
mismatch.proposal = await proposal(unit, "mismatch", [pay("6")], [alice, bob]);
const held = await settle("reserve", { kind: "hold", from: account, to: bob.id, amount: "7",
  actor: direct(alice), custodian: "escrow", hold_id: "order", conditions: "delivery proof",
  expires: Date.now() + 300_000, on_expiry: "refund" }, [alice]);
const nextIntent = (await proposal(unit, "release", [{ kind: "release", from: account, to: bob.id, amount: "7",
  actor: { ...direct(admin), capability_id: policy.operator_capability }, rationale: "delivery", hold_id: "order" }],
[admin])).intent;
const frozen = await settle("freeze", { kind: "freeze", from: account, rationale: "check",
  actor: { ...direct(admin), admin_id: policy.admin_id, capability_id: policy.operator_capability } }, [admin]);
const origin = "https://phase.test/";
const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN || undefined });
try {
  const context = await browser.newContext({ viewport: { width: 390, height: 840 }, hasTouch: true });
  const page = await context.newPage();
  page.setDefaultTimeout(12_000);
  const calls = [], errors = [];
  page.on("pageerror", error => errors.push(String(error)));
  await context.route("**/*", route => {
    const url = route.request().url();
    if (url === origin) return route.fulfill({ contentType: "text/html",
      headers: { "content-security-policy": "default-src 'self'; connect-src 'none'" },
      body: '<!doctype html><meta name="viewport" content="width=device-width,initial-scale=1"><main></main>' });
    if (url === origin + "view.mjs") return route.fulfill({ contentType: "text/javascript", body: source });
    errors.push("unexpected network request");
    return route.abort();
  });

  const initialize = () => setupPhaseSigner(prefs, {
    user: account, ledger: selected => { assert.equal(selected, unit); return service; },
    active: id => id === account,
    sign: (id, domain, value) => {
      assert.equal(id, account);
      calls.push(domain);
      return sign(alice.key, domain, value);
    },
    approveNext: (review, hash) => review.tx_id === held.tx_id && hash === commitment("intent", nextIntent),
  });
  let current = plain, corrupt = false, pause, release;
  const client = await initialize();
  async function load() {
    const verification = await service.verify(current.tx_id);
    if (corrupt) verification.signature = "0".repeat(128);
    return { verification, proposal: current.proposal, policy };
  }
  await page.exposeBinding("host", async ({ frame }, method, ...args) => {
    assert.equal(frame.url(), origin);
    if (method === "load") {
      const data = await load();
      if (pause) await new Promise(resolve => { release = resolve; pause(); });
      return data;
    }
    if (method === "settings") return client.settings();
    if (method === "save") return client.save(...args);
    assert.equal(method, "manual");
    // A structured clone is not an authorization. Run the same review
    // again in the signing host on the selected, authenticated wallet.
    const fresh = await reviewPhase({ unit, account, authority, tx_id: current.tx_id, ...await load() });
    for (const key of ["account", "authority", "tx_id", "action", "digest", "matches", "reason"])
      assert.deepEqual(args[0][key], fresh[key]);
    return client.manual(fresh, args[1]);
  });

  const mount = async (fixture, next) => {
    current = fixture;
    await page.evaluate(async args => {
      const { mountPhaseReview } = await import("./view.mjs");
      const controller = new AbortController();
      const signer = Object.fromEntries(["manual", "settings", "save"]
        .map(method => [method, (...items) => window.host(method, ...items)]));
      const panel = mountPhaseReview(document.querySelector("main"), {
        ...args, principal: args.account, signal: controller.signal, signer,
        load: () => window.host("load"), current: (user, account) => user === account && user === args.account,
      });
      window.retire = () => controller.abort();
      await panel.ready;
    }, { account, authority, unit, tx_id: fixture.tx_id, nextIntent: next });
  };
  const text = () => page.locator("main").innerText();
  const button = name => page.getByRole("button", { name, exact: true });
  const tap = name => button(name).tap();
  const world = page.getByLabel("World transactions");
  const personal = page.getByLabel("Personal transactions");
  const unavailable = page.getByText(/Review unavailable/);
  await page.goto(origin);
  await mount(plain);
  assert.ok((await text()).includes("-9007199254740993 credits"));
  assert.equal(await world.isChecked(), true);
  assert.equal(await personal.isChecked(), false);
  assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
  await world.uncheck();
  await personal.check();
  await tap("Sign and save settings");
  await page.getByText("Signature settings saved.").waitFor();
  assert.deepEqual(calls, ["phase-preference"]);
  const saved = await (await initialize()).settings();
  assert.equal(saved.world, false);
  assert.equal(saved.personal, true);

  await button("Sign receipt").evaluate(node => node.click());
  assert.equal(calls.length, 1);
  await page.locator("strong").evaluate(node => { node.textContent = "Different result"; });
  await tap("Sign receipt");
  await unavailable.waitFor();
  assert.equal(calls.length, 1);
  await mount(plain);
  corrupt = true;
  await tap("Sign receipt");
  await unavailable.waitFor();
  assert.equal(calls.length, 1);
  await mount(plain);
  assert.equal(await button("Sign contestation").count(), 0);
  assert.equal(await button("Sign receipt").count(), 0);
  corrupt = false;

  await mount(plain);
  const loading = new Promise(resolve => { pause = resolve; });
  await tap("Sign receipt");
  await Promise.race([loading, unavailable.waitFor().then(() => { throw Error("refresh failed"); })]);
  await page.evaluate(() => window.retire());
  pause = null;
  release();
  assert.equal(await text(), "");
  await mount(plain);
  await tap("Sign receipt");
  await page.getByText("Receipt signed", { exact: true }).waitFor();
  assert.deepEqual(calls, ["phase-preference", "after"]);
  const proof = (await service.verify(plain.tx_id)).receipts.find(r => r.account === account).evidence;
  assert.ok(await verifies(authority, proof.signature, "event", proof.record));
  assert.equal(proof.record.detail.record.next_intent, undefined);
  await mount(plain);
  assert.equal(await button("Sign receipt").count(), 0);

  await mount(held);
  assert.equal(await button("Confirm next phase").count(), 0);
  await mount(held, nextIntent);
  assert.ok((await text()).includes(commitment("intent", nextIntent)));
  assert.equal((await text()).includes("delivery proof"), false);
  await tap("Confirm next phase");
  await page.getByText("Next phase confirmed", { exact: true }).waitFor();
  const b = (await service.verify(held.tx_id)).receipts.find(r => r.account === account).evidence;
  assert.equal(b.record.detail.record.next_intent, commitment("intent", nextIntent));
  assert.equal((await service.hold("order")).remaining, "7");

  for (const item of [mismatch, frozen]) {
    await mount(item);
    assert.equal(await button("Sign receipt").count(), 0);
    assert.equal(await button("Confirm next phase").count(), 0);
    assert.ok((await text()).includes(item === mismatch ? "differs" : "Operator action"));
    await tap("Sign contestation");
    await page.getByText("Select a reason before signing.").waitFor();
    await page.getByLabel("Reason").selectOption("wrong-result");
    await tap("Sign contestation");
    await page.getByText("Contestation recorded", { exact: true }).waitFor();
    const result = await service.verify(item.tx_id);
    assert.equal(result.contests.length, 1);
    assert.equal(result.contests[0].record.detail.record.rationale, "wrong-result");
    assert.equal(result.record.status, "settled");
  }
  assert.deepEqual(calls, ["phase-preference", "after", "after", "contest", "contest"]);
  assert.deepEqual(errors, []);
  console.log("PASS signed receipt review, verified next intent, contestation and separate world/user preferences");
} finally {
  await browser.close();
  prefs.close();
  db.close();
}
