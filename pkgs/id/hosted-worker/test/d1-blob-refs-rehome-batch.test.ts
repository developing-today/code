import { test } from "node:test";
import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import type { D1Binding, D1BoundStatement } from "../src/d1-bridge-store.ts";
import { type BlobRef, D1BlobRefStore, rehomeBlobRefs } from "../src/d1-blob-refs.ts";

function fakeD1Binding(): D1Binding {
  const db = new DatabaseSync(":memory:");
  const execMeta = new WeakMap<
    D1BoundStatement,
    () => { results: unknown[]; success: true; meta: { changes: number } }
  >();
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
        const results = db.prepare(query).all(...(values as never[])) as T[];
        return { results };
      },
      async first<T extends Record<string, unknown>>() {
        const row = db.prepare(query).get(...(values as never[])) as T | undefined;
        return row ?? null;
      },
    };
    execMeta.set(statement, () => {
      const prepared = db.prepare(query);
      if (/\bRETURNING\b/i.test(query)) {
        const results = prepared.all(...(values as never[]));
        return { results, success: true, meta: { changes: results.length } };
      }
      const res = prepared.run(...(values as never[]));
      return { results: [], success: true, meta: { changes: Number(res.changes) } };
    });
    return statement;
  };
  return {
    prepare,
    async batch<T = unknown>(statements: D1BoundStatement[]) {
      return statements.map((stmt) => {
        const fn = execMeta.get(stmt);
        if (!fn) throw new Error("unknown D1 statement");
        return fn() as T;
      });
    },
  };
}

const mkHash = (ch: string) => ch.repeat(64);

test("D1BlobRefStore.hasBatch checks existence in chunks and rehomeBlobRefs avoids full-table list()", async () => {
  const store = new D1BlobRefStore(fakeD1Binding());
  await store.ensureSchema();

  const refA: BlobRef = { hash: mkHash("a"), size: 100, owner: "u1", created_at: "2026-12-24T00:00:00Z" };
  const refB: BlobRef = { hash: mkHash("b"), size: 200, owner: "u1", created_at: "2026-12-24T00:00:01Z" };
  const refC: BlobRef = { hash: mkHash("c"), size: 300, owner: "u1", created_at: "2026-12-24T00:00:02Z" };
  await store.record(refA);

  const present = await store.hasBatch([refA.hash, refB.hash, refA.hash], 1);
  assert.deepEqual([...present], [refA.hash]);

  // Guard: fail if rehomeBlobRefs ever invokes an unbounded full-table list().
  store.list = async () => {
    throw new Error("rehomeBlobRefs must use indexed getBatch, not full-table list()");
  };

  const report = await rehomeBlobRefs([refA, refB, refC], store);
  assert.deepEqual(report, { recorded: 2, present: 1 });

  const after = await store.hasBatch([refA.hash, refB.hash, refC.hash]);
  assert.equal(after.size, 3);
});
