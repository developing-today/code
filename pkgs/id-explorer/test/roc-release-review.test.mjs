import assert from "node:assert/strict";
import { mkdtemp, rm } from "node:fs/promises";
import test from "node:test";
import { reviewRocEntry } from "../scripts/roc-submission.mjs";
import { releaseManifest } from "../src/named-release.mjs";
import { graph, reviewFixture } from "./roc-review-fixture.mjs";

const unavailable = /review-unavailable|denied|unavailable|refused|inactive|revoked/;
const states = row => row.history.map(item => item.state);

test("review state oracle: an authenticated source update is automatic, durable and explicitly promoted", async t => {
  const dir = await mkdtemp("/tmp/roc-review-");
  t.after(() => rm(dir, { recursive: true, force: true }));
  const { host, catalog, actor, packet, source, post, stage, rows, decide, reviewer, previous,
    submit, outsider, upload } = await reviewFixture(t, { filename: dir + "/private.sqlite" });
  const draft = await stage();
  const { id } = draft;
  assert.equal(draft.publishFirst, undefined);
  assert.equal(draft.manifest, releaseManifest({ ...packet, source, demos: host.review.demos }).id);
  assert.ok(previous());
  await assert.rejects(submit(), /review-required/);
  for (const request of [post(outsider.request), post(reviewer.request), upload(), new Request(host.origin)]) {
    await assert.rejects(draft.submit(request, id), unavailable);
    await assert.rejects(draft.publish(request, id), unavailable);
  }
  await assert.rejects(rows(post(outsider.request)));
  await assert.rejects(draft.publish(post(), id), unavailable);
  await assert.rejects(draft.submit(post(), draft.manifest), unavailable);
  assert.deepEqual(states((await rows())[0]), ["draft"]);
  const readDemo = host.readDemo;
  host.readDemo = async key => {
    assert.equal((await rows())[0].state, "submitted");
    assert.ok(previous());
    return readDemo(key);
  };
  assert.equal((await draft.submit(post(), id)).state, "approved");
  host.readDemo = readDemo;
  assert.ok(previous());
  await assert.rejects(draft.submit(post(), id), unavailable);
  await assert.rejects(decide(id, "approved", "Duplicate"), unavailable);
  host.storage.reopen();
  const resumed = await stage();
  assert.equal(resumed.id, id);
  const row = (await rows(post(reviewer.request)))[0];
  assert.equal(row.record.actor, actor.id);
  assert.equal(row.record.manifest, draft.manifest);
  assert.doesNotMatch(JSON.stringify(row), /sessionHash|private-roc-builds|Milk|signature/);
  assert.match(row.reason, /checks passed/);
  assert.equal((await resumed.publish(post(), id)).id, host.profile.app);
  assert.equal(previous(), false);
  await assert.rejects(draft.publish(post(), id), unavailable);
  assert.equal(catalog.one("SELECT count(*) AS n FROM release_history").n, 2);
  assert.deepEqual(states((await rows())[0]), ["draft", "submitted", "approved", "published"]);
});

test("group oracle: first receipt, approval, replacement and admin withdrawal refer to one exact release", async t => {
  const { host, ledger, actor, stage, post, rows, decide, reviewer, catalog, publisher } =
    await reviewFixture(t, { first: true, group: true });
  const first = await stage();
  await first.submit(post(), first.id);
  await first.publish(post(), first.id);
  const { record } = (await rows())[0];
  const { app, buildSha256 } = record;
  assert.equal(record.actor, actor.id);
  assert.equal(record.group.owner, ledger.account);
  assert.equal(record.group.grant, host.group.grant);
  assert.equal(catalog.one("SELECT actor FROM roc_group_promotions").actor, actor.id);
  delete host.draft;
  host.review.listing = { ...record.listing, version: "2" };
  const revision = catalog.publicationRevision(app);
  const second = await stage();
  assert.notEqual(second.id, first.id);
  assert.equal(second.manifest, first.manifest);
  await second.submit(post(), second.id);
  assert.ok(catalog.published(app, publisher, buildSha256, revision));
  assert.equal((await rows())[1].state, "published");
  await second.publish(post(), second.id);
  assert.ok(!catalog.published(app, publisher, buildSha256, revision));
  assert.deepEqual((await rows()).map(row => row.state), ["published", "superseded"]);
  await assert.rejects(decide(second.id, "revoked", "Withdraw"), unavailable);
  host.administrator = who => who === reviewer.reader;
  await assert.rejects(decide(first.id, "revoked", "Old decision"), unavailable);
  await decide(second.id, "revoked", "Withdraw from distribution");
  assert.ok(!catalog.published(app, publisher, buildSha256));
  assert.equal((await rows())[0].state, "revoked");
});

