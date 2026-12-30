import { test } from "node:test";
import assert from "node:assert/strict";
import {
  DEFAULT_PUBLISH_LIST_LIMIT,
  MAX_PUBLISH_LIST_LIMIT,
  PUBLISH_INDEX_SCHEMA_STATEMENTS,
  PUBLISH_KINDS,
  countPublishedByTenant,
  isValidContentHash,
  isValidPublishKind,
  listPublishedByTenant,
  lookupPublishBatch,
  lookupPublishById,
  publishPreimage,
  type PublishIndexSql,
  type PublishInput,
} from "../src/publish-index.ts";

function makeInput(overrides: Partial<PublishInput> = {}): PublishInput {
  return {
    tenantId: "tenant-alpha",
    publisherBindingId: "bind-pub-1",
    contentHash: "a".repeat(64),
    kind: "document",
    artifact: {
      envelopeId: "env-001",
      digest: "b".repeat(64),
      artifactBytes: new Uint8Array([1, 2, 3]),
      signerKeyHex: "c".repeat(64),
      signatureHex: "d".repeat(128),
    },
    ...overrides,
  };
}

test("publishPreimage is domain-separated, deterministic, and length-prefixed against concatenation collisions", () => {
  const a = publishPreimage(makeInput({ tenantId: "ab", publisherBindingId: "cd" }));
  const b = publishPreimage(makeInput({ tenantId: "abc", publisherBindingId: "d" }));
  const a2 = publishPreimage(makeInput({ tenantId: "ab", publisherBindingId: "cd" }));

  assert.deepEqual(a, a2);
  assert.notDeepEqual(a, b);
  const prefix = new TextDecoder().decode(a.slice(0, 28));
  assert.equal(prefix, "id/hosted-tenancy/publish/v1");
});

test("vocabulary, hash validators, and schema constants match closed contract", () => {
  assert.deepEqual([...PUBLISH_KINDS], ["document", "note", "tag", "artifact"]);
  assert.equal(DEFAULT_PUBLISH_LIST_LIMIT, 100);
  assert.equal(MAX_PUBLISH_LIST_LIMIT, 500);
  assert.equal(PUBLISH_INDEX_SCHEMA_STATEMENTS.length, 3);

  for (const kind of PUBLISH_KINDS) {
    assert.equal(isValidPublishKind(kind), true);
  }
  assert.equal(isValidPublishKind("binary"), false);
  assert.equal(isValidPublishKind(""), false);

  assert.equal(isValidContentHash("0123456789abcdef".repeat(4)), true);
  assert.equal(isValidContentHash("0123456789ABCDEF".repeat(4)), false);
  assert.equal(isValidContentHash("0".repeat(63)), false);
  assert.equal(isValidContentHash("0".repeat(65)), false);
});

test("read helpers enforce limit/kind validation and chunk batch lookups at scale", () => {
  const queries: string[] = [];
  const fakeSql: PublishIndexSql = {
    exec(query: string) {
      queries.push(query);
      return { toArray: () => [] };
    },
  };

  assert.throws(() => listPublishedByTenant(fakeSql, "t1", { limit: 0 }));
  assert.throws(() => listPublishedByTenant(fakeSql, "t1", { limit: MAX_PUBLISH_LIST_LIMIT + 1 }));
  assert.throws(() => listPublishedByTenant(fakeSql, "t1", { kind: "unknown" }));
  assert.throws(() => countPublishedByTenant(fakeSql, "t1", "unknown"));

  // Blank publishId short-circuits before hitting SQL.
  assert.equal(lookupPublishById(fakeSql, "   "), null);
  assert.equal(queries.length, 0);

  // Empty batch short-circuits with zero SQL queries.
  assert.equal(lookupPublishBatch(fakeSql, []).size, 0);
  assert.equal(queries.length, 0);

  // 250 unique hashes (plus duplicates) execute in 3 chunks (100 + 100 + 50).
  const hashes: string[] = [];
  for (let i = 0; i < 250; i++) {
    const h = i.toString(16).padStart(64, "0");
    hashes.push(h, h);
  }
  const map = lookupPublishBatch(fakeSql, hashes);
  assert.equal(map.size, 0);
  assert.equal(queries.length, 3);
});
