// Fleet-only, from the existing owned Checklist compiler smoke. Exercise
// actual signed bytes with the real isolated worker and private SQL custody.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { runIsolated } from "../../player/isolation/sandbox.mjs";
import { backendAdmissions } from "../../src/backend/admission.mjs";
import { backendCapacity } from "../../src/backend/capacity.mjs";
import { hostedWorld } from "../../src/backend/world.mjs";
import { rocBackendArchive } from "../../src/backend/roc-archive.mjs";
import { catalogDb } from "../catalog-db.mjs";
import { all, cost, tag } from "./fixture.mjs";
import { placement } from "./placement.mjs";
import { playerSession } from "./player-session.mjs";
import { worker } from "./publisher-fixture.mjs";
import { request } from "./world-fixture.mjs";

const sha = text => createHash("sha256").update(text).digest("hex");
const backend = "checklist";
const protocol = { name: "id.roc.command/v1", commands: ["add", "check", "uncheck"] };
const MiB = 1024 * 1024;
const budget = cost(100_000_000, 16 * MiB, 128 * 1024, 15000);

function policy(appId, buildSha256, variantHash) {
  const capacity = cost(1_000_000_000, 160 * MiB, 2 * MiB, 150000);
  const hard = { ...capacity, memoryBytes: 144 * MiB };
  const base = { ...budget, memoryBytes: 32 * MiB };
  const tags = { appId, buildSha256, variantHash, cache: "warm", source: "backend" };
  return { capacity, windowMs: 60000, recentMs: 300000, pulseMs: 10000, maxPlayers: 16,
    budgets: [backend, "other"].map(backend => ({ backend, hard, base, increment: all(1) })),
    slots: [
      { backend, instance: "east", shard: "main", host: "edge", ceiling: hard, tags },
      { backend, instance: "west", shard: "second", host: "operator", ceiling: hard, tags },
      { backend: "other", instance: "other", shard: "main", host: "operator", ceiling: hard,
        tags: { ...tags, appId: "other", buildSha256: tag(2), variantHash: tag(3) } },
    ] };
}

