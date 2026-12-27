import assert from "node:assert/strict";
import { fileURLToPath } from "node:url";
import { build } from "esbuild";
import { chromium } from "playwright-core";
import { paymentTokenHash } from "../src/payments/authority.mjs";
import { CurrencyLedger } from "../src/payments/currency-ledger.mjs";
import { createCurrencyLibrary } from "../src/payments/currency-library.mjs";
import { createRecording } from "../src/payments/recording.mjs";
import { descriptor, digest } from "../graph/pack.mjs";
import { commitment, hex, sign, verifies } from "../src/payments/signing.mjs";
import { proposal, signer } from "./payments/conformance.mjs";
import { makeSuperWorldCtx } from "./e2e-teamwork/helpers/doubles.mjs";

const { outputFiles } = await build({ entryPoints: [
  fileURLToPath(new URL("../player/isolation/payment-consent.mjs", import.meta.url)),
], bundle: true, write: false, format: "esm" });
const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN || undefined });
const { ctx, db } = makeSuperWorldCtx();
const errors = [];

async function session(user) {
  const page = await browser.newPage({ hasTouch: true, viewport: { width: 395, height: 750 } });
  page.setDefaultTimeout(5000);
  page.on("pageerror", error => errors.push(error.message));
  await page.route("**/*", route => {
    const url = route.request().url();
    if (url === "https://wallet.test/") return route.fulfill({ contentType: "text/html", body:
      '<!doctype html><meta name="viewport" content="width=device-width"><main>App surface</main>' });
    if (url === "https://wallet.test/consent.mjs")
      return route.fulfill({ contentType: "text/javascript", body: outputFiles[0].text });
    return route.abort();
  });
  await page.goto("https://wallet.test/");
  // Independent browser sessions hold only their own test identity. The
  // transfer fixture never receives a callback to sign arbitrary bytes.
  await page.evaluate(async ({ account, bytes }) => {
    const { paymentConsent } = await import("/consent.mjs");
    const key = await crypto.subtle.importKey("pkcs8", new Uint8Array(bytes), "Ed25519", false, ["sign"]);
    const abort = new AbortController();
    window.exitWallet = () => abort.abort();
    window.paused = 0;
    window.wallet = paymentConsent({ account, privateKey: key, signal: abort.signal,
      active: id => id === account && !abort.signal.aborted,
      surface: document.querySelector("main"), pause: () => { window.paused++; return () => window.paused--; },
    });
  }, { account: user.id, bytes: [...new Uint8Array(await crypto.subtle.exportKey("pkcs8", user.key))] });
  return page;
}

