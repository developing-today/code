import assert from "node:assert/strict";
import test from "node:test";
import { MessageChannel } from "node:worker_threads";
import { openConnectedRelease } from "../player/isolation/release-client.mjs";
import { serveRelease } from "../src/release-service.mjs";
import { signIn } from "./roc-supervisor-connected.mjs";
import { backendReleasePolicy } from "../scripts/roc-review-ledger.mjs";
import { releaseManifest, releaseNames, resolveRelease } from "../src/named-release.mjs";
import { NamespaceDelegates } from "../src/namespace-delegates.mjs";
import { signNamespaceAction } from "../src/namespace-signatures.mjs";
import { file, key } from "./release-fixture.mjs";
import { tag } from "./backend/fixture.mjs";
import { publisher } from "./backend/publisher-fixture.mjs";
import { graph, reviewFixture } from "./roc-review-fixture.mjs";

const unavailable = /review-unavailable/;
async function linked(t, { group = false, roc = false, large = false } = {}) {
  const keys = await key();
  const review = await reviewFixture(t, { group, large, keys });
  const backend = await publisher(t, { roc });
  const actor = review.actor.id.slice(2);
  const { buildSha256 } = JSON.parse(review.packet.record);
  const { server, form, identity } = backend;
  identity.actor = actor;
  const owns = backend.host.owns;
  backend.host.owns = (who, ...rest) => who === actor && owns(tag(1), ...rest);
  form.clients = [buildSha256];
  const service = await server.submit(form);
  const policy = backendReleasePolicy(review.host, server);
  Object.assign(review.host, policy);
  review.host.review.services = [service.reference];
  const draft = await review.stage();
  const submit = await draft.submit(review.post(), draft.id);
  assert.equal(submit.state, "review-required");
  const approve = () => review.decide(draft.id, "approved", "Checked server and release");
  const publish = () => draft.publish(review.post(), draft.id);
  const { app, publisher: name } = JSON.parse(review.packet.record);
  const current = (pins = [service.reference]) =>
    policy.servicesCurrent(draft.manifest, { app, publisher: name, buildSha256 }, pins);
  return { review, keys, backend, buildSha256, actor, service, draft, approve, publish, current };
}

test("exact prepared server and client required for independent release review and live service pins", async t => {
  const { review, keys, backend, buildSha256, actor, service, draft, approve, publish, current } = await linked(t);
  const { server, operator, identity, world } = backend;
  const { previous, host, packet, source } = review;
  const { reference, version } = service;
  assert.equal(reference, "content/raw-blake3-256." + version);
  const input = { ...packet, source, demos: host.review.demos };
  assert.equal(draft.manifest, releaseManifest({ ...input, services: [reference] }).id);
  assert.notEqual(draft.manifest, releaseManifest(input).id);
  assert.equal(current(), false);
  await assert.rejects(approve(), unavailable);
  operator();
  server.review(version, "accepted", "Server ABI and provenance checked");
  await assert.rejects(approve(), unavailable);
  assert.equal(identity.started, 0);
  await server.prepare(version, "a1");
  assert.equal(identity.started, 2);
  assert.equal(server.permitsRelease(reference, actor, buildSha256), true);
  assert.throws(() => server.permitsRelease(reference, actor, tag(91)));
  assert.throws(() => server.permitsRelease(reference, tag(1), buildSha256));
  assert.equal(host.servicesAdmitted(draft.id, draft.manifest, [graph("another server")]), false);
  assert.equal(host.servicesAdmitted(draft.id, graph("another release"), [reference]), false);
  await approve();
  assert.equal(current(), false);
  identity.active = false;
  await assert.rejects(publish(), unavailable);
  assert.ok(previous());
  identity.active = true;
  const result = await publish();
  assert.equal(result.manifest, draft.manifest);
  assert.ok(current());
  assert.equal(current([]), false);
  assert.equal(current([graph("another server")]), false);
  assert.equal(identity.started, 2);
  assert.throws(() => world.inspect());
  const sourceCheck = backend.host.source;
  backend.host.source = () => false;
  assert.equal(current(), false);
  backend.host.source = sourceCheck;
  assert.ok(current());
  const { release, remote } = await bind(t, keys, review, result);
  assert.deepEqual(remote.services, [reference]);
  // The client service fixture has a privileged clock dependency.
  // Its separate launch approval is deliberately absent.
  assert.equal((await remote.run({ actions: [{ op: "view" }] })).reason, "library");
  assert.ok((await remote.checkDemo(input.demos[0])).summary.replayed);
  assert.deepEqual(release.services, [reference]);
  assert.ok((await release.checkDemo(input.demos[0])).summary.replayed);
  assert.equal(identity.started, 2);
  const { generation } = world.install(version, null);
  world.control("revoke", generation);
  assert.equal(release.current(), false);
  assert.equal(release.signal.aborted, true);
  await assert.rejects(release.run(), /release-unavailable/);
  await assert.rejects(remote.checkDemo(input.demos[0]), /release-unavailable|demo-unavailable/);
  assert.ok(remote.signal.aborted);
  assert.equal(current(), false);
  assert.throws(() => server.permitsRelease(reference, actor, buildSha256));
});

