// Fork reports for a push's own authors, and a one-row custody check
// (#30230).
//
// Oracle: a store's reports for some authors are exactly its full
// report list filtered to those authors, in the same order, in both
// the DO and the D1 store; and the custody check says what "some
// chain has an applied event" says over the heads.
import { test } from "node:test";
import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import { BRIDGE_SCHEMA, BridgeStore } from "../src/bridge-store.ts";
import { D1BridgeStore, type D1Binding, type D1BoundStatement } from "../src/d1-bridge-store.ts";
import { type IdKey, importIdKey } from "../src/ed25519.ts";
import { type SignedEvent, signEvent } from "../src/event.ts";

function doStore(): BridgeStore {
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
  for (const statement of BRIDGE_SCHEMA) sql.exec(statement);
  return new BridgeStore(sql as never);
}

function d1Binding(): D1Binding {
  const db = new DatabaseSync(":memory:");
  const prepare = (query: string): D1BoundStatement => {
    let values: unknown[] = [];
    const statement: D1BoundStatement = {
      bind(...bound: Array<string | number | null | Uint8Array | ArrayBuffer>) {
        values = bound;
        return statement;
      },
      async run() {
        db.prepare(query).run(...(values as never[]));
      },
      async all<T extends Record<string, unknown>>() {
        return { results: db.prepare(query).all(...(values as never[])) as T[] };
      },
      async first<T extends Record<string, unknown>>() {
        return (db.prepare(query).get(...(values as never[])) as T | undefined) ?? null;
      },
    };
    return statement;
  };
  return {
    prepare,
    async batch<T>(statements: D1BoundStatement[]) {
      db.exec("BEGIN");
      try {
        for (const statement of statements) await statement.run();
        db.exec("COMMIT");
      } catch (error) {
        db.exec("ROLLBACK");
        throw error;
      }
      return [] as T[];
    },
  };
}

async function first(key: IdKey, body: string): Promise<SignedEvent> {
  return signEvent(key, { seq: 0, backlink: null, kind: "message", body: new TextEncoder().encode(body) });
}

/** 130 authors, every third one forked at seq 0. */
async function events(): Promise<{ authors: string[]; batches: SignedEvent[][] }> {
  const authors: string[] = [];
  const firsts: SignedEvent[] = [];
  const seconds: SignedEvent[] = [];
  for (let n = 0; n < 130; n++) {
    const seed = new Uint8Array(32);
    new DataView(seed.buffer).setUint32(0, n + 1);
    const key = await importIdKey(seed);
    authors.push(key.publicHex);
    firsts.push(await first(key, `a${n}`));
    if (n % 3 === 0) seconds.push(await first(key, `b${n}`));
  }
  return { authors, batches: [firsts, seconds] };
}

test("both stores report forks for given authors as the full list filtered", async () => {
  const { authors, batches } = await events();
  const dos = doStore();
  const d1 = new D1BridgeStore(d1Binding());
  await d1.ensureSchema();
  assert.equal(dos.hasAppliedChain(), false);
  assert.equal(await d1.hasAppliedChain(), false);
  for (const batch of batches) {
    dos.ingestBatch(batch, 0);
    await d1.ingestBatch(batch, 0);
  }
  const all = dos.conflictReports();
  assert.equal(all.length, 44);
  assert.deepEqual(await d1.conflictReports(), all);
  // Over the D1 chunk size, unsorted, with repeats and unknown authors.
  const some = [...authors.slice(0, 120)].reverse().concat(authors.slice(5, 9), ["ff".repeat(32)]);
  const want = all.filter((r) => some.includes(r.author));
  assert.equal(want.length, 40);
  assert.deepEqual(dos.conflictReports(some), want);
  assert.deepEqual(await d1.conflictReports(some), want);
  assert.deepEqual(dos.conflictReports([]), []);
  assert.deepEqual(await d1.conflictReports([]), []);
  assert.equal(dos.hasAppliedChain(), true);
  assert.equal(await d1.hasAppliedChain(), true);
});
