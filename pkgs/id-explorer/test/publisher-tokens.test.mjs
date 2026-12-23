import assert from "node:assert/strict";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";
import { Catalog } from "../src/catalog.mjs";
import { parseArgs, runCli } from "../scripts/launchpad-publish.mjs";
import { inspectPackageFile } from "../store/wasm-preview.mjs";
import { catalogDb } from "./catalog-db.mjs";
import { worker, signIn, ok, origin } from "./launchpad-fixture.mjs";

const actor = (n) => ({ id: "u-" + String(n).padStart(64, "0"), admin: false });
const baseListing = (ns, name = "Tool") => ({
  namespace: ns, name, title: name, description: "Test app", kind: "app", primaryGenre: "utility",
  platforms: ["Web"], required: [], optional: [], degraded: "", audience: "",
  topology: "local", shards: 1, capacity: null, tickRate: null, serverFps: null,
  minFps: null, recommendedFps: null, image: "", video: "", launch: "", pages: [],
  primaryGenre: "utility",
});

test("Catalog retains up to 10 history entries, supports rollback, and enforces scoped tokens", () => {
  const db = catalogDb();
  const alice = actor(1);
  const catalog = new Catalog(db.sql, []);
  try {
    let lastId;
    for (let v = 1; v <= 12; v++) {
      const payload = new TextEncoder().encode("version-" + v);
      const hexDigest = String(v).padStart(64, "0");
      ({ id: lastId } = db.transactionSync(() => catalog.publish(alice, {
        listing: { ...baseListing(alice.id), version: "1.0." + v },
        bytes: payload.buffer,
        sha256: hexDigest,
        filename: `app-v${v}.roc`,
      }, undefined, 1000 + v)));
    }
    const history = catalog.releases(alice, lastId);
    assert.equal(history.versions.length, 10);
    assert.equal(history.versions[0].version, "1.0.12");
    assert.equal(history.versions[0].current, true);
    assert.equal(history.versions.at(-1).version, "1.0.3");

    const v5 = history.versions.find((v) => v.version === "1.0.5");
    const rolled = db.transactionSync(() => catalog.rollback(alice, { id: lastId, seq: v5.seq }, 5000));
    assert.equal(rolled.version, "1.0.5");
    assert.equal(new TextDecoder().decode(catalog.download(lastId).bytes), "version-5");

    // Tokens require non-apiToken session to mint/revoke
    assert.throws(() => catalog.createToken({ ...alice, apiToken: true }, {
      tokenHash: "a".repeat(64), prefix: "idp_" + "a".repeat(8), label: "Nested", scopes: ["publish"],
    }), { status: 403 });
  } finally {
    db.close();
  }
});

