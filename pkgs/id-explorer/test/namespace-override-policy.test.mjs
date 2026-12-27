import assert from "node:assert/strict";
import test from "node:test";
import { NamespaceAuthority } from "../src/namespace-registry.mjs";
import { OverridePolicies, signOverridePolicy } from "../src/namespace-override-policy.mjs";
import { catalogDb } from "./catalog-db.mjs";

const branch = "newest-within-branch", newest = "float-to-newest";
const defaults = { pre1: branch, nonSemVer: newest, tie: "ranked" };
const pair = () => crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);

async function fixture(t) {
  const db = catalogDb(), keys = await pair();
  t.after(db.close);
  const admin = Buffer.from(await crypto.subtle.exportKey("raw", keys.publicKey)).toString("hex");
  const authority = new NamespaceAuthority(db);
  const open = () => new OverridePolicies(authority, admin);
  const sign = (settings = defaults, previous = null, signer = keys) =>
    signOverridePolicy(signer.privateKey, { admin, context: "play", reason: "Review release branch", previous, settings });
  return { open, sign, authority };
}

test("a context requires explicit admin settings for pre-1.0, non-SemVer and ties", async t => {
  const { open, sign } = await fixture(t);
  const store = open();
  await assert.rejects(store.prepare("play"));
  for (const field of Object.keys(defaults)) {
    const bad = { ...defaults };
    delete bad[field];
    await assert.rejects(sign(bad));
  }
  const first = await store.commit(await sign());
  const select = await open().prepare("play");
  assert.deepEqual(select("play"), { version: first, strategies: ["ladder"], combine: "first",
    stable: branch, ...defaults });
  assert.throws(() => select("verify"));
  const settings = { strategies: ["ladder", "specificity", "ranking-led"], combine: "majority",
    stable: newest, pre1: newest, nonSemVer: branch, tie: "ascii",
    preferences: { user: 200000, server: 180000, app: 75000 } };
  const second = await store.commit(await sign(settings, first));
  assert.notEqual(second, first);
  assert.throws(() => select("play"));
  assert.deepEqual((await open().prepare("play"))("play"), { version: second, ...settings });
});

test("the server pins a signer, rejects replay and concurrent branches, and verifies restored rows", async t => {
  const { open, sign, authority } = await fixture(t);
  const catalog = open();
  await assert.rejects(catalog.commit(await sign(defaults, null, await pair())));
  const signed = await sign();
  await assert.rejects(catalog.commit({ ...signed, event: { ...signed.event, context: "verify" } }));
  const results = await Promise.allSettled([catalog.commit(signed), open().commit(signed)]);
  assert.equal(results.filter(x => x.status === "fulfilled").length, 1);
  await assert.rejects(catalog.commit(signed));
  const policy = await catalog.prepare("play");
  assert.throws(() => authority.sql("DELETE FROM namespace_override_policy"), /immutable/);
  authority.sql("DROP TRIGGER immutable_override_policy_UPDATE");
  const altered = { ...signed, event: { ...signed.event, reason: "Untrusted" } };
  authority.sql("UPDATE namespace_override_policy SET signed=?", JSON.stringify(altered));
  assert.throws(() => policy("play"));
  await assert.rejects(open().prepare("play"));
});
