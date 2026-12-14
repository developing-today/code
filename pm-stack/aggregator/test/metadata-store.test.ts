import { describe, expect, test } from "bun:test";
import { Database } from "bun:sqlite";
import {
  createPmMetadataStore,
  getPmMetadata,
  parsePmMetadata,
  PM_METADATA_COERCIONS,
  PM_METADATA_STORE_DDL,
  projectPmMetadata,
  upsertPmMetadata,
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
    const result = parsePmMetadata({
      pm_meta: 1,
      direct_parent: false,
      provenance: { lane: 7, future_flag: true },
      links: ["bad-link"],
    });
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
      expect(new Set(indexes.map((index) => index.name))).toEqual(
        new Set([
          "pm_metadata_parent_idx",
          "pm_metadata_session_idx",
          "pm_metadata_lane_idx",
          "pm_metadata_host_idx",
          "pm_metadata_queue_idx",
          "sqlite_autoindex_pm_metadata_items_1",
        ]),
      );
      const linkIndexes = db.query("PRAGMA index_list(pm_metadata_links)").all() as { name: string }[];
      expect(new Set(linkIndexes.map((index) => index.name))).toEqual(
        new Set(["pm_metadata_link_status_idx", "pm_metadata_link_target_idx", "sqlite_autoindex_pm_metadata_links_1"]),
      );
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

  test("unchanged artifact replays issue no row writes and one changed link updates only its row", () => {
    const db = new Database(":memory:");
    try {
      createPmMetadataStore(db);
      const source = {
        pm_meta: 1,
        links: [
          { target: { repo: "developing-today/code", number: 123 }, relation: "parent", status: "active" },
          { target: { repo: "developing-today/code", number: 456 }, relation: "blocks", status: "active" },
        ],
      };
      const parsed = parsePmMetadata(source);
      expect(parsed.ok).toBe(true);
      if (!parsed.ok) return;
      const record = {
        artifactId: "sha256:metadata-write-audit",
        repo: "developing-today/code",
        itemNumber: 14865,
        itemKind: "issue",
        sourceUrl: "https://github.com/developing-today/code/issues/14865",
        parsed: parsed.value,
        sourceUpdatedAt: "2026-11-24T00:00:00Z",
      };
      upsertPmMetadata(db, record);

      // Oracle: SQL triggers record each persisted row mutation. An exact
      // replay must mutate zero rows; changing one derived link may update
      // only its source row and that one indexed link row.
      db.exec(`
        CREATE TABLE write_audit (table_name TEXT, operation TEXT);
        CREATE TRIGGER audit_item_update AFTER UPDATE ON pm_metadata_items
          BEGIN INSERT INTO write_audit VALUES ('items', 'UPDATE'); END;
        CREATE TRIGGER audit_link_update AFTER UPDATE ON pm_metadata_links
          BEGIN INSERT INTO write_audit VALUES ('links', 'UPDATE'); END;
        CREATE TRIGGER audit_link_delete AFTER DELETE ON pm_metadata_links
          BEGIN INSERT INTO write_audit VALUES ('links', 'DELETE'); END;
        CREATE TRIGGER audit_link_insert AFTER INSERT ON pm_metadata_links
          BEGIN INSERT INTO write_audit VALUES ('links', 'INSERT'); END;
      `);

      upsertPmMetadata(db, record);
      expect(db.query("SELECT table_name, operation FROM write_audit ORDER BY table_name, operation").all()).toEqual(
        [],
      );

      const changedSource = {
        ...source,
        links: source.links.map((link, index) => (index === 1 ? { ...link, status: "historical" } : link)),
      };
      const changed = parsePmMetadata(changedSource);
      expect(changed.ok).toBe(true);
      if (!changed.ok) return;
      upsertPmMetadata(db, { ...record, parsed: changed.value, sourceUpdatedAt: "2026-11-24T01:00:00Z" });
      expect(db.query("SELECT table_name, operation FROM write_audit ORDER BY table_name, operation").all()).toEqual([
        { table_name: "items", operation: "UPDATE" },
        { table_name: "links", operation: "UPDATE" },
      ]);
      expect(getPmMetadata(db, record.artifactId)?.indexes.links).toEqual(changed.value.indexes.links);
    } finally {
      db.close();
    }
  });

  test("an older source snapshot changes neither the row nor derived links", () => {
    const db = new Database(":memory:");
    try {
      createPmMetadataStore(db);
      const newerSource = {
        pm_meta: 1,
        direct_parent: { repo: "developing-today/code", number: 3447, kind: "epic" },
        links: [{ target: { repo: "developing-today/code", number: 123 }, relation: "parent", status: "active" }],
      };
      const newer = parsePmMetadata(newerSource);
      expect(newer.ok).toBe(true);
      if (!newer.ok) return;
      const newerRecord = {
        artifactId: "sha256:metadata-monotonic",
        repo: "developing-today/code",
        itemNumber: 16012,
        itemKind: "issue",
        sourceUrl: "https://github.com/developing-today/code/issues/16012",
        parsed: newer.value,
        sourceUpdatedAt: "2026-11-25T10:00:00Z",
      };
      upsertPmMetadata(db, newerRecord);

      // A delayed older snapshot (stale dual-ingestion delivery) carries
      // different content but must not roll the stored row or links back.
      const olderSource = {
        pm_meta: 1,
        direct_parent: { repo: "developing-today/code", number: 9999, kind: "epic" },
        links: [{ target: { repo: "developing-today/code", number: 456 }, relation: "blocks", status: "active" }],
      };
      const older = parsePmMetadata(olderSource);
      expect(older.ok).toBe(true);
      if (!older.ok) return;
      upsertPmMetadata(db, { ...newerRecord, parsed: older.value, sourceUpdatedAt: "2026-11-25T09:00:00Z" });

      // Oracle (#16012): inside the transaction, an incoming snapshot older
      // than the stored source_updated_at changes neither the item row nor
      // its derived links; equal snapshots remain idempotent.
      const stored = getPmMetadata(db, newerRecord.artifactId);
      expect(stored?.sourceUpdatedAt).toBe("2026-11-25T10:00:00Z");
      expect(stored?.indexes.directParentNumber).toBe(3447);
      expect(stored?.indexes.links).toEqual(newer.value.indexes.links);
      expect(db.query("SELECT COUNT(*) AS count FROM pm_metadata_links").get()).toEqual({ count: 1 });

      // Replaying the newer snapshot verbatim stays idempotent.
      upsertPmMetadata(db, newerRecord);
      expect(getPmMetadata(db, newerRecord.artifactId)?.indexes.directParentNumber).toBe(3447);
      expect(db.query("SELECT COUNT(*) AS count FROM pm_metadata_links").get()).toEqual({ count: 1 });

      // A snapshot without a comparable timestamp keeps replace behavior.
      const timeless = parsePmMetadata(newerSource);
      expect(timeless.ok).toBe(true);
      if (!timeless.ok) return;
      upsertPmMetadata(db, { ...newerRecord, parsed: timeless.value, sourceUpdatedAt: undefined });
      expect(db.query("SELECT COUNT(*) AS count FROM pm_metadata_items").get()).toEqual({ count: 1 });
    } finally {
      db.close();
    }
  });
});

