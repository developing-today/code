import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import test from "node:test";

const source = await readFile(new URL("../src/index.js", import.meta.url), "utf8");
const worker = (await import(`data:text/javascript;base64,${Buffer.from(source).toString("base64")}`)).default;

test("scheduled sweep deletes only selected delivered payload bodies and retains ledger rows", async () => {
  const deleted = [];
  const updates = [];
  const queries = [];
  const oldDeliveredRows = [
    { id: 11, payload_key: "github/old-delivered.json" },
  ];
  const env = {
    DB: {
      prepare(sql) {
        const query = { sql, values: [] };
        queries.push(query);
        return {
          bind(...values) {
            query.values = values;
            return this;
          },
          async all() {
            return { results: sql.includes("status = 'delivered'") ? oldDeliveredRows : [] };
          },
          async run() {
            if (sql.includes("UPDATE deliveries")) updates.push({ sql, values: query.values });
            return { success: true };
          },
        };
      },
    },
    DELIVERY_QUEUE: { async send() { assert.fail("no pending deliveries should be enqueued"); } },
    PAYLOADS: { async delete(keys) { deleted.push(keys); } },
  };

  await worker.scheduled({}, env, {});

  const retentionQuery = queries.find(({ sql }) => sql.includes("status = 'delivered'"));
  assert.ok(retentionQuery, "a delivered-only retention query should run");
  assert.match(retentionQuery.sql, /delivered_at IS NOT NULL/);
  assert.match(retentionQuery.sql, /delivered_at < \?/);
  assert.match(retentionQuery.sql, /payload_deleted_at IS NULL/);
  assert.match(retentionQuery.sql, /LIMIT 1000/);
  assert.match(retentionQuery.sql, /ORDER BY delivered_at ASC, id ASC/);
  const cutoff = Date.parse(retentionQuery.values[0]);
  assert.ok(Number.isFinite(cutoff));
  assert.ok(Math.abs(cutoff - (Date.now() - 30 * 24 * 60 * 60 * 1000)) < 1000);
  assert.deepEqual(deleted, [["github/old-delivered.json"]], "one batched array delete for the whole sweep batch");
  assert.equal(updates.length, 1, "successfully deleted payloads should advance future batches");
  assert.match(updates[0].sql, /SET payload_deleted_at = \?/);
  assert.match(updates[0].sql, /WHERE id IN \(\?\)/, "ledger bookkeeping is one batched UPDATE ... WHERE id IN (...)");
  assert.deepEqual(updates[0].values.slice(1), [11]);
  assert.equal(oldDeliveredRows.length, 1, "the D1 ledger row must remain intact");
  assert.ok(
    queries.every(({ sql }) => !/DELETE\s+FROM\s+deliveries/i.test(sql)),
    "the sweep must not delete D1 ledger rows"
  );
});