test("independent review oracle: services are exact and cannot be approved or activated by the uploader", async t => {
  const services = [graph("owned service")];
  const { stage, post, previous, host, rows, reviewer, decide, outsider, actor } =
    await reviewFixture(t, { services });
  const draft = await stage();
  const { id } = draft;
  assert.equal((await draft.submit(post(), id)).state, "review-required");
  await assert.rejects(draft.publish(post(), id), unavailable);
  await assert.rejects(decide(id, "approved", "Only the package"), unavailable);
  host.servicesAdmitted = (review, manifest, pins) =>
    review === id && manifest === draft.manifest && pins.length === 1 && pins[0] === graph("owned service");
  await assert.rejects(decide(id, "approved", "Not authorized", post(outsider.request)), unavailable);
  host.reviewer = who => [reviewer.reader, actor.id].includes(who);
  await assert.rejects(decide(id, "approved", "Self approval", post()), unavailable);
  await assert.rejects(decide(id, "approved", " "), unavailable);
  await decide(id, "approved", "Reviewed service and code");
  host.reviewer = () => false;
  await assert.rejects(draft.publish(post(), id), unavailable);
  host.reviewer = who => who === reviewer.reader;
  services.push(graph("other service"));
  await assert.rejects(draft.publish(post(), id), unavailable);
  services.pop();
  host.servicesAdmitted = () => false;
  await assert.rejects(draft.publish(post(), id), unavailable);
  assert.ok(previous());
  assert.deepEqual((await rows())[0].record.services, services);
  await decide(id, "revoked", "Access ended");
  await assert.rejects(draft.publish(post(), id), unavailable);
  assert.equal((await rows())[0].reason, "Access ended");
});

for (const route of ["reviewed", "first-party"]) {
  test("signed artifact oracle: " + route + " cannot become automatic or silently change approval or effects", async t => {
    const priv = { askedFor: [], canAskFor: [{ op: "time.tick" }], noAdditional: true };
    const { host, stage, post, rows, previous, sign, packet, decide } = await reviewFixture(t, { route, priv });
    const damaged = structuredClone(packet);
    damaged.signature[0] ^= 1;
    host.readPrebuilt = () => damaged;
    await assert.rejects(stage());
    host.readPrebuilt = () => ({ ...packet, bytes: packet.bytes.slice(1) });
    await assert.rejects(stage());
    host.readPrebuilt = () => packet;
    const draft = await stage();
    assert.equal((await draft.submit(post(), draft.id)).state, "review-required");
    assert.deepEqual((await rows())[0].record.priv, priv);
    assert.ok(previous());
    if (route === "reviewed") {
      await decide(draft.id, "rejected", "Remove the optional effect.");
      assert.equal((await rows())[0].reason, "Remove the optional effect.");
      await assert.rejects(decide(draft.id, "approved", "Changed mind"), unavailable);
      await assert.rejects(draft.publish(post(), draft.id), unavailable);
      assert.ok(previous());
      return;
    }
    await decide(draft.id, "approved", "Checked first-party admission.");
    for (const change of [{ approval: "b".repeat(64) }, { priv: { ...priv, canAskFor: [] } }]) {
      host.readPrebuilt = () => sign(change);
      await assert.rejects(draft.publish(post(), draft.id), unavailable);
      assert.ok(previous());
    }
    host.readPrebuilt = () => packet;
    await draft.publish(post(), draft.id);
    assert.equal((await rows())[0].state, "published");
  });
}

test("stale history oracle: replacing an identical package or changing metadata invalidates a pending approval", async t => {
  const { host, stage, post, previous, publish, catalog } = await reviewFixture(t);
  const approved = await stage();
  await approved.submit(post(), approved.id);
  const snapshot = host.review.listing;
  host.review.listing = { ...snapshot, version: "3" };
  await assert.rejects(approved.publish(post(), approved.id), unavailable);
  host.review.listing = snapshot;
  const revision = catalog.publicationRevision(host.profile.app);
  publish(new TextEncoder().encode("documentation"));
  assert.equal(catalog.publicationRevision(host.profile.app), revision);
  assert.ok(previous());
  await assert.rejects(approved.publish(post(), approved.id), unavailable);
  assert.ok(previous());
});

test("demo oracle: failed replay is visible and the previous package survives", async t => {
  const { stage, host, rows, post, previous } = await reviewFixture(t);
  const draft = await stage();
  host.readDemo = () => new Uint8Array([0]);
  await assert.rejects(draft.submit(post(), draft.id), unavailable);
  const [row] = await rows();
  assert.deepEqual(states(row), ["draft", "submitted", "rejected"]);
  assert.match(row.reason, /demos/);
  assert.ok(previous());
});

