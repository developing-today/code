import { describe, expect, test } from "bun:test";
import { Database } from "bun:sqlite";
import {
  createPmMetadataStore,
  diffPmMetadata,
  getPmMetadata,
  parsePmMetadata,
  PM_METADATA_STORE_DDL,
  queryPmMetadata,
  upsertPmMetadata,
  type JsonObject,
  type PmMetadataRecord,
  type PmMetadataRow,
} from "../src/metadata-store.ts";

describe("PM Metadata schema v1 adapter", () => {
  test("keeps the complete section-12 object and extracts registered query fields", () => {
    const source = {
      pm_meta: 1,
      direct_parent: { repo: "developing-today/code", number: 3447, kind: "epic" },
      links: [{ target: { repo: "developing-today/code", number: 123 }, relation: "parent", status: "historical" }],
      provenance: { queue_id: "q-7", session_id: "ses_A9", lane: "oc-code-03", host: "build-host" },
      new_classifier_data: { score: 0.75 },
    };

    const result = parsePmMetadata(source);
    expect(result.ok).toBe(true);
    if (!result.ok) return;
    expect(result.value.metadata).toEqual(source);
    expect(result.value.schemaVersion).toBe(1);
    expect(result.value.indexes).toEqual({
      directParentRepo: "developing-today/code",
      directParentNumber: 3447,
      sessionId: "ses_A9",
      lane: "oc-code-03",
      host: "build-host",
      queueId: "q-7",
      links: [{ targetRepo: "developing-today/code", targetNumber: 123, relation: "parent", status: "historical" }],
    });
    expect(result.value.extras).toEqual({ new_classifier_data: { score: 0.75 } });
  });

  test("preserves optional absence and relocates wrong-typed registered values to extras", () => {
    const result = parsePmMetadata({ pm_meta: 1, direct_parent: false, provenance: { lane: 7, future_flag: true }, links: ["bad-link"] });
    expect(result.ok).toBe(true);
    if (!result.ok) return;
    expect(result.value.indexes.directParentRepo).toBeUndefined();
    expect(result.value.indexes.sessionId).toBeUndefined();
    expect(result.value.extras).toEqual({
      direct_parent: false,
      "provenance.lane": 7,
      "provenance.future_flag": true,
      "links.0": "bad-link",
    });
    expect(result.value.metadata).toEqual({
      pm_meta: 1,
      direct_parent: false,
      provenance: { lane: 7, future_flag: true },
      links: ["bad-link"],
    });
  });

  test("rejects unknown versions rather than silently extracting with the v1 adapter", () => {
    expect(parsePmMetadata({ pm_meta: 2 })).toMatchObject({ ok: false });
    expect(parsePmMetadata({ direct_parent: null })).toMatchObject({ ok: false });
  });

  test("creates versioned source rows and indexed link/query fields", () => {
    const db = new Database(":memory:");
    try {
      for (const statement of PM_METADATA_STORE_DDL) db.exec(statement);
      const columns = db.query("PRAGMA table_info(pm_metadata_items)").all() as { name: string }[];
      const names = new Set(columns.map((column) => column.name));
      expect(names.has("artifact_id")).toBe(true);
      expect(names.has("source_url")).toBe(true);
      expect(names.has("schema_version")).toBe(true);
      expect(names.has("metadata_json")).toBe(true);
      expect(names.has("extras_json")).toBe(true);
      const indexes = db.query("PRAGMA index_list(pm_metadata_items)").all() as { name: string }[];
      expect(new Set(indexes.map((index) => index.name))).toEqual(new Set([
        "pm_metadata_parent_idx", "pm_metadata_session_idx", "pm_metadata_lane_idx",
        "pm_metadata_host_idx", "pm_metadata_queue_idx", "sqlite_autoindex_pm_metadata_items_1",
      ]));
      const linkIndexes = db.query("PRAGMA index_list(pm_metadata_links)").all() as { name: string }[];
      expect(new Set(linkIndexes.map((index) => index.name))).toEqual(new Set([
        "pm_metadata_link_status_idx", "pm_metadata_link_target_idx",
        "sqlite_autoindex_pm_metadata_links_1",
      ]));
    } finally {
      db.close();
    }
  });

  test("upserts and reads a versioned record idempotently by artifact identity", () => {
    const db = new Database(":memory:");
    try {
      createPmMetadataStore(db);
      const source = {
        pm_meta: 1,
        direct_parent: { repo: "developing-today/code", number: 3447, kind: "epic" },
        links: [{ target: { repo: "developing-today/code", number: 123 }, relation: "parent", status: "historical" }],
        provenance: { queue_id: "q-7", session_id: "ses_A9", lane: "oc-code-03", host: "build-host" },
        extras: { classifier: { score: 0.75 } },
      };
      const parsed = parsePmMetadata(source);
      expect(parsed.ok).toBe(true);
      if (!parsed.ok) return;
      const record = {
        artifactId: "sha256:sample-metadata-1",
        repo: "developing-today/code",
        itemNumber: 9074,
        itemKind: "issue",
        sourceUrl: "https://github.com/developing-today/code/issues/9074",
        parsed: parsed.value,
        sourceUpdatedAt: "2026-11-23T03:00:00Z",
      };

      // Oracle: artifact identity is the primary key. Replaying the same
      // source replaces one row and its derived links; it never creates a
      // second row or duplicate link, and the read reconstructs the parsed
      // source exactly enough for the query projection.
      upsertPmMetadata(db, record);
      upsertPmMetadata(db, record);

      expect(db.query("SELECT COUNT(*) AS count FROM pm_metadata_items").get()).toEqual({ count: 1 });
      expect(db.query("SELECT COUNT(*) AS count FROM pm_metadata_links").get()).toEqual({ count: 1 });
      expect(getPmMetadata(db, record.artifactId)).toMatchObject({
        artifactId: record.artifactId,
        repo: record.repo,
        itemNumber: record.itemNumber,
        itemKind: record.itemKind,
        sourceUrl: record.sourceUrl,
        schemaVersion: 1,
        metadata: source,
        indexes: parsed.value.indexes,
      });

      const changedSource = { ...source, links: [] };
      const changed = parsePmMetadata(changedSource);
      expect(changed.ok).toBe(true);
      if (!changed.ok) return;
      upsertPmMetadata(db, { ...record, parsed: changed.value, sourceUpdatedAt: "2026-11-23T04:00:00Z" });
      expect(db.query("SELECT COUNT(*) AS count FROM pm_metadata_items").get()).toEqual({ count: 1 });
      expect(db.query("SELECT COUNT(*) AS count FROM pm_metadata_links").get()).toEqual({ count: 0 });
      expect(getPmMetadata(db, record.artifactId)?.indexes.links).toEqual([]);
    } finally {
      db.close();
    }
  });
});

