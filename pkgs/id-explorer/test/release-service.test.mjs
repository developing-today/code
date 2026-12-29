import { identityFixture } from "./release-identity-fixture.mjs";
import { fixture } from "./connected-listing-fixture.mjs";
import assert from "node:assert/strict";
import test from "node:test";
import { once } from "node:events";
import { openConnectedRelease, showConnectedRelease } from "../player/isolation/release-client.mjs";
import { isNamedRelease } from "../src/named-release.mjs";
import { owner, sha } from "./release-fixture.mjs";
import { intakeFor } from "./takedown-accounts.mjs";
import { TakedownPolicy } from "../src/takedown-policy.mjs";
import { hash } from "./closure-fixture.mjs";

const refused = /release-unavailable/;
const event = (target, name) => once(target, name, { signal: AbortSignal.timeout(8000) });
const stopped = signal => signal.aborted ? Promise.resolve() : event(signal, "abort");

for (const route of ["reviewed", "first-party", "service-roc"]) {
  test("private session verifies " + route + " through the named sandbox and meters the real worker", async t => {
    const f = await fixture(t, route);
    const { release, service } = await f.open();
    assert.ok(isNamedRelease(release));
    assert.equal(release.route, route);
    assert.equal(release.binding, f.pin.binding);
    assert.equal(release.artifact, f.wasm.id);
    assert.equal(release.sourceLabel, route === "service-roc" ? "source" : "source not available");
    if (route === "service-roc") assert.deepEqual((await release.readSource()).bytes, f.source.bytes);
    else await assert.rejects(release.readSource(), refused);
    assert.ok(f.readers.length && f.readers.every(reader => reader === owner));
    assert.equal("files" in release || "admission" in release || "port" in release, false);
    const demo = await release.checkDemo(f.demo.id);
    assert.ok(demo.summary.replayed && demo.summary.restored && demo.summary.touchCommands === 1);
    const result = await release.run({ actions: [{ op: "view" }] });
    assert.ok(result.ok && result.metering.fuel > 0 && f.receipts.some(r => r.fuel > 0));
    await assert.rejects(release.run({ bytes: f.wasm.bytes }), refused);
    release.disconnect();
    await stopped(service.signal);
  });
}

test("signed local suspensions end private release channels and require a fresh open", async t => {
  const f = await fixture(t, "service-roc", true);
  const report = await intakeFor(f);
  const build = "content/raw-blake3-256." + JSON.parse(f.status.packet.record).build;
  const pin = { query: { ...f.query, pin: f.pin } };
  const other = await report(hash("unrelated"));
  await other.suspend();
  for (const [id, scope] of [
    [f.pin.binding, "binding"], [hash(f.query.name), "name"], [f.query.namespace, "namespace-resolution"],
    [f.manifest.file.hash], [f.wasm.id], [f.demo.file.hash], [build],
  ]) {
    const decision = await report(id, scope);
    const { release, service } = await f.open(pin);
    assert.ok((await release.run({ actions: [{ op: "view" }] })).ok);
    await decision.suspend();
    await assert.rejects(release.run(), refused);
    await stopped(service.signal);
    const before = f.readers.length;
    await assert.rejects(f.open(pin), refused);
    if (scope) assert.equal(f.readers.length, before, "stop before opening a blocked name");
    await decision.clear();
    assert.equal(release.current(), false);
  }
  assert.ok((await f.open(pin)).release.current());
});

test("a signed withdrawal while retrieving source prevents the response reaching the player", async t => {
  const f = await fixture(t, "service-roc", true);
  const { release, service } = await f.open();
  const report = await intakeFor(f);
  const rule = await report(f.source.file.hash);
  const read = f.archive.read;
  f.archive.read = async (reader, id) => {
    const file = read(reader, id);
    if (id === f.source.id) await rule.suspend();
    return file;
  };
  await assert.rejects(release.readSource(), refused);
  await stopped(service.signal);
  f.archive.read = read;
  const hidden = await f.open();
  assert.equal(hidden.release.source, null);
  assert.ok((await hidden.release.run({ actions: [{ op: "view" }] })).ok);
  await assert.rejects(hidden.release.readSource(), refused);
  await rule.clear();
  const fresh = await f.open();
  assert.deepEqual((await fresh.release.readSource()).bytes, f.source.bytes);
});