try {
  const [alice, bob, app, service, bank, library] = await Promise.all(Array.from({ length: 6 }, signer));
  const sender = await session(alice), recipient = await session(bob);
  const unit = "street", valid_until = Date.now() + 120000;
  const release = { id: commitment("app", "board"), world: commitment("world", "city"),
    key: app.id, path: ["city", "board"], active: true };
  const policy = { authority: bank.id, operator: service.id, issuer: service.id, library: library.id,
    operator_capability: "admin", transferable: true, fees: { bps: 0, flat: "1" },
    bindings: { [app.id]: { app: release.id, world: release.world, path: release.path } },
    apps: { [app.id]: service.id }, disabled_keys: [], revoked_grants: [] };
  const token = "idp_" + hex(crypto.getRandomValues(new Uint8Array(32)));
  const grant = { unit, issuer: alice.id, delegate: library.id, id: "payments", kinds: ["submit"],
    valid_until, path: ["payments"], parent: null, depth: 0 };
  const access = { unit, role: "library", account: alice.id, scopes: ["submit"], expires: valid_until,
    revoked: false, chain: [{ grant, signature: await sign(alice.key, "grant", grant) }] };
  ctx.id = unit;
  let alarm = null;
  ctx.storage.getAlarm = async () => alarm;
  ctx.storage.setAlarm = async at => { alarm = at; };
  const env = { PAYMENT_CALLERS: { [await paymentTokenHash(token)]: access },
    LEDGER_UNITS: { [unit]: policy }, LEDGER_SIGNER: hex(await crypto.subtle.exportKey("pkcs8", bank.key)),
    LEDGER: { idFromName: name => name, get: name => {
      assert.equal(name, unit);
      return { fetch: (url, init) => ledger.fetch(new Request(url, init)) };
    } } };
  const ledger = new CurrencyLedger(ctx, env);
  await ledger.open(unit);
  const mint = await proposal(unit, "mint", [{ kind: "issuance", from: "issuance", to: alice.id, amount: "30",
    actor: { mode: "direct", principal: service.id, signer: service.id } }], [service]);
  assert.equal((await ledger.submit(mint)).status, "settled");
  const reviews = [];
  const host = { env, app: () => release, user: () => alice.id, policy: () => policy, token: () => token,
    signApp: (id, key, domain, data) => {
      assert.equal(id, release.id);
      assert.equal(key, app.id);
      assert.equal(domain, "proposal");
      return sign(app.key, domain, data);
    },
    confirm: async (account, intent, context) => {
      const page = account === alice.id ? sender : recipient;
      const proof = await page.evaluate(values => window.wallet(...values), [account, intent, context]);
      reviews.push({ account, intent, context, proof });
      return proof;
    } };
  const { app: methods } = createCurrencyLibrary(host);
  const transfer = idempotency_key => methods.transfer({ unit, to: bob.id, amount: "11", idempotency_key, valid_until })
    .catch(error => error.message);
  const answer = async (page, name, accept) => {
    const dialog = page.getByRole("dialog", { name });
    await dialog.waitFor();
    assert.equal(await page.evaluate(() => window.paused === 1 && document.querySelector("main").inert), true);
    const text = await dialog.textContent();
    for (const value of [alice.id, bob.id, release.world, release.id, "Sender pays11", "Recipient gets10", "Fee1"])
      assert.ok(text.includes(value));
    const button = dialog.getByRole("button", { name, exact: true });
    await button.evaluate(node => node.click());
    assert.equal(await dialog.isVisible(), true);
    if (accept) await button.tap();
    else await dialog.getByRole("button", { name: "Cancel" }).click();
    await dialog.waitFor({ state: "detached" });
  };

  const denied = transfer("declined");
  await answer(sender, "Send transfer", true);
  await answer(recipient, "Accept transfer", false);
  assert.equal(await denied, "Currency request denied");
  assert.equal(ledger.account(alice.id).available, "30");
  const settled = transfer("approved");
  await answer(sender, "Send transfer", true);
  await answer(recipient, "Accept transfer", true);
  assert.equal(await settled, "success");
  assert.equal(ledger.account(alice.id).available, "19");
  assert.equal(ledger.account(bob.id).available, "10");
  assert.equal(ledger.account("fees").available, "1");
  for (const { account, intent, context, proof } of reviews.slice(-2)) {
    assert.ok(await verifies(account, proof, "intent", intent));
    assert.ok(await verifies(app.id, context.proposal.signature, "proposal", intent));
    assert.ok(!await verifies(account, proof, "intent", { ...intent, unit: "other" }));
  }
  const { intent, context } = reviews.at(-1);
  const forged = { ...context, role: "sender", proposal: { ...context.proposal, signature: "0".repeat(128) } };
  assert.equal(await sender.evaluate(args => window.wallet(...args), [alice.id, intent, forged]), null);
  const settlement = JSON.parse(ledger.read("SELECT event FROM ledger_log ORDER BY seq DESC LIMIT 1").event);
  const tx = ledger.transaction(settlement.record.tx_id);
  const checkpoint = await ledger.record("checkpoint", { ...ledger.tip(), at: Date.now(), operator: service.id,
    issuance: "-30", revoked: "0", escrow: "0", previous: null });
  const bytes = new TextEncoder().encode(JSON.stringify(checkpoint));
  checkpoint.binding = { target: descriptor({ kind: "file", format: "record", label: "id.ledger/checkpoint/v1",
    size: bytes.length, hash: digest(bytes), sources: [] }), namespaceId: commitment("name", service.id),
    claimId: commitment("claim", service.id),
    name: "u-" + service.id + "/ledger/" + commitment("unit", unit).split(".").at(-1) + "/" + checkpoint.record.count };
  const input = { tx, proposal: ledger.load("proposal:" + tx.tx_id), checkpoint, settlement, secret: bank.key };
  const signed = await createRecording(input);
  assert.deepEqual(signed.record.legs[0].proposal, intent.ops[0].proposal);
  input.proposal.proposals = [];
  await assert.rejects(createRecording(input));
  const abandoned = transfer("closed");
  await sender.getByRole("dialog").waitFor();
  await sender.evaluate(() => window.exitWallet());
  assert.equal(await abandoned, "Currency request denied");
  for (const page of [sender, recipient]) assert.equal(await page.evaluate(() => window.paused), 0);
  assert.equal(ledger.tip().count, 6);
  assert.deepEqual(errors, []);
  console.log("PASS independent platform wallets, trusted taps, proposal proof, recipient veto, service debit and credit, recording and logout");
} finally {
  db.close();
  await browser.close();
}
