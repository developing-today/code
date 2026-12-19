import test from "node:test";
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { archive, collect, cloudflare } from "../archive-validators.mjs";
import { validatorsPath, validatorResponse } from "../src/validator-archive.mjs";

const revision = "b".repeat(40);
const build = Buffer.from([0,97,115,109,1,0,0,0]);
const wasmSha256 = createHash("sha256").update(build).digest("hex");
const catalog = Buffer.from(JSON.stringify([{ id: "sample", wasmSha256 }]));
const read = path => path.endsWith(".json") ? catalog : path.endsWith(".wasm") ? build : Buffer.from(path);
const request = path => new Request("https://test.invalid" + validatorsPath + path);

test("archive immutable releases, deduplicate, reject catalog drift and serve only intact bytes", async () => {
  const memory = new Map();
  let writes = 0;
  const store = { get: key => memory.get(key), put: (key, data) => { writes++; memory.set(key, data); } };
  const { objects, descriptor } = collect(revision, read);
  assert.equal(objects.size, 7);
  assert.equal(descriptor.apps[0].validatorSha256, wasmSha256);
  assert.throws(() => collect(revision, path => path.endsWith(".wasm") ? Buffer.from("wrong") : read(path)));
  await assert.rejects(archive({ objects, descriptor }, { ...store, put() { throw Error("outage"); } }));
  assert.equal(memory.size, 0);
  await archive({ objects, descriptor }, store);
  assert.equal(writes, 9);
  await archive({ objects, descriptor }, store);
  assert.equal(writes, 10);
  await assert.rejects(archive({ objects, descriptor: { ...descriptor, apps: [] } }, store));
  const bucket = { get(key) {
    const data = memory.get(key.slice("validators-v1-".length).replace("-", "/"));
    return data && new Response(data);
  }};
  const path = "sha256/" + wasmSha256 + ".wasm";
  const served = await validatorResponse(request(path), bucket);
  assert.deepEqual(Buffer.from(await served.arrayBuffer()), build);
  const doc = await validatorResponse(request("release/" + revision + ".json"), bucket);
  assert.deepEqual(await doc.json(), descriptor);
  assert.equal((await validatorResponse(request("last-complete.json"), bucket)).status, 404);
  const workerPath = "release/" + revision + "/player/replay-worker.mjs";
  const worker = await validatorResponse(request(workerPath), bucket);
  assert.equal(worker.headers.get("content-type"), "text/javascript");
  assert.match(worker.headers.get("content-security-policy"), /connect-src 'none'/);
  assert.equal(worker.headers.get("x-id-object-sha256"), descriptor.workerSha256);
  const wakePath = "release/" + revision + "/reach/wake-worker.mjs";
  const wake = await validatorResponse(request(wakePath), bucket);
  assert.equal(wake.headers.get("content-type"), "text/javascript");
  assert.match(wake.headers.get("content-security-policy"), /connect-src 'none'/);
  assert.equal(wake.headers.get("x-id-object-sha256"), descriptor.wakeWorkerSha256);
  assert.notEqual(descriptor.workerSha256, descriptor.wakeWorkerSha256);
  assert.equal((await validatorResponse(request(wakePath.replace("reach", "player")), bucket)).status, 404);
  memory.set("sha256/" + descriptor.wakeWorkerSha256 + ".mjs", Buffer.from("incorrect"));
  assert.equal((await validatorResponse(request(wakePath), bucket)).status, 502);
  const direct = await validatorResponse(request("sha256/" + descriptor.workerSha256 + ".mjs"), bucket);
  assert.equal(direct.headers.get("content-type"), "text/plain");
  memory.set("sha256/" + descriptor.workerSha256 + ".mjs", Buffer.from("wrong code"));
  assert.equal((await validatorResponse(request(workerPath), bucket)).status, 502);
  memory.set(path, Buffer.from("tampered"));
  assert.equal((await validatorResponse(request(path), bucket)).status, 502);
});

test("publisher limits credentials to fixed origins and fails closed", async () => {
  const env = { CLOUDFLARE_ACCOUNT_ID: "0".repeat(32), CLOUDFLARE_API_TOKEN: "fixture" };
  const api = cloudflare(env, (url, opts) => {
    assert.equal(new URL(url).host, "api.cloudflare.com");
    assert.equal(opts.redirect, "error");
    return new Response(null, { status: opts.method === "GET" ? 404 : 403 });
  });
  assert.equal(await api.get("last-complete.json"), null);
  await assert.rejects(api.put("last-complete.json", Buffer.from("[]")), /403/);
});
