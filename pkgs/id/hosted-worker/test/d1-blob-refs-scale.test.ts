// Scale, batching, pagination, and stats tests for D1BlobRefStore (#15538, #20785).
import { test } from "node:test";
import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import type { D1Binding, D1BoundStatement } from "../src/d1-bridge-store.ts";
import { type BlobRef, D1BlobRefStore, rehomeBlobRefs } from "../src/d1-blob-refs.ts";

function fakeD1Binding(opts: { onBatch?: (statementCount: number) => void; omitMeta?: boolean } = {}): D1Binding {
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
      if (/\bRETURNING\b/i.test(query) || /^\s*select\b/i.test(query)) {
        const rows = prepared.all(...(values as never[])) as unknown[];
        return { results: rows, success: true, meta: { changes: rows.length } };
      }
      const info = prepared.run(...(values as never[])) as { changes?: number | bigint };
      return { results: [], success: true, meta: { changes: Number(info.changes ?? 0) } };
    });
    return statement;
  };
  return {
    prepare,
    async batch<T>(statements: D1BoundStatement[]) {
      opts.onBatch?.(statements.length);
      db.exec("BEGIN");
      const out: unknown[] = [];
      try {
        for (const statement of statements) {
          const runOne = execMeta.get(statement);
          if (runOne) {
            const res = runOne();
            out.push(opts.omitMeta ? { success: true } : res);
          } else {
            await statement.run();
            out.push({ results: [], success: true, meta: { changes: 0 } });
          }
        }
        db.exec("COMMIT");
      } catch (error) {
        db.exec("ROLLBACK");
        throw error;
      }
      return out as T[];
    },
  };
}

function hashFor(n: number): string {
  return n.toString(16).padStart(64, "0");
}

function makeRef(n: number, size = 100): BlobRef {
  return {
    hash: hashFor(n),
    size,
    owner: "binding-a",
    created_at: "2026-12-23T00:00:00.000Z",
  };
}

test("removeBatch chunks deletes, deduplicates hashes, and reports exact counts", async () => {
  const batchSizes: number[] = [];
  const store = new D1BlobRefStore(fakeD1Binding({ onBatch: (n) => batchSizes.push(n) }));
  await store.ensureSchema();
  await store.recordBatch([makeRef(1, 10), makeRef(2, 20), makeRef(3, 30), makeRef(4, 40), makeRef(5, 50)]);
  batchSizes.length = 0;

  const result = await store.removeBatch([hashFor(1), hashFor(2), hashFor(2), hashFor(99), hashFor(4)], 2);
  assert.deepEqual(result, { removed: 3, missing: 1, submitted: 4 });
  assert.deepEqual(batchSizes, [2, 2]);
  assert.deepEqual(
    (await store.list()).map((r) => r.hash),
    [hashFor(3), hashFor(5)],
  );
});

test("removeBatch validates all hashes before executing any delete and handles omitted D1 metadata", async () => {
  let batches = 0;
  const store = new D1BlobRefStore(fakeD1Binding({ onBatch: () => batches++, omitMeta: true }));
  await store.ensureSchema();
  await store.record(makeRef(1, 42));
  batches = 0;

  await assert.rejects(() => store.removeBatch([hashFor(1), "not-a-hash"]), /malformed blob reference/);
  assert.equal(batches, 0);
  assert.notEqual(await store.get(hashFor(1)), null);

  const res = await store.removeBatch([hashFor(1), hashFor(2)]);
  assert.deepEqual(res, { removed: null, missing: null, submitted: 2 });
  assert.equal(await store.get(hashFor(1)), null);
  assert.deepEqual(await store.removeBatch([]), { removed: 0, missing: 0, submitted: 0 });
});

test("listPage traverses all refs via keyset cursor and stats reports count and totalBytes", async () => {
  const store = new D1BlobRefStore(fakeD1Binding());
  await store.ensureSchema();
  assert.deepEqual(await store.stats(), { count: 0, totalBytes: 0 });

  const refs = [makeRef(1, 10), makeRef(2, 25), makeRef(3, 40), makeRef(4, 55), makeRef(5, 70)];
  await store.recordBatch(refs);
  assert.deepEqual(await store.stats(), { count: 5, totalBytes: 200 });

  const seen: string[] = [];
  let cursor: string | undefined;
  let pages = 0;
  for (;;) {
    const page = await store.listPage({ afterHash: cursor, limit: 2 });
    pages++;
    for (const item of page.items) seen.push(item.hash);
    if (!page.hasMore) {
      assert.equal(page.nextAfterHash, null);
      break;
    }
    assert.notEqual(page.nextAfterHash, null);
    cursor = page.nextAfterHash ?? undefined;
  }
  assert.equal(pages, 3);
  assert.deepEqual(
    seen,
    refs.map((r) => r.hash),
  );
  await assert.rejects(() => store.listPage({ limit: 0 }), /page limit/);
  await assert.rejects(() => store.listPage({ afterHash: "bad" }), /malformed pagination cursor/);
});

test("getBatch chunks IN queries, deduplicates hashes, validates upfront, and empty rehome skips D1 scan", async () => {
  let prepareCalls = 0;
  const base = fakeD1Binding();
  const countingDb: D1Binding = {
    prepare(query: string) {
      prepareCalls++;
      return base.prepare(query);
    },
    batch: base.batch.bind(base),
  };
  const store = new D1BlobRefStore(countingDb);
  await store.ensureSchema();
  await store.recordBatch([makeRef(1, 10), makeRef(2, 20), makeRef(3, 30), makeRef(4, 40)]);

  prepareCalls = 0;
  assert.equal((await store.getBatch([])).size, 0);
  assert.equal(prepareCalls, 0);

  await assert.rejects(() => store.getBatch([hashFor(1), "bad-hash"]), /malformed blob reference/);
  assert.equal(prepareCalls, 0);

  await assert.rejects(() => store.getBatch([hashFor(1)], 0), /batch chunk size/);
  await assert.rejects(() => store.getBatch([hashFor(1)], 101), /batch chunk size/);

  const found = await store.getBatch([hashFor(1), hashFor(2), hashFor(2), hashFor(99), hashFor(4)], 2);
  assert.equal(prepareCalls, 2);
  assert.equal(found.size, 3);
  assert.equal(found.get(hashFor(1))?.size, 10);
  assert.equal(found.get(hashFor(2))?.size, 20);
  assert.equal(found.get(hashFor(4))?.size, 40);
  assert.equal(found.has(hashFor(99)), false);

  prepareCalls = 0;
  const rehome = await rehomeBlobRefs([], store);
  assert.deepEqual(rehome, { recorded: 0, present: 0 });
  assert.equal(prepareCalls, 0);
});
