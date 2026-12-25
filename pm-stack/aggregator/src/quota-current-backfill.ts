import type { QuotaCurrentEntry } from "./model.ts";

/** One agg_quota_current_entries row, in the migration 20261129_0005
 * column shape. generatedAt is the source file's snapshot stamp, which
 * the schema carries on every entry row. */
export interface QuotaCurrentEntryRow {
  serviceId: string;
  providerId: string;
  providerName: string;
  state: QuotaCurrentEntry["state"];
  measuredAt: string;
  source: string;
  credentialWatch: boolean;
  error: string | null;
  credentialExpiresAt: string | null;
  credentialSource: NonNullable<QuotaCurrentEntry["credentialSource"]> | null;
  generatedAt: string;
}

/** One agg_quota_current_windows row, keyed under its entry. */
export interface QuotaCurrentWindowRow {
  serviceId: string;
  providerId: string;
  name: string;
  value: number | null;
  pctOfLimit: number | null;
  valueLabel: string | null;
  windowSeconds: number | null;
  resetsAt: string | null;
  measuredAt: string;
  source: string;
  state: "ok" | "error" | "lapsed";
}

export interface QuotaCurrentSnapshot {
  generatedAt: string;
  entries: QuotaCurrentEntryRow[];
  windows: QuotaCurrentWindowRow[];
}

/** Backfill and the later live writer share this narrow remote contract. */
export interface QuotaCurrentRemote {
  loadAll(): Promise<QuotaCurrentSnapshot>;
  insertEntries(rows: readonly QuotaCurrentEntryRow[]): Promise<void>;
  insertWindows(rows: readonly QuotaCurrentWindowRow[]): Promise<void>;
}

export interface QuotaCurrentBackfillReport {
  mode: "dry-run" | "apply";
  sourceCount: number;
  sourceWindowCount: number;
  alreadyPresent: number;
  windowsAlreadyPresent: number;
  imported: number;
  windowsImported: number;
  conflictingKeys: string[];
  conflictingWindowKeys: string[];
  verified: boolean;
}

const ENTRY_STATES: ReadonlySet<string> = new Set(["ok", "error", "lapsed", "unconfigured"]);
const WINDOW_STATES: ReadonlySet<string> = new Set(["ok", "error", "lapsed"]);
const CREDENTIAL_SOURCES: ReadonlySet<string> = new Set(["claude-code", "opencode", "environment"]);

// The agg_quota_current_* contract has no columns for these entry
// fields. Never accept a source record that its row encoder would
// silently strip (the agg_actions origin rule, #19250).
const UNSUPPORTED_ENTRY_FIELDS = [
  "credentialId",
  "credentialLabel",
  "planLabel",
  "failureClass",
  "lastSuccessAt",
  "retainedFromFailedTick",
  "retentionFailureKind",
  "usage",
] as const;

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function normalizedInstant(value: unknown, what: string): string {
  if (typeof value !== "string") throw new Error(`${what} is not a timestamp string`);
  const epoch = Date.parse(value);
  if (!Number.isFinite(epoch)) throw new Error(`${what} is not parseable`);
  return new Date(epoch).toISOString();
}

function optionalInstant(value: unknown, what: string): string | null {
  if (value === undefined || value === null) return null;
  return normalizedInstant(value, what);
}

function finiteOrNull(value: unknown, what: string): number | null {
  if (value === null || value === undefined) return null;
  if (typeof value !== "number" || !Number.isFinite(value)) throw new Error(`${what} must be a finite number or null`);
  return value;
}

/** Parse without the reader's isolate-and-sanitize recovery behavior
 * (parseQuotaCurrent drops malformed rows and rewrites error text):
 * a backfill either imports the whole file faithfully or refuses it. */
