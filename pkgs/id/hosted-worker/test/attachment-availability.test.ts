import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import { test } from "node:test";
import { exportAttachmentPage, MAX_EXPORT_BYTES } from "../src/attachment-export.ts";
import { sha256Hex } from "../src/object-plane.ts";
import { attachmentPage, type AttachmentSource } from "../src/attachment-availability.ts";
import { R2ObjectPlaneAdapter } from "../src/object-plane-r2.ts";
import { REFERENCE_SCHEMA_STATEMENTS, type Partition } from "../src/references.ts";

const partition: Partition = { jurisdiction: "us", tier: "tenant-private" };
const ids = Array.from({ length: 7 }, (_, i) => String(i + 1).repeat(64));

function fixture(values = ids) {
  const sql = new DatabaseSync(":memory:");
  for (const statement of REFERENCE_SCHEMA_STATEMENTS) sql.exec(statement);
  const add = sql.prepare("INSERT INTO content_reference VALUES (?, ?, ?, ?, 'standard', ?, 'now', ?)");
  for (const [i, id] of values.entries()) {
    add.run(String(i), id, i === 4 ? "eu" : "us", i === 5 ? "public" : partition.tier, "a", i === 6 ? "gone" : null);
  }
  add.run("duplicate", values[0], "us", partition.tier, "b", null);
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
      assert.deepEqual(
        probes,
        ids.slice(0, 4).map((id) => `objects/us/tenant-private/${id}`),
      );
    }
  }
  sql.close();
});

