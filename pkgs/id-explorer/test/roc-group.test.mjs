import assert from "node:assert/strict";
import test from "node:test";
import { shareRocEntry } from "../scripts/roc-submission.mjs";
import { attenuates, namespaceArea, permits, previewArea } from "../src/meadowcap.mjs";
import { setup } from "./roc-submission-fixture.mjs";
import { signIn } from "./roc-supervisor-connected.mjs";

const draft = t => setup(t, { first: true, group: true });
const denied = /denied|refused|unavailable|inactive/;
const post = (host, request) => new Request(host.origin, {
  method: "POST", headers: { origin: host.origin, cookie: request.headers.get("cookie") },
});

test("Meadowcap oracle: a viewer area is finite, nondelegable and cannot be used as a namespace grant", async t => {
  const { ledger, actor } = await draft(t);
  const scope = { namespace: ledger.namespace, prefix: "apps/checklist", recipient: actor.id, start: 10, end: 20 };
  const area = previewArea({ ...scope, role: "preview" });
  const publish = namespaceArea({ ...scope, role: "publish" });
  const action = { namespace: scope.namespace, recipient: actor.id, path: scope.prefix, operation: "preview", at: 10 };
  assert.ok(permits(area, action));
  assert.throws(() => namespaceArea(area));
  assert.throws(() => previewArea({ ...area, depth: 1 }));
  assert.throws(() => previewArea({ ...area, prefix: "" }));
  const { end, ...unbounded } = area;
  assert.throws(() => previewArea(unbounded));
  assert.equal(attenuates(publish, area), false);
  assert.equal(attenuates(area, area), false);
  assert.equal(permits(publish, action), false);
  for (const change of [{ operation: "publish" }, { path: "apps/checklists" },
    { path: "apps/checklist/extra" }, { at: 9 }, { at: end }])
    assert.equal(permits(area, { ...action, ...change }), false);
});

test("private invitation oracle: an unrelated viewer trusts one signed group build and can revoke it", async t => {
  const { host, accounts, catalog, warm, upload, actor, publisher, ledger, usage } = await draft(t);
  const built = await warm();
  const { reader, request } = await signIn(accounts);
  const other = await signIn(accounts);
  const viewer = () => post(host, request);
  assert.deepEqual(catalog.rows("SELECT 1 FROM publishers WHERE member=?", reader), []);
  const invite = await shareRocEntry(upload(), host, undefined, reader);
  const info = await invite.describe(viewer());
  assert.equal(invite.publishFirst, undefined);
  assert.equal(info.viewer, reader);
  assert.equal(info.group, ledger.account);
  assert.equal(info.publisher, publisher);
  assert.equal(info.build, built.build);
  assert.equal(info.path, "apps/checklist");
  assert.equal(info.trusted, false);
  assert.equal(await invite.current(viewer()), false);
  await assert.rejects(invite.read(viewer()), denied);
  await assert.rejects(invite.trust(viewer(), built.build), denied);
  for (const bad of [post(host, other.request), post(host, upload()), upload(), new Request(host.origin)]) {
    await assert.rejects(invite.describe(bad), denied);
    await assert.rejects(invite.trust(bad, info.id), denied);
    await assert.rejects(invite.revoke(bad, info.id), denied);
  }
  await invite.trust(viewer(), info.id);
  assert.equal((await invite.describe(viewer())).trusted, true);
  assert.equal(await invite.current(viewer()), true);
  const packet = await invite.read(viewer());
  assert.deepEqual(packet.bytes, built.bytes);
  assert.deepEqual(Object.keys(packet).sort(), ["bytes", "record", "signature"]);
  assert.equal(JSON.parse(packet.record).publisher, publisher);
  assert.equal(await invite.current(post(host, other.request)), false);
  assert.equal(await invite.current(post(host, upload())), false);
  const again = await shareRocEntry(upload(), host, undefined, reader);
  assert.equal(await again.current(viewer()), false);
  assert.equal(ledger.report().rate.uploads, 1);
  assert.equal(usage().apps, 0);
  assert.equal(catalog.one("SELECT count(*) AS n FROM namespace_actions WHERE path IS NOT NULL").n, 0);
  assert.deepEqual(catalog.rows("SELECT * FROM release_history"), []);
  await invite.revoke(viewer(), info.id);
  await assert.rejects(invite.read(viewer()), denied);
  await assert.rejects(invite.trust(viewer(), info.id), denied);
  assert.equal(await invite.current(viewer()), false);
  const second = await again.describe(viewer());
  await again.trust(viewer(), second.id);
  await assert.rejects(again.withdraw(viewer(), second.id), denied);
  await again.withdraw(post(host, upload()), second.id);
  assert.equal(await again.current(viewer()), false);
  assert.notEqual(actor.id, reader);
});

