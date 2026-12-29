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
  const permission = { unit, issuer: alice.id, delegate: release.id, id: "approved-debits", kinds: ["charge"],
    app: release.id, world: release.world, path: release.path, parent: null, depth: 0,
    per_tx: "15", total: "15", valid_until, conditions: [{ approval: { above: "5" } }] };
  const accessChain = [{ grant: permission, signature: await sign(alice.key, "grant", permission) }];
  const reviews = [];
  const host = { env, app: () => release, user: () => alice.id, policy: () => policy, token: () => token,
    capability: () => accessChain,
    signApp: (id, key, domain, data) => {
      assert.equal(id, release.id);
      assert.equal(key, app.id);
      assert.ok(["proposal", "intent"].includes(domain));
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
    for (const value of [alice.id, name === "Approve charge" ? app.id : bob.id, release.world, release.id, "Sender pays11", "Recipient gets10", "Fee1"])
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
  async function latestEvidence() {
    const settlement = JSON.parse(ledger.read("SELECT event FROM ledger_log ORDER BY seq DESC LIMIT 1").event);
    const tx = ledger.transaction(settlement.record.tx_id);
    const checkpoint = await ledger.record("checkpoint", { ...ledger.tip(), at: Date.now(), operator: service.id,
      issuance: "-30", revoked: "0", escrow: "0", previous: null });
    const bytes = new TextEncoder().encode(JSON.stringify(checkpoint));
    checkpoint.binding = { target: descriptor({ kind: "file", format: "record", label: "id.ledger/checkpoint/v1",
      size: bytes.length, hash: digest(bytes), sources: [] }), namespaceId: commitment("name", service.id),
      claimId: commitment("claim", service.id),
      name: "u-" + service.id + "/ledger/" + commitment("unit", unit).split(".").at(-1) + "/" + checkpoint.record.count };
    return { tx, proposal: ledger.load("proposal:" + tx.tx_id), checkpoint, settlement, secret: bank.key };
  }
  const input = await latestEvidence();
  const signed = await createRecording(input);
  assert.deepEqual(signed.record.legs[0].proposal, intent.ops[0].proposal);
  input.proposal.proposals = [];
  await assert.rejects(createRecording(input));
  assert.equal(ledger.tip().count, 6);
  const charge = idempotency_key => methods.charge({ unit, amount: "11", idempotency_key, valid_until })
    .catch(error => error.message);
  const refused = charge("no-debit");
  await answer(sender, "Approve charge", false);
  assert.equal(await refused, "Currency request denied");
  assert.equal(ledger.account(alice.id).available, "19");
  const accepted = charge("yes-debit");
  await answer(sender, "Approve charge", true);
  assert.equal(await accepted, "success");
  assert.equal(ledger.account(alice.id).available, "8");
  assert.equal(ledger.account(app.id).available, "10");
  assert.equal(ledger.account("fees").available, "2");
  const debit = await latestEvidence();
  assert.equal(debit.proposal.signatures.length, 2);
  const receipt = await createRecording(debit);
  assert.equal(receipt.record.legs[0].actor.capability_id, permission.id);
  assert.equal(receipt.record.legs[0].actor.principal, alice.id);
  debit.proposal.signatures = debit.proposal.signatures.filter(s => s.signer !== alice.id);
  await assert.rejects(createRecording(debit));
  // Oracle. Only a trusted payer tap for the final, signed quote reaches
  // the order adapter. An order proposal does not debit the test ledger.
  const listing_id = commitment("listing", "city"), quote_id = commitment("quote", "city");
  const order_id = commitment("order", "city");
  const item = { unit, listing_id, quote_id, amount: "6", seller: bob.id, valid_until };
  const orders = [];
  host.marketplace = {
    resolve: () => ({ ...item }),
    purchase(order) { orders.push(order); return { order_id, private: "withheld" }; },
  };
  const permit = { ...permission, id: "purchase-review", kinds: ["purchase"] };
  const chain = [{ grant: permit, signature: await sign(alice.key, "grant", permit) }];
  host.capability = ({ kind }) => kind === "purchase" ? chain : accessChain;
  const buy = (idempotency_key, mode = "direct") =>
    methods.purchase({ unit, quote_id, mode, valid_until, idempotency_key }).catch(error => error.message);
  async function review(mode, approve, change) {
    const dialog = sender.getByRole("dialog", { name: "Approve purchase" });
    await dialog.waitFor();
    assert.ok(await sender.evaluate(() => window.paused === 1 && document.querySelector("main").inert));
    const text = await dialog.textContent();
    for (const fact of [listing_id, quote_id, "Seller" + bob.id, "Buyer" + alice.id, "You pay6",
      "Currency" + unit, release.id, release.world, "/city/board", mode])
      assert.ok(text.includes(fact), fact);
    if (item.order_id) for (const fact of ["Order" + item.order_id, "Fee2", "Seller gets4"])
      assert.ok(text.includes(fact), fact);
    const button = dialog.getByRole("button", { name: "Approve purchase" });
    await button.evaluate(node => node.click());
    assert.ok(await dialog.isVisible());
    change?.();
    if (approve) await button.tap();
    else await dialog.getByRole("button", { name: "Cancel" }).tap();
    await dialog.waitFor({ state: "detached" });
  }
  const cancelled = buy("cancelled");
  await review("Direct", false);
  assert.equal(await cancelled, "Currency request denied");
  const stale = buy("requote");
  await review("Direct", true, () => { item.amount = "7"; });
  assert.equal(await stale, "Currency request denied");
  item.amount = "6";
  assert.equal(orders.length, 0);
  for (const mode of ["direct", "delegated"]) {
    const offer = buy("buy-" + mode, mode);
    await review(mode === "direct" ? "Direct" : "Delegated with confirmation", true);
    assert.deepEqual(await offer, { order_id });
    const order = orders.at(-1);
    assert.equal(order.intent.ops[0].actor.mode, mode);
    assert.equal(order.signatures.length, mode === "direct" ? 1 : 2);
    assert.ok(await verifies(app.id, order.proposals[0].signature, "proposal", order.intent));
    for (const proof of order.signatures)
      assert.ok(await verifies(proof.signer, proof.signature, "intent", order.intent));
    const receipt = reviews.at(-1);
    for (const changed of [{ appKey: bob.id }, { path: ["other"] }, { world: listing_id }, { role: "sender" }]) {
      const values = [alice.id, receipt.intent, { ...receipt.context, ...changed }];
      assert.equal(await sender.evaluate(v => window.wallet(...v), values), null);
    }
    const swapped = structuredClone(receipt.intent);
    swapped.ops[0].quote_id = listing_id;
    assert.equal(await sender.evaluate(v => window.wallet(...v), [alice.id, swapped, receipt.context]), null);
  }
  assert.equal(orders.length, 2);
  // The approved order includes its fee and net proceeds. A bare adapter
  // acknowledgment cannot stand in for a verified ledger result.
  Object.assign(item, { order_id: quote_id, fee: "2" });
  host.marketplace.purchase = () => ({ order_id: quote_id });
  const unpaid = buy("unpaid-order", "delegated");
  await review("Delegated with confirmation", true);
  assert.equal(await unpaid, "Currency request denied");
  const reviewed = reviews.at(-1);
  assert.ok(await verifies(alice.id, reviewed.proof, "intent", reviewed.intent));
  assert.equal(reviewed.intent.ops[0].order_id, quote_id);
  assert.equal(ledger.account(alice.id).available, "8");
  console.log("PASS direct and hybrid purchase proposals, trusted payer tap, cancellation and changed quote");
  const abandoned = transfer("closed");
  await sender.getByRole("dialog").waitFor();
  await sender.evaluate(() => window.exitWallet());
  assert.equal(await abandoned, "Currency request denied");
  for (const page of [sender, recipient]) assert.equal(await page.evaluate(() => window.paused), 0);
  assert.equal(ledger.tip().count, 9);
  assert.deepEqual(errors, []);
  console.log("PASS independent platform wallets, trusted taps, proposal proof, recipient veto, hybrid debit and credit, signed recordings and logout");
} finally {
  db.close();
  await browser.close();
}
