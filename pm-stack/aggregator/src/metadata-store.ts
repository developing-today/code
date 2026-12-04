/** Versioned PM Metadata storage contract for issue #9074. */
import type { Database } from "bun:sqlite";

export type JsonObject = Record<string, unknown>;

export interface MetadataIndexes {
  directParentRepo?: string;
  directParentNumber?: number;
  sessionId?: string;
  lane?: string;
  host?: string;
  queueId?: string;
  links: { targetRepo?: string; targetNumber?: number; relation?: string; status?: string }[];
}

export interface ParsedPmMetadata {
  schemaVersion: number;
  /** Original, complete object; stored verbatim as JSON by the DB layer. */
  metadata: JsonObject;
  /** Unknown keys and values with a registered field's wrong shape. */
  extras: JsonObject;
  indexes: MetadataIndexes;
}

export type ParsePmMetadataResult = { ok: true; value: ParsedPmMetadata } | { ok: false; error: string };

export interface PmMetadataRecord {
  artifactId: string;
  repo: string;
  itemNumber: number;
  itemKind: string;
  sourceUrl: string;
  parsed: ParsedPmMetadata;
  sourceUpdatedAt?: string;
}

export interface PmMetadataRow {
  artifactId: string;
  repo: string;
  itemNumber: number;
  itemKind: string;
  sourceUrl: string;
  schemaVersion: number;
  metadata: JsonObject;
  extras: JsonObject;
  indexes: MetadataIndexes;
  sourceUpdatedAt?: string;
}

export const PM_METADATA_SCHEMA_VERSION = 1;

export const PM_METADATA_STORE_DDL: readonly string[] = [
  `CREATE TABLE IF NOT EXISTS pm_metadata_items (
    artifact_id TEXT PRIMARY KEY,
    repo TEXT NOT NULL,
    item_number INTEGER NOT NULL,
    item_kind TEXT NOT NULL,
    source_url TEXT NOT NULL,
    schema_version INTEGER NOT NULL,
    metadata_json TEXT NOT NULL,
    extras_json TEXT NOT NULL,
    direct_parent_repo TEXT,
    direct_parent_number INTEGER,
    session_id TEXT,
    lane TEXT,
    host TEXT,
    queue_id TEXT,
    links_json TEXT NOT NULL,
    source_updated_at TEXT
  )`,
  "CREATE INDEX IF NOT EXISTS pm_metadata_parent_idx ON pm_metadata_items (direct_parent_repo, direct_parent_number)",
  "CREATE INDEX IF NOT EXISTS pm_metadata_session_idx ON pm_metadata_items (session_id)",
  "CREATE INDEX IF NOT EXISTS pm_metadata_lane_idx ON pm_metadata_items (lane)",
  "CREATE INDEX IF NOT EXISTS pm_metadata_host_idx ON pm_metadata_items (host)",
  "CREATE INDEX IF NOT EXISTS pm_metadata_queue_idx ON pm_metadata_items (queue_id)",
  `CREATE TABLE IF NOT EXISTS pm_metadata_links (
    artifact_id TEXT NOT NULL,
    link_index INTEGER NOT NULL,
    target_repo TEXT,
    target_number INTEGER,
    relation TEXT,
    status TEXT,
    link_json TEXT NOT NULL,
    PRIMARY KEY (artifact_id, link_index)
  )`,
  "CREATE INDEX IF NOT EXISTS pm_metadata_link_status_idx ON pm_metadata_links (status, relation)",
  "CREATE INDEX IF NOT EXISTS pm_metadata_link_target_idx ON pm_metadata_links (target_repo, target_number)",
];

/** Create the metadata tables and their rebuildable query indexes. */
export function createPmMetadataStore(db: Database): void {
  for (const statement of PM_METADATA_STORE_DDL) db.exec(statement);
}

/** Parse an ISO source timestamp to epoch millis; null when absent or unparseable. */
function sourceTimeMs(value: string | undefined): number | null {
  if (value === undefined) return null;
  const time = Date.parse(value);
  return Number.isNaN(time) ? null : time;
}

/**
 * True when the stored row for this artifact carries a newer source
 * timestamp than the incoming snapshot. The check runs inside the
 * caller's `BEGIN IMMEDIATE` transaction, so the read and the guarded
 * write are atomic against concurrent ingestion paths.
 */
