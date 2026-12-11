import type { ViewFilters } from "./views.ts";
import { validateViewFilters, validateViewName } from "./views.ts";

/** One agg_views row: one SavedView under its id (migration
 * 20261129_0002). The row carries the record exactly as the file
 * store holds it — name as stored (the app validators store names
 * pre-trimmed), filters as the validated filter set, timestamps
 * normalized to ISO-8601 UTC — so a row never round-trips to a
 * different record than the file store would hold. */
export interface SavedViewRow {
  id: string;
  name: string;
  owner: string;
  filters: ViewFilters;
  isDefault: boolean;
  createdAt: string;
  updatedAt: string;
}

/** Backfill and the later live writer share this narrow remote contract. */
export interface ViewsRemote {
  loadAll(): Promise<SavedViewRow[]>;
  insertViews(rows: readonly SavedViewRow[]): Promise<void>;
}

export interface ViewsBackfillReport {
  mode: "dry-run" | "apply";
  sourceCount: number;
  alreadyPresent: number;
  imported: number;
  conflictingKeys: string[];
  verified: boolean;
}

/** Read and validate the canonical rows for a file-backend rollback.
 * The caller writes this envelope only after an operator explicitly
 * selects apply mode; malformed remote state is never serialized. */
export async function readViewsForRestore(
  remote: Pick<ViewsRemote, "loadAll">,
): Promise<{ version: 1; views: SavedViewRow[] }> {
  const views = parseViewsBackfillFile({ version: 1, views: await remote.loadAll() });
  return { version: 1, views };
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function normalizedInstant(value: unknown, what: string): string {
  if (typeof value !== "string") throw new Error(`invalid ${what}: must be a timestamp string`);
  const epoch = Date.parse(value);
  if (!Number.isFinite(epoch)) throw new Error(`invalid ${what}: is not parseable`);
  return new Date(epoch).toISOString();
}

/** The store's uniqueness comparison form (normalizedViewName in
 * views.ts): trimmed, case-insensitive. */
function normalizedViewName(name: string): string {
  return name.trim().toLowerCase();
}

function parseView(value: unknown, index: number): SavedViewRow {
  const what = `view at row ${index}`;
  if (!isRecord(value)) throw new Error(`invalid ${what}: expected an object`);
  if (typeof value.id !== "string" || value.id.length === 0) {
    throw new Error(`invalid ${what}: id must be a non-empty string`);
  }
  if (validateViewName(value.name) === null) {
    throw new Error(`invalid ${what}: name must be a non-empty string of at most 120 characters`);
  }
  if (typeof value.owner !== "string" || value.owner.length === 0) {
    throw new Error(`invalid ${what}: owner must be a non-empty string`);
  }
  const filters = validateViewFilters(value.filters);
  if (!filters.ok) throw new Error(`invalid ${what}: ${filters.error}`);
  if (typeof value.isDefault !== "boolean") {
    throw new Error(`invalid ${what}: isDefault must be a boolean`);
  }
  return {
    id: value.id,
    name: value.name as string,
    owner: value.owner,
    filters: filters.value,
    isDefault: value.isDefault,
    createdAt: normalizedInstant(value.createdAt, `${what} createdAt`),
    updatedAt: normalizedInstant(value.updatedAt, `${what} updatedAt`),
  };
}

/** Parse without the views loader's quarantine-and-continue recovery
 * behavior (a malformed file is quarantined there and the store
 * starts empty): a backfill either imports the whole file faithfully
 * or refuses it. The store's cross-row invariants are enforced here
 * because the table enforces them too — duplicate ids, a duplicate
 * (owner, normalized name) pair, or a second default for one owner
 * can never land in agg_views. */
export function parseViewsBackfillFile(value: unknown): SavedViewRow[] {
  if (!isRecord(value)) throw new Error("views file must be a JSON object envelope");
  if (value.version !== 1) throw new Error("views file must carry the literal version 1");
  if (!Array.isArray(value.views)) throw new Error("views file views must be an array");
  const rows = value.views.map((candidate, index) => parseView(candidate, index));
  const ids = new Set<string>();
  const namesByOwner = new Map<string, Set<string>>();
  const ownersWithDefault = new Set<string>();
  for (const row of rows) {
    if (ids.has(row.id)) throw new Error(`duplicate view id ${JSON.stringify(row.id)}`);
    ids.add(row.id);
    let names = namesByOwner.get(row.owner);
    if (!names) {
      names = new Set<string>();
      namesByOwner.set(row.owner, names);
    }
    const normalized = normalizedViewName(row.name);
    if (names.has(normalized)) {
      throw new Error(`duplicate view name ${JSON.stringify(row.name)} for owner ${JSON.stringify(row.owner)}`);
    }
    names.add(normalized);
    if (row.isDefault) {
      if (ownersWithDefault.has(row.owner)) {
        throw new Error(`second default view for owner ${JSON.stringify(row.owner)}`);
      }
      ownersWithDefault.add(row.owner);
    }
  }
  return rows;
}

/** Deterministic JSON for content comparison: filters read back from
 * jsonb may carry their keys in any order, so rows compare by
 * canonical form, never by raw text. */
export function canonicalJson(value: unknown): string {
  if (value === null || typeof value !== "object") return JSON.stringify(value) ?? "null";
  if (Array.isArray(value)) return `[${value.map(canonicalJson).join(",")}]`;
  const entries = Object.entries(value as Record<string, unknown>)
    .sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0))
    .map(([key, entry]) => `${JSON.stringify(key)}:${canonicalJson(entry)}`);
  return `{${entries.join(",")}}`;
}