test("a member in a later delivery batch and an independent hold invalidate a cached check", async t => {
  const f = await fixture(t);
  const report = await intakeFor(f);
  const policy = new TakedownPolicy(f.authority);
  const check = () => policy.watchDelivery({ ...f.query, ...f.pin });
  const refs = Array.from({ length: 530 }, (_, i) => hash("file " + i));
  const first = await report(refs[511]), second = await report(refs[529]);
  const view = check();
  view.include(...refs);
  assert.ok(view.current());
  await first.suspend();
  await second.suspend();
  assert.equal(view.current(), false);
  await first.clear();
  const grown = check();
  grown.include(...refs.slice(0, 529));
  assert.ok(grown.current());
  grown.include(refs[529]);
  assert.equal(grown.current(), false);
  await second.clear();
  assert.equal(grown.current(), false);
  const reopened = check();
  reopened.include(...refs);
  assert.ok(reopened.current());
});

test("absent, replaced and wrong-account sessions cannot borrow an eligible publisher", async t => {
  const f = await fixture(t);
  await assert.rejects(f.open({ request: new Request("https://id.test") }), refused);
  await assert.rejects(f.open({ runtime: { reader: "u-" + "2".repeat(64) } }), refused);
  assert.deepEqual(f.readers, []);
  const { release } = await f.open();
  f.db.sql.exec("DELETE FROM web_sessions WHERE hash=?", f.session);
  await assert.rejects(release.run(), refused);
  assert.equal(release.signal.aborted, true);
});

test("a private port exposes neither an arbitrary graph read nor its caller's archive row", async t => {
  const f = await fixture(t, "reviewed", true);
  const { client, service } = f.pair();
  const channel = crypto.randomUUID();
  const answer = event(client, "message");
  client.postMessage({ channel, seq: 1, op: "open", reader: owner, query: f.query });
  const [{ value }] = await answer;
  assert.equal(value.files.has(f.source.id), false);
  assert.deepEqual([...value.files.keys()], [f.manifest.id, f.wasm.id, f.demo.id]);
  for (const row of value.files.values()) assert.deepEqual(Object.keys(row).sort(), ["bytes", "file"]);
  assert.equal(JSON.stringify(value).includes(f.session), false);
  const before = f.readers.length;
  client.postMessage({ channel, seq: 2, op: "read", id: f.source.id });
  await stopped(service.signal);
  assert.equal(f.readers.length, before);
});

test("the player rechecks the signed name, admission and exact Wasm across the channel", async t => {
  const f = await fixture(t);
  for (const tamper of [
    value => { value.binding.signed.event.path = "apps/other"; },
    value => { value.admission.signature[0] ^= 1; },
    value => { value.files.get(f.wasm.id).bytes[0] ^= 1; },
    value => { value.files.delete(f.demo.id); },
  ]) {
    const { server, client } = f.pair();
    const send = server.postMessage.bind(server);
    server.postMessage = packet => {
      const copy = structuredClone(packet);
      if (copy.seq === 1) tamper(copy.value);
      send(copy);
    };
    await assert.rejects(openConnectedRelease(client, f.query, f.runtime), refused);
  }
});

test("a denied source cannot travel with a signed build, and withdrawing a grant interrupts transfer", async t => {
  const f = await fixture(t, "service-roc");
  f.status.allowed = false;
  const { release: hidden } = await f.open();
  assert.equal(hidden.source, null);
  assert.ok(!f.reads.includes(f.source.id));
  await assert.rejects(hidden.readSource(), refused);
  hidden.disconnect();
  f.status.allowed = true;
  const { release } = await f.open();
  const read = f.archive.read;
  f.archive.read = (reader, id) => {
    if (id === f.source.id) f.status.allowed = false;
    return read(reader, id);
  };
  await assert.rejects(release.readSource(), refused);
  await stopped(release.signal);
  f.policy.evidenceAllowed = () => false;
  await assert.rejects(f.open(), refused);
});