function isStaleSnapshot(db: Database, artifactId: string, incoming: string | undefined): boolean {
  const incomingMs = sourceTimeMs(incoming);
  if (incomingMs === null) return false;
  const stored = db.query("SELECT source_updated_at FROM pm_metadata_items WHERE artifact_id = ?").get(artifactId) as {
    source_updated_at: string | null;
  } | null;
  const storedMs =
    stored?.source_updated_at === null || stored?.source_updated_at === undefined
      ? null
      : sourceTimeMs(stored.source_updated_at);
  return storedMs !== null && incomingMs < storedMs;
}

/**
 * Persist one parsed source row. The artifact ID is the identity boundary:
 * replaying an artifact replaces its row and rebuilds its derived link rows.
 * Oracle: one source artifact must have one current row and exactly its
 * current derived links, regardless of replay count.
 *
 * Monotonic source versions (issue #16012): dual ingestion delivers
 * snapshots out of order (an older webhook event can arrive after a newer
 * sweep). Inside this transaction, a snapshot whose `sourceUpdatedAt`
 * predates the stored row changes neither the row nor the derived links;
 * equal snapshots stay idempotent. Snapshots without a comparable
 * timestamp on either side keep the old replace behavior.
 */
export function upsertPmMetadata(db: Database, record: PmMetadataRecord): void {
  if (!nonempty(record.artifactId)) throw new Error("artifactId must be non-empty");
  if (!nonempty(record.repo)) throw new Error("repo must be non-empty");
  if (!positiveInteger(record.itemNumber)) throw new Error("itemNumber must be a positive integer");
  if (!nonempty(record.itemKind)) throw new Error("itemKind must be non-empty");
  if (!nonempty(record.sourceUrl)) throw new Error("sourceUrl must be non-empty");

  const { parsed } = record;
  db.exec("BEGIN IMMEDIATE");
  try {
    if (isStaleSnapshot(db, record.artifactId, record.sourceUpdatedAt)) {
      // An older snapshot lost the race: commit the no-op so the
      // transaction closes cleanly without touching the row or links.
      db.exec("COMMIT");
      return;
    }
    db.query(`
    INSERT INTO pm_metadata_items (
      artifact_id, repo, item_number, item_kind, source_url, schema_version,
      metadata_json, extras_json, direct_parent_repo, direct_parent_number,
      session_id, lane, host, queue_id, links_json, source_updated_at
    ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
    ON CONFLICT(artifact_id) DO UPDATE SET
      repo = excluded.repo,
      item_number = excluded.item_number,
      item_kind = excluded.item_kind,
      source_url = excluded.source_url,
      schema_version = excluded.schema_version,
      metadata_json = excluded.metadata_json,
      extras_json = excluded.extras_json,
      direct_parent_repo = excluded.direct_parent_repo,
      direct_parent_number = excluded.direct_parent_number,
      session_id = excluded.session_id,
      lane = excluded.lane,
      host = excluded.host,
      queue_id = excluded.queue_id,
      links_json = excluded.links_json,
      source_updated_at = excluded.source_updated_at
    WHERE pm_metadata_items.repo IS NOT excluded.repo
      OR pm_metadata_items.item_number IS NOT excluded.item_number
      OR pm_metadata_items.item_kind IS NOT excluded.item_kind
      OR pm_metadata_items.source_url IS NOT excluded.source_url
      OR pm_metadata_items.schema_version IS NOT excluded.schema_version
      OR pm_metadata_items.metadata_json IS NOT excluded.metadata_json
      OR pm_metadata_items.extras_json IS NOT excluded.extras_json
      OR pm_metadata_items.direct_parent_repo IS NOT excluded.direct_parent_repo
      OR pm_metadata_items.direct_parent_number IS NOT excluded.direct_parent_number
      OR pm_metadata_items.session_id IS NOT excluded.session_id
      OR pm_metadata_items.lane IS NOT excluded.lane
      OR pm_metadata_items.host IS NOT excluded.host
      OR pm_metadata_items.queue_id IS NOT excluded.queue_id
      OR pm_metadata_items.links_json IS NOT excluded.links_json
      OR pm_metadata_items.source_updated_at IS NOT excluded.source_updated_at
    `).run(
      record.artifactId,
      record.repo,
      record.itemNumber,
      record.itemKind,
      record.sourceUrl,
      parsed.schemaVersion,
      JSON.stringify(parsed.metadata),
      JSON.stringify(parsed.extras),
      parsed.indexes.directParentRepo ?? null,
      parsed.indexes.directParentNumber ?? null,
      parsed.indexes.sessionId ?? null,
      parsed.indexes.lane ?? null,
      parsed.indexes.host ?? null,
      parsed.indexes.queueId ?? null,
      JSON.stringify(parsed.indexes.links),
      record.sourceUpdatedAt ?? null,
    );

    // Upsert only changed derived rows. A source replay must not delete and
    // recreate every link for an artifact; remove only trailing indexes left
    // behind when the source has fewer links than before.
    const insertLink = db.query(`
    INSERT INTO pm_metadata_links (
      artifact_id, link_index, target_repo, target_number, relation, status, link_json
    ) VALUES (?, ?, ?, ?, ?, ?, ?)
    ON CONFLICT(artifact_id, link_index) DO UPDATE SET
      target_repo = excluded.target_repo,
      target_number = excluded.target_number,
      relation = excluded.relation,
      status = excluded.status,
      link_json = excluded.link_json
    WHERE pm_metadata_links.target_repo IS NOT excluded.target_repo
      OR pm_metadata_links.target_number IS NOT excluded.target_number
      OR pm_metadata_links.relation IS NOT excluded.relation
      OR pm_metadata_links.status IS NOT excluded.status
      OR pm_metadata_links.link_json IS NOT excluded.link_json
    `);
    for (const [linkIndex, link] of parsed.indexes.links.entries()) {
      insertLink.run(
        record.artifactId,
        linkIndex,
        link.targetRepo ?? null,
        link.targetNumber ?? null,
        link.relation ?? null,
        link.status ?? null,
        JSON.stringify(link),
      );
    }
    db.query("DELETE FROM pm_metadata_links WHERE artifact_id = ? AND link_index >= ?").run(
      record.artifactId,
      parsed.indexes.links.length,
    );
    db.exec("COMMIT");
  } catch (error) {
    db.exec("ROLLBACK");
    throw error;
  }
}