export function parseQuotaCurrentBackfillFile(value: unknown): QuotaCurrentSnapshot {
  if (!isRecord(value)) {
    throw new Error("quota-current file must be an object envelope");
  }
  if (value.version !== 1 || !Array.isArray(value.providers)) {
    throw new Error("quota-current file must have version 1 and a providers array");
  }
  const generatedAt = normalizedInstant(value.generatedAt, "quota-current generatedAt");

  const entries: QuotaCurrentEntryRow[] = [];
  const windows: QuotaCurrentWindowRow[] = [];
  const entryKeys = new Set<string>();
  for (const [index, candidate] of value.providers.entries()) {
    if (!isRecord(candidate)) throw new Error(`invalid quota entry at row ${index}: expected an object`);
    for (const field of UNSUPPORTED_ENTRY_FIELDS) {
      if (candidate[field] !== undefined) {
        throw new Error(
          `quota entry at row ${index} has ${field} metadata unsupported by the current agg_quota_current schema`,
        );
      }
    }
    const { serviceId, providerId } = candidate;
    if (
      typeof serviceId !== "string" ||
      serviceId.trim() === "" ||
      typeof providerId !== "string" ||
      providerId.trim() === "" ||
      typeof candidate.providerName !== "string" ||
      typeof candidate.state !== "string" ||
      !ENTRY_STATES.has(candidate.state) ||
      typeof candidate.source !== "string" ||
      (candidate.credentialWatch !== undefined && typeof candidate.credentialWatch !== "boolean") ||
      (candidate.error !== undefined && candidate.error !== null && typeof candidate.error !== "string") ||
      (candidate.credentialSource !== undefined &&
        (typeof candidate.credentialSource !== "string" || !CREDENTIAL_SOURCES.has(candidate.credentialSource))) ||
      !Array.isArray(candidate.windows)
    ) {
      throw new Error(`invalid quota entry at row ${index}`);
    }
    const key = entryKey(serviceId, providerId);
    if (entryKeys.has(key)) throw new Error(`duplicate quota entry key ${JSON.stringify(key)}`);
    entryKeys.add(key);
    entries.push({
      serviceId,
      providerId,
      providerName: candidate.providerName,
      state: candidate.state as QuotaCurrentEntry["state"],
      measuredAt: normalizedInstant(candidate.measuredAt, `quota entry at row ${index} measuredAt`),
      source: candidate.source,
      credentialWatch: candidate.credentialWatch ?? false,
      error: typeof candidate.error === "string" ? candidate.error : null,
      credentialExpiresAt: optionalInstant(
        candidate.credentialExpiresAt,
        `quota entry at row ${index} credentialExpiresAt`,
      ),
      credentialSource:
        candidate.credentialSource === undefined
          ? null
          : (candidate.credentialSource as QuotaCurrentEntryRow["credentialSource"]),
      generatedAt,
    });

    const windowNames = new Set<string>();
    for (const [windowIndex, windowCandidate] of candidate.windows.entries()) {
      const what = `quota window at row ${index}.${windowIndex}`;
      if (!isRecord(windowCandidate)) throw new Error(`invalid ${what}: expected an object`);
      const windowValue = finiteOrNull(windowCandidate.value, `${what} value`);
      const windowSeconds = finiteOrNull(windowCandidate.windowSeconds, `${what} windowSeconds`);
      if (
        typeof windowCandidate.name !== "string" ||
        windowCandidate.name.trim() === "" ||
        (windowValue !== null && windowValue < 0) ||
        (windowCandidate.pctOfLimit !== null &&
          windowCandidate.pctOfLimit !== undefined &&
          (typeof windowCandidate.pctOfLimit !== "number" || !Number.isFinite(windowCandidate.pctOfLimit))) ||
        (windowCandidate.valueLabel !== undefined &&
          windowCandidate.valueLabel !== null &&
          typeof windowCandidate.valueLabel !== "string") ||
        (windowSeconds !== null && windowSeconds < 0) ||
        typeof windowCandidate.state !== "string" ||
        !WINDOW_STATES.has(windowCandidate.state) ||
        typeof windowCandidate.source !== "string"
      ) {
        throw new Error(`invalid ${what}`);
      }
      if (windowNames.has(windowCandidate.name)) {
        throw new Error(`duplicate quota window key ${JSON.stringify(`${key}/${windowCandidate.name}`)}`);
      }
      windowNames.add(windowCandidate.name);
      windows.push({
        serviceId,
        providerId,
        name: windowCandidate.name,
        value: windowValue,
        pctOfLimit: finiteOrNull(windowCandidate.pctOfLimit, `${what} pctOfLimit`),
        valueLabel: typeof windowCandidate.valueLabel === "string" ? windowCandidate.valueLabel : null,
        windowSeconds,
        resetsAt: optionalInstant(windowCandidate.resetsAt, `${what} resetsAt`),
        measuredAt: normalizedInstant(windowCandidate.measuredAt, `${what} measuredAt`),
        source: windowCandidate.source,
        state: windowCandidate.state as QuotaCurrentWindowRow["state"],
      });
    }
  }
  return { generatedAt, entries, windows };
}