test("admission replacement, name movement and lost namespace eligibility require a fresh lease", async t => {
  const f = await fixture(t);
  const { release } = await f.open();
  const original = f.status.packet;
  f.status.packet = await f.reissue({ expires: Date.now() + 120_000 });
  await assert.rejects(release.run(), refused);
  f.status.packet = original;
  const { release: moved } = await f.open();
  await f.publish(f.manifest);
  await assert.rejects(moved.run(), refused);
  const { release: pinned } = await f.open({ query: { ...f.query, pin: f.pin } });
  assert.equal(pinned.binding, f.pin.binding);
  f.status.eligible = false;
  await assert.rejects(pinned.run(), refused);
});

test("committed hide and restore interrupt a pending worker without reviving the old revision", async t => {
  const f = await fixture(t);
  const begun = Promise.withResolvers();
  const workers = new Set();
  let starts = 0;
  const { release } = await f.open({ runtime: {
    createWorker() {
      const worker = { postMessage: () => begun.resolve(), terminate: () => workers.delete(worker) };
      workers.add(worker);
      ++starts;
      return worker;
    },
  } });
  const running = release.run();
  await begun.promise;
  f.hide();
  f.hide(false);
  await assert.rejects(running, refused);
  assert.equal(starts, 1);
  assert.equal(workers.size, 0);
  assert.equal(release.current(), false);
  assert.deepEqual(f.receipts.map(receipt => receipt.outcome), ["revoked"]);
  assert.ok((await f.open()).release.current());
});

test("a replayed response or a silent authority closes an idle connected cache", async t => {
  const f = await fixture(t);
  const { server, client } = f.pair();
  let prior;
  const send = server.postMessage.bind(server);
  server.postMessage = packet => {
    if (packet.value === true) prior = structuredClone(packet);
    send(packet);
  };
  const release = await openConnectedRelease(client, f.query, f.runtime);
  assert.ok(prior?.seq > 1);
  server.postMessage(prior);
  await stopped(release.signal);
  assert.equal(release.signal.reason, "disconnected");
  const { server: silent, release: stale } = await f.open();
  silent.postMessage = () => {};
  await stopped(stale.signal);
  assert.equal(stale.signal.reason, "disconnected");
  await assert.rejects(stale.run(), refused);
});

test("loss of the status service disconnects the cache, while a local suspension revokes it", async t => {
  const f = await fixture(t);
  for (const [status, reason] of [["suspended", "revoked"], ["unavailable", "disconnected"]]) {
    const original = f.archive.status;
    const { release } = await f.open();
    f.archive.status = () => status;
    await assert.rejects(release.run(), refused);
    assert.equal(release.signal.reason, reason);
    assert.equal(release.current(), false);
    f.archive.status = original;
  }
});

test("a policy change during an asynchronous approval lookup cannot release stale bytes", async t => {
  const f = await fixture(t);
  const { release } = await f.open();
  const replacement = await f.reissue({ approval: sha("replacement") });
  f.archive.status = async () => {
    f.status.packet = replacement;
    return "active";
  };
  const before = f.status.workers;
  await assert.rejects(release.run(), refused);
  assert.equal(f.status.workers, before);
});

test("a connected session preserves the local fuel limit even if its observer fails", async t => {
  const f = await fixture(t);
  let observed;
  const { release } = await f.open({ runtime: {
    budget: { ...f.runtime.budget, fuel: 1 },
    observe(meter) { observed = meter; throw Error("collector offline"); },
  } });
  const result = await release.run({ actions: [{ op: "view" }] });
  assert.equal(result.ok, false);
  assert.equal(result.reason, "fuel");
  assert.equal(observed.outcome, "fuel");
  assert.equal(observed.source, f.runtime.budget.source);
});

