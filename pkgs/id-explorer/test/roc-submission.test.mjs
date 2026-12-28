import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import test from "node:test";
import { digest } from "../graph/pack.mjs";
import { submitRocEntry } from "../scripts/roc-submission.mjs";
import { Catalog } from "../src/catalog.mjs";
import { PublisherAccounts } from "../src/identity.mjs";
import { admitRocBuild } from "../src/roc-build.mjs";
import { catalogDb } from "./catalog-db.mjs";
import { fixture } from "./roc-build-fixture.mjs";
import { signIn } from "./roc-supervisor-connected.mjs";

const encode = text => new TextEncoder().encode(text);
const sha = bytes => createHash("sha256").update(bytes).digest("hex");

async function setup(t, { group = false, allowances = true } = {}) {
  const f = await fixture();
  const { source, service, files, attest, visits, lookups } = f;
  const storage = catalogDb();
  t.after(storage.close);
  const accounts = new PublisherAccounts(storage);
  const { reader, request } = await signIn(accounts);
  const origin = new URL(request.url).origin;
  const cookie = request.headers.get("cookie");
  const catalog = new Catalog(storage.sql, []);
  if (allowances) catalog.enablePrivateAllowances();
  const publisher = group ? "g-publishers" : reader;
  const actor = { id: reader };
  const admin = { ...actor, admin: true };
  const write = command => storage.transactionSync(() => catalog.write(admin, command));
  if (group) write({ op: "grant", namespace: publisher, member: reader });
  const listing = { namespace: publisher, name: "checklist", shards: 1 };
  const publish = bytes => storage.transactionSync(() => catalog.write(actor, {
    op: "publish", listing, filename: "package", bytes: new Uint8Array(bytes).buffer, sha256: sha(bytes),
  }));
  const before = encode("documentation");
  const { id: app } = publish(before);
  const previous = () => catalog.published(app, publisher, sha(before));
  const hide = hidden => write({ op: "hide", id: app, hidden });
  const usage = () => catalog.publicationAllowance(actor, { op: "allowance", namespace: publisher }).usage;
  const limits = overrides => storage.transactionSync(() => catalog.publicationAllowance(admin,
    { op: "set_allowance", namespace: publisher,
      limits: { apps: 1, storageBytes: 1 << 20, uploadsPerMinute: 60, ...overrides } }));
  Object.assign(service, { publisher, app, sourceRoot: "checklist" });
  const { bytes, file, ...decision } = files.get(source);
  const policy = service.scope;
  const scope = member => digest(encode(JSON.stringify(["id.roc.upload/v1", policy, app, publisher, member, source])));
  const profile = { ...service,
    authorizeEntry(grant) {
      if (grant.id !== source) return null;
      assert.equal(grant.scope, policy);
      assert.equal(grant.submission, scope(grant.actor));
      assert.deepEqual(grant.file, file);
      return decision;
    },
    authorizedFile(grant) {
      assert.notEqual(grant.id, source);
      assert.equal(grant.scope, policy);
      assert.equal(grant.submission, scope(grant.actor));
      return service.authorizedFile(grant);
    },
  };
  async function warm() {
    service.scope = scope(reader);
    const packet = await admitRocBuild(source, service, await attest());
    visits.length = lookups.length = 0;
    return packet;
  }
  const host = { origin, storage, catalog, accounts, profile };
  const upload = (headers, body = bytes, signal) => new Request(origin + "/owned", {
    method: "POST", headers: { origin, cookie, "content-type": "text/plain",
      "content-length": String(body.length), ...headers }, body, signal,
  });
  const submit = (req = upload()) => submitRocEntry(req, host);
  const logout = () => accounts.handle(new Request(origin + "/try/store/auth", {
    method: "POST", headers: { origin, cookie, "content-type": "application/json" },
    body: JSON.stringify({ op: "logout" }),
  }));
  return { ...f, profile, upload, submit, actor, publisher, write, publish, previous,
    hide, limits, usage, accounts, warm, logout, decision };
}

