import { test } from "node:test";
import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import { BLOB_HOLDER_PATH, BlobHolderDO, HDR_BLOB_HOLDER } from "../src/blob-holder-do.ts";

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

function makeDo() {
  const bucket = {
    async head() {
      return null;
    },
    async get() {
      return null;
    },
    async put() {
      return;
    },
    async delete() {
      return;
    },
  };
  return new BlobHolderDO(
    {
      id: { name: "us:0a" },
      storage: { sql: fakeSql() },
      blockConcurrencyWhile: (fn) => fn(),
    },
    { BLOBS_US: bucket } as never,
  );
}

test("BlobHolderDO rejects unknown POST routes before body parsing and tracks completedOps", async () => {
  const holder = makeDo();

  // Unknown route with invalid JSON body must still return 404, not 400.
  const badRoute = await holder.fetch(
    new Request(`https://holder.internal${BLOB_HOLDER_PATH}unknown`, {
      method: "POST",
      headers: { [HDR_BLOB_HOLDER]: "1" },
      body: "{not-json",
    }),
  );
  assert.equal(badRoute.status, 404);

  const admit = await holder.fetch(
    new Request(`https://holder.internal${BLOB_HOLDER_PATH}admit`, {
      method: "POST",
      headers: { [HDR_BLOB_HOLDER]: "1" },
      body: JSON.stringify({ hash: "0a" + "b".repeat(62), binding: "a".repeat(32) }),
    }),
  );
  assert.equal(admit.status, 200);

  const stateRes = await holder.fetch(
    new Request(`https://holder.internal${BLOB_HOLDER_PATH}state`, {
      method: "GET",
      headers: { [HDR_BLOB_HOLDER]: "1" },
    }),
  );
  assert.equal(stateRes.status, 200);
  const state = (await stateRes.json()) as {
    pendingOps: number;
    completedOps: { admit: number; release: number; sweep: number; backfill: number; promote: number };
  };
  assert.equal(state.pendingOps, 0);
  assert.equal(state.completedOps.admit, 1);
  assert.equal(state.completedOps.release, 0);
});
