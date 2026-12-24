import assert from "node:assert/strict";
import test from "node:test";
import {
  countPublishedByTenant,
  publishIndexStatsForTenant,
  type PublishIndexSql,
} from "../src/publish-index.ts";

function mockSql(
  handler: (query: string, params: (string | number | null)[]) => Record<string, unknown>[],
): PublishIndexSql {
  return {
    exec(query, ...params) {
      return { toArray: () => handler(query, params) };
    },
  };
}

test("countPublishedByTenant scopes query to tenant and optional kind", () => {
  const calls: { query: string; params: (string | number | null)[] }[] = [];
  const sql = mockSql((query, params) => {
    calls.push({ query, params });
    return [{ n: params.length === 2 ? 3 : 7 }];
  });

  assert.equal(countPublishedByTenant(sql, "tenant-a"), 7);
  assert.equal(countPublishedByTenant(sql, "tenant-a", "document"), 3);
  assert.equal(calls.length, 2);
  assert.deepEqual(calls[0]!.params, ["tenant-a"]);
  assert.deepEqual(calls[1]!.params, ["tenant-a", "document"]);
  assert.match(calls[0]!.query, /r\.retracted_at IS NULL/);
  assert.match(calls[1]!.query, /e\.kind = \?/);
});

test("countPublishedByTenant rejects unknown publish kinds", () => {
  const sql = mockSql(() => [{ n: 1 }]);
  assert.throws(() => countPublishedByTenant(sql, "tenant-a", "bogus"), /unknown publish kind/);
});

test("publishIndexStatsForTenant aggregates per-kind counts and ignores zero rows", () => {
  const sql = mockSql((query, params) => {
    assert.deepEqual(params, ["tenant-b"]);
    assert.match(query, /GROUP BY e\.kind/);
    return [
      { kind: "document", n: 4 },
      { kind: "note", n: 2 },
      { kind: "tag", n: 0 },
    ];
  });

  const stats = publishIndexStatsForTenant(sql, "tenant-b");
  assert.deepEqual(stats, {
    tenantId: "tenant-b",
    liveEntries: 6,
    byKind: { document: 4, note: 2 },
  });
});