test("large update oracle: revocation during R2 upload preserves the old package and collects the transfer", async t => {
  const { authority, host, stage, post, previous, catalog } = await reviewFixture(t, { group: true, large: true });
  const draft = await stage();
  await draft.submit(post(), draft.id);
  let removed;
  host.bucket = {
    async put(key, stream) {
      const size = (await new Response(stream).arrayBuffer()).byteLength;
      await authority.revoke(host.group.grant);
      return { size };
    },
    delete(key) { removed = key; },
  };
  await assert.rejects(draft.publish(post(), draft.id), unavailable);
  assert.match(removed, /^launchpad\/v1\//);
  assert.ok(previous());
  assert.equal(catalog.one("SELECT count(*) AS n FROM release_history").n, 1);
});

test("promotion oracle: a disappearing demo, new privilege declaration or expired sign-in denies release", async t => {
  const { host, stage, previous, logout, post } = await reviewFixture(t);
  const draft = await stage();
  await draft.submit(post(), draft.id);
  const read = host.readDemo;
  host.readDemo = () => Uint8Array.of(0);
  await assert.rejects(draft.publish(post(), draft.id), unavailable);
  host.readDemo = read;
  host.profile.priv = { askedFor: [{ op: "time.tick" }], canAskFor: [], noAdditional: true };
  await assert.rejects(draft.publish(post(), draft.id), unavailable);
  delete host.profile.priv;
  await logout();
  await assert.rejects(draft.publish(post(), draft.id), unavailable);
  assert.ok(previous());
});

test("atomicity oracle: a failed audit append rolls back the whole package update and lease revision", async t => {
  const { host, stage, previous, catalog, post, rows } = await reviewFixture(t);
  const draft = await stage();
  await draft.submit(post(), draft.id);
  const revision = catalog.publicationRevision(host.profile.app);
  catalog.rows(`CREATE TRIGGER reject_audit BEFORE INSERT ON roc_review_events
    WHEN NEW.state='published' BEGIN SELECT RAISE(ABORT,'review-write-failed'); END`);
  await assert.rejects(draft.publish(post(), draft.id), /review-write-failed/);
  assert.ok(previous());
  assert.equal(catalog.publicationRevision(host.profile.app), revision);
  assert.equal(catalog.one("SELECT count(*) AS n FROM release_history").n, 1);
  assert.equal((await rows())[0].state, "approved");
  catalog.rows("DROP TRIGGER reject_audit");
  await draft.publish(post(), draft.id);
  assert.equal((await rows())[0].state, "published");
});

test("concurrency oracle: two approved proposals for the same predecessor admit at most one replacement", async t => {
  const { host, stage, catalog, post, rows, upload } = await reviewFixture(t);
  const first = await stage();
  const otherHost = { ...host, review: { ...host.review, listing: { ...host.review.listing, version: "3" } } };
  const second = await reviewRocEntry(upload(), otherHost);
  const both = [first, second];
  await Promise.all(both.map(draft => draft.submit(post(), draft.id)));
  const updates = await Promise.allSettled(both.map(draft => draft.publish(post(), draft.id)));
  assert.equal(updates.filter(item => item.status === "fulfilled").length, 1);
  assert.equal((await rows()).filter(item => item.state === "published").length, 1);
  assert.equal(catalog.one("SELECT count(*) AS n FROM release_history").n, 2);
});

test("group grant oracle: a successful R2 update records the exact member and service decision", async t => {
  const services = [graph("reviewed service")];
  const { host, stage, post, decide, rows, authority, ledger, previous } =
    await reviewFixture(t, { group: true, large: true, services });
  const draft = await stage();
  await draft.submit(post(), draft.id);
  host.servicesAdmitted = (id, manifest, entries) =>
    id === draft.id && manifest === draft.manifest && entries.length === 1 && entries[0] === services[0];
  await decide(draft.id, "approved", "Service reviewed");
  host.bucket = { async put(_path, stream) {
    return { size: (await new Response(stream).arrayBuffer()).byteLength };
  } };
  await draft.publish(post(), draft.id);
  const [row] = await rows();
  assert.equal(row.state, "published");
  assert.equal(row.record.group.owner, ledger.account);
  assert.equal(row.record.group.member, authority.state.member);
  assert.equal(row.record.group.grant, host.group.grant);
  assert.deepEqual(row.record.services, services);
  assert.deepEqual(states(row), ["draft", "submitted", "review-required", "approved", "published"]);
  assert.equal(previous(), false);
});