test("a signed-in publisher may reuse only the exact private entry and readers need a live publication", async t => {
  const { profile, submit, visits, source, logout, previous, warm, publish, hide, cache } = await setup(t);
  const old = await warm();
  const admission = await crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
  profile.admissionKey = admission.privateKey;
  const { cacheHit, packet, openArchive } = await submit();
  assert.ok(cacheHit && previous());
  assert.equal(cache.size, 1);
  assert.ok(visits.length > 0 && !visits.includes(source));
  assert.equal(packet.build, old.build);
  assert.ok(await crypto.subtle.verify("Ed25519", admission.publicKey, packet.signature, encode(packet.record)));
  assert.notDeepEqual(packet.signature, old.signature);
  const signal = new AbortController().signal;
  const read = { allowed: who => who === "reader", sourceAllowed: () => false };
  await assert.rejects(openArchive(read), /publication-unavailable/);
  publish(packet.bytes);
  assert.equal((await logout()).status, 200);
  await assert.rejects(submit(), /submission-denied/);
  const archive = await openArchive(read);
  assert.equal(await archive.read("other", packet.artifact, signal), null);
  assert.deepEqual((await archive.read("reader", packet.artifact, signal)).bytes, packet.bytes);
  assert.deepEqual(await archive.read("reader", source, signal), { status: "denied" });
  hide(true);
  await assert.rejects(openArchive(read), /publication-unavailable/);
  hide(false);
  assert.equal(await archive.read("reader", packet.artifact, signal), null);
});

test("group members cannot borrow each other's build scope and losing membership stops a pending upload", async t => {
  const { submit, upload, warm, accounts, actor, publisher, write, profile, lookups, cache } =
    await setup(t, { group: true });
  await warm();
  const { reader, request } = await signIn(accounts);
  const other = () => upload({ cookie: request.headers.get("cookie") });
  await assert.rejects(submit(other()), /submission-denied/);
  assert.equal(lookups.length, 0);
  write({ op: "grant", namespace: publisher, member: reader });
  await assert.rejects(submit(other()), /builder-configuration/);
  assert.ok((await submit()).cacheHit);
  assert.notEqual(lookups[0], lookups[1]);
  assert.equal(cache.size, 1);
  const dep = profile.authorizedFile;
  profile.authorizedFile = grant => {
    write({ op: "revoke", namespace: publisher, member: actor.id });
    return dep(grant);
  };
  await assert.rejects(submit(), /submission-denied/);
  assert.equal(lookups.length, 2);
});

test("refuse changed grants, lost sessions and hidden then restored listings before touching the cache", async t => {
  const { warm, submit, upload, hide, decision, profile, logout, lookups } = await setup(t);
  await warm();
  decision.library = "clock";
  await assert.rejects(submit(), /entry-denied/);
  decision.library = null;
  await assert.rejects(submit(upload({}, encode("unapproved entry"))), /entry-denied/);
  const approve = profile.authorizeEntry;
  profile.authorizeEntry = grant => { hide(true); hide(false); return approve(grant); };
  await assert.rejects(submit(), /submission-denied/);
  profile.authorizeEntry = async grant => { await logout(); return approve(grant); };
  await assert.rejects(submit(), /submission-denied/);
  assert.deepEqual(lookups, []);
});

test("charge authorized attempts before bounded UTF-8 intake and preserve the previous listing on refusals", async t => {
  const { submit, upload, usage, previous, visits, lookups, limits } = await setup(t);
  const count = usage().uploadsPerMinute;
  for (const headers of [{ cookie: "" }, { origin: "https://other.invalid" }, { "content-type": "application/json" },
    { "content-encoding": "gzip" }, { "content-length": "" }, { "content-length": "6291457" }])
    await assert.rejects(submit(upload(headers)), /submission-/);
  const stop = new AbortController();
  stop.abort();
  await assert.rejects(submit(upload({}, undefined, stop.signal)), /submission-denied/);
  limits({ apps: 0 });
  await assert.rejects(submit(), /count allowance/);
  limits({ storageBytes: 5 });
  await assert.rejects(submit(), /storage allowance/);
  assert.equal(usage().uploadsPerMinute, count);
  limits({ uploadsPerMinute: count + 3 });
  await assert.rejects(submit(upload({ "content-length": "2" })), { code: "body_too_large" });
  await assert.rejects(submit(upload({ "content-length": "2" }, encode("x"))), /submission-size/);
  await assert.rejects(submit(upload({}, Uint8Array.of(255))), { code: "invalid_utf8" });
  await assert.rejects(submit(), { status: 429 });
  assert.equal(usage().uploadsPerMinute, count + 3);
  assert.ok(previous());
  assert.deepEqual(visits, []);
  assert.deepEqual(lookups, []);
  const disabled = await setup(t, { allowances: false });
  await assert.rejects(disabled.submit(), { status: 403 });
});
