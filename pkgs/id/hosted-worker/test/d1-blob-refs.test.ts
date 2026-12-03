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
import { type BlobRef, D1BlobRefStore, reconcileServingIndex } from "../src/d1-blob-refs.ts";

function fakeD1Binding(): D1Binding {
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
        const results = db.prepare(query).all(...(values as never[])) as T[];
        return { results };
      },
      async first<T extends Record<string, unknown>>() {
        const row = db.prepare(query).get(...(values as never[])) as T | undefined;
        return row ?? null;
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