test("publisher API tokens authenticate Bearer requests, enforce scopes, and support release rollback in Worker", async (t) => {
  const mf = await worker(t);
  const alice = await signIn(mf);
  const storeApi = origin + "/try/store/api";

  const withCookie = (body) => ok(mf.dispatchFetch(storeApi, {
    method: "POST",
    headers: { Origin: origin, Cookie: alice.cookie, "Content-Type": "application/json" },
    body: JSON.stringify(body),
  })).then((r) => r.json());

  const pubToken = await withCookie({ op: "token_create", label: "CI publish", scopes: ["read", "publish"] });
  assert.match(pubToken.token, /^idp_[a-f0-9]{64}$/);
  assert.equal(pubToken.prefix, pubToken.token.slice(0, 12));

  const rbToken = await withCookie({ op: "token_create", label: "CI rollback", scopes: ["read", "rollback"] });

  const listing = { ...baseListing(alice.actor, "TokenApp"), version: "1.0.0" };
  const pubRes = await ok(mf.dispatchFetch(storeApi, {
    method: "POST",
    headers: { Authorization: "Bearer " + pubToken.token, "Content-Type": "application/json" },
    body: JSON.stringify({
      op: "publish", listing, filename: "v1.roc", base64: Buffer.from("payload-v1").toString("base64"),
    }),
  })).then((r) => r.json());

  const v2Res = await mf.dispatchFetch(storeApi, {
    method: "POST",
    headers: { Authorization: "Bearer " + pubToken.token, "Content-Type": "application/json" },
    body: JSON.stringify({
      op: "publish", listing: { ...listing, version: "2.0.0" },
      filename: "v2.roc", base64: Buffer.from("payload-v2").toString("base64"),
    }),
  });
  assert.equal(v2Res.status, 200);

  // Publish-only token cannot rollback or manage tokens
  const forbidRb = await mf.dispatchFetch(storeApi, {
    method: "POST",
    headers: { Authorization: "Bearer " + pubToken.token, "Content-Type": "application/json" },
    body: JSON.stringify({ op: "releases", id: pubRes.id }),
  });
  assert.equal(forbidRb.status, 200);
  const { versions } = await forbidRb.json();
  assert.equal(versions.length, 2);

  assert.equal((await mf.dispatchFetch(storeApi, {
    method: "POST",
    headers: { Authorization: "Bearer " + pubToken.token, "Content-Type": "application/json" },
    body: JSON.stringify({ op: "rollback", id: pubRes.id, seq: versions[1].seq }),
  })).status, 403);

  assert.equal((await mf.dispatchFetch(storeApi, {
    method: "POST",
    headers: { Authorization: "Bearer " + pubToken.token, "Content-Type": "application/json" },
    body: JSON.stringify({ op: "token_list" }),
  })).status, 403);

  // Rollback token succeeds
  const rolled = await ok(mf.dispatchFetch(storeApi, {
    method: "POST",
    headers: { Authorization: "Bearer " + rbToken.token, "Content-Type": "application/json" },
    body: JSON.stringify({ op: "rollback", id: pubRes.id, seq: versions[1].seq }),
  })).then((r) => r.json());
  assert.equal(rolled.version, "1.0.0");

  const dl = await ok(mf.dispatchFetch(storeApi, {
    method: "POST",
    headers: { Origin: origin, "Content-Type": "application/json" },
    body: JSON.stringify({ op: "download", id: pubRes.id }),
  })).then((r) => r.text());
  assert.equal(dl, "payload-v1");

  // Non-canonical whitespace / scheme casing with a REAL active token must be rejected 401 with nosniff.
  for (const [label, auth] of [
    ["double space real token", "Bearer  " + rbToken.token],
    ["tab real token", "Bearer\t" + rbToken.token],
    ["lowercase bearer real token", "bearer " + rbToken.token],
  ]) {
    const res = await mf.dispatchFetch(storeApi, {
      method: "POST",
      headers: { Authorization: auth, "Content-Type": "application/json" },
      body: JSON.stringify({ op: "releases", id: pubRes.id }),
    });
    assert.equal(res.status, 401, label);
    assert.equal(res.headers.get("cache-control"), "private, no-store", label);
    assert.equal(res.headers.get("x-content-type-options"), "nosniff", label);
    assert.equal((await res.json()).error, "Invalid publisher token.", label);
  }

  // Revoke token immediately blocks subsequent requests with nosniff
  await withCookie({ op: "token_revoke", prefix: pubToken.prefix });
  const revokedRes = await mf.dispatchFetch(storeApi, {
    method: "POST",
    headers: { Authorization: "Bearer " + pubToken.token, "Content-Type": "application/json" },
    body: JSON.stringify({ op: "releases", id: pubRes.id }),
  });
  assert.equal(revokedRes.status, 401);
  assert.equal(revokedRes.headers.get("cache-control"), "private, no-store");
  assert.equal(revokedRes.headers.get("x-content-type-options"), "nosniff");
});

test("wasm-preview validates minimal WASM module header and exports cleanly", async () => {
  const minimalWasm = new Uint8Array([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]);
  const valid = await inspectPackageFile({
    name: "game.wasm", size: minimalWasm.length, arrayBuffer: async () => minimalWasm.buffer,
  });
  assert.equal(valid.valid, true);
  assert.match(valid.summary, /Valid WASM/);

  const corrupt = new Uint8Array([0x00, 0x00, 0x00, 0x00, 0x01, 0x02]);
  const bad = await inspectPackageFile({
    name: "bad.wasm", size: corrupt.length, arrayBuffer: async () => corrupt.buffer,
  });
  assert.equal(bad.valid, false);
});