export async function verifyChecklistBackend({ source, service, hit, authority }) {
  const storage = catalogDb();
  try {
    assert.equal(service.sourceRoot, backend);
    const publisher = service.publisher.slice(2), artifact = sha(hit.bytes);
    assert.equal("u-" + publisher, service.publisher);
    const pin = { backend, source, publisher, artifact, build: hit.build };
    assert.throws(() => rocBackendArchive(service, { ...pin, publisher: tag(6) }));
    const archive = rocBackendArchive(service, pin);
    await assert.rejects(archive.artifact(backend, tag(6), artifact));
    await assert.rejects(rocBackendArchive(service, { ...pin, build: source }).artifact(backend, publisher, artifact));
    const config = policy(service.app, artifact, sha(hit.build));
    let at = 0, user = publisher, current, withdrawn = false, workers = 0;
    const now = () => at;
    const pool = backendCapacity({ storage, now, policy: config, allowed: () => true });
    const sandbox = () => ({ authority, grants: new Set(), status: (id, hash) =>
      !withdrawn && id === service.app && hash === artifact ? "active" : "revoked",
      createWorker() { ++workers; return worker(); } });
    const operator = tag(23);
    const host = {
      ...archive, sandbox, principal: () => user, license: license => license === "MIT", budget: () => budget,
      allowed: (actor, action, id) => id === backend && (action === "publish" ? actor === publisher : actor === operator),
      current: (actor, id, version) => actor === publisher && id === backend && version === current && !withdrawn,
      commands: m => m.publisher === publisher && m.backend === backend && m.artifact === artifact &&
        m.source === source && m.clients.length === 1 && m.clients[0] === artifact &&
        JSON.stringify(m.protocol) === JSON.stringify(protocol),
    };
    const server = backendAdmissions({ storage, pool, host });
    const form = { backend, source, artifact, route: "roc", abi: "id.backend/v1", protocol, clients: [artifact],
      callers: [], proof: [], ownership: "owned", sourceLicense: "MIT", license: "MIT",
      intervalMs: null, idle: "freeze", stepMs: 1000, maxSteps: 1 };
    await assert.rejects(server.submit({ ...form, source: hit.artifact }));
    const { version, status } = await server.submit(form);
    assert.equal(status, "accepted");
    current = version;
    user = operator;
    await server.prepare(version, "east");
    assert.equal(server.admitted(backend, version).origin.build, hit.build.split(".").at(-1));

    const first = tag(101), second = tag(102);
    const open = instance => hostedWorld({ storage, pool, instance, now, executor: server.executor,
      authority: { admitted: server.admitted, caller: () => ({ kind: "app", id: user, artifact }),
        allowed: ({ actor }) => actor ? [first, second].includes(actor.id) && actor.artifact === artifact :
          user === operator } });
    function inspect(target) {
      const caller = user;
      user = operator;
      try { return target.inspect(); } finally { user = caller; }
    }
    let world = open("east");
    const sibling = open("west");
    for (const target of [world, sibling]) target.install(version, null);
    const initial = inspect(sibling).checkpoint;
    user = first;
    await world.turn("join");
    await sibling.turn("join");
    user = second;
    await world.turn("join");
    assert.equal(inspect(world).online, 2);
    assert.equal(pool.report().backends[0].recent.distinct, 2);
    const add = "add item Bread", mark = "check item";
    user = first;
    assert.equal((await world.turn("call", request(1, add))).status, "call");
    user = second;
    const before = inspect(world).checkpoint;
    const seen = await world.turn("view");
    assert.match(seen.view, /Bread/);
    assert.ok(!seen.view.includes("[x]"));
    assert.equal(inspect(world).checkpoint, before);
    assert.equal("checkpoint" in seen, false);
    await assert.rejects(world.turn("call", request(1, "as alice")));

    // A competing forecast constrains memory. The larger shared excess is
    // paused across both placements, without starting another guest.
    const count = workers;
    pool.demand("west", cost(1, 90 * MiB));
    pool.demand("other", cost(1, 64 * MiB));
    const reason = pool.reservation("east").pause;
    assert.equal(reason.metric, "memoryBytes");
    assert.equal(pool.reservation("other").pause, null);
    assert.deepEqual(await world.turn("call", request(1, mark)),
      { status: "capacity", metric: "memoryBytes", reason: "pressure" });
    assert.equal(workers, count);
    world = open("east");
    assert.equal(inspect(world).checkpoint, before);
    pool.demand("other", all(0));
    assert.equal(pool.recover("east", reason.generation), true);
    pool.demand("west", all(0));
    assert.equal((await world.turn("call", request(1, mark))).status, "call");
    assert.equal((await world.turn("call", request(1, mark))).status, "duplicate");
    assert.equal(inspect(sibling).checkpoint, initial);
    await world.turn("leave");
    user = first;
    await sibling.turn("leave");
    await world.turn("leave");
    assert.equal(inspect(world).online, 0);
    const { used } = pool.report().backends[0];
    assert.ok(Object.values(used).every(value => value > 0));
    assert.ok(!JSON.stringify(pool.report()).includes("Bread"));

    at += 3600000;
    world = open("east");
    assert.equal((await world.turn("join")).remaining, 0);
    assert.equal((await world.turn("call", request(1, add))).status, "duplicate");
    const shown = await world.turn("view");
    assert.match(shown.view, /Bread/);
    assert.ok(shown.view.includes("[x]"));
    const checkpoint = inspect(world).checkpoint;
    const reference = await runIsolated({ ...hit, actions: [
      { op: "input", participant: 1, text: add }, { op: "input", participant: 1, text: mark },
      { op: "view" }, { op: "snapshot" },
    ] }, { ...sandbox(), budget: { source: "continuous", timeMs: 15000 } });
    assert.ok(reference.ok, reference.reason);
    assert.deepEqual(reference.results, [shown.view, checkpoint]);
    // Repeat the same model on the operator binding with a real workerd
    // custody actor. No executable or authority travels in the request.
    const cleanup = [];
    try {
      const remote = await placement({ after: fn => cleanup.push(fn) }, { config, initial, instance: "west",
        manifest: server.admitted(backend, version), admitted: server.admitted, executor: server.executor,
        players: true });
      await remote.install();
      // Two independent device challenges. Neither client supplies a
      // principal, operator command, deployment, target or participant.
      const alice = await playerSession(remote.fetch), bob = await playerSession(remote.fetch);
      const a = await alice.join(version), b = await bob.join(version);
      assert.equal((await a("call", [1, add])).status, "call");
      assert.match((await b("view")).view, /Bread/);
      remote.control.drop = "after";
      await assert.rejects(b("call", [1, mark]), /backend-player-unavailable/);
      delete remote.control.drop;
      await remote.restart();
      await assert.rejects(b("view"), /backend-player-unavailable/);
      const rejoined = await bob.join(version);
      assert.deepEqual(await rejoined("call", [1, mark]), { status: "backpressure" });
      assert.equal(await remote.drain(), true);
      const committed = await rejoined("call", [1, mark]);
      assert.equal(committed.status, "call");
      assert.deepEqual(await rejoined("call", [1, mark]), { status: "duplicate", turn: committed.turn });
      const again = await alice.join(version);
      assert.deepEqual(await again("view"), { status: "view", view: shown.view });
      assert.equal((await remote.inspect()).checkpoint, checkpoint);
      const measured = (await remote.send("report")).backends[0];
      assert.equal(measured.recent.distinct, 2);
      assert.equal(remote.control.launches, 5);
      console.log("Verified workerd Checklist placement", { turns: (await remote.inspect()).turns,
        launches: remote.control.launches, charged: measured.used, checkpoint: sha(checkpoint) });
    } finally {
      for (const fn of cleanup.reverse()) await fn();
    }
    withdrawn = true;
    await assert.rejects(world.turn("view"));
    assert.equal(inspect(world).checkpoint, checkpoint);
    console.log("Verified Checklist backend", { artifact, checkpoint: sha(checkpoint), used, players: 2,
      shards: 2, constrained: reason.metric, workers });
  } finally {
    storage.close();
  }
}
