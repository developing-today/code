/** One agg_identity_sessions row: one SessionRecord under its
 * (source, id) identity (migration 20261129_0008). Provenance is the
 * record's effective value: the registry load filter's provenance
 * migration (registry.ts migrateRegistryProvenance) stamps
 * pre-migration records "asserted-legacy", and the row carries that
 * same effective value so a row never round-trips to a different
 * record than the file store would hold. */
export interface IdentitySessionRow {
  source: string;
  id: string;
  label: string;
  agentId: string;
  agentLabel: string;
  provenance: "verified" | "asserted-legacy";
  parentId: string | null;
  startedAt: string | null;
  lastSeenAt: string | null;
  status: string;
  model: string | null;
  title: string | null;
  directory: string | null;
  tokensTotal: number | null;
  taskRefs: string[];
}

/** Backfill and the later live writer share this narrow remote contract. */
export interface IdentityRegistryRemote {
  loadAll(): Promise<IdentitySessionRow[]>;
  insertSessions(rows: readonly IdentitySessionRow[]): Promise<void>;
}

export interface IdentityRegistryBackfillReport {
  mode: "dry-run" | "apply";
  sourceCount: number;
  alreadyPresent: number;
  imported: number;
  conflictingKeys: string[];
  verified: boolean;
}

/** The RegistrySource list the schema states as its source check. */
export const IDENTITY_SOURCES: ReadonlySet<string> = new Set([
  "opencode-sandbox",
  "opencode-laptop",
  "jules",
  "claude-code",
  "cron",
]);

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function requiredString(row: Record<string, unknown>, field: string, what: string): string {
  const value = row[field];
  if (typeof value !== "string") throw new Error(`invalid ${what}: ${field} must be a string`);
  return value;
}

function optionalString(row: Record<string, unknown>, field: string, what: string): string | null {
  const value = row[field];
  if (value === undefined || value === null) return null;
  if (typeof value !== "string") throw new Error(`invalid ${what}: ${field} must be a string or null`);
  return value;
}

function optionalInstant(row: Record<string, unknown>, field: string, what: string): string | null {
  const value = row[field];
  if (value === undefined || value === null) return null;
  if (typeof value !== "string") throw new Error(`invalid ${what}: ${field} must be a timestamp string`);
  const epoch = Date.parse(value);
  if (!Number.isFinite(epoch)) throw new Error(`invalid ${what}: ${field} is not parseable`);
  return new Date(epoch).toISOString();
}

function parseSession(value: unknown, index: number): IdentitySessionRow {
  const what = `registry record at row ${index}`;
  if (!isRecord(value)) throw new Error(`invalid ${what}: expected an object`);
  const source = requiredString(value, "source", what);
  if (!IDENTITY_SOURCES.has(source)) throw new Error(`invalid ${what}: unknown source ${JSON.stringify(source)}`);
  const id = requiredString(value, "id", what);
  if (id.trim() === "") throw new Error(`invalid ${what}: id must be non-empty`);
  let provenance: IdentitySessionRow["provenance"] = "asserted-legacy";
  if (value.provenance !== undefined) {
    if (value.provenance !== "verified" && value.provenance !== "asserted-legacy") {
      throw new Error(`invalid ${what}: provenance must be verified or asserted-legacy`);
    }
    provenance = value.provenance;
  }
  let tokensTotal: number | null = null;
  if (value.tokensTotal !== undefined && value.tokensTotal !== null) {
    if (typeof value.tokensTotal !== "number" || !Number.isFinite(value.tokensTotal) || value.tokensTotal < 0) {
      throw new Error(`invalid ${what}: tokensTotal must be a finite non-negative number`);
    }
    tokensTotal = value.tokensTotal;
  }
  // SessionRecord requires taskRefs (registry.ts isSessionRecord
  // rejects a record without it); element validity (parseRef) stays
  // a validator rule, as the migration states — the importer checks
  // only that the elements are strings the text[] column can carry.
  if (!Array.isArray(value.taskRefs) || !value.taskRefs.every((ref) => typeof ref === "string")) {
    throw new Error(`invalid ${what}: taskRefs must be an array of strings`);
  }
  return {
    source,
    id,
    label: requiredString(value, "label", what),
    agentId: requiredString(value, "agentId", what),
    agentLabel: requiredString(value, "agentLabel", what),
    provenance,
    parentId: optionalString(value, "parentId", what),
    startedAt: optionalInstant(value, "startedAt", what),
    lastSeenAt: optionalInstant(value, "lastSeenAt", what),
    status: requiredString(value, "status", what),
    model: optionalString(value, "model", what),
    title: optionalString(value, "title", what),
    directory: optionalString(value, "directory", what),
    tokensTotal,
    taskRefs: [...value.taskRefs],
  };
}

