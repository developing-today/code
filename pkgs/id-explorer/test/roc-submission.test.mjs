import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import test from "node:test";
import { digest } from "../graph/pack.mjs";
import { previewRocEntry, submitRocEntry } from "../scripts/roc-submission.mjs";
import { Catalog } from "../src/catalog.mjs";
import { PublisherAccounts } from "../src/identity.mjs";
import { admitRocBuild } from "../src/roc-build.mjs";
import { catalogDb } from "./catalog-db.mjs";
import { fixture } from "./roc-build-fixture.mjs";
import { signIn } from "./roc-supervisor-connected.mjs";

const encode = text => new TextEncoder().encode(text);
const sha = bytes => createHash("sha256").update(bytes).digest("hex");

async function setup(t, { group = false, allowances = true, first = false, extra = {}, keys } = {}) {
  const f = await fixture();
  const { source, service, files, attest, visits, lookups } = f;
  const storage = catalogDb();
  t.after(storage.close);
  const accounts = new PublisherAccounts(storage);
  const { reader, request } = await signIn(accounts, keys);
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
  const draft = first ? catalog.planPublication(actor, { ...listing, kind: "app",
    description: "Make a list", version: "1", platforms: ["Web"], topology: "local",
    primaryGenre: "productivity", ...extra }) : undefined;
  const { id: app } = draft ?? publish(before);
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
  async function warm(bytes) {
    service.scope = scope(reader);
    const packet = await admitRocBuild(source, service, await attest(bytes));
    visits.length = lookups.length = 0;
    return packet;
  }
  const host = { origin, storage, catalog, accounts, profile, draft };
  const upload = (headers, body = bytes, signal) => new Request(origin + "/owned", {
    method: "POST", headers: { origin, cookie, "content-type": "text/plain",
      "content-length": String(body.length), ...headers }, body, signal,
  });
  const submit = (req = upload()) => submitRocEntry(req, host);
  const logout = () => accounts.handle(new Request(origin + "/try/store/auth", {
    method: "POST", headers: { origin, cookie, "content-type": "application/json" },
    body: JSON.stringify({ op: "logout" }),
  }));
  return { ...f, host, catalog, draft, profile, upload, submit, actor, publisher, write, publish, previous,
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

test("first release keeps the assigned UUID private until the exact verified package wins publication", async t => {
  for (const group of [false, true]) {
    const { catalog, draft, warm, submit, profile, publisher, usage, wasm } = await setup(t,
      { first: true, group, extra: { id: "forged", featured: true, asset: "/try/" } });
    const releases = () => catalog.rows("SELECT * FROM releases");
    const history = () => catalog.rows("SELECT id,sha256 FROM release_history");
    assert.ok(Object.isFrozen(draft) && draft.id !== "forged");
    assert.deepEqual(releases(), []);
    assert.equal(usage().apps, 0);
    await assert.rejects(submit(), /builder-configuration/);
    await warm();
    const result = await submit();
    assert.ok(result.cacheHit);
    assert.equal(JSON.parse(result.packet.record).app, draft.id);
    assert.equal(profile.app, draft.id);
    assert.deepEqual(releases(), []);
    assert.deepEqual(history(), []);
    await assert.rejects(result.openArchive({}), /publication-unavailable/);
    // The caller's copy is not an input to publication.
    result.packet.bytes.fill(0);
    result.packet.artifact = "forged";
    assert.deepEqual(await result.publishFirst(), { id: draft.id });
    assert.equal(usage().apps, 1);
    assert.equal(usage().storageBytes, wasm.length);
    assert.equal(usage().uploadsPerMinute, 3);
    assert.ok(catalog.published(draft.id, publisher, sha(wasm)));
    const [row] = releases();
    assert.deepEqual(new Uint8Array(row.package), wasm);
    const data = JSON.parse(row.manifest);
    assert.equal(data.kind, "app");
    assert.equal(data.primaryGenre, "productivity");
    for (const key of ["id", "featured", "asset"]) assert.equal(key in data, false);
    await assert.rejects(result.publishFirst(), /submission-denied/);
    assert.deepEqual(history(), [{ id: draft.id, sha256: sha(wasm) }]);
  }
});

test("first release drafts cannot cross actors, catalogs or profiles or overwrite a competing listing", async t => {
  const { actor, accounts, catalog, draft, host, profile, publisher, submit, upload, usage, warm, write } =
    await setup(t, { first: true, group: true });
  const { request, reader } = await signIn(accounts);
  write({ op: "grant", namespace: publisher, member: reader });
  await assert.rejects(submit(upload({ cookie: request.headers.get("cookie") })), { status: 403 });
  assert.throws(() => catalog.planPublication({ ...actor, apiToken: true }, draft), { status: 403 });
  assert.throws(() => catalog.checkDraft(actor, structuredClone(draft)), { status: 403 });
  const other = new Catalog(host.storage.sql, []);
  other.enablePrivateAllowances();
  assert.throws(() => other.checkDraft(actor, draft), { status: 403 });
  profile.app = crypto.randomUUID();
  await assert.rejects(submit(), /submission-profile/);
  assert.equal(usage().uploadsPerMinute, 0);
  profile.app = draft.id;
  await warm();
  const result = await submit();
  const bytes = encode("someone else published first");
  const { id } = write({ op: "publish", draft, listing: { namespace: publisher, name: draft.name,
    shards: 1, id: draft.id }, filename: "other", bytes: bytes.buffer, sha256: sha(bytes) });
  assert.notEqual(id, draft.id);
  await assert.rejects(result.publishFirst(), /submission-denied/);
  assert.ok(catalog.published(id, publisher, sha(bytes)));
  assert.throws(() => catalog.planPublication(actor, draft), { status: 409 });
  const route = await setup(t, { first: true, extra: { launch: "https://other.invalid/" } });
  await assert.rejects(route.submit(), /submission-profile/);
  assert.equal(route.usage().uploadsPerMinute, 0);
});

test("first release rechecks current build grants, account and package limits at commit", async t => {
  const { profile, catalog, warm, submit, decision, limits, logout, usage } = await setup(t, { first: true });
  let status = "active";
  profile.status = () => status;
  await warm();
  const { publishFirst } = await submit();
  decision.allowed = false;
  await assert.rejects(publishFirst(), /entry-denied/);
  decision.allowed = true;
  status = "revoked";
  await assert.rejects(publishFirst(), /build-inactive/);
  status = "active";
  limits({ apps: 0 });
  await assert.rejects(publishFirst(), /count allowance/);
  limits({ storageBytes: 1 });
  await assert.rejects(publishFirst(), /storage allowance/);
  limits({ uploadsPerMinute: 1 });
  await assert.rejects(publishFirst(), { status: 429 });
  limits({});
  await logout();
  await assert.rejects(publishFirst(), /submission-denied/);
  assert.equal(usage().apps, 0);
  assert.equal(usage().uploadsPerMinute, 1);
  assert.deepEqual(catalog.rows("SELECT * FROM release_history"), []);
});

// Add a valid 1 MiB Wasm custom section (empty name) to reach the R2 path.
function largeModule(wasm) {
  const bytes = new Uint8Array(wasm.length + (1 << 20) + 4);
  bytes.set(wasm);
  bytes.set([0, 128, 128, 64, 0], wasm.length);
  assert.ok(WebAssembly.validate(bytes));
  return bytes;
}

test("first release uses real R2 reservation and cleanup, reauthorizing after the asynchronous upload", async t => {
  for (const change of ["logout", "withdraw-grant", "quota", "none"]) {
    const { draft, catalog, service, wasm, warm, submit, host, usage, logout, decision, limits } =
      await setup(t, { first: true });
    const bytes = largeModule(wasm);
    service.budget.outputBytes = 2 << 20;
    await warm(bytes);
    await assert.rejects((await submit()).publishFirst(), /large-package-unavailable/);
    let path, removed;
    host.bucket = {
      async put(key, stream, { sha256 }) {
        path = key;
        assert.match(key, /^launchpad\/v1\//);
        assert.equal(usage().reservedApps, 1);
        assert.equal(usage().reservedBytes, bytes.length);
        assert.equal(Buffer.from(sha256).toString("hex"), sha(bytes));
        assert.deepEqual(new Uint8Array(await new Response(stream).arrayBuffer()), bytes);
        if (change === "logout") await logout();
        if (change === "withdraw-grant") decision.allowed = false;
        if (change === "quota") limits({ apps: 0 });
        return { size: bytes.length };
      },
      delete(key) { removed = key; },
    };
    const { publishFirst } = await submit();
    if (change === "none") {
      assert.deepEqual(await publishFirst(), { id: draft.id });
      assert.equal(removed, undefined);
      assert.equal(usage().storageBytes, bytes.length);
      assert.ok(catalog.published(draft.id, draft.namespace, sha(bytes)));
    } else {
      await assert.rejects(publishFirst(), /submission-denied|entry-denied|count allowance/);
      assert.ok(path && removed === path);
      assert.deepEqual(catalog.rows("SELECT * FROM package_objects"), []);
      assert.deepEqual(catalog.rows("SELECT * FROM releases"), []);
      assert.deepEqual(catalog.rows("SELECT * FROM release_history"), []);
    }
    assert.equal(usage().reservedApps, 0);
    assert.equal(usage().uploadsPerMinute, 3);
  }
});

test("private preview oracle: the exact actor and device can open one signed draft without publication", async t => {
  const keys = await crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
  const { host, accounts, catalog, draft, upload, warm, decision, actor, usage, logout } =
    await setup(t, { first: true, keys });
  const built = await warm();
  const post = (request = upload(), origin = host.origin) => new Request(host.origin, {
    method: "POST", headers: { origin, cookie: request.headers.get("cookie") },
  });
  const preview = await previewRocEntry(upload(), host);
  assert.deepEqual(Object.keys(preview).sort(), ["app", "author", "build", "current", "expires", "read"]);
  assert.ok(Object.isFrozen(preview));
  assert.equal(preview.app, draft.id);
  assert.equal(preview.author, actor.id);
  assert.equal(preview.build, built.build);
  const first = await preview.read(post());
  assert.deepEqual(Object.keys(first).sort(), ["bytes", "record", "signature"]);
  assert.deepEqual(first.bytes, built.bytes);
  assert.equal(JSON.parse(first.record).expires, preview.expires);
  assert.ok(preview.expires <= Date.now() + 60_000);
  first.bytes.fill(0);
  first.signature.fill(0);
  const next = await preview.read(post());
  assert.deepEqual(next.bytes, built.bytes);
  assert.equal(next.record, first.record);
  assert.equal(await preview.current(post()), true);
  const { request } = await signIn(accounts);
  const otherSession = await signIn(accounts, keys);
  assert.equal(otherSession.reader, actor.id);
  for (const denied of [post(request), post(otherSession.request), post(upload(), "https://elsewhere.invalid"),
    new Request(host.origin), upload()]) {
    await assert.rejects(preview.read(denied), /submission-denied/);
    assert.equal(await preview.current(denied), false);
  }
  decision.allowed = false;
  await assert.rejects(preview.read(post()), /entry-denied/);
  assert.equal(await preview.current(post()), false);
  decision.allowed = true;
  assert.equal((await logout()).status, 200);
  assert.equal(await preview.current(post()), false);
  await assert.rejects(preview.read(post()), /submission-denied/);
  assert.deepEqual(catalog.rows("SELECT * FROM releases"), []);
  assert.deepEqual(catalog.rows("SELECT * FROM release_history"), []);
  assert.equal(usage().apps, 0);
  assert.equal(usage().uploadsPerMinute, 1);
});

test("private preview oracle: no existing listing or group fallback, stale and replaced drafts fail closed", async t => {
  for (const options of [{ first: false }, { first: true, group: true }]) {
    const { host, upload, warm, usage, lookups } = await setup(t, options);
    await warm();
    const before = usage();
    await assert.rejects(previewRocEntry(upload(), host), /submission-denied/);
    assert.deepEqual(lookups, []);
    assert.deepEqual(before, usage());
  }
  const { host, upload, warm, cache, submit, catalog, publisher } = await setup(t, { first: true });
  await warm();
  const post = () => new Request(host.origin, { method: "POST",
    headers: { origin: host.origin, cookie: upload().headers.get("cookie") } });
  const preview = await previewRocEntry(upload(), host);
  const [[key, original]] = cache;
  cache.set(key, Uint8Array.of(1));
  assert.equal(await preview.current(post()), false);
  await assert.rejects(preview.read(post()));
  cache.set(key, original);
  assert.equal(await preview.current(post()), true);
  // Publication requires a distinct submission. The preview cannot
  // become a named run, even if the released Wasm bytes are identical.
  const separate = await submit();
  assert.equal(separate.packet.build, preview.build);
  const { id } = await separate.publishFirst();
  assert.ok(catalog.published(id, publisher, sha(separate.packet.bytes)));
  assert.equal(await preview.current(post()), false);
  await assert.rejects(preview.read(post()), /submission-denied/);
});