test("a detached region is refused before requesting a listing or any private file", async t => {
  const f = await fixture(t);
  const { service, client } = f.pair();
  await assert.rejects(showConnectedRelease({ isConnected: false }, client, f.query, f.runtime),
    /trusted-host-required/);
  await stopped(service.signal);
  assert.deepEqual(f.readers, []);
});

test("cancelling the trusted host during a transfer leaves no live channel", async t => {
  const f = await fixture(t);
  const interrupted = new AbortController();
  const original = f.archive.read;
  f.archive.read = (reader, id) => {
    if (id === f.wasm.id) interrupted.abort();
    return original(reader, id);
  };
  const { service, client } = f.pair({ signal: interrupted.signal });
  await assert.rejects(openConnectedRelease(client, f.query, f.runtime), refused);
  await stopped(service.signal);
  assert.equal(service.signal.reason, "disconnected");
});

test("the app-bound port accepts only the exact publisher lease, never an ordinary release", async t => {
  const f = await identityFixture(t, await fixture(t, "reviewed", true));
  const { release: ordinary } = await f.open();
  const { release: appRelease } = await f.admit();
  for (const candidate of [undefined, null, ordinary, { ...appRelease }]) {
    await assert.rejects(f.open({ appRelease: candidate }), refused);
  }
  const { release } = await f.open({ appRelease });
  assert.equal((await release.run({ actions: [{ op: "view" }] })).ok, true);
  assert.equal("currency" in release || "attest" in release || "challenge" in release, false);
  assert.equal(f.registry.history(f.id).length, 1);
  release.disconnect();
  assert.ok(appRelease.current());
  const pinned = await f.admit({}, { pin: f.pin });
  await f.publish(f.manifest);
  await assert.rejects(f.open({ appRelease: pinned.release }), refused);
  assert.ok((await f.open({ appRelease: pinned.release, query: { ...f.query, pin: f.pin } })).release.current());
});

test("suspension interrupts remote work even if the publisher is reinstated immediately", async t => {
  const f = await identityFixture(t, await fixture(t, "reviewed", true));
  const { release: appRelease } = await f.admit();
  const begun = Promise.withResolvers(), workers = new Set();
  const { release, service } = await f.open({ appRelease, runtime: {
    createWorker() {
      const worker = { postMessage: () => begun.resolve(), terminate: () => workers.delete(worker) };
      workers.add(worker);
      return worker;
    },
  } });
  const rejected = assert.rejects(release.run(), refused);
  await begun.promise;
  await f.transition("suspend");
  assert.ok(service.signal.aborted && appRelease.signal.aborted);
  await f.transition("reinstate");
  await rejected;
  assert.equal(workers.size, 0);
  assert.equal(release.signal.reason, "revoked");
  assert.deepEqual(f.receipts.map(r => r.outcome), ["revoked"]);
  await assert.rejects(f.open({ appRelease }), refused);
  const fresh = await f.admit();
  const next = await f.open({ appRelease: fresh.release });
  assert.ok(next.release.current());
  await f.transition("revoke");
  await stopped(next.release.signal);
  assert.equal(next.release.signal.reason, "revoked");
  await assert.rejects(f.admit(), refused);
});

test("a publisher revoke during remote source delivery suppresses the response", async t => {
  const f = await identityFixture(t, await fixture(t, "service-roc", true));
  const { release: appRelease } = await f.admit();
  const { release, service, server } = await f.open({ appRelease });
  const read = f.archive.read, send = server.postMessage.bind(server);
  const leaked = [];
  server.postMessage = packet => {
    if (packet.value?.bytes) leaked.push(packet.seq);
    send(packet);
  };
  f.archive.read = async (reader, id) => {
    const row = read(reader, id);
    if (id === f.source.id) await f.transition("revoke");
    return row;
  };
  await assert.rejects(release.readSource(), refused);
  await stopped(service.signal);
  assert.equal(service.signal.reason, "revoked");
  assert.deepEqual(leaked, []);
});