describe("PM Metadata query surface + divergence (section 15)", () => {
  // Hand-checked sample: five items whose Metadata bodies are written
  // out below. Every expected set in this block was derived by reading
  // the sample bodies, not by running the query code — the sample is
  // the oracle for the five section-13 filter verbs.
  const sampleSources: Record<string, JsonObject> = {
    a: {
      pm_meta: 1,
      direct_parent: { repo: "developing-today/code", number: 3447, kind: "epic" },
      links: [{ target: { repo: "developing-today/code", number: 3447 }, relation: "parent", status: "current" }],
      provenance: { queue_id: "q-1", session_id: "ses_A", lane: "oc-code-03", host: "amd-6" },
    },
    b: {
      pm_meta: 1,
      direct_parent: { repo: "developing-today/code", number: 3447, kind: "epic" },
      links: [{ target: { repo: "developing-today/code", number: 3447 }, relation: "parent", status: "historical" }],
      provenance: { queue_id: "q-2", session_id: "ses_A", lane: "oc-code-03", host: "amd-6" },
    },
    c: {
      pm_meta: 1,
      direct_parent: { repo: "developing-today/code", number: 2056, kind: "epic" },
      links: [],
      provenance: { queue_id: "q-3", session_id: "ses_B", lane: "lane-fv", host: "amd-6" },
    },
    d: {
      pm_meta: 1,
      links: [{ target: { repo: "developing-today/code", number: 9494 }, relation: "blocks", status: "current" }],
      provenance: { session_id: "ses_B", lane: "lane-fv", host: "sandbox" },
    },
    e: {
      pm_meta: 1,
      direct_parent: { repo: "developing-today/code", number: 3447, kind: "epic" },
      provenance: { session_id: "ses_C", lane: "oc-code-05", host: "sandbox" },
    },
  };
  const sampleItems: Record<string, { repo: string; itemNumber: number; itemKind: string }> = {
    a: { repo: "developing-today/code", itemNumber: 100, itemKind: "issue" },
    b: { repo: "developing-today/code", itemNumber: 101, itemKind: "issue" },
    c: { repo: "developing-today/code", itemNumber: 102, itemKind: "pr" },
    d: { repo: "dezren39/fleet", itemNumber: 103, itemKind: "issue" },
    e: { repo: "developing-today/code", itemNumber: 104, itemKind: "issue" },
  };

  const sampleRecord = (key: string, source?: JsonObject): PmMetadataRecord => {
    const item = sampleItems[key]!;
    const parsed = parsePmMetadata(source ?? sampleSources[key]);
    if (!parsed.ok) throw new Error(`sample ${key} must parse: ${parsed.error}`);
    return {
      artifactId: `sample:${key}`,
      repo: item.repo,
      itemNumber: item.itemNumber,
      itemKind: item.itemKind,
      sourceUrl: `https://github.com/${item.repo}/${item.itemKind === "pr" ? "pull" : "issues"}/${item.itemNumber}`,
      parsed: parsed.value,
    };
  };

  const seededDb = (): Database => {
    const db = new Database(":memory:");
    createPmMetadataStore(db);
    for (const key of Object.keys(sampleSources)) upsertPmMetadata(db, sampleRecord(key));
    return db;
  };

  const ids = (rows: PmMetadataRow[]): string[] => rows.map((row) => row.artifactId);

  test("filters by direct parent, session, lane, host, queue and link status against the hand-checked sample", () => {
    const db = seededDb();
    try {
      // No filter: every row, in the documented stable order.
      expect(ids(queryPmMetadata(db, {}))).toEqual(["sample:a", "sample:b", "sample:c", "sample:e", "sample:d"]);
      // By direct parent.
      expect(ids(queryPmMetadata(db, { directParentRepo: "developing-today/code", directParentNumber: 3447 }))).toEqual([
        "sample:a",
        "sample:b",
        "sample:e",
      ]);
      expect(ids(queryPmMetadata(db, { directParentRepo: "developing-today/code", directParentNumber: 2056 }))).toEqual([
        "sample:c",
      ]);
      // By session.
      expect(ids(queryPmMetadata(db, { sessionId: "ses_A" }))).toEqual(["sample:a", "sample:b"]);
      expect(ids(queryPmMetadata(db, { sessionId: "ses_B" }))).toEqual(["sample:c", "sample:d"]);
      // By lane.
      expect(ids(queryPmMetadata(db, { lane: "oc-code-03" }))).toEqual(["sample:a", "sample:b"]);
      expect(ids(queryPmMetadata(db, { lane: "lane-fv" }))).toEqual(["sample:c", "sample:d"]);
      // By host.
      expect(ids(queryPmMetadata(db, { host: "amd-6" }))).toEqual(["sample:a", "sample:b", "sample:c"]);
      expect(ids(queryPmMetadata(db, { host: "sandbox" }))).toEqual(["sample:e", "sample:d"]);
      // By queue id.
      expect(ids(queryPmMetadata(db, { queueId: "q-2" }))).toEqual(["sample:b"]);
      // By link status / relation.
      expect(ids(queryPmMetadata(db, { linkStatus: "current" }))).toEqual(["sample:a", "sample:d"]);
      expect(ids(queryPmMetadata(db, { linkStatus: "historical" }))).toEqual(["sample:b"]);
      expect(ids(queryPmMetadata(db, { linkRelation: "parent" }))).toEqual(["sample:a", "sample:b"]);
      expect(ids(queryPmMetadata(db, { linkRelation: "blocks" }))).toEqual(["sample:d"]);
      // Filters combine with AND.
      expect(ids(queryPmMetadata(db, { lane: "lane-fv", host: "amd-6" }))).toEqual(["sample:c"]);
      expect(ids(queryPmMetadata(db, { directParentRepo: "developing-today/code", directParentNumber: 3447, linkStatus: "current" }))).toEqual([
        "sample:a",
      ]);
      // A half-specified parent is a malformed filter, not an empty result.
      expect(() => queryPmMetadata(db, { directParentRepo: "developing-today/code" })).toThrow();
      expect(() => queryPmMetadata(db, { directParentNumber: 3447 })).toThrow();
    } finally {
      db.close();
    }
  });

  test("reports body-vs-DB divergence with the body winning on content", () => {
    const db = seededDb();
    try {
      // Stored row matches its body: no divergence.
      expect(diffPmMetadata(db, sampleRecord("a"))).toBeNull();

      // Body edited after ingestion (lane moved): the report names the
      // content and its extracted projection, with both values.
      const movedSource = {
        ...sampleSources.a,
        provenance: { queue_id: "q-1", session_id: "ses_A", lane: "oc-code-09", host: "amd-6" },
      } as JsonObject;
      const moved = sampleRecord("a", movedSource);
      const divergence = diffPmMetadata(db, moved);
      expect(divergence?.artifactId).toBe("sample:a");
      expect(divergence?.fields.map((field) => field.field)).toEqual(["metadata", "lane"]);
      expect(divergence?.fields.find((field) => field.field === "lane")).toMatchObject({
        dbValue: "oc-code-03",
        bodyValue: "oc-code-09",
      });

      // A link-status edit diverges on metadata + links only.
      const relinkedSource = {
        ...sampleSources.a,
        links: [{ target: { repo: "developing-today/code", number: 3447 }, relation: "parent", status: "historical" }],
      } as JsonObject;
      expect(diffPmMetadata(db, sampleRecord("a", relinkedSource))?.fields.map((field) => field.field)).toEqual([
        "metadata",
        "links",
      ]);

      // A body with no DB row is a presence divergence.
      const ghost = { ...sampleRecord("a"), artifactId: "sample:ghost" };
      expect(diffPmMetadata(db, ghost)?.fields).toEqual([{ field: "presence", dbValue: "missing", bodyValue: "present" }]);

      // Body wins: healing is a rebuild from the body. After the upsert
      // the divergence is gone and queries serve the body's values.
      upsertPmMetadata(db, moved);
      expect(diffPmMetadata(db, moved)).toBeNull();
      expect(ids(queryPmMetadata(db, { lane: "oc-code-09" }))).toEqual(["sample:a"]);
      expect(ids(queryPmMetadata(db, { lane: "oc-code-03" }))).toEqual(["sample:b"]);
    } finally {
      db.close();
    }
  });
});
