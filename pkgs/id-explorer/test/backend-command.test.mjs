import test from "node:test";
import assert from "node:assert/strict";
import { tag } from "./backend/fixture.mjs";
import { request } from "./backend/world-fixture.mjs";
import { publisher } from "./backend/publisher-fixture.mjs";

const protocol = { name: "id.roc.command/v1", commands: ["add", "check"] };
async function project(t) {
  const p = await publisher(t, { roc: true });
  Object.assign(p.form, { idle: "freeze", protocol });
  return p;
}

test("commands require an explicit current service build, operator grant and an effect-free freeze profile", async t => {
  const { host, server, form, identity } = await project(t);
  assert.deepEqual((await server.describe(form)).protocol, protocol);
  await assert.rejects(server.submit(form));
  host.commands = m => m.source === form.source && m.artifact === form.artifact &&
    m.backend === form.backend && m.publisher === identity.actor && m.origin.route === "service-roc" &&
    m.clients.join() === form.clients.join() && m.protocol.commands.join() === protocol.commands.join();
  const approved = await server.submit(form);
  assert.equal(approved.status, "accepted");
  assert.deepEqual(await server.submit({ ...form, protocol: { ...protocol, commands: ["check", "add"] } }), approved);
  assert.notEqual((await server.submit({ ...form, protocol: undefined })).version, approved.version);
  for (const bad of [null, "commands", { ...protocol, name: "id.roc.command/v2" }, { ...protocol, clock: true },
    ...[[], ["as"], ["add", "add"], ["add check"], ["add", "as"], ["add", "check", "sync"]]
      .map(commands => ({ ...protocol, commands }))])
    await assert.rejects(server.submit({ ...form, protocol: bad }));
  await assert.rejects(server.submit({ ...form, clients: [tag(72)] }));
  for (const change of [{ idle: "pure" }, { callers: [tag(5)] }, { intervalMs: 3000 }]) {
    const next = { ...form, ...change };
    await assert.rejects(server.describe(next));
    const { id } = await server.describe({ ...next, protocol: undefined });
    await assert.rejects(server.submit({ ...next, acknowledged: id, justification: "Server effects" }));
  }
  assert.equal(identity.started, 0);
  const wasm = await publisher(t);
  wasm.host.commands = () => true;
  await assert.rejects(wasm.server.submit({ ...wasm.form, idle: "freeze", protocol }));
});

test("one metered command, a joined read-only view and no implicit ticks, privileged input, or stale grant", async t => {
  const { host, server, world, pool, form, operator, identity } = await project(t);
  host.commands = () => true;
  const { version } = await server.submit(form);
  operator();
  await server.prepare(version, "a1");
  world.install(version, null);
  await assert.rejects(world.turn("view"));
  await world.turn("join");
  await assert.rejects(world.turn("view", { payload: "add x" }));
  for (const text of ["", "as writer", "syncall", "add\tx", "add x\ncheck x", "add \u2028", "add \ud800",
    "add \u202e", '{"op":"step"}', "add " + "é".repeat(512)])
    await assert.rejects(world.turn("call", request(1, text)));
  assert.equal(identity.started, 2);
  identity.at = 100000;
  const payload = "add x café";
  const original = world.inspect().checkpoint;
  const prior = pool.report().backends[0].used.bandwidthBytes;
  assert.equal((await world.turn("call", request(1, payload))).status, "call");
  const result = await world.turn("view");
  const { checkpoint, history } = world.inspect();
  const acc = Buffer.from(payload).reduce((n, byte) => (n * 31 ^ byte ^ 1) & 0xfffffff, Number(original.split(":")[2]));
  assert.equal(JSON.parse(result.view).text, "acc=" + acc + " steps=1");
  assert.equal("checkpoint" in result, false);
  assert.equal(pool.report().backends[0].used.bandwidthBytes - prior,
    Buffer.byteLength(original + payload + checkpoint + checkpoint + result.view + checkpoint));
  assert.equal((await world.turn("call", request(1, payload))).status, "duplicate");
  await assert.rejects(world.turn("call", request(1, "check x")));
  assert.equal(identity.started, 4);
  assert.equal(JSON.stringify([history, pool.report()]).includes(payload), false);
  assert.equal(JSON.stringify([history, pool.report()]).includes("acc="), false);
  const sandbox = host.sandbox;
  host.sandbox = () => ({ ...sandbox(), createWorker() {
    host.commands = () => false;
    return sandbox().createWorker();
  } });
  await assert.rejects(world.turn("view"));
  assert.equal(pool.reservation("a1").pending, false);
  await assert.rejects(world.turn("call", request(2, "check x")));
  assert.equal(identity.started, 5);
  host.commands = () => true;
  host.source = () => false;
  await assert.rejects(world.turn("view"));
  assert.equal(world.inspect().checkpoint, checkpoint);
});

test("view over wire budget is withheld and charged in full, old server versions cannot read views", async t => {
  const { host, server, world, form, operator, pool } = await project(t);
  host.commands = () => true;
  const budget = { ...host.budget(), bandwidthBytes: 40 };
  host.budget = () => budget;
  const { version } = await server.submit(form);
  const old = await server.submit({ ...form, protocol: undefined });
  operator();
  await server.prepare(version, "a1");
  world.install(version, null);
  await world.turn("join");
  const before = world.inspect();
  const prior = pool.report().backends[0].used.bandwidthBytes;
  await assert.rejects(world.turn("view"));
  assert.deepEqual(world.inspect(), before);
  assert.equal(pool.report().backends[0].used.bandwidthBytes - prior, 40);
  await server.prepare(old.version, "a1", before.checkpoint);
  assert.throws(() => world.install(old.version, 1));
});
