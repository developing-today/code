import assert from "node:assert/strict";
import test from "node:test";
import { buildSyntheticRocWasmBytes } from "./roc-wasm-fixture.mjs";
import { tag } from "./backend/fixture.mjs";
import { publisher } from "./backend/publisher-fixture.mjs";
import { request } from "./backend/world-fixture.mjs";

test("signed Roc provenance admits a private backend and the actual sandbox advances and restores it", async t => {
  const { pool, server, form, world, identity, operator } = await publisher(t, { roc: true });
  const row = await server.submit(form);
  assert.equal(row.status, "accepted");
  assert.deepEqual(await server.submit(form), row);
  assert.equal(identity.started, 0);
  assert.throws(() => server.admitted(form.backend, row.version));
  operator();
  await server.prepare(row.version, "a1");
  assert.equal(identity.started, 2);
  const manifest = server.admitted(form.backend, row.version);
  assert.equal(manifest.origin.route, "service-roc");
  assert.equal(manifest.origin.build.length, 64);
  assert.equal(manifest.artifact, form.artifact);
  world.install(row.version, null);
  await world.turn("join");
  await assert.rejects(world.turn("view"));
  await world.turn("call", request(1));
  const checkpoint = world.inspect().checkpoint;
  assert.match(checkpoint, /^IDW1:/);
  assert.equal(Number(checkpoint.split(":")[3]), 1);
  await world.turn("leave");
  identity.at = 540;
  assert.equal((await world.turn("join")).remaining, 2);
  assert.equal((await world.turn("join")).remaining, 0);
  assert.equal(Number(world.inspect().checkpoint.split(":")[3]), 6);
  assert.equal((await world.turn("call", request(1))).status, "duplicate");
  assert.equal(identity.started, 5);
  const { used } = pool.report().backends[0];
  assert.equal(used.memoryBytes, 5 * 65536);
  assert.ok(used.fuel > 0 && used.bandwidthBytes > 0);
  identity.active = false;
  await assert.rejects(world.turn("call", request(2)));
  assert.equal(identity.started, 5);
});

test("Wasm client trust is insufficient, proof custody and explicit server review gate preparation", async t => {
  const { server, form, world, operator, identity } = await publisher(t);
  const bytes = Uint8Array.of(1, 2, 3), id = server.upload(bytes);
  assert.equal(server.upload(bytes), id);
  assert.throws(() => server.upload(new Uint8Array(512 * 1024 + 1)));
  form.proof = [id];
  for (const change of [{ route: "roc" }, { route: "javascript" }, { abi: "id.roc-web-wasm/v1" },
    { source: null }, { license: "" }, { sourceLicense: "" }, { whyWasm: " " }, { artifact: tag(29) },
    { proof: ["content/raw-blake3-256." + tag(99)] }])
    await assert.rejects(server.submit({ ...form, ...change }));
  const row = await server.submit(form);
  assert.equal(row.status, "pending");
  assert.throws(() => server.review(row.version));
  identity.role = "operator";
  assert.throws(() => server.review(row.version, "accepted", "self review"));
  operator();
  assert.deepEqual(server.review(row.version).form.proof, [id]);
  assert.deepEqual(server.evidence(row.version, id), bytes);
  await assert.rejects(server.prepare(row.version, "a1"));
  assert.equal(identity.started, 0);
  server.review(row.version, "accepted", "Source and execution scope verified");
  assert.throws(() => server.review(row.version, "rejected", "Second decision"));
  await assert.rejects(server.prepare(row.version, "b1"));
  assert.throws(() => world.install(row.version, null));
  await server.prepare(row.version, "a1");
  assert.equal(world.install(row.version, null).generation, 1);
});

test("sensitive requests require explanation and an exact version disclosure on join", async t => {
  const { server, form, world, operator } = await publisher(t, { clock: true });
  await assert.rejects(server.submit(form));
  const first = { ...form, justification: "Subscribed clock", intervalMs: 1000 };
  const second = { ...first, intervalMs: 2000 };
  await assert.rejects(server.submit(first));
  const view = await server.describe(first);
  const a = await server.submit({ ...first, acknowledged: view.id });
  await assert.rejects(server.submit({ ...second, acknowledged: view.id }));
  const b = await server.submit({ ...second, acknowledged: (await server.describe(second)).id });
  assert.notEqual(a.version, b.version);
  assert.deepEqual(a.effects, ["clock", "interval"]);
  operator();
  server.review(a.version, "accepted", "Clock reviewed");
  server.review(b.version, "rejected", "Schedule declined");
  await assert.rejects(server.prepare(b.version, "a1"));
  await server.prepare(a.version, "a1");
  world.install(a.version, null);
  const disclosure = await world.turn("join", { ack: b.version });
  assert.equal(disclosure.status, "disclose");
  assert.deepEqual(disclosure.effects, a.effects);
  assert.equal((await world.turn("join", { ack: a.version })).status, "join");
});

test("unknown licensing and doubtful ownership trigger additional questions for Roc too", async t => {
  const { server, form } = await publisher(t, { roc: true });
  for (const changes of [{ license: "custom" }, { sourceLicense: "unrecognized" }, { ownership: "doubtful" }]) {
    const request = { ...form, ...changes };
    await assert.rejects(server.submit(request));
    Object.assign(request, { whyLicense: "Rights holder grant", whySafe: "Reviewed redistribution terms" });
    await assert.rejects(server.submit(request));
    assert.equal((await server.submit({ ...request, affirmation: true })).status, "pending");
  }
});

test("invalid server ABI, failed state restoration and low fuel cannot install a reviewed build", async t => {
  for (const [settings, prior] of [
    [{ bytes: buildSyntheticRocWasmBytes({}, { version: 2, wants: "{}" }) }, null],
    [{}, "incompatible"],
    [{ fuel: 1 }, null],
  ]) {
    const { server, form, operator, pool } = await publisher(t, settings);
    const { version } = await server.submit(form);
    operator();
    server.review(version, "accepted", "Review done");
    await assert.rejects(server.prepare(version, "a1", prior));
    assert.throws(() => server.admitted("garden", version));
    assert.ok(pool.report().backends[0].used.fuel > 0);
    assert.equal(pool.reservation("a1").pending, false);
  }
});