function canonicalView(row: SavedViewRow): string {
  return canonicalJson({
    id: row.id,
    name: row.name,
    owner: row.owner,
    filters: row.filters,
    isDefault: row.isDefault,
    createdAt: new Date(row.createdAt).toISOString(),
    updatedAt: new Date(row.updatedAt).toISOString(),
  });
}

export interface ViewsBackfillPlan {
  imports: SavedViewRow[];
  alreadyPresent: number;
  conflictingKeys: string[];
}

/** id-keyed merge oracle: identical rows stay, absent rows append,
 * and different content under one id is an all-or-nothing conflict.
 * Views mutate in place in the live store (rename, set-default,
 * delete), so a backfill never overwrites a row a live mutation may
 * already have advanced. */
export function planViewsBackfill(
  source: readonly SavedViewRow[],
  existing: readonly SavedViewRow[],
): ViewsBackfillPlan {
  const byKey = new Map<string, SavedViewRow>();
  for (const row of existing) {
    if (byKey.has(row.id)) throw new Error(`duplicate remote view id ${JSON.stringify(row.id)}`);
    byKey.set(row.id, row);
  }
  const imports: SavedViewRow[] = [];
  const conflictingKeys: string[] = [];
  let alreadyPresent = 0;
  for (const row of source) {
    const current = byKey.get(row.id);
    if (!current) imports.push(row);
    else if (canonicalView(current) === canonicalView(row)) alreadyPresent++;
    else conflictingKeys.push(row.id);
  }
  return { imports, alreadyPresent, conflictingKeys };
}

export async function backfillViewsToRemote(
  source: readonly SavedViewRow[],
  remote: ViewsRemote,
  apply: boolean,
): Promise<ViewsBackfillReport> {
  const initial = planViewsBackfill(source, await remote.loadAll());
  const hasConflicts = initial.conflictingKeys.length > 0;
  const report: ViewsBackfillReport = {
    mode: apply ? "apply" : "dry-run",
    sourceCount: source.length,
    alreadyPresent: initial.alreadyPresent,
    imported: hasConflicts ? 0 : initial.imports.length,
    conflictingKeys: initial.conflictingKeys,
    verified: false,
  };
  if (hasConflicts || !apply) return report;

  if (initial.imports.length > 0) await remote.insertViews(initial.imports);

  const verified = planViewsBackfill(source, await remote.loadAll());
  if (verified.conflictingKeys.length > 0 || verified.alreadyPresent !== source.length) {
    throw new Error(
      `agg_views readback mismatch (missing ${source.length - verified.alreadyPresent}, ` +
        `conflicts ${verified.conflictingKeys.length})`,
    );
  }
  report.verified = true;
  return report;
}
