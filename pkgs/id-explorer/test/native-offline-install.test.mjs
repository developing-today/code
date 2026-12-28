import assert from "node:assert/strict";
import test from "node:test";
import { mkdtemp, rm } from "node:fs/promises";
import { join } from "node:path";
import { tmpdir } from "node:os";
import { bootHistory, installedBootIds } from "../graph/boot-cache.mjs";
import { nativeBootStorage } from "../graph/native-boot-storage.mjs";
import { useOfflineHistory } from "../src/offline-history.mjs";
import { offlineInstallation, lastInstallation, removeInstallation } from "../src/offline-install.mjs";
import { fixture } from "./offline-install-fixture.mjs";
import { owned } from "./owned-checklist-fixture.mjs";

async function nativeScenario(t, app, actions) {
  const dir = await mkdtemp(join(tmpdir(), "exact-offline-"));
  let storage;
  t.after(async () => {
    storage?.close();
    await rm(dir, { recursive:true, force:true });
  });
  function reopen() {
    storage?.close();
    storage = nativeBootStorage(join(dir,"objects.db"));
  }
  reopen();
  const f = await fixture(t, app, () => storage);
  const { id } = f.record;
  const partial = await f.install(f.cache(), { keepHistory:true });
  await partial.advance();
  assert.deepEqual(f.requests, [f.boot.id]);
  assert.equal(await lastInstallation(f.cache(), f.query), null);
  reopen();
  const continued = await f.install(f.cache(), { keepHistory:true });
  await continued.advance();
  const first = await continued.open({ remember:true });
  t.after(first.release.disconnect);
  const before = await first.release.run({ actions });
  assert.ok(before.ok);
  first.release.disconnect();
  assert.deepEqual(f.requests, [f.boot.id, f.extra.id]);
  const latest = await f.publish(f.manifest,"2");
  assert.equal((await f.open({ version:null })).binding, latest.id);
  await f.evictUnrelated();

  // Replace all remote lookups. The signing authority, account key and
  // host permission checks still come from the current trusted session.
  reopen();
  const cache = f.cache();
  assert.deepEqual(await installedBootIds(cache), [id]);
  assert.equal(await lastInstallation(cache, f.query), id);
  const forbidden = () => assert.fail("unexpected source request");
  const cold = cache => useOfflineHistory({ cache, host:{ ...f.host, resolve:forbidden, read:forbidden,
    admission:forbidden }, pack:() => ({ trust:f.trust, authorize:() => "public", request:forbidden }),
    authorized:plan => plan.id === id });
  f.state.status = "unavailable";
  const local = await offlineInstallation(id, cold(cache));
  const restored = await local.open();
  t.after(restored.release.disconnect);
  assert.ok(restored.stale);
  assert.equal(restored.release.binding, f.binding.id);
  assert.equal(restored.release.manifest, f.record.query.pin.target);
  assert.ok((await restored.release.checkDemo(f.demo.id)).summary.replayed);
  const after = await restored.release.run({ actions, replay:before.events });
  assert.ok(after.ok);
  assert.deepEqual(after.results, before.results);
  assert.deepEqual((await restored.readLate(f.extra.id, f.late.id)).bytes, f.late.bytes);
  assert.deepEqual(f.requests, [f.boot.id, f.extra.id]);
  restored.release.disconnect();
  f.state.account = "second";
  await assert.rejects(bootHistory(cache,id), { code:"forbidden" });
  f.state.account = "user";
  f.state.status = "revoked";
  await assert.rejects(local.open(), { code:"revoked" });
  reopen();
  f.state.status = "unavailable";
  const blocked = await offlineInstallation(id, cold(f.cache()));
  await assert.rejects(blocked.open(), { code:"unavailable" });
  await removeInstallation(f.cache(), f.record);
  reopen();
  assert.deepEqual(await installedBootIds(f.cache()), []);
  assert.equal(await lastInstallation(f.cache(),f.query), null);
  await assert.rejects(bootHistory(f.cache(),id), { code:"offline-incomplete" });
  t.diagnostic(JSON.stringify({ build:f.record.variant.buildSha256, bytes:f.wasm.bytes.length,
    first:1, resume:1, replay:f.requests.length - 2 }));
}

test("native release, identity, late member and denial survive successive database reopens", async t => {
  await nativeScenario(t, undefined, [
    { op:"touch", participant:2, text:"left" }, { op:"view" }, { op:"snapshot" },
  ]);
});

test("native Checklist retains the exact signed version and replays after a floating update",
  { skip:!process.env.ID_OWNED_PLAYER, timeout:60000 }, async t => {
    const { wasm } = await owned();
    const inputs = [{ op:"input", text:"add a Milk", participant:1 },
      { op:"touch", text:"check a", participant:1 }];
    await nativeScenario(t, { bytes:wasm.bytes, actions:inputs }, [...inputs, { op:"view" }, { op:"snapshot" }]);
  });