/** Parse without the registry loader's filter-and-degrade recovery
 * behavior (a poisoned record is dropped there and an unreadable
 * file reads as empty): a backfill either imports the whole file
 * faithfully or refuses it. */
export function parseIdentityRegistryBackfillFile(value: unknown): IdentitySessionRow[] {
  if (!Array.isArray(value)) throw new Error("registry file must be an array of session records");
  const rows = value.map((candidate, index) => parseSession(candidate, index));
  const seen = new Set<string>();
  for (const row of rows) {
    const key = sessionKey(row);
    if (seen.has(key)) throw new Error(`duplicate registry session key ${JSON.stringify(key)}`);
    seen.add(key);
  }
  return rows;
}

export function sessionKey(row: IdentitySessionRow): string {
  return `${row.source}/${row.id}`;
}

function canonicalSession(row: IdentitySessionRow): string {
  return JSON.stringify({
    source: row.source,
    id: row.id,
    label: row.label,
    agentId: row.agentId,
    agentLabel: row.agentLabel,
    provenance: row.provenance,
    parentId: row.parentId,
    startedAt: row.startedAt === null ? null : new Date(row.startedAt).toISOString(),
    lastSeenAt: row.lastSeenAt === null ? null : new Date(row.lastSeenAt).toISOString(),
    status: row.status,
    model: row.model,
    title: row.title,
    directory: row.directory,
    tokensTotal: row.tokensTotal,
    taskRefs: row.taskRefs,
  });
}

export interface IdentityRegistryBackfillPlan {
  imports: IdentitySessionRow[];
  alreadyPresent: number;
  conflictingKeys: string[];
}

/** (source, id)-keyed merge oracle: identical rows stay, absent rows
 * append, and different content under one key is an all-or-nothing
 * conflict. Registry records merge in place under their key in the
 * live store, so a backfill never overwrites a row a live merge may
 * already have advanced. */
export function planIdentityRegistryBackfill(
  source: readonly IdentitySessionRow[],
  existing: readonly IdentitySessionRow[],
): IdentityRegistryBackfillPlan {
  const byKey = new Map<string, IdentitySessionRow>();
  for (const row of existing) {
    if (byKey.has(sessionKey(row))) {
      throw new Error(`duplicate remote registry session key ${JSON.stringify(sessionKey(row))}`);
    }
    byKey.set(sessionKey(row), row);
  }
  const imports: IdentitySessionRow[] = [];
  const conflictingKeys: string[] = [];
  let alreadyPresent = 0;
  for (const row of source) {
    const current = byKey.get(sessionKey(row));
    if (!current) imports.push(row);
    else if (canonicalSession(current) === canonicalSession(row)) alreadyPresent++;
    else conflictingKeys.push(sessionKey(row));
  }
  return { imports, alreadyPresent, conflictingKeys };
}

export async function backfillIdentityRegistryToRemote(
  source: readonly IdentitySessionRow[],
  remote: IdentityRegistryRemote,
  apply: boolean,
): Promise<IdentityRegistryBackfillReport> {
  const initial = planIdentityRegistryBackfill(source, await remote.loadAll());
  const hasConflicts = initial.conflictingKeys.length > 0;
  const report: IdentityRegistryBackfillReport = {
    mode: apply ? "apply" : "dry-run",
    sourceCount: source.length,
    alreadyPresent: initial.alreadyPresent,
    imported: hasConflicts ? 0 : initial.imports.length,
    conflictingKeys: initial.conflictingKeys,
    verified: false,
  };
  if (hasConflicts || !apply) return report;

  if (initial.imports.length > 0) await remote.insertSessions(initial.imports);

  const verified = planIdentityRegistryBackfill(source, await remote.loadAll());
  if (verified.conflictingKeys.length > 0 || verified.alreadyPresent !== source.length) {
    throw new Error(
      `agg_identity_sessions readback mismatch (missing ${source.length - verified.alreadyPresent}, ` +
        `conflicts ${verified.conflictingKeys.length})`,
    );
  }
  report.verified = true;
  return report;
}