test("signed grant oracle: membership alone, wrong paths and revoked parent grants cannot promote or share", async t => {
  const { host, warm, submit, authority, upload, accounts, catalog, usage } = await draft(t);
  await warm();
  const { reader, request } = await signIn(accounts);
  for (const grant of [null, await authority.issue({ prefix: "apps/checklist-other" }),
    await authority.issue({ role: "manage-delegates" }), await authority.issue({ recipient: reader })]) {
    host.group.grant = grant;
    await assert.rejects(submit(), denied);
    await assert.rejects(shareRocEntry(upload(), host, undefined, reader), denied);
  }
  assert.equal(usage().uploadsPerMinute, 0);
  const parent = await authority.issue({ role: "manage-delegates", prefix: "apps" });
  host.group.grant = await authority.issue({ end: Date.now() + 60_000 }, parent);
  const invite = await shareRocEntry(upload(), host, undefined, reader);
  const viewer = () => post(host, request);
  const info = await invite.describe(viewer());
  await invite.trust(viewer(), info.id);
  const { publishFirst } = await submit();
  const member = authority.state.member;
  authority.state.member = null;
  assert.equal(await invite.current(viewer()), false);
  await assert.rejects(publishFirst(), denied);
  authority.state.member = member;
  await authority.revoke(parent);
  assert.equal(await invite.current(viewer()), false);
  await assert.rejects(publishFirst(), denied);
  assert.deepEqual(catalog.rows("SELECT * FROM releases"), []);
});

test("promotion transaction oracle: record exact actor, group, member and grant, or roll back both writes", async t => {
  const { catalog, draft: item, host, warm, submit, authority, ledger, publisher, actor, limits } = await draft(t);
  const built = await warm();
  const { publishFirst } = await submit();
  assert.throws(() => host.storage.transactionSync(() => catalog.publish(actor, {
    listing: JSON.parse(item.metadata), filename: "test.wasm", bytes: built.bytes.slice().buffer,
    sha256: JSON.parse(built.record).buildSha256,
  }, undefined, Date.now(), item)), /Missing group promotion grant/);
  limits({ apps: 0 });
  await assert.rejects(publishFirst(), /count allowance/);
  assert.equal(catalog.one("SELECT count(*) AS n FROM releases").n, 0);
  limits({});
  // Simulate a failure after the promotion receipt, during the package insert.
  catalog.rows("CREATE TRIGGER interrupt BEFORE INSERT ON releases BEGIN SELECT RAISE(ABORT,'failed-write'); END");
  await assert.rejects(publishFirst(), /failed-write/);
  assert.deepEqual(catalog.rows("SELECT * FROM releases"), []);
  // This is the first promotion, so creation of its table also rolls back.
  assert.deepEqual(catalog.rows("SELECT 1 FROM sqlite_master WHERE name='roc_group_promotions'"), []);
  catalog.rows("DROP TRIGGER interrupt");
  await publishFirst();
  const row = catalog.one("SELECT * FROM roc_group_promotions WHERE app=?", item.id);
  const record = JSON.parse(row.record);
  assert.equal(row.actor, actor.id);
  assert.equal(row.publisher, publisher);
  assert.equal(record.owner, ledger.account);
  assert.equal(record.namespace, ledger.namespace);
  assert.equal(record.grant, host.group.grant);
  assert.equal(record.member, authority.state.member);
  assert.equal(record.path, "apps/checklist");
  assert.equal(record.build, built.build);
  assert.equal(record.artifact, built.artifact);
  assert.equal(record.listing.name, item.name);
  assert.equal(catalog.one("SELECT sha256 FROM releases WHERE id=?", item.id).sha256, record.buildSha256);
});

test("large package oracle: revocation during R2 upload discards the object and records no publication", async t => {
  const { catalog, host, warm, submit, authority, service, wasm } = await draft(t);
  const bytes = new Uint8Array(wasm.length + (1 << 20) + 4);
  bytes.set(wasm);
  bytes.set([0, 128, 128, 64, 0], wasm.length);
  service.budget.outputBytes = 2 << 20;
  await warm(bytes);
  let removed;
  host.bucket = {
    async put(key, stream) {
      const size = (await new Response(stream).arrayBuffer()).byteLength;
      await authority.revoke(host.group.grant);
      return { size };
    },
    delete(key) { removed = key; },
  };
  const { publishFirst } = await submit();
  await assert.rejects(publishFirst(), denied);
  assert.match(removed, /^launchpad\/v1\//);
  assert.deepEqual(catalog.rows("SELECT * FROM releases"), []);
  assert.deepEqual(catalog.rows("SELECT * FROM release_history"), []);
});

test("group grant replacement oracle: previously admitted previews and promotions retain the old grant", async t => {
  const { host, warm, submit, authority, accounts, upload, catalog } = await draft(t);
  await warm();
  const { reader, request } = await signIn(accounts);
  const first = await submit();
  const invite = await shareRocEntry(upload(), host, undefined, reader);
  const viewer = () => post(host, request);
  const { id } = await invite.describe(viewer());
  await invite.trust(viewer(), id);
  const next = await authority.issue();
  assert.notEqual(next, host.group.grant);
  host.group = { ...host.group, grant: next };
  assert.equal(await invite.current(viewer()), false);
  await assert.rejects(first.publishFirst(), denied);
  assert.deepEqual(catalog.rows("SELECT * FROM releases"), []);
  const separate = await submit();
  assert.equal(separate.packet.build, first.packet.build);
  await separate.publishFirst();
  assert.equal(JSON.parse(catalog.one("SELECT record FROM roc_group_promotions").record).grant, next);
});
