import assert from "node:assert/strict";
import { createRequire } from "node:module";
import test from "node:test";
import { setTimeout as pause } from "node:timers/promises";
import { build } from "esbuild";
import { verifyProvisionalPolicy } from "../src/payments/provisional-policy.mjs";
import { commitment, hex, sign } from "../src/payments/signing.mjs";
import { signer } from "./payments/conformance.mjs";

const require = createRequire(import.meta.url);
const { Miniflare, convertV4MiniflareOptions } = createRequire(require.resolve("wrangler"))("miniflare");

test("workerd wakes private checkout twice without browser return or explicit alarm delivery", async t => {
  const [owner, buyer] = await Promise.all([signer(), signer()]);
  const namespace = commitment("test-namespace", owner.id);
  const pin = { namespace, owner: owner.id, currency: "credits", provisional: "credits-p" };
  const record = { ...pin, label: "Pending credits", currencyLabel: "Credits",
    windows: { steam: 86_400_000 }, transferable: false, trusted: [] };
  const signed = { record, signature: await sign(owner.key, "provisional-policy", record) };
  const policy = await verifyProvisionalPolicy(signed, pin);
  const units = [];
  for (const unit of [pin.currency, pin.provisional]) {
    const main = unit === pin.currency;
    const registration = { namespace, unit, issuer: owner.id, world: null, at: Date.now(),
      label: main ? policy.currencyLabel : policy.label, kind: main ? "platform" : "provisional",
      transferable: main, platform_functions: main, revocation: "operator", rate_type: "fixed",
      accepts: main ? [pin.currency] : [], provisional_policy: main ? null : policy.id };
    units.push({ record: registration, issuerSignature: null,
      signature: await sign(owner.key, "currency-registration", registration) });
  }
  const { outputFiles } = await build({ entryPoints: ["test/payments/purchase-object.mjs"],
    bundle: true, write: false, format: "esm", external: ["cloudflare:*", "node:*"] });
  const origin = "https://purchase.test";
  const cookie = "__Host-launchpad=" + hex(crypto.getRandomValues(new Uint8Array(32)));
  const options = { cf: {}, workers: [{
    name: "checkout-test", compatibilityDate: "2026-10-01", compatibilityFlags: ["nodejs_compat"],
    modules: [{ type: "ESModule", path: "checkout.mjs", contents: outputFiles[0].text }],
    bindings: { FIXTURE: { pin, signed, units, buyer: buyer.id, cookie } },
    durableObjects: { CHECKOUT: { className: "Checkout", useSQLite: true } },
  }] };
  const worker = new Miniflare(convertV4MiniflareOptions ? convertV4MiniflareOptions(options) : options);
  t.after(() => worker.dispose());
  async function call(action, input) {
    const response = await worker.dispatchFetch(origin + "/private/purchases", { method: "POST",
      headers: { origin, cookie, "content-type": "application/json" }, body: JSON.stringify({ action, input }) });
    assert.equal(response.status, 200);
    return response.json();
  }
  const terms = await call("quote", { buyer: buyer.id, method: "steam", sku: "pack",
    idempotency_key: "workerd", valid_until: Date.now() + 60_000 });
  const pending = await call("start", { record: terms, signature: await sign(buyer.key, "purchase-intent", terms) });
  assert.equal(pending.status, "pending");
  // Poll an observation-only fixture path. No status refresh, return,
  // reconciliation call, fake time or manual alarm dispatch drives this.
  let observed;
  const deadline = Date.now() + 15_000;
  do {
    await pause(100);
    observed = await (await worker.dispatchFetch(origin + "/counts")).json();
  } while (observed.state !== "failed" && Date.now() < deadline);
  assert.equal(observed.state, "failed");
  assert.ok(observed.alarms >= 2);
  assert.equal(observed.queries, 2);
  assert.equal(observed.unexpected, 0);
  assert.deepEqual(await call("status", pending.purchase_id), { purchase_id: pending.purchase_id, status: "failed" });
});