const stringOrUndefined = (value: unknown): string | undefined => (typeof value === "string" ? value : undefined);
const numberOrUndefined = (value: unknown): number | undefined => (typeof value === "number" ? value : undefined);

/** Read a source row with its extracted query projection. */
export function getPmMetadata(db: Database, artifactId: string): PmMetadataRow | null {
  const row = db
    .query(`
    SELECT artifact_id, repo, item_number, item_kind, source_url, schema_version,
      metadata_json, extras_json, direct_parent_repo, direct_parent_number,
      session_id, lane, host, queue_id, source_updated_at
    FROM pm_metadata_items WHERE artifact_id = ?
  `)
    .get(artifactId) as Record<string, unknown> | null;
  if (!row) return null;

  const links = db
    .query(`
    SELECT target_repo, target_number, relation, status
    FROM pm_metadata_links WHERE artifact_id = ? ORDER BY link_index
  `)
    .all(artifactId) as Record<string, unknown>[];
  return {
    artifactId: String(row.artifact_id),
    repo: String(row.repo),
    itemNumber: Number(row.item_number),
    itemKind: String(row.item_kind),
    sourceUrl: String(row.source_url),
    schemaVersion: Number(row.schema_version),
    metadata: JSON.parse(String(row.metadata_json)) as JsonObject,
    extras: JSON.parse(String(row.extras_json)) as JsonObject,
    indexes: {
      ...(stringOrUndefined(row.direct_parent_repo) ? { directParentRepo: String(row.direct_parent_repo) } : {}),
      ...(numberOrUndefined(row.direct_parent_number) !== undefined
        ? { directParentNumber: Number(row.direct_parent_number) }
        : {}),
      ...(stringOrUndefined(row.session_id) ? { sessionId: String(row.session_id) } : {}),
      ...(stringOrUndefined(row.lane) ? { lane: String(row.lane) } : {}),
      ...(stringOrUndefined(row.host) ? { host: String(row.host) } : {}),
      ...(stringOrUndefined(row.queue_id) ? { queueId: String(row.queue_id) } : {}),
      links: links.map((link) => ({
        ...(stringOrUndefined(link.target_repo) ? { targetRepo: String(link.target_repo) } : {}),
        ...(numberOrUndefined(link.target_number) !== undefined ? { targetNumber: Number(link.target_number) } : {}),
        ...(stringOrUndefined(link.relation) ? { relation: String(link.relation) } : {}),
        ...(stringOrUndefined(link.status) ? { status: String(link.status) } : {}),
      })),
    },
    ...(stringOrUndefined(row.source_updated_at) ? { sourceUpdatedAt: String(row.source_updated_at) } : {}),
  };
}