describe("PM Metadata canonical projection (design §3.2, #19510)", () => {
  // Oracle: the `expected_projection` fixtures in the #9095 conformance
  // set (doc/2026-11-21T17-56-24Z_design_atlas_metadata_schema_v1/
  // fixtures/pm-metadata-v1.json), asserted identically by the fleet
  // crate's projection test. The two cases below are those fixtures'
  // blocks and expected projections, verbatim.
  test("projects unknown keys into extras (pm-v1-unknown-keys fixture)", () => {
    const source = {
      pm_meta: 1,
      direct_parent: null,
      links: [],
      lineage: { design: null, roadmap_item: null, priority: null },
      provenance: {},
      extras: {},
      sprint: "2026-W47",
      review: { round: 2, verdict: "accept" },
    };
    const result = projectPmMetadata(source);
    expect(result.ok).toBe(true);
    if (!result.ok) return;
    expect(result.value.metadata).toEqual({
      pm_meta: 1,
      direct_parent: null,
      links: [],
      lineage: { design: null, roadmap_item: null, priority: null },
      provenance: {},
      extras: { sprint: "2026-W47", review: { round: 2, verdict: "accept" } },
    });
    expect(result.value.extras).toEqual({ sprint: "2026-W47", review: { round: 2, verdict: "accept" } });
    expect(result.value.relocations).toEqual([
      { path: "sprint", value: "2026-W47", reason: "unknown-field" },
      { path: "review", value: { round: 2, verdict: "accept" }, reason: "unknown-field" },
    ]);
    // The source object (and therefore its exact-byte artifact ID) is
    // untouched by projection.
    expect(source).toEqual({
      pm_meta: 1,
      direct_parent: null,
      links: [],
      lineage: { design: null, roadmap_item: null, priority: null },
      provenance: {},
      extras: {},
      sprint: "2026-W47",
      review: { round: 2, verdict: "accept" },
    });
  });

  test("projects a type-mismatched links value into extras and defaults the view to [] (pm-v1-type-mismatch fixture)", () => {
    const mismatched = { relation: "parent", target: { repo: "developing-today/code", number: 9060 } };
    const result = projectPmMetadata({ pm_meta: 1, links: mismatched });
    expect(result.ok).toBe(true);
    if (!result.ok) return;
    expect(result.value.metadata).toEqual({ pm_meta: 1, links: [], extras: { links: mismatched } });
    expect(result.value.extras).toEqual({ links: mismatched });
    expect(result.value.relocations).toEqual([{ path: "links", value: mismatched, reason: "type-mismatch" }]);
    expect(result.value.indexes.links).toEqual([]);
  });

  test("flattens existing extras without overwriting them; collisions append to $relocated", () => {
    const result = projectPmMetadata({
      pm_meta: 1,
      extras: { legacy_tool: "metadata-sweeper", links: "already-relocated" },
      legacy_tool: "other-writer",
      links: { relation: "parent" },
    });
    expect(result.ok).toBe(true);
    if (!result.ok) return;
    // Pre-existing extras entries win their keys (§3.2).
    expect(result.value.extras.legacy_tool).toBe("metadata-sweeper");
    expect(result.value.extras.links).toBe("already-relocated");
    // Both colliding values survive, with their paths, in $relocated.
    expect(result.value.extras["$relocated"]).toEqual([
      { path: "links", value: { relation: "parent" }, reason: "type-mismatch" },
      { path: "legacy_tool", value: "other-writer", reason: "unknown-field" },
    ]);
    expect(result.value.metadata.links).toEqual([]);
  });

  test("relocates source keys beginning with $ into $relocated", () => {
    const result = projectPmMetadata({ pm_meta: 1, $custom: 1 });
    expect(result.ok).toBe(true);
    if (!result.ok) return;
    expect(result.value.metadata).toEqual({
      pm_meta: 1,
      extras: { $relocated: [{ path: "$custom", value: 1, reason: "unknown-field" }] },
    });
  });

  // Named test profile for the generic array coercions: it binds a real
  // (known, unindexed) provenance field, never a PM core field, and never
  // coerces `links` from an object into an array.
  const TEST_PROFILE = { coercions: { "provenance.lane_start_issues": "int-array-to-string-array" } };

  test("applies a registered lossless coercion and reports it", () => {
    const source = { pm_meta: 1, provenance: { lane_start_issues: [9060, 9073] } };
    const result = projectPmMetadata(source, TEST_PROFILE);
    expect(result.ok).toBe(true);
    if (!result.ok) return;
    expect(result.value.metadata.provenance).toEqual({ lane_start_issues: ["9060", "9073"] });
    expect(result.value.coercions).toEqual([
      { path: "provenance.lane_start_issues", coercion: "int-array-to-string-array" },
    ]);
    expect(result.value.extras).toEqual({});
    expect(source.provenance.lane_start_issues).toEqual([9060, 9073]);
  });

  test("a partly convertible value moves whole to extras as unconvertible", () => {
    const profile = { coercions: { "provenance.lane_start_issues": "string-array-to-int-array" } };
    for (const bad of [["12", "x7"], ["12", "07"], ["12", 12], ["9007199254740993"]]) {
      const result = projectPmMetadata({ pm_meta: 1, provenance: { lane_start_issues: bad } }, profile);
      expect(result.ok).toBe(true);
      if (!result.ok) return;
      expect(result.value.metadata.provenance).toEqual({});
      expect(result.value.extras).toEqual({ "provenance.lane_start_issues": bad });
      expect(result.value.relocations).toEqual([
        { path: "provenance.lane_start_issues", value: bad, reason: "unconvertible" },
      ]);
      expect(result.value.coercions).toEqual([]);
    }
    // And the fully convertible case succeeds.
    const good = projectPmMetadata({ pm_meta: 1, provenance: { lane_start_issues: ["12", "-3", "0"] } }, profile);
    expect(good.ok).toBe(true);
    if (!good.ok) return;
    expect(good.value.metadata.provenance).toEqual({ lane_start_issues: [12, -3, 0] });
  });

  test("coercion totality + source immutability over generated values (property)", () => {
    // Deterministic generator (seeded LCG): arrays mixing integers,
    // canonical and non-canonical integer strings, floats, and objects.
    let state = 0x19510;
    const next = () => {
      state = (state * 1103515245 + 12345) % 2147483648;
      return state;
    };
    const atoms: unknown[] = [0, 1, -7, 42, "0", "-3", "42", "07", "+1", "1.5", 1.5, "x", {}, null, true];
    const profile = { coercions: { "provenance.lane_start_issues": "string-array-to-int-array" } };
    const coercion = PM_METADATA_COERCIONS["string-array-to-int-array"];
    for (let trial = 0; trial < 200; trial++) {
      const length = next() % 5;
      const value = Array.from({ length }, () => atoms[next() % atoms.length]);
      const source = { pm_meta: 1, provenance: { lane_start_issues: value } };
      const before = JSON.stringify(source);
      const result = projectPmMetadata(source, profile);
      expect(result.ok).toBe(true);
      if (!result.ok) return;
      // Totality: the value is either coerced losslessly (the registered
      // inverse reproduces it exactly) or preserved whole in extras as
      // unconvertible. There is no third outcome.
      if (result.value.coercions.length === 1) {
        const projected = (result.value.metadata.provenance as Record<string, unknown>).lane_start_issues;
        const roundTrip = coercion.revert(projected);
        expect(roundTrip.ok).toBe(true);
        if (roundTrip.ok) expect(roundTrip.value).toEqual(value);
        expect(result.value.extras).toEqual({});
      } else {
        expect(result.value.coercions).toEqual([]);
        expect(result.value.extras).toEqual({ "provenance.lane_start_issues": value });
        expect(result.value.relocations).toEqual([
          { path: "provenance.lane_start_issues", value, reason: "unconvertible" },
        ]);
      }
      // Immutability: projection never rewrites the source object.
      expect(JSON.stringify(source)).toBe(before);
    }
  });

  test("rejects non-objects and unsupported versions like the parser", () => {
    expect(projectPmMetadata([1, 2])).toMatchObject({ ok: false });
    expect(projectPmMetadata({ pm_meta: 2 })).toMatchObject({ ok: false });
    expect(projectPmMetadata({ links: [] })).toMatchObject({ ok: false });
  });
});