function entryKey(serviceId: string, providerId: string): string {
  return `${serviceId}/${providerId}`;
}

function windowKey(window: QuotaCurrentWindowRow): string {
  return `${entryKey(window.serviceId, window.providerId)}/${window.name}`;
}

function canonicalEntry(row: QuotaCurrentEntryRow): string {
  return JSON.stringify({
    serviceId: row.serviceId,
    providerId: row.providerId,
    providerName: row.providerName,
    state: row.state,
    measuredAt: new Date(row.measuredAt).toISOString(),
    source: row.source,
    credentialWatch: row.credentialWatch,
    error: row.error,
    credentialExpiresAt: row.credentialExpiresAt === null ? null : new Date(row.credentialExpiresAt).toISOString(),
    credentialSource: row.credentialSource,
    generatedAt: new Date(row.generatedAt).toISOString(),
  });
}

function canonicalWindow(row: QuotaCurrentWindowRow): string {
  return JSON.stringify({
    serviceId: row.serviceId,
    providerId: row.providerId,
    name: row.name,
    value: row.value,
    pctOfLimit: row.pctOfLimit,
    valueLabel: row.valueLabel,
    windowSeconds: row.windowSeconds,
    resetsAt: row.resetsAt === null ? null : new Date(row.resetsAt).toISOString(),
    measuredAt: new Date(row.measuredAt).toISOString(),
    source: row.source,
    state: row.state,
  });
}

export interface QuotaCurrentBackfillPlan {
  entryImports: QuotaCurrentEntryRow[];
  windowImports: QuotaCurrentWindowRow[];
  alreadyPresent: number;
  windowsAlreadyPresent: number;
  conflictingKeys: string[];
  conflictingWindowKeys: string[];
}

/** Key-keyed merge oracle: identical rows stay, absent rows append, and
 * different content under one (service, provider[, window]) key is an
 * all-or-nothing conflict. A backfill never overwrites a row a live
 * writer may already have produced in the mutable cache tables. */