const isObject = (value: unknown): value is JsonObject =>
  typeof value === "object" && value !== null && !Array.isArray(value);
const nonempty = (value: unknown): value is string => typeof value === "string" && value.trim().length > 0;
const positiveInteger = (value: unknown): value is number => Number.isSafeInteger(value) && (value as number) > 0;

/**
 * Read a PM Metadata object through its version adapter and extract only
 * registered, correctly shaped query fields. The source object is retained
 * untouched; malformed/unknown fields are preserved in `extras` rather than
 * discarded or guessed. Oracle: the section-12 JSON fixture and #9095's
 * versioned-reader / type-mismatch preservation rules.
 */
export function parsePmMetadata(input: unknown): ParsePmMetadataResult {
  if (!isObject(input)) return { ok: false, error: "Metadata must be a JSON object" };
  const version = input.pm_meta;
  if (!Number.isSafeInteger(version) || (version as number) < 1 || (version as number) > PM_METADATA_SCHEMA_VERSION) {
    return { ok: false, error: `unsupported PM Metadata schema version: ${String(version)}` };
  }

  const extras: JsonObject = {};
  const registered = new Set(["pm_meta", "direct_parent", "links", "lineage", "provenance"]);
  for (const [key, value] of Object.entries(input)) if (!registered.has(key)) extras[key] = value;

  const indexes: MetadataIndexes = { links: [] };
  const parent = input.direct_parent;
  if (parent === undefined || parent === null) {
    // Optional and absent/null are intentionally not collapsed into false.
  } else if (isObject(parent) && nonempty(parent.repo) && positiveInteger(parent.number) && nonempty(parent.kind)) {
    indexes.directParentRepo = parent.repo.trim();
    indexes.directParentNumber = parent.number;
  } else {
    extras.direct_parent = parent;
  }

  const provenance = input.provenance;
  if (provenance === undefined || provenance === null) {
    // Optional forever; absence remains absence.
  } else if (isObject(provenance)) {
    const fields = ["session_id", "lane", "host", "queue_id"] as const;
    const knownProvenance = new Set([
      "queue_id",
      "session_id",
      "lane",
      "host",
      "worktree",
      "picked_up_at",
      "work_started_at",
      "created_at",
      "model",
      "lane_start_issues",
    ]);
    for (const [key, value] of Object.entries(provenance)) {
      if (!knownProvenance.has(key)) extras[`provenance.${key}`] = value;
    }
    for (const field of fields) {
      const value = provenance[field];
      if (value === undefined || value === null) continue;
      if (nonempty(value)) {
        const index = { session_id: "sessionId", lane: "lane", host: "host", queue_id: "queueId" }[field] as
          | "sessionId"
          | "lane"
          | "host"
          | "queueId";
        indexes[index] = value.trim();
      } else {
        extras[`provenance.${field}`] = value;
      }
    }
  } else {
    extras.provenance = provenance;
  }

  const links = input.links;
  if (links === undefined || links === null) {
    // As above, preserve absent versus present values in metadata_json.
  } else if (Array.isArray(links)) {
    indexes.links = links.map((raw, position) => {
      if (!isObject(raw)) {
        extras[`links.${position}`] = raw;
        return {};
      }
      const target = isObject(raw.target) ? raw.target : {};
      if (
        !isObject(raw.target) ||
        !nonempty(target.repo) ||
        !positiveInteger(target.number) ||
        !nonempty(raw.relation) ||
        !nonempty(raw.status)
      ) {
        extras[`links.${position}`] = raw;
      }
      return {
        ...(nonempty(target.repo) ? { targetRepo: target.repo.trim() } : {}),
        ...(positiveInteger(target.number) ? { targetNumber: target.number } : {}),
        ...(nonempty(raw.relation) ? { relation: raw.relation.trim() } : {}),
        ...(nonempty(raw.status) ? { status: raw.status.trim() } : {}),
      };
    });
  } else {
    extras.links = links;
  }

  return { ok: true, value: { schemaVersion: version as number, metadata: input, extras, indexes } };
}

