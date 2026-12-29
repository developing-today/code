import assert from "node:assert/strict";
import test from "node:test";
import { counterService } from "../src/backend/counter.mjs";
import { privateBackendPlayer } from "../src/backend/private-player.mjs";
import { PublisherAccounts } from "../src/identity.mjs";
import { catalogDb } from "./catalog-db.mjs";
import { backendCapacity } from "../src/backend/capacity.mjs";
import { hostedWorld } from "../src/backend/world.mjs";
import { cost, tag } from "./backend/fixture.mjs";
import { placement } from "./backend/placement.mjs";
import { playerSession } from "./backend/player-session.mjs";
import { version, worldPolicy } from "./backend/world-fixture.mjs";

const denied = /backend-player-unavailable/;
const manifest = version(1, { effects: ["clock"], callers: [], budget: cost(8, 65536, 2048, 800) });
const origin = "https://player.test";

async function refused(response) {
  const result = await response;
  assert.equal(result.status, 403);
  assert.equal(result.headers.get("cache-control"), "private, no-store");
  assert.deepEqual(await result.json(), { error: "backend-player-unavailable" });
}

test("real workerd sessions pin a review and client before sending private operator inputs", async t => {
  const executor = counterService();
  const remote = await placement(t, { config: worldPolicy(), manifest, instance: "a2", executor,
    initial: executor.initial(manifest), admitted: () => manifest, players: true });
  await remote.install();
  const alice = await playerSession(remote.fetch), bob = await playerSession(remote.fetch);
  const fresh = await playerSession(remote.fetch, alice.keys);
  const open = [null, "open", [alice.account()]];
  const { token } = await (await alice.raw(open)).json();
  assert.equal(typeof token, "string");
  const review = [token, "reviewJoin", []];
  for (const person of [fresh, bob]) await refused(person.raw(review));
  for (const extra of [{ cookie: "" }, { origin: "https://other.test" }, { authorization: "Bearer guest" }])
    await refused(alice.raw(review, extra));
  for (const body of [[token, "join", [manifest.version]], [...review, {}], [token, "call", [1, "5"]],
    [token, "open", []], [token, "reviewJoin", [manifest.version]], [null, "open", [bob.account()]]])
    await refused(alice.raw(body));

  const panel = await alice.open();
  assert.deepEqual(await panel.call("reviewJoin"), {
    backend: "garden", version: manifest.version, effects: ["clock"], intervalMs: null,
  });
  assert.equal((await remote.inspect()).online, 0);
  await assert.rejects(panel.call("join", [tag(99)]), denied);
  assert.deepEqual(await panel.call("join", [manifest.version]), { status: "join" });
  const second = await bob.join(manifest.version);
  for (const op of ["inspect", "install", "control", "drain", "wake", "pulse", "report"])
    await assert.rejects(panel.call(op), denied);
  for (const args of [[1, "5", { actor: "backend" }], [1, "x".repeat(9000)], [1, {}], [2, "3"]])
    await assert.rejects(panel.call("call", args), denied);
  assert.equal(remote.control.launches, 0);
  const committed = await panel.call("call", [1, "3"]);
  assert.deepEqual(committed, { status: "call", turn: 1 });
  assert.deepEqual(await second("call", [1, "4"]), { status: "call", turn: 2 });
  assert.deepEqual(await second("leave"), { status: "left" });
  await assert.rejects(second("reviewJoin"), denied);
  await remote.restart();
  await assert.rejects(panel.call("call", [1, "3"]), denied);
  const rejoined = await alice.join(manifest.version);
  assert.deepEqual(await rejoined("call", [1, "3"]), { status: "duplicate", turn: 1 });
  await assert.rejects(rejoined("call", [1, "4"]), denied);
  assert.equal(remote.control.launches, 2);
  // Oracle: only the two admitted distinct inputs can affect the model.
  assert.deepEqual(JSON.parse((await remote.inspect()).checkpoint), { value: 8, inputs: 2, intervals: 0 });
});

test("rollout renews disclosure and logout during execution charges work without committing input", async t => {
  const storage = catalogDb(), accounts = new PublisherAccounts(storage);
  t.after(() => storage.close());
  const now = () => 0, instance = "a1", service = counterService();
  const pool = backendCapacity({ storage, policy: worldPolicy(), now, allowed: () => true });
  const updated = version(2);
  const authority = { admitted: (_, pin) => [manifest, updated].find(m => m.version === pin), allowed: () => true };
  const world = hostedWorld({ storage, instance, pool, now, authority, executor: service });
  world.install(manifest.version, null);
  let interrupt;
  const player = privateBackendPlayer({ origin, storage, accounts, artifact: manifest.clients[0],
    authority, instance, pool, now, executor: { async run(m, input) {
      const result = service.run(m, input);
      await interrupt?.();
      return result;
    } } });
  const dispatch = (url, init) => (url === origin + "/auth" ? accounts.handle(new Request(url, init)) :
    player.fetch(new Request(url, init)));
  const alice = await playerSession(dispatch), panel = await alice.open();
  assert.equal((await panel.call("reviewJoin")).version, manifest.version);
  world.install(updated.version, 1);
  assert.deepEqual(await panel.call("join", [manifest.version]), { status: "disclose" });
  await assert.rejects(panel.call("join", [updated.version]), denied);
  const call = await alice.join(updated.version);
  const before = world.inspect().checkpoint;
  interrupt = alice.logout;
  await assert.rejects(call("call", [1, "7"]), denied);
  assert.equal(world.inspect().checkpoint, before);
  assert.ok(pool.report().backends.some(row => row.used.fuel === 3));
  await assert.rejects(call("reviewJoin"), denied);
  interrupt = null;
  const fresh = await playerSession(dispatch, alice.keys);
  const retry = await fresh.join(updated.version);
  assert.deepEqual(await retry("call", [1, "7"]), { status: "call", turn: 1 });
  assert.equal(JSON.parse(world.inspect().checkpoint).value, 8);
});
