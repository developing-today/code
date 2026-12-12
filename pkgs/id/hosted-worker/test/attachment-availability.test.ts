import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import { test } from "node:test";
import { attachmentPage, type AttachmentSource } from "../src/attachment-availability.ts";
import { R2ObjectPlaneAdapter } from "../src/object-plane-r2.ts";
import { REFERENCE_SCHEMA_STATEMENTS, type Partition } from "../src/references.ts";

const partition: Partition = { jurisdiction: "us", tier: "tenant-private" };
const ids = Array.from({ length: 7 }, (_, i) => String(i + 1).repeat(64));

function fixture() {
  const sql = new DatabaseSync(":memory:");
  for (const statement of REFERENCE_SCHEMA_STATEMENTS) sql.exec(statement);
  const add = sql.prepare("INSERT INTO content_reference VALUES (?, ?, ?, ?, 'standard', ?, 'now', ?)");
  for (const [i, id] of ids.entries()) {
    add.run(String(i), id, i === 4 ? "eu" : "us", i === 5 ? "public" : partition.tier, "a", i === 6 ? "gone" : null);
  }
  add.run("duplicate", ids[0], "us", partition.tier, "b", null);
  sql.exec("PRAGMA query_only = ON");
  const sources: AttachmentSource[] = [
    {
      backend: "d1",
      partition,
      db: {
        prepare: (s: string) => ({
          bind: (...args: (string | number)[]) => ({ all: async () => ({ results: sql.prepare(s).all(...args) }) }),
        }),
      } as unknown as Extract<AttachmentSource, { backend: "d1" }>["db"],
    },
    {
      backend: "turso",
      partition,
      db: { execute: async ({ sql: s, args }) => ({ rows: sql.prepare(s).all(...args) }) },
    },
  ];
  return { sql, sources };
}

test("D1 and libSQL queries produce the same live attachment report through R2 for every page size", async () => {
  // Oracle: four distinct live objects, one per outcome. Metadata only, even on lookahead.
  const { sources, sql } = fixture();
  const probes: string[] = [];
  const bucket = {
    head: async (key: string) => {
      probes.push(key);
      if (key.endsWith(ids[3])) throw new Error("offline");
      return key.endsWith(ids[0]) ? { size: 0 } : null;
    },
    get: assert.fail,
    put: assert.fail,
    delete: assert.fail,
    list: assert.fail,
  };
  const plane = new R2ObjectPlaneAdapter({
    partition,
    capabilityKey: new Uint8Array(32),
    bucket,
    replicas: [{ bucket: { ...bucket, head: async (key) => (key.endsWith(ids[1]) ? { size: 1 } : null) } }],
  });
  for (const source of sources) {
    for (let limit = 1; limit <= 20; limit++) {
      probes.length = 0;
      const states = [];
      let after: string | undefined;
      do {
        const page = await attachmentPage(source, plane, { limit, after });
        assert.ok(page.ok);
        assert.equal(page.value.items.length, Math.min(limit, 4 - states.length));
        for (const [state, n] of Object.entries(page.value.counts)) {
          assert.equal(page.value.items.filter((item) => item.state === state).length, n);
        }
        states.push(...page.value.items.map((item) => item.state));
        after = page.value.next ?? undefined;
        assert.equal(after, states.length < 4 ? ids[states.length - 1] : undefined);
      } while (after);
      assert.deepEqual(states, ["primary", "replica", "missing", "unknown"]);
      assert.deepEqual(probes, ids.slice(0, 4).map((id) => `objects/us/tenant-private/${id}`));
    }
  }
  sql.close();
});

test("invalid partitions, cursors, rows and provider errors cannot become a clean report", async () => {
  // Oracle: no probes on invalid input or SQL failure, no provider message in the result.
  let queries = 0;
  let probes = 0;
  const plane = { partition, head: async () => { probes++; return null; } };
  const source: AttachmentSource = {
    backend: "turso",
    partition,
    db: { execute: async () => { queries++; throw new Error("provider detail"); } },
  };
  for (const opts of [{ limit: 0 }, { limit: 21 }, { limit: 1.5 }, { after: "invalid" }]) {
    assert.equal((await attachmentPage(source, plane, opts)).ok, false);
  }
  assert.equal((await attachmentPage(source, { ...plane, partition: { ...partition, jurisdiction: "eu" } })).ok, false);
  assert.equal(queries, 0);
  const failure = await attachmentPage(source, plane);
  assert.ok(!failure.ok && failure.refusal.kind === "unavailable");
  assert.doesNotMatch(JSON.stringify(failure), /provider detail/);
  for (const values of [[ids[0], ids[0]], [ids[2], ids[1]], ["bad"]]) {
    const db = { execute: async () => ({ rows: values.map((content_id) => ({ content_id })) }) };
    assert.equal((await attachmentPage({ ...source, db }, plane)).ok, false);
  }
  assert.equal(probes, 0);
});