// ---------------------------------------------------------------------------
// Canonical projection (design §3.2 / §7 slice 2; issue #19510)
//
// `parsePmMetadata` preserves the source object in place; the projector is
// the separate canonical view the doctrine specifies: unknown keys and
// wrong-typed declared values relocate into `extras`, the source's own
// `extras` entries flatten in first and are never overwritten (a colliding
// relocation appends to the reserved `extras["$relocated"]` array), and the
// source object is never mutated. Oracle: design §3.2 plus the
// `expected_projection` fixtures in the #9095 conformance set.

export type PmRelocationReason = "unknown-field" | "unknown-enum" | "type-mismatch" | "unconvertible";

export interface PmRelocation {
  path: string;
  value: unknown;
  reason: PmRelocationReason;
}

export interface PmCoercionApplication {
  path: string;
  coercion: string;
}

/**
 * A projection profile binds field paths (top-level declared fields or
 * `provenance.<key>`) to registered coercion names. Coercions are never
 * applied silently: a path with no binding is never coerced.
 */
export interface PmProjectionProfile {
  coercions?: Record<string, string>;
}

export interface ProjectedPmMetadata {
  schemaVersion: number;
  /** Canonical projected object (registered keys + `extras`); a new object. */
  metadata: JsonObject;
  extras: JsonObject;
  indexes: MetadataIndexes;
  relocations: PmRelocation[];
  coercions: PmCoercionApplication[];
}

export type ProjectPmMetadataResult =
  | { ok: true; value: ProjectedPmMetadata }
  | { ok: false; error: string };

interface PmCoercion {
  convert: (value: unknown) => { ok: true; value: unknown } | { ok: false };
  revert: (value: unknown) => { ok: true; value: unknown } | { ok: false };
}

function intsToStrings(value: unknown): { ok: true; value: unknown } | { ok: false } {
  if (!Array.isArray(value)) return { ok: false };
  const out: string[] = [];
  for (const element of value) {
    if (typeof element !== "number" || !Number.isSafeInteger(element)) return { ok: false };
    out.push(String(element));
  }
  return { ok: true, value: out };
}

function stringsToInts(value: unknown): { ok: true; value: unknown } | { ok: false } {
  if (!Array.isArray(value)) return { ok: false };
  const out: number[] = [];
  for (const element of value) {
    // Canonical decimal only: the string must re-encode to itself, so
    // "01", "+1", " 1", and integers beyond the safe range never convert.
    if (typeof element !== "string" || !/^-?(0|[1-9]\d*)$/.test(element)) return { ok: false };
    const parsed = Number(element);
    if (!Number.isSafeInteger(parsed) || String(parsed) !== element) return { ok: false };
    out.push(parsed);
  }
  return { ok: true, value: out };
}

/**
 * The registered lossless coercions (§3.2). A coercion applies only when it
 * converts the whole value and the inverse conversion reproduces the source
 * exactly (round-trip checked at projection time); partial conversion is
 * forbidden and the whole value relocates as `unconvertible` instead.
 */
export const PM_METADATA_COERCIONS: Record<string, PmCoercion> = {
  "int-array-to-string-array": { convert: intsToStrings, revert: stringsToInts },
  "string-array-to-int-array": { convert: stringsToInts, revert: intsToStrings },
};

function jsonDeepEqual(a: unknown, b: unknown): boolean {
  if (a === b) return true;
  if (Array.isArray(a) && Array.isArray(b)) {
    return a.length === b.length && a.every((element, i) => jsonDeepEqual(element, b[i]));
  }
  if (isObject(a) && isObject(b)) {
    const keysA = Object.keys(a);
    const keysB = Object.keys(b);
    return (
      keysA.length === keysB.length &&
      keysA.every((key) => Object.prototype.hasOwnProperty.call(b, key) && jsonDeepEqual(a[key], b[key]))
    );
  }
  return false;
}

function jsonClone<T>(value: T): T {
  return value === undefined ? value : (JSON.parse(JSON.stringify(value)) as T);
}

