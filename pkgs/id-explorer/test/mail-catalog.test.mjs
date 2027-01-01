import assert from "node:assert/strict";
import { createRequire } from "node:module";
import { fileURLToPath } from "node:url";
import test from "node:test";
import { build } from "esbuild";
import { digest } from "../graph/pack.mjs";
import { deliverReceipt, mailReceiptPath } from "../src/mail/catalog.mjs";
import { origin, signIn } from "./launchpad-fixture.mjs";
import { graphRecord } from "../src/namespace-registry.mjs";

const { Miniflare, convertV4MiniflareOptions } = createRequire(import.meta.url)("miniflare");
const token = "synthetic-retained-delivery-key-42";
const headers = { "content-type": "application/json", "x-mail-receipt-token": token };
const internal = "https://catalog.internal" + mailReceiptPath;
const fixture = "https://fixture.test";
const receipt = { source: "retained-delivery", ref: digest(Uint8Array.of(82)),
  classification: "private", kind: "dmca-email", at: Date.now() - 5000 };
const expected = graphRecord({ schema: "id.account.notice/v1", ref: receipt.ref, kind: receipt.kind }).id;

async function host(t, secret, bindings = {}) {
  // Test-only dispatchers reach the real PublicLaunchpad catalog or the
  // public edge. Neither the row inspection nor raw dispatch exists live.
  const { outputFiles } = await build({
    stdin: { resolveDir: fileURLToPath(new URL("../", import.meta.url)), contents: `
      import launchpad, { PublicLaunchpad } from "./src/public.ts";
      import { deliverReceipt } from "./src/mail/catalog.mjs";
      import { mailNotifications, privateMailRoute } from "../../pm-stack/console/edge/src/mail-notifications.ts";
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
        async fetch(request, env, ctx) {
          const url = new URL(request.url);
          if (url.origin === "https://pm.security.cab") {
            const service = {fetch:r=>launchpad.fetch(r,env,ctx)};
            const notices = {service, token:env.MAIL_PM_READER_TOKEN};
            return privateMailRoute(request, "pm.security.cab", () =>
              mailNotifications(request,notices,async()=>({email:"operator@example.test",via:"edge",sub:"person-A"})));
          }
          if (url.origin !== "https://fixture.test") return launchpad.fetch(request, env, ctx);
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
    bindings: secret ? { MAIL_RECEIPT_TOKEN: secret, ...bindings } : bindings,
    durableObjects: { STORE: { className: "TestCatalog", useSQLite: true } },
  }] };
  const runtime = new Miniflare(convertV4MiniflareOptions ? convertV4MiniflareOptions(options) : options);
  t.after(() => runtime.dispose());
  await runtime.ready;
  const post = row => ({ method: "POST", headers, body: JSON.stringify(row) });
  return {
    runtime,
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

const readKey = "fixture-only-pm-notification-reader-42";
async function surfaces(t,expiresAt = Date.now()+3600000) {
  const keys = await crypto.subtle.generateKey("Ed25519",false,["sign","verify"]);
  const actor = "u-" + Buffer.from(await crypto.subtle.exportKey("raw",keys.publicKey)).toString("hex");
  const api = await host(t,token,{
    RUN_ISSUER_ORIGIN:origin,MAIL_PM_READER_TOKEN:readKey,
    MAIL_NOTIFICATION_GRANTS:JSON.stringify([{actor,issuer:"edge",subject:"person-A",expiresAt}]),
  });
  const login = await signIn(api.runtime,keys);
  const call = (site,body,extra={}) => api.runtime.dispatchFetch(site+"/private/mail-notifications",{
    method:"POST",headers:{"content-type":"application/json",origin:site,...extra},
    body:JSON.stringify(body??{op:"list"}),
  });
  return {api,login,id:(body,extra)=>call(origin,body,{cookie:login.cookie,...extra}),
    pm:body=>call("https://pm.security.cab",body)};
}

async function approved(promise) {
  const reply = await promise;
  assert.equal(reply.status,200);
  assert.match(reply.headers.get("cache-control"),/no-store/);
  return reply.json();
}

test("workerd: verified PM owner and direct ID account share the same notification pages and read marks", async t=>{
  // Oracle: a 21-receipt model plus one replay, with no other metadata.
  const {api,id,pm} = await surfaces(t);
  const { mailPanelScript } = await import("../src/mail/panel.mjs");
  const reviewed = await mailPanelScript().text();
  for (const site of [origin, "https://pm.security.cab"]) {
    const panel = await api.runtime.dispatchFetch(site + "/private/mail-panel.js");
    assert.equal(panel.status, 200);
    assert.match(panel.headers.get("cache-control"), /no-store/);
    assert.equal(await panel.text(), reviewed, "same fixed script, no grants or secrets");
  }
  const {viewer,items} = await approved(id());
  assert.deepEqual(items,[]);
  assert.deepEqual(await approved(pm()),{viewer,items:[],next:null});
  const rows = [];
  for(let n=1;n<=21;n++) {
    const row = {...receipt,ref:digest(Uint8Array.of(n)),at:receipt.at+n};
    const saved = await api.publish(row);
    if (n===21) assert.deepEqual(await api.publish(row),saved);
    rows.unshift({id:saved.id,ref:row.ref,at:row.at,read:false});
  }
  const next = rows[19].id;
  const page = {viewer,items:rows.slice(0,20),next};
  assert.deepEqual(await approved(id()),page);
  assert.deepEqual(await approved(pm()),page);
  const older = {op:"list",before:next,viewer};
  assert.deepEqual(await approved(pm(older)),{viewer,items:rows.slice(20),next:null});
  const change = {op:"mark",viewer,id:rows[0].id,read:true};
  assert.deepEqual(await approved(pm(change)),{id:change.id,read:true});
  rows[0].read = true;
  assert.deepEqual(await approved(id()),page);
  await approved(id({...change,read:false}));
  rows[0].read = false;
  assert.deepEqual(await approved(pm()),page);
  await opaque(await pm({...change,viewer:rows[0].ref}));
  await opaque(await id({...change,id:rows[0].ref}));
  await opaque(await id({op:"list",before:next}));
});

test("workerd: unrelated credentials, forged browser principals and expired grants cannot read private notices", async t=>{
  // Oracle: each rejection is an opaque 404 on both routes.
  const {api,id,pm,login} = await surfaces(t);
  const other = await signIn(api.runtime);
  for (const extra of [{cookie:""},{cookie:other.cookie},{cookie:login.cookie+"; "+login.cookie},
    {origin:"https://pm.security.cab"},{"x-mail-issuer":"edge","x-mail-subject":"person-A","x-pm-review-token":readKey},
    {authorization:"Bearer unrelated"}]) await opaque(await id(undefined,extra));
  for (const body of [{op:"list",owner:login.actor},{op:"mail-file"},{op:"receipt"},{op:"mark"},
    {op:"list",viewer:"stale"},{op:"list",before:"invalid"},{op:"list",sender:"x".repeat(1024)}]) {
    await opaque(await id(body));
    await opaque(await pm(body));
  }
  for (const attempt of [{"x-mail-issuer":"other"},{"x-mail-subject":"unknown"},{"x-pm-review-token":token}]) {
    await opaque(await api.runtime.dispatchFetch("https://mail-review.internal/private/mail-notifications",{
      method:"POST",headers:{"content-type":"application/json","x-pm-review-token":readKey,
        "x-mail-issuer":"edge","x-mail-subject":"person-A",...attempt},body:JSON.stringify({op:"list"})}));
  }
  const expired = await surfaces(t,1);
  await opaque(await expired.id());
  await opaque(await expired.pm());
});

test("workerd: disabled readers stay inert while direct mail requests still fail closed", async t => {
  // Oracle: no private POST in the browser program, unchanged opaque 404 on direct access.
  const grant = {actor:"u-"+"a".repeat(64),issuer:"edge",subject:"person-A",expiresAt:1};
  for (const value of [undefined, "[]", "{", JSON.stringify([grant])]) {
    const bindings = { RUN_ISSUER_ORIGIN:origin };
    if (value !== undefined) bindings.MAIL_NOTIFICATION_GRANTS = value;
    const {runtime} = await host(t,token,bindings);
    const script = await runtime.dispatchFetch(origin + "/private/mail-panel.js");
    assert.equal(script.status, 200);
    assert.match(script.headers.get("cache-control"), /no-store/);
    assert.match(script.headers.get("content-type"), /^text\/javascript/);
    assert.equal(await script.text(), "void 0;");
    await opaque(await runtime.dispatchFetch(origin + "/private/mail-notifications", {
      method:"POST", headers:{origin, "content-type":"application/json"}, body:'{"op":"list"}',
    }));
  }
});
