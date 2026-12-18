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
  namespace: ns, name, title: name, description: "Test app", kind: "app",
  platforms: ["Web"], required: [], optional: [], degraded: "", audience: "",
  topology: "local", shards: 1, capacity: null, tickRate: null, serverFps: null,
  minFps: null, recommendedFps: null, image: "", video: "", launch: "", pages: [],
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

  // Revoke token immediately blocks subsequent requests
  await withCookie({ op: "token_revoke", prefix: pubToken.prefix });
  assert.equal((await mf.dispatchFetch(storeApi, {
    method: "POST",
    headers: { Authorization: "Bearer " + pubToken.token, "Content-Type": "application/json" },
    body: JSON.stringify({ op: "releases", id: pubRes.id }),
  })).status, 401);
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