const PM_PROVENANCE_KNOWN_KEYS = [
  "queue_id",
  "session_id",
  "lane",
  "host",
  "worktree",
  "picked_up_at",
  "work_started_at",
  "created_at",
  "model",
  "lane_start_issues",
] as const;
const PM_PROVENANCE_INDEXED_KEYS = ["session_id", "lane", "host", "queue_id"] as const;

/**
 * Project a PM Metadata object into its canonical §3.2 form. The input is
 * treated as read-only; every value placed into the projection is a copy.
 */
export function projectPmMetadata(input: unknown, profile: PmProjectionProfile = {}): ProjectPmMetadataResult {
  if (!isObject(input)) return { ok: false, error: "Metadata must be a JSON object" };
  const version = input.pm_meta;
  if (!Number.isSafeInteger(version) || (version as number) < 1 || (version as number) > PM_METADATA_SCHEMA_VERSION) {
    return { ok: false, error: `unsupported PM Metadata schema version: ${String(version)}` };
  }
  const bindings = profile.coercions ?? {};
  const extras: JsonObject = {};
  const relocations: PmRelocation[] = [];
  const coercionApplications: PmCoercionApplication[] = [];

  const appendRelocated = (path: string, value: unknown, reason: PmRelocationReason): void => {
    const existing = extras["$relocated"];
    if (Array.isArray(existing)) {
      existing.push({ path, value: jsonClone(value), reason });
    } else if (existing === undefined) {
      extras["$relocated"] = [{ path, value: jsonClone(value), reason }];
    } else {
      // A non-array $relocated arrived via flattened source extras; keep it
      // as an entry of its own so no value is lost, then append.
      extras["$relocated"] = [
        { path: "$relocated", value: existing, reason: "unknown-field" },
        { path, value: jsonClone(value), reason },
      ];
      relocations.push({ path: "$relocated", value: existing, reason: "unknown-field" });
    }
    relocations.push({ path, value: jsonClone(value), reason });
  };

  const relocate = (path: string, value: unknown, reason: PmRelocationReason): void => {
    // Keys beginning with `$` are reserved for the doctrine; a source key
    // the doctrine does not define relocates into $relocated itself.
    if (path.startsWith("$")) {
      appendRelocated(path, value, reason);
      return;
    }
    if (!(path in extras)) {
      extras[path] = jsonClone(value);
      relocations.push({ path, value: jsonClone(value), reason });
      return;
    }
    if (jsonDeepEqual(extras[path], value)) return; // already preserved identically
    appendRelocated(path, value, reason);
  };

  /** Attempt the profile's coercion for a path; null when none applies. */
  const tryCoerce = (path: string, value: unknown): { applied: boolean; value: unknown } | null => {
    if (!Object.prototype.hasOwnProperty.call(bindings, path)) return null;
    const coercion = PM_METADATA_COERCIONS[bindings[path]];
    if (!coercion) return { applied: false, value };
    const converted = coercion.convert(value);
    if (!converted.ok) return { applied: false, value };
    const roundTrip = coercion.revert(converted.value);
    if (!roundTrip.ok || !jsonDeepEqual(roundTrip.value, value)) return { applied: false, value };
    coercionApplications.push({ path, coercion: bindings[path] });
    return { applied: true, value: converted.value };
  };

  // 1. Flatten the source's own extras first: those entries already hold
  //    relocated data and win their keys (§3.2: relocation never
  //    overwrites an existing extras value).
  if ("extras" in input) {
    const sourceExtras = input.extras;
    if (isObject(sourceExtras)) {
      for (const [key, value] of Object.entries(sourceExtras)) {
        if (key === "$relocated" && Array.isArray(value)) {
          extras["$relocated"] = jsonClone(value);
        } else if (key.startsWith("$")) {
          appendRelocated(key, value, "unknown-field");
        } else {
          extras[key] = jsonClone(value);
        }
      }
    } else if (sourceExtras !== undefined && sourceExtras !== null) {
      relocate("extras", sourceExtras, "type-mismatch");
    }
  }

  const projected: JsonObject = { pm_meta: version as number };

  // 2. direct_parent: valid shape stays; anything else relocates whole and
  //    the declared view stays absent (§3.2).
  if ("direct_parent" in input) {
    const parent = input.direct_parent;
    if (parent === undefined || parent === null) {
      if (parent === null) projected.direct_parent = null;
    } else {
      const coerced = tryCoerce("direct_parent", parent);
      const effective = coerced && coerced.applied ? coerced.value : parent;
      if (coerced && !coerced.applied) {
        relocate("direct_parent", parent, "unconvertible");
      } else if (
        isObject(effective) &&
        nonempty(effective.repo) &&
        positiveInteger(effective.number) &&
        nonempty(effective.kind)
      ) {
        projected.direct_parent = jsonClone(effective);
      } else {
        relocate("direct_parent", parent, "type-mismatch");
      }
    }
  }

  // 3. links: an array stays (object entries are caller data, preserved
  //    verbatim; non-object entries relocate per position). A non-array
  //    value relocates whole and the declared view defaults to [].
  if ("links" in input) {
    const links = input.links;
    if (links === null) {
      projected.links = null;
    } else if (links === undefined) {
      // present-but-undefined: treat as absent
    } else {
      const coerced = tryCoerce("links", links);
      const effective = coerced && coerced.applied ? coerced.value : links;
      if (coerced && !coerced.applied) {
        relocate("links", links, "unconvertible");
        projected.links = [];
      } else if (Array.isArray(effective)) {
        const view: unknown[] = [];
        effective.forEach((raw, position) => {
          if (isObject(raw)) view.push(jsonClone(raw));
          else relocate(`links.${position}`, raw, "type-mismatch");
        });
        projected.links = view;
      } else {
        relocate("links", links, "type-mismatch");
        projected.links = [];
      }
    }
  }

  // 4. lineage: registered, no shape rules; preserved verbatim.
  if ("lineage" in input && input.lineage !== undefined) {
    projected.lineage = jsonClone(input.lineage);
  }

  // 5. provenance: known keys stay (indexed string fields must be
  //    non-empty strings), unknown keys and wrong-typed indexed fields
  //    relocate by dotted path.
  if ("provenance" in input) {
    const provenance = input.provenance;
    if (provenance === null) {
      projected.provenance = null;
    } else if (provenance !== undefined) {
      const coerced = tryCoerce("provenance", provenance);
      const effective = coerced && coerced.applied ? coerced.value : provenance;
      if (coerced && !coerced.applied) {
        relocate("provenance", provenance, "unconvertible");
      } else if (isObject(effective)) {
        const view: JsonObject = {};
        const known = new Set<string>(PM_PROVENANCE_KNOWN_KEYS);
        const indexed = new Set<string>(PM_PROVENANCE_INDEXED_KEYS);
        for (const [key, value] of Object.entries(effective)) {
          const path = `provenance.${key}`;
          if (!known.has(key)) {
            relocate(path, value, "unknown-field");
            continue;
          }
          const fieldCoerced = tryCoerce(path, value);
          if (fieldCoerced) {
            if (fieldCoerced.applied) view[key] = jsonClone(fieldCoerced.value);
            else relocate(path, value, "unconvertible");
            continue;
          }
          if (indexed.has(key)) {
            if (value === undefined || value === null) continue;
            if (nonempty(value)) view[key] = value;
            else relocate(path, value, "type-mismatch");
            continue;
          }
          view[key] = jsonClone(value);
        }
        projected.provenance = view;
      } else {
        relocate("provenance", provenance, "type-mismatch");
      }
    }
  }

  // 6. Unknown top-level keys relocate by name. (`extras` was handled in
  //    step 1; the registered set matches parsePmMetadata.)
  const registered = new Set(["pm_meta", "direct_parent", "links", "lineage", "provenance", "extras"]);
  for (const [key, value] of Object.entries(input)) {
    if (!registered.has(key)) relocate(key, value, "unknown-field");
  }

  projected.extras = extras;

  // Indexes are derived from the projected object with the same extraction
  // rules as a parse, so a projected record indexes exactly like a parsed
  // one.
  const reparsed = parsePmMetadata(projected);
  const indexes = reparsed.ok ? reparsed.value.indexes : { links: [] };

  return {
    ok: true,
    value: {
      schemaVersion: version as number,
      metadata: projected,
      extras,
      indexes,
      relocations,
      coercions: coercionApplications,
    },
  };
}