test("launchpad-publish CLI enforces #3352 strict argument grammar and dry-run", async () => {
  for (const badArgv of [
    [],
    ["--unknown"],
    ["nope"],
    ["publish", "--unknown", "x"],
    ["releases", "--id", "abc", "extra-positional"],
    ["releases", "--id"],
    ["releases", "--id=abc", "--seq=1"],
    ["rollback", "--id=abc", "--seq=notanint"],
    ["publish", "--manifest=m.json", "--file=a.wasm", "--dry-run=yes"],
  ]) {
    assert.throws(() => parseArgs(badArgv), (err) => err.exitCode === 2, JSON.stringify(badArgv));
  }

  const dir = mkdtempSync(join(tmpdir(), "launchpad-cli-"));
  try {
    const manifestPath = join(dir, "manifest.json");
    const filePath = join(dir, "app.wasm");
    writeFileSync(manifestPath, JSON.stringify(baseListing("u-" + "a".repeat(64), "CliApp")));
    writeFileSync(filePath, new Uint8Array([0, 97, 115, 109, 1, 0, 0, 0]));

    const lines = [];
    let fetchCalled = false;
    const plan = await runCli(
      ["publish", "--manifest", manifestPath, "--file", filePath, "--dry-run"],
      { fetchImpl: () => { fetchCalled = true; }, stdout: (line) => lines.push(line) },
    );
    assert.equal(fetchCalled, false);
    assert.equal(plan.dryRun, true);
    assert.equal(plan.mode, "inline-publish");
    assert.equal(lines.length, 1);

    const posted = [];
    await runCli(
      ["releases", "--id", "rel-1", "--token-env", "MY_TOK"],
      {
        env: { MY_TOK: "idp_" + "b".repeat(64) },
        fetchImpl: async (url, init) => {
          posted.push({ url, init });
          return Response.json({ id: "rel-1", versions: [] });
        },
        stdout: () => {},
      },
    );
    assert.equal(posted.length, 1);
    assert.equal(posted[0].init.headers.Authorization, "Bearer idp_" + "b".repeat(64));
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("Worker ingress enforces 401 on malformed/blank/oversized Authorization (#28232) and 204 on favicon GET/HEAD (#28231)", async (t) => {
  // Oracle: guest GET without Authorization returns 200; any present Authorization header that is blank,
  // oversized (>512), wrong-scheme, malformed, or unknown returns 401 instead of silently downgrading to guest;
  // GET/HEAD favicon paths return 204 with cache/security headers and POST does not match 204.
  const mf = await worker(t);
  const storeApi = origin + "/try/store/api";

  // Guest request with NO Authorization header stays 200.
  const guestRes = await mf.dispatchFetch(storeApi, { method: "GET" });
  assert.equal(guestRes.status, 200);

  // Unknown well-formed Bearer token -> DO 401 with nosniff.
  const unknownRes = await mf.dispatchFetch(storeApi, {
    method: "GET",
    headers: { Authorization: "Bearer idp_" + "f".repeat(64) },
  });
  assert.equal(unknownRes.status, 401);
  assert.equal(unknownRes.headers.get("cache-control"), "private, no-store");
  assert.equal(unknownRes.headers.get("x-content-type-options"), "nosniff");

  // Malformed, wrong-scheme, non-canonical Bearer whitespace/case, and oversized Authorization headers -> 401 via Miniflare.
  const validShape = "idp_" + "f".repeat(64);
  for (const [label, auth] of [
    ["malformed bearer", "Bearer not-a-valid-token"],
    ["double space bearer", "Bearer  " + validShape],
    ["tab bearer", "Bearer\t" + validShape],
    ["lowercase bearer", "bearer " + validShape],
    ["basic scheme", "Basic Zm9vOmJhcg=="],
    ["oversized", "Bearer " + "a".repeat(520)],
  ]) {
    const res = await mf.dispatchFetch(storeApi, {
      method: "GET",
      headers: { Authorization: auth },
    });
    assert.equal(res.status, 401, label);
    assert.equal(res.headers.get("cache-control"), "private, no-store", label);
    assert.equal(res.headers.get("x-content-type-options"), "nosniff", label);
    const body = await res.json();
    assert.equal(body.error, "Invalid publisher token.", label);
  }

  // Blank/whitespace/NBSP Authorization headers (omitted or rejected by undici/dispatchFetch before transport)
  // are rejected with 401 directly at public.ts ingress when present on the incoming Request.
  const { build } = await import("esbuild");
  const bundled = await build({
    entryPoints: [new URL("../src/public.ts", import.meta.url).pathname],
    bundle: true,
    format: "esm",
    platform: "node",
    write: false,
    plugins: [{
      name: "cf-stub",
      setup(p) {
        p.onResolve({ filter: /^cloudflare:/ }, (args) => ({ path: args.path, namespace: "cf-stub" }));
        p.onLoad({ filter: /.*/, namespace: "cf-stub" }, () => ({ contents: "export class DurableObject {} export const env = {};", loader: "js" }));
      },
    }],
  });
  const pubMod = await import("data:text/javascript;base64," + Buffer.from(bundled.outputFiles[0].text).toString("base64"));
  const stubEnv = {
    STARTER: { fetch: () => new Response("ok") },
    STORE: { idFromName: (x) => x, get: () => ({ fetch: () => Response.json({ guest: true }) }) },
  };
  for (const [label, auth] of [
    ["blank", ""],
    ["whitespace", "   "],
    ["double space", "Bearer  " + validShape],
    ["tab", "Bearer\t" + validShape],
    ["nbsp", "Bearer\u00a0" + validShape],
    ["lowercase bearer", "bearer " + validShape],
  ]) {
    const req = new Request(storeApi);
    if (auth === "Bearer\u00a0" + validShape) {
      Object.defineProperty(req, "headers", {
        value: {
          has: (k) => k.toLowerCase() === "authorization",
          get: (k) => (k.toLowerCase() === "authorization" ? auth : null),
        },
      });
    } else {
      req.headers.set("Authorization", auth);
    }
    const res = await pubMod.default.fetch(req, stubEnv);
    assert.equal(res.status, 401, label);
    assert.equal(res.headers.get("cache-control"), "private, no-store", label);
    assert.equal(res.headers.get("x-content-type-options"), "nosniff", label);
    assert.equal((await res.json()).error, "Invalid publisher token.", label);
  }
  const directGuest = await pubMod.default.fetch(new Request(storeApi), stubEnv);
  assert.equal(directGuest.status, 200);

  // Malformed Authorization must also reject even when a valid session cookie is attached.
  const alice = await signIn(mf);
  const cookiePlusBadAuth = await mf.dispatchFetch(storeApi, {
    method: "POST",
    headers: {
      Origin: origin,
      Cookie: alice.cookie,
      Authorization: "Bearer not-a-valid-token",
      "Content-Type": "application/json",
    },
    body: JSON.stringify({ op: "token_list" }),
  });
  assert.equal(cookiePlusBadAuth.status, 401);
  assert.equal(cookiePlusBadAuth.headers.get("x-content-type-options"), "nosniff");

  // Favicon GET/HEAD -> 204, POST -> never 204.
  for (const path of ["/favicon.ico", "/try/super/favicon.ico", "/try/player/favicon.ico"]) {
    for (const method of ["GET", "HEAD"]) {
      const res = await mf.dispatchFetch(origin + path, { method });
      assert.equal(res.status, 204, method + " " + path);
      assert.equal(res.headers.get("cache-control"), "public, max-age=86400");
      assert.equal(res.headers.get("x-content-type-options"), "nosniff");
      assert.equal(res.headers.get("referrer-policy"), "no-referrer");
    }
    const postRes = await mf.dispatchFetch(origin + path, { method: "POST" });
    assert.notEqual(postRes.status, 204, "POST " + path + " must not match favicon 204 route");
  }
});
