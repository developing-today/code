// The heads version and the watermark touch (#30258).
//
// Oracle: the version changes whenever `heads()` changes, and a touch
// keeps a live session's row as `advance` would with the same
// watermark, refusing exactly where `advance` refuses.
import { test } from "node:test";
import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import { BRIDGE_SCHEMA, BridgeStore } from "../src/bridge-store.ts";
import { type IdKey, importIdKey } from "../src/ed25519.ts";
import { type SignedEvent, signEvent } from "../src/event.ts";
import { LIVE_SESSION_TTL_MS, SYNC_COORD_SCHEMA, SyncCoord, SyncCoordConflict } from "../src/sync-coord.ts";

function memory() {
  const db = new DatabaseSync(":memory:");
  const sql = {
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
  for (const statement of [...BRIDGE_SCHEMA, ...SYNC_COORD_SCHEMA]) sql.exec(statement);
  return sql;
}

async function chain(key: IdKey, count: number, tag = "e"): Promise<SignedEvent[]> {
  const out: SignedEvent[] = [];
  for (let seq = 0; seq < count; seq++) {
    out.push(
      await signEvent(key, {
        seq,
        backlink: seq === 0 ? null : out[seq - 1]!.idBytes,
        kind: "message",
        body: new TextEncoder().encode(`${tag}${seq}`),
      }),
    );
  }
  return out;
}

test("the heads version moves with every change heads() can see, and not otherwise", async () => {
  const store = new BridgeStore(memory() as never);
  assert.equal(store.headsVersion(), null);
  const a = await importIdKey(new Uint8Array(32).fill(41));
  const b = await importIdKey(new Uint8Array(32).fill(42));
  const ca = await chain(a, 3);
  const cb = await chain(b, 3);
  const steps: [string, () => void][] = [
    ["an accepted event", () => store.ingestBatch([ca[0]!], 0)],
    ["a held event of a new author", () => store.ingestBatch([cb[2]!], 0)],
    ["a release", () => store.ingestBatch([cb[0]!, cb[1]!], 0)],
  ];
  for (const [what, step] of steps) {
    const before = store.headsVersion();
    const heads = JSON.stringify(store.heads());
    step();
    assert.notEqual(store.headsVersion(), before, what);
    assert.notEqual(JSON.stringify(store.heads()), heads, what);
  }
  const before = store.headsVersion();
  store.ingestBatch([(await chain(a, 1, "x"))[0]!], 0);
  assert.notEqual(store.headsVersion(), before, "a fork");
  // A duplicate changes nothing, and neither does the version.
  const settled = store.headsVersion();
  store.ingestBatch([ca[0]!, cb[0]!], 0);
  assert.equal(store.headsVersion(), settled);
});

test("a touch keeps the caller's session alive and refuses as advance refuses", () => {
  let now = 1_000_000;
  const coord = new SyncCoord(memory() as never, "tenant", () => now);
  const watermark = [{ author: "aa".repeat(32), next_seq: 2, head: "bb".repeat(32) }];
  assert.equal(coord.ownerOf("peer"), null);
  assert.throws(() => coord.touch("peer", "s1"), SyncCoordConflict);
  coord.own("peer", "s1", watermark);
  assert.equal(coord.ownerOf("peer"), "s1");
  now += 5_000;
  coord.touch("peer", "s1");
  const row = coord.get("peer")!;
  assert.equal(row.updated_ms, now);
  assert.equal(row.state, "active");
  assert.deepEqual(row.watermark, watermark);
  assert.throws(() => coord.touch("peer", "s2"), SyncCoordConflict);
  now += LIVE_SESSION_TTL_MS;
  assert.throws(() => coord.touch("peer", "s1"), SyncCoordConflict);
  assert.throws(() => coord.advance("peer", "s1", watermark), SyncCoordConflict);
  coord.end("peer", "s1");
  assert.throws(() => coord.touch("peer", "s1"), SyncCoordConflict);
  assert.throws(() => coord.touch("", "s1"), /invalid sync peer/);
});
