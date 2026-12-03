/**
 * The Atlas schema version registry (#18611, design #9099 §6.2): the
 * append-only `atlas_versions` table in this Worker's D1 database
 * (migration 0006) and the registry digest a query record carries in
 * `provenance.store_schemas` / `versions.registry_digest`.
 *
 * Rows are appended by the job that applies the thing they record:
 * the deploy step for Worker rows (G4, #18610), the migration job for
 * D1 rows (one per applied migration file, digest = the file's
 * SHA-256), and the schema job for Turso rows (one per applied
 * `*_vN.sql` file, digest = the file's SHA-256) — the laptop-side
 * Turso stores cannot write to D1, so their rows arrive with the job
 * that applied their schema (§6.2). This module never updates or
 * deletes a row: the current row for a (kind, name) is its latest
 * applied row.
 *
 * The registry digest is SHA-256 over the sorted current
 * (kind, name, version, digest) rows, serialised one row per line as
 * `kind<TAB>name<TAB>version<TAB>digest`, LF-joined with no trailing
 * newline. It changes exactly when a current row changes: applying a
 * new migration changes it, re-recording an identical row does not.
 */

export const VERSION_KINDS = [
  "worker",
  "d1-schema",
  "turso-schema",
  "query-parameters",
  "trace-schema",
] as const;

export type VersionKind = (typeof VERSION_KINDS)[number];

export interface VersionRow {
  kind: VersionKind;
  name: string;
  version: string;
  digest: string;
  applied_at_ms: number;
  source: string;
}

/** A current registry row: the fields the digest is computed over. */
export interface CurrentVersionRow {
  kind: VersionKind;
  name: string;
  version: string;
  digest: string;
}

export class VersionRegistryError extends Error {
  readonly code: string;

  constructor(code: string, message: string) {
    super(message);
    this.name = "VersionRegistryError";
    this.code = code;
  }
}

export async function sha256Hex(text: string): Promise<string> {
  const bytes = new TextEncoder().encode(text);
  const hash = await crypto.subtle.digest("SHA-256", bytes);
  return [...new Uint8Array(hash)].map((b) => b.toString(16).padStart(2, "0")).join("");
}

function checkRow(row: VersionRow): void {
  if (!VERSION_KINDS.includes(row.kind)) {
    throw new VersionRegistryError("bad-kind", `unknown version kind: ${String(row.kind)}`);
  }
  for (const field of ["name", "version", "digest", "source"] as const) {
    if (typeof row[field] !== "string" || row[field].length === 0) {
      throw new VersionRegistryError("bad-row", `version row field ${field} must be a non-empty string`);
    }
  }
  if (!Number.isInteger(row.applied_at_ms)) {
    throw new VersionRegistryError("bad-row", "version row applied_at_ms must be an integer");
  }
}

/**
 * The row for one applied D1 migration file: version is the file's
 * numeric prefix (`0006` for `0006_atlas_versions.sql`) and digest is
 * the SHA-256 of the file's exact text (§6.2).
 */
export async function d1MigrationRow(
  fileName: string,
  sqlText: string,
  appliedAtMs: number,
  source: string,
): Promise<VersionRow> {
  const match = /^(\d+)_/.exec(fileName);
  if (!match) {
    throw new VersionRegistryError("bad-file-name", `D1 migration file has no numeric prefix: ${fileName}`);
  }
  return {
    kind: "d1-schema",
    name: fileName,
    version: match[1],
    digest: await sha256Hex(sqlText),
    applied_at_ms: appliedAtMs,
    source,
  };
}

/**
 * The row for one applied Turso schema file: version is the file's
 * `_vN` suffix (`v1` for `atlas_stage_v1.sql`) and digest is the
 * SHA-256 of the file's exact text (§6.2).
 */
export async function tursoSchemaRow(
  fileName: string,
  sqlText: string,
  appliedAtMs: number,
  source: string,
): Promise<VersionRow> {
  const match = /_v(\d+)\.sql$/.exec(fileName);
  if (!match) {
    throw new VersionRegistryError("bad-file-name", `Turso schema file has no _vN suffix: ${fileName}`);
  }
  return {
    kind: "turso-schema",
    name: fileName,
    version: `v${match[1]}`,
    digest: await sha256Hex(sqlText),
    applied_at_ms: appliedAtMs,
    source,
  };
}

/** Sort current rows into the §6.2 digest order: (kind, name, version, digest). */
export function sortedCurrentRows(rows: CurrentVersionRow[]): CurrentVersionRow[] {
  return [...rows].sort((a, b) => {
    for (const field of ["kind", "name", "version", "digest"] as const) {
      if (a[field] < b[field]) return -1;
      if (a[field] > b[field]) return 1;
    }
    return 0;
  });
}

/** The registry digest over a set of current rows (§6.2). */
export async function registryDigestOf(rows: CurrentVersionRow[]): Promise<string> {
  const canonical = sortedCurrentRows(rows)
    .map((row) => `${row.kind}\t${row.name}\t${row.version}\t${row.digest}`)
    .join("\n");
  return sha256Hex(canonical);
}

export class VersionRegistry {
  private readonly db: D1Database;

  constructor(db: D1Database) {
    this.db = db;
  }

  /** Append one row. Rows are never updated or deleted (§6.2). */
  async record(row: VersionRow): Promise<void> {
    checkRow(row);
    await this.db
      .prepare(
        "INSERT INTO atlas_versions (kind, name, version, digest, applied_at_ms, source) VALUES (?, ?, ?, ?, ?, ?)",
      )
      .bind(row.kind, row.name, row.version, row.digest, row.applied_at_ms, row.source)
      .run();
  }

  /** Append the row for one D1 migration file this job applied. */
  async recordD1Migration(
    fileName: string,
    sqlText: string,
    appliedAtMs: number,
    source: string,
  ): Promise<VersionRow> {
    const row = await d1MigrationRow(fileName, sqlText, appliedAtMs, source);
    await this.record(row);
    return row;
  }

  /** Append the row for one Turso `*_vN.sql` file this job applied. */
  async recordTursoSchema(
    fileName: string,
    sqlText: string,
    appliedAtMs: number,
    source: string,
  ): Promise<VersionRow> {
    const row = await tursoSchemaRow(fileName, sqlText, appliedAtMs, source);
    await this.record(row);
    return row;
  }

  /**
   * The current rows: for each (kind, name), its latest applied row
   * (highest applied_at_ms, then most recently appended).
   */
  async currentRows(): Promise<CurrentVersionRow[]> {
    const result = await this.db
      .prepare(
        "SELECT kind, name, version, digest, applied_at_ms FROM atlas_versions ORDER BY kind, name, applied_at_ms, rowid",
      )
      .all<CurrentVersionRow & { applied_at_ms: number }>();
    const current = new Map<string, CurrentVersionRow>();
    for (const row of result.results) {
      current.set(`${row.kind}\t${row.name}`, {
        kind: row.kind,
        name: row.name,
        version: row.version,
        digest: row.digest,
      });
    }
    return [...current.values()];
  }

  /** The registry digest over the current rows (§6.2). */
  async digest(): Promise<string> {
    return registryDigestOf(await this.currentRows());
  }
}