export function planQuotaCurrentBackfill(
  source: QuotaCurrentSnapshot,
  existing: QuotaCurrentSnapshot,
): QuotaCurrentBackfillPlan {
  const sourceEntries = new Map<string, QuotaCurrentEntryRow>();
  for (const row of source.entries) {
    const key = entryKey(row.serviceId, row.providerId);
    if (sourceEntries.has(key)) throw new Error(`duplicate source quota entry key ${JSON.stringify(key)}`);
    sourceEntries.set(key, row);
  }
  const existingEntries = new Map<string, QuotaCurrentEntryRow>();
  for (const row of existing.entries) {
    const key = entryKey(row.serviceId, row.providerId);
    if (existingEntries.has(key)) throw new Error(`duplicate remote quota entry key ${JSON.stringify(key)}`);
    existingEntries.set(key, row);
  }
  const entryImports: QuotaCurrentEntryRow[] = [];
  const conflictingKeys: string[] = [];
  let alreadyPresent = 0;
  for (const row of source.entries) {
    const current = existingEntries.get(entryKey(row.serviceId, row.providerId));
    if (!current) entryImports.push(row);
    else if (canonicalEntry(current) === canonicalEntry(row)) alreadyPresent++;
    else conflictingKeys.push(entryKey(row.serviceId, row.providerId));
  }

  const sourceWindows = new Map<string, QuotaCurrentWindowRow>();
  for (const row of source.windows) {
    if (sourceWindows.has(windowKey(row))) {
      throw new Error(`duplicate source quota window key ${JSON.stringify(windowKey(row))}`);
    }
    sourceWindows.set(windowKey(row), row);
  }
  const existingWindows = new Map<string, QuotaCurrentWindowRow>();
  for (const row of existing.windows) {
    if (existingWindows.has(windowKey(row))) {
      throw new Error(`duplicate remote quota window key ${JSON.stringify(windowKey(row))}`);
    }
    existingWindows.set(windowKey(row), row);
  }
  const windowImports: QuotaCurrentWindowRow[] = [];
  const conflictingWindowKeys: string[] = [];
  let windowsAlreadyPresent = 0;
  for (const row of source.windows) {
    const current = existingWindows.get(windowKey(row));
    if (!current) windowImports.push(row);
    else if (canonicalWindow(current) === canonicalWindow(row)) windowsAlreadyPresent++;
    else conflictingWindowKeys.push(windowKey(row));
  }

  return {
    entryImports,
    windowImports,
    alreadyPresent,
    windowsAlreadyPresent,
    conflictingKeys,
    conflictingWindowKeys,
  };
}

export async function backfillQuotaCurrentToRemote(
  source: QuotaCurrentSnapshot,
  remote: QuotaCurrentRemote,
  apply: boolean,
): Promise<QuotaCurrentBackfillReport> {
  const initial = planQuotaCurrentBackfill(source, await remote.loadAll());
  const hasConflicts = initial.conflictingKeys.length > 0 || initial.conflictingWindowKeys.length > 0;
  const report: QuotaCurrentBackfillReport = {
    mode: apply ? "apply" : "dry-run",
    sourceCount: source.entries.length,
    sourceWindowCount: source.windows.length,
    alreadyPresent: initial.alreadyPresent,
    windowsAlreadyPresent: initial.windowsAlreadyPresent,
    imported: hasConflicts ? 0 : initial.entryImports.length,
    windowsImported: hasConflicts ? 0 : initial.windowImports.length,
    conflictingKeys: initial.conflictingKeys,
    conflictingWindowKeys: initial.conflictingWindowKeys,
    verified: false,
  };
  if (hasConflicts || !apply) return report;

  // Entries land before windows: agg_quota_current_windows holds a
  // RESTRICT foreign key to the entry key.
  if (initial.entryImports.length > 0) await remote.insertEntries(initial.entryImports);
  if (initial.windowImports.length > 0) await remote.insertWindows(initial.windowImports);

  const verified = planQuotaCurrentBackfill(source, await remote.loadAll());
  if (
    verified.conflictingKeys.length > 0 ||
    verified.conflictingWindowKeys.length > 0 ||
    verified.alreadyPresent !== source.entries.length ||
    verified.windowsAlreadyPresent !== source.windows.length
  ) {
    throw new Error(
      `agg_quota_current readback mismatch (missing entries ${source.entries.length - verified.alreadyPresent}, ` +
        `missing windows ${source.windows.length - verified.windowsAlreadyPresent}, ` +
        `conflicts ${verified.conflictingKeys.length + verified.conflictingWindowKeys.length})`,
    );
  }
  report.verified = true;
  return report;
}