test("invalid partitions, cursors, rows and provider errors cannot become a clean report", async () => {
  // Oracle: no probes on invalid input or SQL failure, no provider message in the result.
  let queries = 0;
  let probes = 0;
  const plane = {
    partition,
    head: async () => {
      probes++;
      return null;
    },
  };
  const source: AttachmentSource = {
    backend: "turso",
    partition,
    db: {
      execute: async () => {
        queries++;
        throw new Error("provider detail");
      },
    },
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

async function exportFixture() {
  const payloads = [new Uint8Array(), new Uint8Array([1]), new Uint8Array([1, 2]), new Uint8Array([1, 2, 3])];
  const data = new Map(await Promise.all(payloads.map(async (b) => [await sha256Hex(b), b] as const)));
  const sorted = [...data.keys()].sort();
  const { sql, sources } = fixture(sorted);
  const reads: string[] = [];
  const cancelled: string[] = [];
  const adapter = (corrupt = false, fallback = false, delta = 0) => {
    const bucket = (primary: boolean) => ({
      head: assert.fail,
      put: assert.fail,
      delete: assert.fail,
      list: assert.fail,
      get: async (key: string) => {
        const id = key.split("/").at(-1)!;
        reads.push(id);
        const bytes = data.get(id);
        if (!bytes) return null;
        const size = bytes.length + delta;
        const body = new ReadableStream<Uint8Array>(
          {
            start(controller) {
              const actual = primary && corrupt ? new Uint8Array(bytes.length) : bytes;
              for (const octet of actual) controller.enqueue(Uint8Array.of(octet));
            },
            pull(controller) {
              controller.close();
            },
            cancel() {
              cancelled.push(id);
            },
          },
          { highWaterMark: 0 },
        );
        return { body, size };
      },
    });
    return new R2ObjectPlaneAdapter({
      partition,
      capabilityKey: new Uint8Array(32),
      bucket: bucket(true),
      replicas: fallback ? [{ bucket: bucket(false) }] : [],
    });
  };
  const plane = adapter();
  const grant = (contentId: string) => plane.mintCapability({ contentId, expiresAt: "2099-01-01T00:00:00Z" });
  return { sql, sources, sorted, data, reads, cancelled, adapter, plane, grant };
}

test("oracle: every D1 and Turso export page order reconstructs the original content-addressed map", async () => {
  const { sql, sources, sorted, data, reads, adapter, grant } = await exportFixture();
  for (const source of sources) {
    for (let limit = 1; limit <= 20; limit++) {
      const recovered: string[] = [];
      const plane = adapter(true, true);
      let after: string | undefined;
      do {
        const page = await exportAttachmentPage(source, plane, grant, { limit, after, maxBytes: 6 });
        assert.ok(page.ok);
        assert.equal(
          page.value.sizeBytes,
          page.value.objects.reduce((sum, o) => sum + o.bytes.length, 0),
        );
        assert.deepEqual(page.value.partition, partition);
        for (const item of page.value.objects) {
          assert.deepEqual(item.bytes, data.get(item.contentId));
          assert.equal(item.servedFromReplica, item.bytes.length ? 1 : 0);
          recovered.push(item.contentId);
        }
        after = page.value.next ?? undefined;
      } while (after);
      assert.deepEqual(recovered, sorted);
    }
  }
  assert.ok(reads.length > 0);
  sql.close();
});

test("oracle: rejected grants never read bytes and a later refusal never releases a partial page", async () => {
  const {
    sql,
    sources: [source],
    sorted,
    reads,
    plane,
    grant,
  } = await exportFixture();
  const valid = await grant(sorted[0]);
  const denied = { ok: false, refusal: { kind: "attachment", reason: "denied" } };
  for (const value of [
    null,
    { ...valid, mac: "bad" },
    await grant(sorted[1]),
    await plane.mintCapability({ contentId: sorted[0], expiresAt: "2000-01-01" }),
    await plane.mintCapability({ contentId: sorted[0], expiresAt: "2099-01-01", rangeStart: 0, rangeEnd: 1 }),
  ]) {
    assert.deepEqual(await exportAttachmentPage(source, plane, async () => value), denied);
  }
  for (const maxBytes of [0, -1, 1.5, MAX_EXPORT_BYTES + 1]) {
    assert.equal((await exportAttachmentPage(source, plane, grant, { maxBytes })).ok, false);
  }
  assert.deepEqual(reads, []);
  assert.deepEqual(
    await exportAttachmentPage(source, plane, async (id) => (id === sorted[1] ? null : grant(id))),
    denied,
  );
  assert.deepEqual(reads, [sorted[0]]);
  sql.close();
});

test("oracle: cap is cumulative, stream length must match and read errors never count as absence", async () => {
  const {
    sql,
    sources: [source],
    data,
    sorted,
    cancelled,
    adapter,
    plane,
    grant,
  } = await exportFixture();
  const tooLarge = await exportAttachmentPage(source, plane, grant, { maxBytes: 5 });
  assert.deepEqual(tooLarge, { ok: false, refusal: { kind: "attachment", reason: "byte_limit" } });
  assert.equal(cancelled.length, 1);
  const absent = { ok: false, refusal: { kind: "attachment", reason: "no_verified_copy" } };
  for (const bad of [adapter(true), adapter(false, false, 1), adapter(false, false, -1)]) {
    assert.deepEqual(await exportAttachmentPage(source, bad, grant), absent);
  }
  const outage = await exportAttachmentPage(
    source,
    {
      partition,
      async readBounded() {
        throw new Error("private provider diagnostic");
      },
    },
    grant,
  );
  assert.ok(!outage.ok && outage.refusal.kind === "unavailable");
  assert.doesNotMatch(JSON.stringify(outage), /private provider/);
  data.delete(sorted.at(-1)!);
  assert.deepEqual(await exportAttachmentPage(source, plane, grant), absent);
  sql.close();
});

test("attachmentPage probes object-plane heads concurrently while preserving page order", async () => {
  const { sources, sql } = fixture();
  let inFlight = 0;
  let maxInFlight = 0;
  const plane = {
    partition,
    head: async (contentId: string) => {
      inFlight++;
      maxInFlight = Math.max(maxInFlight, inFlight);
      await new Promise((resolve) => setTimeout(resolve, 10));
      inFlight--;
      if (contentId === ids[0]) return { contentId, size: 1, servedFromReplica: 0 };
      if (contentId === ids[1]) return { contentId, size: 1, servedFromReplica: 1 };
      if (contentId === ids[2]) return null;
      throw new Error("transient outage");
    },
  };
  const page = await attachmentPage(sources[0], plane, { limit: 4 });
  assert.ok(page.ok);
  assert.equal(maxInFlight, 4, "all page HEAD probes should run concurrently");
  assert.deepEqual(page.value.items, [
    { contentId: ids[0], state: "primary" },
    { contentId: ids[1], state: "replica" },
    { contentId: ids[2], state: "missing" },
    { contentId: ids[3], state: "unknown" },
  ]);
  assert.deepEqual(page.value.counts, { primary: 1, replica: 1, missing: 1, unknown: 1 });
  sql.close();
});
