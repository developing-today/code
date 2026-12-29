import assert from "node:assert/strict";
import { createRequire } from "node:module";
import { fileURLToPath } from "node:url";
import test from "node:test";
import { build } from "esbuild";
import { digest } from "../graph/pack.mjs";
import { deliverReceipt, mailReceiptPath } from "../src/mail/catalog.mjs";
import { graphRecord } from "../src/namespace-registry.mjs";

const { Miniflare, convertV4MiniflareOptions } = createRequire(import.meta.url)("miniflare");
const token = "synthetic-retained-delivery-key-42";
const headers = { "content-type": "application/json", "x-mail-receipt-token": token };
const internal = "https://catalog.internal" + mailReceiptPath;
const fixture = "https://fixture.test";
const receipt = { source: "retained-delivery", ref: digest(Uint8Array.of(82)),
  classification: "private", kind: "dmca-email", at: Date.now() - 5000 };
const expected = graphRecord({ schema: "id.account.notice/v1", ref: receipt.ref, kind: receipt.kind }).id;

async function host(t, secret) {
  // Test-only dispatchers reach the real PublicLaunchpad catalog or the
  // public edge. Neither the row inspection nor raw dispatch exists live.
  const { outputFiles } = await build({
    stdin: { resolveDir: fileURLToPath(new URL("../", import.meta.url)), contents: `
      import launchpad, { PublicLaunchpad } from "./src/public.ts";
      import { deliverReceipt } from "./src/mail/catalog.mjs";
      export class TestCatalog extends PublicLaunchpad {
        async fetch(request) {
          if (request.url !== "https://fixture.test/rows") return super.fetch(request);
          const {sql} = this.accounts.namespaces;
          if (!sql("SELECT 1 FROM sqlite_master WHERE name='mail_review_receipts'").length)
            return Response.json([]);
          return Response.json(sql("SELECT id,ref,kind,classification,at,actor,recipient FROM notification_events"));
        }
      }
      export default {
        async fetch(request, env) {
          const url = new URL(request.url);
          if (url.origin !== "https://fixture.test") return launchpad.fetch(request, env);
          if (url.pathname === "/publish") {
            const id = await deliverReceipt({ CATALOG: env.STORE, MAIL_RECEIPT_TOKEN: env.MAIL_RECEIPT_TOKEN },
              await request.json());
            return Response.json({id});
          }
          const target = name => env.STORE.get(env.STORE.idFromName(name));
          if (url.pathname === "/rows") return target("catalog").fetch(request);
          const {name, address, options} = await request.json();
          return target(name).fetch(new Request(address, options));
        },
      };
    ` },
    bundle: true, format: "esm", write: false, external: ["node:*", "cloudflare:*"],
  });
  const options = { cf: {}, workers: [{
    name: "mail-host", compatibilityDate: "2026-10-01", compatibilityFlags: ["nodejs_compat"],
    modules: [{ type: "ESModule", path: "test-catalog.mjs", contents: outputFiles[0].text }],
    bindings: secret ? { MAIL_RECEIPT_TOKEN: secret } : {},
    durableObjects: { STORE: { className: "TestCatalog", useSQLite: true } },
  }] };
  const runtime = new Miniflare(convertV4MiniflareOptions ? convertV4MiniflareOptions(options) : options);
  t.after(() => runtime.dispose());
  await runtime.ready;
  const post = row => ({ method: "POST", headers, body: JSON.stringify(row) });
  return {
    publicRead: url => runtime.dispatchFetch(url, post(receipt)),
    rows: async () => (await runtime.dispatchFetch(fixture + "/rows")).json(),
    publish: async row => (await runtime.dispatchFetch(fixture + "/publish", post(row))).json(),
    raw: ({ name = "catalog", address = internal, options = {} } = {}) =>
      runtime.dispatchFetch(fixture + "/direct", post({ name, address, options: { ...post(receipt), ...options } })),
  };
}

async function opaque(response) {
  assert.equal(response.status, 404);
  assert.equal(await response.text(), "");
}

test("workerd: only the trusted private sender can append one priority event per delivery", async t => {
  // Oracle: actual catalog SQLite, deterministic event ID and exact public edge refusals.
  const api = await host(t, token);
  for (const url of [internal, "https://id.test" + mailReceiptPath, internal + "?admin=1"])
    await opaque(await api.publicRead(url));
  for (const variation of [
    { name: "other" }, { address: internal + "?admin=1" }, { address: "https://id.test" + mailReceiptPath },
    { options: { method: "PUT" } }, { options: { headers: { "content-type": "application/json" } } },
    ...[{ "x-mail-receipt-token": token + "x" }, { "x-mail-receipt-token": token.slice(0, -1) + "f" },
      { "content-type": "text/plain" }, { origin: "https://id.test" }, { cookie: "session=synthetic" },
      { authorization: "Bearer synthetic" }].map(extra => ({ options: { headers: { ...headers, ...extra } } })),
    ...["{", " ".repeat(513), ...[{ classification: "public" }, { kind: "dmca-form" }, { sender: "private" }]
      .map(change => JSON.stringify({ ...receipt, ...change }))].map(body => ({ options: { body } })),
  ]) await opaque(await api.raw(variation));
  assert.deepEqual(await api.rows(), []);
  assert.deepEqual(await api.publish(receipt), { id: expected });
  assert.deepEqual(await api.publish(receipt), { id: expected });
  await opaque(await api.raw({ options: { body: JSON.stringify({ ...receipt, at: receipt.at - 1 }) } }));
  assert.deepEqual(await api.rows(), [{
    id: expected, ref: receipt.ref, kind: "dmca-email", classification: "private",
    at: receipt.at, actor: null, recipient: null,
  }]);
});

test("workerd: absent or weak mailbox credentials leave catalog delivery disabled", async t => {
  // Oracle: no receipt table is populated on an unconfigured account host.
  for (const secret of [undefined, "short"]) {
    const api = await host(t, secret);
    await opaque(await api.raw());
    assert.deepEqual(await api.rows(), []);
  }
});

test("sender rejects an uncertain acknowledgment and never forwards message data", async () => {
  // Oracle: only the exact derived event ID can acknowledge the retained reference.
  let calls = 0, response;
  const env = { MAIL_RECEIPT_TOKEN: token, CATALOG: {
    idFromName: name => name,
    get: name => ({ async fetch(request) {
      calls++;
      assert.equal(name, "catalog");
      assert.equal(request.url, internal);
      assert.equal(request.redirect, "manual");
      assert.deepEqual(await request.json(), receipt);
      if (!response) throw Error("Untrusted transport detail");
      return response;
    } }),
  } };
  const denied = { message: "Mail receipt unconfirmed" };
  await assert.rejects(deliverReceipt(env, { ...receipt, message: "private" }), denied);
  await assert.rejects(deliverReceipt({ ...env, MAIL_RECEIPT_TOKEN: "weak" }, receipt), denied);
  assert.equal(calls, 0);
  for (response of [null, Response.json({ id: receipt.ref }), Response.json({ id: expected, actor: "extra" }),
    Response.json({ id: expected }, { status: 503 }), new Response("x".repeat(257))])
    await assert.rejects(deliverReceipt(env, receipt), denied);
  response = Response.json({ id: expected });
  assert.equal(await deliverReceipt(env, receipt), expected);
  assert.equal(calls, 6);
});
