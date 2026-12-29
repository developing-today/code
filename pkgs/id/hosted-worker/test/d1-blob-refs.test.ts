// #15538 blob references slice: the per-tenant D1 record of blob
// references, and the reconcile that rebuilds the UserDO serving
// index from it.
//
// Oracle: a reference recorded through one tenant's binding is read,
// listed and removed through that binding only; a second tenant's
// binding (a separate in-memory SQLite database, as per-tenant D1
// databases are separate) sees nothing; reconcile turns any serving
// index into the record exactly.
import { test } from "node:test";
import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import type { D1Binding, D1BoundStatement } from "../src/d1-bridge-store.ts";
import { type BlobRef, D1BlobRefStore, reconcileServingIndex, rehomeBlobRefs } from "../src/d1-blob-refs.ts";

function fakeD1Binding(onBatch?: (statementCount: number) => void): D1Binding {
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
      onBatch?.(statements.length);
      db.exec("BEGIN");
      const out: unknown[] = [];
      try {
        for (const statement of statements) {
          const runOne = execMeta.get(statement);
          if (runOne) {
            out.push(runOne());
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

const H1 = "11".repeat(32);
const H2 = "22".repeat(32);
const H3 = "33".repeat(32);
const ref = (hash: string, size = 5, owner = "binding-a"): BlobRef => ({
  hash,
  size,
  owner,
  created_at: "2026-12-02T23:00:00.000Z",
});

async function store(): Promise<D1BlobRefStore> {
  const s = new D1BlobRefStore(fakeD1Binding());
  await s.ensureSchema();
  return s;
}

test("record, read, list and remove through one tenant binding; the other binding sees nothing", async () => {
  const tenantA = await store();
  const tenantB = await store();

  assert.deepEqual(await tenantA.record(ref(H2)), { created: true });
  assert.deepEqual(await tenantA.record(ref(H1, 9)), { created: true });
  assert.deepEqual(await tenantA.get(H1), ref(H1, 9));
  assert.deepEqual(
    (await tenantA.list()).map((r) => r.hash),
    [H1, H2],
  );

  assert.equal(await tenantB.get(H1), null);
  assert.deepEqual(await tenantB.list(), []);
  assert.deepEqual(await tenantB.remove(H1), { removed: false });

  assert.deepEqual(await tenantA.remove(H1), { removed: true });
  assert.equal(await tenantA.get(H1), null);
  assert.deepEqual(await tenantA.remove(H1), { removed: false });
});

test("a second record of the same hash keeps the first row", async () => {
  const s = await store();
  await s.record(ref(H1, 5, "binding-a"));
  assert.deepEqual(await s.record(ref(H1, 7, "binding-b")), { created: false });
  assert.deepEqual(await s.get(H1), ref(H1, 5, "binding-a"));
});

test("malformed references are refused before any write", async () => {
  const s = await store();
  await assert.rejects(s.record(ref("not-a-hash")), /hash must be 64/);
  await assert.rejects(s.record(ref(H1, -1)), /size must be/);
  await assert.rejects(s.record(ref(H1, 5, "")), /owner is required/);
  assert.deepEqual(await s.list(), []);
});

test("the store refuses to start without a binding", () => {
  assert.throws(() => new D1BlobRefStore(undefined as unknown as D1Binding), /per-tenant D1 binding/);
});

test("reconcile adds, drops and fixes so the index matches the record", () => {
  const record = [ref(H3), ref(H1, 5), ref(H2, 8)];
  const index = [ref(H2, 4), ref("44".repeat(32)), ref(H1, 5)];
  const plan = reconcileServingIndex(record, index);
  assert.deepEqual(plan, {
    add: [ref(H3)],
    drop: ["44".repeat(32)],
    fix: [ref(H2, 8)],
  });

  // Applying the plan yields the record exactly.
  const rebuilt = new Map(index.map((r) => [r.hash, r]));
  for (const hash of plan.drop) rebuilt.delete(hash);
  for (const r of [...plan.add, ...plan.fix]) rebuilt.set(r.hash, r);
  const sorted = (rows: BlobRef[]) => [...rows].sort((a, b) => a.hash.localeCompare(b.hash));
  assert.deepEqual(sorted([...rebuilt.values()]), sorted(record));
});

test("reconcile of matching sets is empty, and an empty record drops the whole index", () => {
  const rows = [ref(H1), ref(H2)];
  assert.deepEqual(reconcileServingIndex(rows, rows), { add: [], drop: [], fix: [] });
  assert.deepEqual(reconcileServingIndex([], rows), { add: [], drop: [H1, H2], fix: [] });
});

// #15538 rehome: a DO-resident tenant's serving-index rows are copied
// into its D1 record exactly, so the blob access rule is unchanged
// after the record becomes authoritative.
test("rehome copies the serving index into the D1 record and verifies it", async () => {
  const record = await store();
  const index = [ref(H1, 3), ref(H2, 7), ref(H3, 11)];
  // One reference already reached D1 through a bound UserDO's write.
  await record.record(ref(H2, 7));
  assert.deepEqual(await rehomeBlobRefs(index, record), { recorded: 2, present: 1 });
  assert.deepEqual(await record.list(), index);
  assert.deepEqual(reconcileServingIndex(await record.list(), index), { add: [], drop: [], fix: [] });
  // A second run writes nothing.
  assert.deepEqual(await rehomeBlobRefs(index, record), { recorded: 0, present: 3 });
});

test("rehome refuses a conflicting record row before writing anything", async () => {
  const record = await store();
  await record.record(ref(H2, 7, "binding-b"));
  await assert.rejects(() => rehomeBlobRefs([ref(H1), ref(H2, 7)], record), /different size or owner/);
  assert.deepEqual(
    (await record.list()).map((r) => r.hash),
    [H2],
    "nothing was copied",
  );
  await assert.rejects(() => rehomeBlobRefs([{ ...ref(H1), hash: "not-a-hash" }], record), /malformed blob reference/);
});

test("rehome leaves record rows the index lacks for reconcile to add", async () => {
  const record = await store();
  await record.record(ref(H3, 4));
  assert.deepEqual(await rehomeBlobRefs([ref(H1)], record), { recorded: 1, present: 0 });
  assert.deepEqual(reconcileServingIndex(await record.list(), [ref(H1)]).add, [ref(H3, 4)]);
});

test("record and remove each execute in a single D1 statement", async () => {
  const inner = fakeD1Binding();
  let prepared = 0;
  const counted: D1Binding = {
    prepare(query: string) {
      prepared++;
      return inner.prepare(query);
    },
    batch: inner.batch,
  };
  const s = new D1BlobRefStore(counted);
  await s.ensureSchema();
  prepared = 0;

  assert.deepEqual(await s.record(ref(H1)), { created: true });
  assert.equal(prepared, 1);

  assert.deepEqual(await s.record(ref(H1, 99)), { created: false });
  assert.equal(prepared, 2);

  assert.deepEqual(await s.remove(H1), { removed: true });
  assert.equal(prepared, 3);

  assert.deepEqual(await s.remove(H1), { removed: false });
  assert.equal(prepared, 4);
});

test("rehomeBlobRefs writes 1,050 missing refs in 11 chunked D1.batch() calls and is idempotent", async () => {
  const batchSizes: number[] = [];
  const s = new D1BlobRefStore(fakeD1Binding((size) => batchSizes.push(size)));
  await s.ensureSchema();

  const index: BlobRef[] = [];
  for (let i = 0; i < 1050; i++) {
    index.push(ref(i.toString(16).padStart(64, "0"), i));
  }

  // First run: 10 chunks of 100 + 1 chunk of 50 = 11 batches.
  assert.deepEqual(await rehomeBlobRefs(index, s), { recorded: 1050, present: 0 });
  assert.deepEqual(batchSizes, [...Array(10).fill(100), 50]);
  assert.equal((await s.list()).length, 1050);

  // Second run: all present in `before`, so zero batch calls are issued.
  batchSizes.length = 0;
  assert.deepEqual(await rehomeBlobRefs(index, s), { recorded: 0, present: 1050 });
  assert.deepEqual(batchSizes, []);
});

test("rehomeBlobRefs aborts on conflict before running any batch and deduplicates duplicate hashes", async () => {
  const batchSizes: number[] = [];
  const s = new D1BlobRefStore(fakeD1Binding((size) => batchSizes.push(size)));
  await s.ensureSchema();
  await s.record(ref(H2, 7, "binding-b"));

  await assert.rejects(() => rehomeBlobRefs([ref(H1), ref(H2, 7)], s), /different size or owner/);
  assert.deepEqual(batchSizes, [], "no D1.batch() call may execute when conflict is detected");
  assert.deepEqual(
    (await s.list()).map((r) => r.hash),
    [H2],
  );

  // Duplicate H1 in index is written once and counted as recorded: 1, present: 1 (plus H3).
  assert.deepEqual(await rehomeBlobRefs([ref(H1, 5), ref(H1, 5), ref(H3, 9)], s), { recorded: 2, present: 1 });
  assert.deepEqual(batchSizes, [2]);
});

test("recordBatch validates inputs, chunks writes, and accurately counts ON CONFLICT skips", async () => {
  const batchSizes: number[] = [];
  const s = new D1BlobRefStore(fakeD1Binding((size) => batchSizes.push(size)));
  await s.ensureSchema();

  await assert.rejects(s.recordBatch([ref(H1)], 0), /positive safe integer/);
  await assert.rejects(s.recordBatch([ref(H1), { ...ref(H2), hash: "bad" }]), /hash must be 64/);
  assert.deepEqual(batchSizes, [], "invalid batch input fails before any D1.batch() call");

  assert.deepEqual(await s.recordBatch([]), { created: 0, present: 0, submitted: 0 });
  assert.deepEqual(batchSizes, []);

  await s.record(ref(H1, 5, "binding-a"));
  const res = await s.recordBatch([ref(H1, 9, "binding-b"), ref(H2, 2), ref(H3, 3), ref(H2, 2)], 2);
  assert.deepEqual(res, { created: 2, present: 2, submitted: 4 });
  assert.deepEqual(batchSizes, [2, 2]);
  assert.deepEqual(await s.get(H1), ref(H1, 5, "binding-a"), "existing row is preserved on conflict");
});

test("rehomeBlobRefs counts concurrent inserts accurately via per-statement D1 results", async () => {
  const inner = fakeD1Binding();
  let insertedDuringRace = false;
  const racing: D1Binding = {
    prepare: (query: string) => inner.prepare(query),
    async batch<T>(statements: D1BoundStatement[]) {
      if (!insertedDuringRace) {
        insertedDuringRace = true;
        // Simulate a concurrent dual-write landing between `before = list()` and `batch()`.
        await inner
          .prepare(
            "INSERT INTO blob_refs (hash, size, owner, created_at) VALUES (?, ?, ?, ?) ON CONFLICT(hash) DO NOTHING",
          )
          .bind(H1, 5, "binding-a", "2026-12-02T23:00:00.000Z")
          .run();
      }
      return inner.batch<T>(statements);
    },
  };
  const s = new D1BlobRefStore(racing);
  await s.ensureSchema();

  assert.deepEqual(await rehomeBlobRefs([ref(H1, 5), ref(H2, 8)], s), { recorded: 1, present: 1 });
});

test("rehomeBlobRefs remains compatible with legacy fakes whose batch() returns []", async () => {
  const inner = fakeD1Binding();
  const legacy: D1Binding = {
    prepare: (query: string) => inner.prepare(query),
    async batch<T>(statements: D1BoundStatement[]) {
      await inner.batch(statements);
      return [] as T[];
    },
  };
  const s = new D1BlobRefStore(legacy);
  await s.ensureSchema();

  assert.deepEqual(await s.recordBatch([ref(H1)]), { created: null, present: null, submitted: 1 });
  assert.deepEqual(await rehomeBlobRefs([ref(H1), ref(H2)], s), { recorded: 1, present: 1 });
});

test("idempotent rehomeBlobRefs skips the redundant second list() full-table scan", async () => {
  const inner = fakeD1Binding();
  let listQueries = 0;
  let batchReads = 0;
  const counted: D1Binding = {
    prepare(query: string) {
      if (/ORDER BY hash/i.test(query)) listQueries++;
      if (/WHERE hash IN\b/i.test(query)) batchReads++;
      return inner.prepare(query);
    },
    batch: inner.batch,
  };
  const s = new D1BlobRefStore(counted);
  await s.ensureSchema();
  const index = [ref(H1, 3), ref(H2, 7)];
  await s.recordBatch(index);
  listQueries = 0;
  batchReads = 0;

  assert.deepEqual(await rehomeBlobRefs(index, s), { recorded: 0, present: 2 });
  assert.equal(listQueries, 0, "no-op rehome should avoid full-table blob_refs scan");
  assert.equal(batchReads, 1, "no-op rehome should perform one chunked batch read");
});

test("rehomeBlobRefs rejects intra-index conflicting duplicate hashes before writing and reconcile deduplicates", async () => {
  const batchSizes: number[] = [];
  const s = new D1BlobRefStore(fakeD1Binding((size) => batchSizes.push(size)));
  await s.ensureSchema();

  await assert.rejects(
    () => rehomeBlobRefs([ref(H1, 5, "binding-a"), ref(H1, 9, "binding-a")], s),
    /conflicting duplicate entries/,
  );
  assert.deepEqual(batchSizes, [], "no D1 write should run on intra-index conflict");

  const plan = reconcileServingIndex([ref(H1, 5), ref(H1, 5)], [ref(H2, 3), ref(H2, 3)]);
  assert.deepEqual(plan, { add: [ref(H1, 5)], drop: [H2], fix: [] });
});
