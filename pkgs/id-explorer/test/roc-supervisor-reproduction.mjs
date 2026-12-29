// Owned Checklist integration only. This comparison hash is diagnostic.
// It is never an archive key, an authorization decision or a builder pin.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { open, writeFile } from "node:fs/promises";
import { admitRocBuild, buildStatement, prepareRocBuild } from "../src/roc-build.mjs";

const sha = bytes => createHash("sha256").update(bytes).digest("hex");
const schema = "id.test.checklist-rebuild/v1";
const maxBytes = 16 << 10;

export function compilerInputs(recipe) {
  // The two isolated jobs have independent, ephemeral identity and signing
  // scopes. Keep every file, edge, evidence ID, option, pin and limit.
  const { app, publisher, scope, isolation: { builder, ...profile }, ...rest } = recipe;
  return sha(JSON.stringify({ ...rest, isolation: profile }));
}

export function fixtureArchive(cache) {
  return {
    get(key) {
      const bytes = cache.get(key);
      return bytes && { size: bytes.length, arrayBuffer: () => bytes.slice().buffer };
    },
    put(key, bytes, options) {
      assert.equal(options.onlyIf.etagDoesNotMatch, "*");
      if (!cache.has(key)) cache.set(key, bytes.slice());
    },
  };
}

function archiveHash(cache, key) {
  assert.equal(cache.size, 1);
  const pack = cache.get("private-roc-builds/v1/" + key);
  assert.ok(pack, "expected exact authorized archive key");
  return sha(pack);
}

export function receipt({ proof, cache, hit }) {
  const { recipe, at, used, result } = JSON.parse(proof.record);
  const { app, publisher, isolation: { builder }, inputs, host, options } = recipe;
  const key = sha(JSON.stringify(recipe));
  assert.equal(result.id, hit.artifact);
  assert.deepEqual(options.slice(0, 3), ["build", "--no-cache", "--jobs=1"]);
  return {
    schema, authority: { app, publisher, builder }, key, archive: archiveHash(cache, key),
    inputs: compilerInputs(recipe), host: inputs.find(item => item.id === host).sha256,
    count: inputs.length, result, build: hit.build,
    statement: sha(proof.record), at, used, signature: proof.signature,
  };
}

// The sender transfers only disposable fixture identities, a detached public
// signature, counters, digests and a public demo. No cache contents, signing secrets,
// credentials, source, module, admission or saved state cross between jobs.
export async function saveReceipt(file, item) {
  const bytes = Buffer.from(JSON.stringify(item));
  assert.ok(bytes.length <= maxBytes);
  await writeFile(file, bytes, { flag: "wx", mode: 0o600 });
  console.log("Owned receipt SHA-256", sha(bytes));
}

export async function loadReceipt(file, expected) {
  assert.match(expected, /^[a-f0-9]{64}$/);
  const handle = await open(file, "r");
  try {
    const stat = await handle.stat();
    assert.ok(stat.isFile() && stat.size > 0 && stat.size <= maxBytes, "owned receipt size");
    const bytes = Buffer.alloc(stat.size);
    assert.equal((await handle.read(bytes)).bytesRead, stat.size);
    assert.equal(sha(bytes), expected, "require the separately pinned owned fixture");
    const item = JSON.parse(bytes);
    assert.equal(item.schema, schema);
    return item;
  } finally {
    await handle.close();
  }
}

// Reconstruct the ORIGINAL signed archive using only freshly approved
// local inputs and a result independently compiled on this receiver.
// No part of this test adapter is an import endpoint or a runtime grant.
export async function installRebuild({ source, makeService, fresh, proof, previous }) {
  assert.equal(fresh.host, previous.host, "different platform host");
  assert.equal(fresh.inputs, previous.inputs, "different isolated compiler inputs");
  assert.deepEqual(fresh.result, previous.result, "non-reproducible compiler output");
  for (const key of ["app", "publisher", "builder"])
    assert.notEqual(fresh.authority[key], previous.authority[key], "expected a separate build job");
  assert.notEqual(fresh.key, previous.key, "expected separate authorized recipes");
  assert.notEqual(fresh.build, previous.build);
  const cache = new Map();
  const service = makeService(previous.authority, cache);
  const plan = await prepareRocBuild(source, service);
  assert.equal(plan.key, previous.key, "original authorized recipe did not match");
  assert.equal(plan.recipe.inputs.length, previous.count);
  assert.equal(compilerInputs(plan.recipe), previous.inputs);
  const { bytes } = proof;
  const record = await buildStatement(plan.recipe, bytes, previous.at, previous.used);
  assert.equal(sha(record), previous.statement, "original builder statement did not match");
  await assert.rejects(admitRocBuild(source, service), /isolated-build-required/);
  await assert.rejects(admitRocBuild(source, service, proof), /builder-proof/);
  assert.equal(cache.size, 0);
  const first = await admitRocBuild(source, service, { record, signature: previous.signature, bytes });
  assert.equal(first.build, previous.build);
  assert.equal(first.artifact, previous.result.id);
  assert.equal(archiveHash(cache, plan.key), previous.archive, "original graph pack did not match");
  const readOnly = { ...service, archive: { get: service.archive.get } };
  const hit = await admitRocBuild(source, readOnly);
  assert.equal(hit.build, first.build);
  assert.deepEqual(hit.bytes, bytes);
  await assert.rejects(admitRocBuild(source, { ...readOnly, authorizedFile: () => null }), /dependency-denied/);
  await assert.rejects(admitRocBuild(source, { ...readOnly, status: () => "revoked" }), /build-inactive/);
  return hit;
}
