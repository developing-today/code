// C7 slice 3 (#9575): the daily report publisher. A PM-stack process
// interval (fleet schedule registry, Surface 6) that, on aggregator
// startup and on a 5-minute tick, ensures the current America/Chicago
// daily report exists in the canonical report-record store:
//
// - No composed record for today yet: compose one from the stored
//   source evidence; when the day has no composable evidence, append
//   the empty canonical template record instead, so the day always
//   has its report page.
// - New stored source evidence before the period's soft close (the
//   next Chicago morning, 08:00 CT): append one new current version
//   under a stable source cursor derived from the source records
//   themselves — a tick with unchanged evidence is a no-op, never a
//   duplicate version.
// - At or after soft close the automatic job never rewrites the
//   report; late changes go through the report store's own
//   soft-close allowlist (appendReportLateUpdate), not this loop.
// - Restart catch-up covers only the current Chicago day; historical
//   missing periods are never backfilled here.
//
// The decision record is #9575 comment 7403974166 (2026-12-04).
import { createHash } from "node:crypto";
import {
  REPORT_TEMPLATE_VERSION,
  REPORT_TEMPLATES,
  composeReport,
  defaultImportance,
  generateReportFromStoredRecords,
} from "./report-composer.ts";
import { dailyReportPeriod, type DailyReportPeriod } from "./report-periods.ts";
import {
  appendReportRecord,
  defaultReportRecordsFile,
  makeReportRecord,
  readReportRecords,
  selectCurrentReportRecords,
  type ReportRecord,
  type ReportRecordLocation,
} from "./report-records.ts";
import { parseStoreBackend } from "./store-backend.ts";
import { createTursoDocumentRemote } from "./remote-stores.ts";

export const REPORT_SCHEDULER_INTERVAL_MS = 5 * 60_000;

const chicagoDateFormatter = new Intl.DateTimeFormat("en-US", {
  timeZone: "America/Chicago",
  year: "numeric",
  month: "2-digit",
  day: "2-digit",
});

/** The America/Chicago calendar date (YYYY-MM-DD) an instant falls on. */
export function chicagoCalendarDate(instant: string): string {
  const parts = Object.fromEntries(
    chicagoDateFormatter.formatToParts(new Date(instant)).map((part) => [part.type, part.value]),
  );
  return `${parts.year}-${parts.month}-${parts.day}`;
}

function requireCanonicalInstant(value: string, what: string): void {
  if (!Number.isFinite(Date.parse(value)) || new Date(value).toISOString() !== value) {
    throw new Error(`${what} must be a canonical ISO-8601 timestamp`);
  }
}

/** The stable source cursor for one source-evidence fingerprint: the
 * sorted IDs of the latest source records the composer would read.
 * Evidence arriving or changing moves the fingerprint; the clock
 * never does, so repeated ticks stay idempotent. */
export function reportSourceCursor(sourceRecordIds: readonly string[]): string {
  const key = JSON.stringify([...sourceRecordIds].sort());
  return `scheduler:${createHash("sha256").update(key).digest("hex")}`;
}

function overlaps(left: ReportRecord["period"], right: ReportRecord["period"]): boolean {
  return (
    Date.parse(left.periodStart) < Date.parse(right.periodEnd) &&
    Date.parse(left.periodEnd) > Date.parse(right.periodStart)
  );
}

/** Latest version per (period, template) among records visible at
 * asOf — the same selection generateReportFromStoredRecords makes —
 * restricted to the composer's source grain for a daily target:
 * daily records that are not themselves composed rollups. */
function sourceFingerprint(records: readonly ReportRecord[], period: DailyReportPeriod, asOf: string): string[] {
  const latest = new Map<string, ReportRecord>();
  for (const record of records) {
    if (Date.parse(record.asOf) > Date.parse(asOf)) continue;
    const key = `${record.period.id}\n${record.templateVersion}`;
    const previous = latest.get(key);
    if (
      !previous ||
      record.asOf > previous.asOf ||
      (record.asOf === previous.asOf && record.generatedAt > previous.generatedAt)
    ) {
      latest.set(key, record);
    }
  }
  return [...latest.values()]
    .filter(
      (record) =>
        record.period.kind === "daily" &&
        record.templateVersion !== REPORT_TEMPLATE_VERSION &&
        overlaps(record.period, period),
    )
    .map((record) => record.id)
    .sort();
}

function currentDailyRecord(records: readonly ReportRecord[], period: DailyReportPeriod): ReportRecord | undefined {
  return selectCurrentReportRecords([...records]).find(
    (record) => record.period.id === period.id && record.templateVersion === REPORT_TEMPLATE_VERSION,
  );
}

/** The empty canonical template record for a day with no composable
 * source evidence: the daily template sections and nothing else,
 * under the same stable cursor an evidence-free fingerprint yields,
 * so the first real evidence refresh supersedes it exactly once. */
