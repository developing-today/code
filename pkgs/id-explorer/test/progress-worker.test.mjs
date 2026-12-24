// Isolated account tests shared with the player browser exercise.
import assert from "node:assert/strict";
import test from "node:test";
import { worker, ok, origin, signIn } from "./launchpad-fixture.mjs";
const api = origin + "/try/graph/api";

test("player progress is private to the signed-in account and rejects concurrent overwrites", async t => {
  const mf = await worker(t);
  const alice = await signIn(mf), bob = await signIn(mf);
  const url = origin + "/try/player/progress";
  const send = async (command, status = 200, user = alice, headers = {}) => {
    const result = await mf.dispatchFetch(url, {
      method: "POST",
      headers: { origin, cookie: user.cookie, "content-type": "application/json", ...headers },
      body: JSON.stringify({ owner: user.actor, app: "checklist", version: "0.1.0", ...command }),
    });
    assert.equal(result.headers.get("cache-control"), "private, no-store");
    assert.equal(result.headers.has("access-control-allow-origin"), false);
    const data = await result.json();
    if (status) assert.equal(result.status, status, data.error);
    return { status: result.status, data };
  };
  const list = { op: "list" };
  const empty = { head: null, history: [] };
  const payload = JSON.stringify({ state: '{"items":["private note 🌱"]}' });
  const write = { op: "write", base: null, payload };
  assert.equal((await mf.dispatchFetch(url)).status, 405);
  assert.equal((await mf.dispatchFetch(origin + "/internal/player-progress")).status, 404);
  await send(write, 401, alice, { cookie: "", "x-explorer-curator": alice.actor });
  await send(write, 403, alice, { origin: "https://foreign.test" });
  await send(write, 403, alice, { "content-type": "text/plain" });
  await send({ ...write, owner: bob.actor }, 403, alice, { "x-progress-owner": bob.actor });
  assert.deepEqual((await send(list)).data, empty);

  const first = (await send(write)).data;
  assert.match(first.head, /^content\/raw-blake3-256\.[0-9a-f]{64}$/);
  const { savedAt } = first.history[0];
  assert.ok(Number.isSafeInteger(savedAt) && savedAt > 0);
  assert.deepEqual(first.history, [{ id: first.head, savedAt, bytes: Buffer.byteLength(payload) }]);
  // A lost acknowledgement cannot duplicate a revision.
  assert.deepEqual((await send(write)).data, first);
  assert.deepEqual((await send({ ...write, base: first.head })).data, first);
  const read = { op: "read", id: first.head };
  assert.deepEqual((await send(read)).data, { id: first.head, payload });
  await send({ ...read, app: "obsidian" }, 404);
  await send({ ...read, owner: alice.actor }, 403, bob);
  await send(read, 404, bob);
  assert.deepEqual((await send(list, 200, bob)).data, empty);
  assert.equal((await mf.dispatchFetch(api + "?" + new URLSearchParams({ pack: first.head, full: 1 }))).status, 404);
  // Saving a private checkpoint must not create an activity event, even
  // under the author's ID. An anonymous site can read public feeds.
  for (const feed of ["recent","connections","mine"]) {
    const headers = feed === "mine" ? {cookie:alice.cookie} : {};
    const events = await ok(mf.dispatchFetch(api+"?feed="+feed,{headers}));
    assert.deepEqual((await events.json()).items,[]);
  }

  const requests = ["one", "two"].map(state =>
    ({ ...write, base: first.head, payload: JSON.stringify({ state }) }));
  const race = await Promise.all(requests.map(cmd => send(cmd, 0)));
  assert.deepEqual(race.map(r => r.status).sort(), [200, 409]);
  const winner = race.findIndex(r => r.status === 200);
  const second = race[winner].data;
  assert.deepEqual(race[1 - winner].data, second);
  assert.equal((await send({ op: "read", id: second.head })).data.payload, requests[winner].payload);
  assert.deepEqual((await send({ op: "clear", base: first.head }, 409)).data, second);

  const third = (await send({ ...write, base: second.head })).data;
  assert.notEqual(third.head, first.head);
  assert.deepEqual(third.history.map(item => item.id), [third.head, second.head, first.head]);
  await send({ ...write, base: first.head }, 409);
  const fourth = (await send({ ...requests[winner], base: third.head })).data;
  assert.deepEqual(fourth.history.map(item => item.id), [fourth.head, third.head, second.head]);
  await send(read, 404);
  assert.equal((await send({ op: "read", id: third.head })).data.payload, payload);
  assert.deepEqual((await send({ op: "clear", base: fourth.head })).data, empty);
  for (const { id } of fourth.history) await send({ op: "read", id }, 404);
});