test("a group publishing grant cannot replace current server authority during object transfer", async t => {
  const { review, backend, service, approve, publish } = await linked(t, { roc: true, group: true, large: true });
  const { server, operator, identity } = backend;
  const { host, previous, rows } = review;
  assert.equal(service.status, "accepted");
  operator();
  await server.prepare(service.version, "a1");
  await approve();
  let transferred = 0;
  host.bucket = { async put(_path, stream) {
    transferred = (await new Response(stream).arrayBuffer()).byteLength;
    identity.active = false;
    return { size: transferred };
  } };
  await assert.rejects(publish(), unavailable);
  assert.ok(transferred > 1 << 20);
  assert.ok(previous());
  assert.equal((await rows())[0].state, "approved");
  assert.equal(identity.started, 2);
});

// Publishing the bytes does not sign a name. Make that separate choice,
// then reopen the metered private archive through the real named resolver.
async function bind(t, keys, { host, accounts, publisher, packet, source, catalog }, result) {
  const primary = await accounts.namespaces.primary(publisher);
  const namespace = primary.genesis.id;
  const { services, demos } = host.review;
  const manifest = releaseManifest({ ...packet, source, services, demos });
  assert.equal(manifest.id, result.manifest);
  const demo = file("id.roc.demo/v1", await host.readDemo(demos[0]), "record");
  const files = new Map([[manifest.id, manifest], [demo.id, demo]]);
  const delegates = new NamespaceDelegates(accounts.namespaces, {
    key: id => id === publisher ? id.slice(2) : null, ceiling: () => "public", exists: id => files.has(id),
  });
  const query = { namespace, name: "apps/checklist", version: "2" };
  await delegates.commit(await signNamespaceAction(keys.privateKey, {
    schema: "id.namespace.action/v1", namespace, era: primary.proof.id, owner: publisher,
    actor: publisher, grant: null, at: Date.now(), nonce: crypto.randomUUID(),
    operation: "publish", path: query.name, version: query.version, target: manifest.id,
  }));
  const session = await signIn(accounts);
  const archive = await result.openArchive({
    allowed: reader => reader === publisher || reader === session.reader, sourceAllowed: () => false, evidenceAllowed: () => true,
    read: (_, id) => files.get(id), status: () => "active",
  });
  const signal = new AbortController().signal;
  const release = await resolveRelease(query, {
    ...host.runtime, catalog, releaseSignal: signal, servicesCurrent: host.servicesCurrent,
    ...releaseNames(delegates, { home: primary.claim.event.home, ceiling: () => "public",
      eligible: (ns, name) => ns === namespace && name === query.name }),
    admission: id => archive.admission(publisher, id, signal),
    read: id => archive.read(publisher, id, signal),
    buildEvidence: id => archive.buildEvidence(publisher, id, signal),
    status: (...args) => archive.status(publisher, ...args),
  });
  t.after(release.disconnect);
  const home = primary.claim.event.home;
  async function connect(policy) {
    const { port1, port2 } = new MessageChannel();
    const { authority, pins } = host.runtime;
    const service = serveRelease(port1, session.request, {
      accounts, storage: host.storage, archive, home, authority, pins, policy: {
        eligible: id => id === session.reader, ceiling: () => "public",
        evidenceAllowed: () => true, sourceAllowed: () => false, ...policy,
      },
    });
    t.after(service.disconnect);
    return openConnectedRelease(port2, query, { ...host.runtime, home, reader: session.reader });
  }
  await assert.rejects(connect({}), /release-unavailable/);
  const remote = await connect({ servicesCurrent: host.servicesCurrent });
  t.after(remote.disconnect);
  return { release, remote };
}
