// #22870 slice 2 routes: a tenant reads its own commit order and moves
// its own consumer-group cursors through the UserDO.

import { test } from "node:test";
import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import { BridgeStore } from "../src/bridge-store.ts";
import { importIdKey } from "../src/ed25519.ts";
import { signEvent, type SignedEvent } from "../src/event.ts";
import { HDR_BINDING, HDR_JURISDICTION, HDR_ROUTED, UserDO } from "../src/user-do.ts";

const A = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

function fakeSql() {
  const db = new DatabaseSync(":memory:");
  return {
    exec(query: string, ...params: unknown[]) {
      const stmt = db.prepare(query);
      if (/^\s*select/i.test(query)) {
        const rows = stmt.all(...(params as never[])) as Record<string, unknown>[];
        return { toArray: () => rows };
      }
      stmt.run(...(params as never[]));
      return { toArray: () => [] as Record<string, unknown>[] };
    },
  };
}

function routed(path: string, init: RequestInit = {}): Request {
  const headers = new Headers(init.headers);
  headers.set(HDR_BINDING, A);
  headers.set(HDR_JURISDICTION, "us");
  headers.set(HDR_ROUTED, "restricted");
  return new Request(`https://do${path}`, { ...init, headers });
}

const post = (path: string, body: unknown) =>
  routed(path, { method: "POST", body: JSON.stringify(body), headers: { "content-type": "application/json" } });

async function setup(count: number) {
  const sql = fakeSql();
  const state = {
    id: { name: A },
    storage: { sql },
    blockConcurrencyWhile: async <T>(fn: () => Promise<T>): Promise<T> => fn(),
  };
  const userDo = new UserDO(state as never, {} as never);
  assert.equal((await userDo.fetch(routed("/v1/state"))).status, 200);
  const key = await importIdKey(new Uint8Array(32).fill(95));
  const events: SignedEvent[] = [];
  for (let seq = 0; seq < count; seq++) {
    events.push(
      await signEvent(key, {
        seq,
        backlink: seq === 0 ? null : events[seq - 1].idBytes,
        kind: "message",
        body: new TextEncoder().encode(`route ${seq}`),
      }),
    );
  }
  new BridgeStore(sql as never).ingestBatch(events, 1_000);
  return { userDo, events, key };
}

test("a tenant creates a group, polls its events with their bytes, and commits", async () => {
  const { userDo, events } = await setup(3);
  const head = (await (await userDo.fetch(routed("/v1/log"))).json()) as { head: number; ready: boolean };
  assert.deepEqual(head, { head: 3, ready: true });

  const created = await userDo.fetch(routed("/v1/log/groups/search", { method: "PUT", body: "{}" }));
  assert.equal(created.status, 201);
  const again = await userDo.fetch(routed("/v1/log/groups/search", { method: "PUT", body: "{}" }));
  assert.equal(again.status, 200);

  const poll = await userDo.fetch(post("/v1/log/groups/search/poll", { member: "w1", max: 2 }));
  assert.equal(poll.status, 200);
  const leased = (await poll.json()) as {
    status: string;
    lease_id: string;
    from: number;
    to: number;
    entries: { offset: number; id: string; bytes: string }[];
  };
  assert.equal(leased.status, "leased");
  assert.deepEqual([leased.from, leased.to], [1, 2]);
  assert.deepEqual(
    leased.entries.map((e) => e.id),
    [events[0].id, events[1].id],
  );
  assert.deepEqual(
    Uint8Array.from(atob(leased.entries[0].bytes), (c) => c.charCodeAt(0)),
    events[0].bytes,
  );

  const busy = await userDo.fetch(post("/v1/log/groups/search/poll", { member: "w2" }));
  assert.equal(busy.status, 409);

  const commit = await userDo.fetch(
    post("/v1/log/groups/search/commit", { member: "w1", lease_id: leased.lease_id, to: 2 }),
  );
  assert.equal(commit.status, 200);
  const state = (await (await userDo.fetch(routed("/v1/log/groups/search"))).json()) as {
    group: { committed: number; lag: number };
  };
  assert.deepEqual([state.group.committed, state.group.lag], [2, 1]);

  const list = (await (await userDo.fetch(routed("/v1/log/groups"))).json()) as { groups: { group: string }[] };
  assert.deepEqual(
    list.groups.map((g) => g.group),
    ["search"],
  );
});

test("route refusals: unknown group, stale lease, bad names and limits", async () => {
  const { userDo } = await setup(2);
  assert.equal((await userDo.fetch(post("/v1/log/groups/nobody/poll", { member: "w1" }))).status, 404);
  await userDo.fetch(routed("/v1/log/groups/meter", { method: "PUT", body: "{}" }));
  const stale = await userDo.fetch(post("/v1/log/groups/meter/commit", { member: "w1", lease_id: "nope", to: 1 }));
  assert.equal(stale.status, 409);
  assert.equal(((await stale.json()) as { status: string }).status, "lease_lost");
  assert.equal((await userDo.fetch(routed("/v1/log/groups/Bad%20Name", { method: "PUT", body: "{}" }))).status, 400);
  assert.equal((await userDo.fetch(post("/v1/log/groups/meter/poll", { member: "w1", max: 65 }))).status, 400);
  assert.equal((await userDo.fetch(post("/v1/log/groups/meter/seek", { offset: 3 }))).status, 400);
  const seek = await userDo.fetch(post("/v1/log/groups/meter/seek", { offset: 2 }));
  assert.equal(seek.status, 200);
  const caughtUp = await userDo.fetch(post("/v1/log/groups/meter/poll", { member: "w1" }));
  assert.deepEqual(await caughtUp.json(), { status: "caught_up", committed: 2, head: 2 });
});