export function emptyDailyTemplateRecord(period: DailyReportPeriod, asOf: string): ReportRecord {
  return makeReportRecord(
    {
      period,
      asOf,
      templateVersion: REPORT_TEMPLATE_VERSION,
      sourceCursor: reportSourceCursor([]),
      sources: [],
      blocks: REPORT_TEMPLATES.daily.map((title, index) => ({
        id: `template:section:${String(index + 1).padStart(2, "0")}`,
        text: title,
        relatedAt: period.periodStart,
        importance: defaultImportance("daily"),
      })),
    },
    asOf,
  );
}

export type DailyReportEnsureAction =
  | "created-template"
  | "created-from-evidence"
  | "refreshed"
  | "unchanged"
  | "after-soft-close";

export interface DailyReportEnsureResult {
  action: DailyReportEnsureAction;
  period: DailyReportPeriod;
  record?: ReportRecord;
}

/** One scheduler pass for one explicit daily period. Exported apart
 * from the current-day entry so the soft-close rule is exercisable
 * on a period whose close has already passed. */
export async function ensureDailyReport(
  location: ReportRecordLocation,
  period: DailyReportPeriod,
  now: string,
): Promise<DailyReportEnsureResult> {
  requireCanonicalInstant(now, "scheduler tick time");
  if (Date.parse(now) >= Date.parse(period.softCloseAt)) {
    return { action: "after-soft-close", period };
  }
  if (Date.parse(now) < Date.parse(period.periodStart) || Date.parse(now) >= Date.parse(period.periodEnd)) {
    throw new Error("scheduler tick time must fall within the target daily period");
  }

  const records = await readReportRecords(location);
  const fingerprint = sourceFingerprint(records, period, now);
  const cursor = reportSourceCursor(fingerprint);
  const current = currentDailyRecord(records, period);
  if (current && current.sourceCursor === cursor) {
    return { action: "unchanged", period, record: current };
  }

  if (fingerprint.length === 0) {
    // No evidence yet: an existing composed record (e.g. from the
    // generate-report CLI) is never downgraded to the template.
    if (current) return { action: "unchanged", period, record: current };
    const template = emptyDailyTemplateRecord(period, now);
    const appended = await appendReportRecord(location, template);
    return { action: "created-template", period, record: appended.record };
  }

  try {
    const generated = await generateReportFromStoredRecords(location, period, {
      asOf: now,
      generatedAt: now,
      sourceCursor: cursor,
    });
    return { action: current ? "refreshed" : "created-from-evidence", period, record: generated.record };
  } catch (error) {
    // Source records exist but none compose into this period (every
    // block is out-of-period or after the tick): the day still gets
    // its template record if it has none, and an existing record is
    // left exactly as it stands.
    if (!(error instanceof Error) || !error.message.startsWith("cannot compose a report")) throw error;
    if (current) return { action: "unchanged", period, record: current };
    const template = emptyDailyTemplateRecord(period, now);
    const appended = await appendReportRecord(location, template);
    return { action: "created-template", period, record: appended.record };
  }
}

/** One scheduler pass for the current America/Chicago day — the only
 * day this publisher ever touches. */
export async function ensureCurrentDailyReport(
  location: ReportRecordLocation,
  now: string,
): Promise<DailyReportEnsureResult> {
  requireCanonicalInstant(now, "scheduler tick time");
  return ensureDailyReport(location, dailyReportPeriod(chicagoCalendarDate(now)), now);
}

/** The report-record location the live aggregator writes to, resolved
 * exactly as the generate-report CLI resolves it. */
export function defaultReportSchedulerLocation(): ReportRecordLocation {
  return parseStoreBackend() === "turso" ? createTursoDocumentRemote() : defaultReportRecordsFile();
}

export interface ReportSchedulerHandle {
  stop(): void;
}

/** Start the publisher: one pass immediately, then one pass per
 * interval. Live-mode wiring lives in server.ts; a failed pass is
 * logged and retried on the next tick, and the timer is unref'd so
 * it never keeps the process alive. */
export function startDailyReportScheduler(
  location: ReportRecordLocation,
  options: { intervalMs?: number; now?: () => string } = {},
): ReportSchedulerHandle {
  const intervalMs = options.intervalMs ?? REPORT_SCHEDULER_INTERVAL_MS;
  const now = options.now ?? (() => new Date().toISOString());
  let running = false;
  const tick = async (): Promise<void> => {
    if (running) return;
    running = true;
    try {
      const result = await ensureCurrentDailyReport(location, now());
      if (result.action !== "unchanged") {
        console.log(`[reports] daily report ${result.action} for ${result.period.id}`);
      }
    } catch (error) {
      console.error(
        `[reports] WARNING: daily report scheduler pass failed: ${error instanceof Error ? error.message : String(error)}`,
      );
    } finally {
      running = false;
    }
  };
  void tick();
  const timer = setInterval(() => void tick(), intervalMs);
  timer.unref?.();
  return {
    stop(): void {
      clearInterval(timer);
    },
  };
}
