import { afterEach, describe, expect, test } from "bun:test";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { chicagoCalendarDate, ensureCurrentDailyReport, ensureDailyReport } from "../src/report-scheduler.ts";
import {
  appendReportRecord,
  makeReportRecord,
  readCurrentReportRecords,
  readReportRecords,
} from "../src/report-records.ts";
import { dailyReportPeriod } from "../src/report-periods.ts";

const tempDirs: string[] = [];

async function storePath(): Promise<string> {
  const dir = await mkdtemp(join(tmpdir(), "report-scheduler-c7-"));
  tempDirs.push(dir);
  return join(dir, "reports.jsonl");
}

afterEach(async () => {
  await Promise.all(tempDirs.splice(0).map((dir) => rm(dir, { recursive: true, force: true })));
});

// 2026-12-04T14:30:00Z is 08:30 in Chicago (CST, UTC-6): the current
// Chicago day is 2026-12-04, whose soft close is 2026-12-05T14:00Z.
const MORNING = "2026-12-04T14:30:00.000Z";

function sourceEvidenceRecord(id: string, at: string, text: string) {
  const period = dailyReportPeriod("2026-12-04");
  return makeReportRecord(
    {
      period,
      asOf: at,
      templateVersion: "daily-source-v1",
      sourceCursor: `github:source:${id}`,
      sources: [{ id, uri: `https://example.invalid/${id}`, observedAt: at }],
      blocks: [
        {
          id,
          text,
          relatedAt: at,
          links: [`https://example.invalid/${id}`],
          importance: ["daily", "weekly"],
          classification: "implemented",
        },
      ],
    },
    at,
  );
}

describe("C7 daily report scheduler", () => {
  test("chicagoCalendarDate is DST-aware", () => {
    // CDT (UTC-5): 2026-07-01T04:30Z is still June 30 in Chicago.
    expect(chicagoCalendarDate("2026-07-01T04:30:00.000Z")).toBe("2026-06-30");
    expect(chicagoCalendarDate("2026-07-01T05:30:00.000Z")).toBe("2026-07-01");
    // CST (UTC-6): 2026-12-04T05:30Z is still December 3 in Chicago.
    expect(chicagoCalendarDate("2026-12-04T05:30:00.000Z")).toBe("2026-12-03");
    expect(chicagoCalendarDate(MORNING)).toBe("2026-12-04");
  });

  test("first tick creates one current-day template and repeated ticks do not duplicate it", async () => {
    const file = await storePath();
    const first = await ensureCurrentDailyReport(file, MORNING);
    expect(first.action).toBe("created-template");
    expect(first.period.id).toBe("daily:2026-12-04:America/Chicago");
    expect(first.record?.blocks.map((block) => block.text)).toEqual([
      "What changed",
      "Pivots and why",
      "Permanent remediations",
      "Activity",
    ]);

    const second = await ensureCurrentDailyReport(file, "2026-12-04T14:35:00.000Z");
    expect(second.action).toBe("unchanged");
    expect(second.record?.id).toBe(first.record?.id);
    expect(await readReportRecords(file)).toHaveLength(1);
  });

  test("stored evidence composes the current-day report instead of the template", async () => {
    const file = await storePath();
    await appendReportRecord(file, sourceEvidenceRecord("ev-1", "2026-12-04T13:00:00.000Z", "Shipped the thing."));
    const result = await ensureCurrentDailyReport(file, MORNING);
    expect(result.action).toBe("created-from-evidence");
    expect(result.record?.blocks.some((block) => block.text === "Shipped the thing.")).toBe(true);

    const again = await ensureCurrentDailyReport(file, "2026-12-04T14:35:00.000Z");
    expect(again.action).toBe("unchanged");
  });

  test("a new source cursor creates one new current record before soft close, idempotently", async () => {
    const file = await storePath();
    await appendReportRecord(file, sourceEvidenceRecord("ev-1", "2026-12-04T13:00:00.000Z", "First update."));
    const created = await ensureCurrentDailyReport(file, MORNING);
    expect(created.action).toBe("created-from-evidence");

    await appendReportRecord(file, sourceEvidenceRecord("ev-2", "2026-12-04T14:40:00.000Z", "Second update."));
    const refreshed = await ensureCurrentDailyReport(file, "2026-12-04T14:45:00.000Z");
    expect(refreshed.action).toBe("refreshed");
    if (!refreshed.record) throw new Error("Expected the refreshed report");
    expect(refreshed.record.id).not.toBe(created.record?.id);
    expect(refreshed.record.blocks.some((block) => block.text === "Second update.")).toBe(true);

    const repeated = await ensureCurrentDailyReport(file, "2026-12-04T14:50:00.000Z");
    expect(repeated.action).toBe("unchanged");
    const current = (await readCurrentReportRecords(file)).filter(
      (record) => record.period.id === "daily:2026-12-04:America/Chicago" && record.templateVersion === "c7-rollup-v1",
    );
    expect(current.map((record) => record.id)).toEqual([refreshed.record.id]);
  });

  test("after soft close the scheduler does not rewrite the report", async () => {
    const file = await storePath();
    const period = dailyReportPeriod("2026-12-03");
    const created = await ensureDailyReport(file, period, "2026-12-03T15:00:00.000Z");
    expect(created.action).toBe("created-template");
    const before = await readReportRecords(file);

    // The period's soft close is 2026-12-04T14:00:00.000Z (08:00 CT).
    expect(period.softCloseAt).toBe("2026-12-04T14:00:00.000Z");
    const late = await ensureDailyReport(file, period, "2026-12-04T14:05:00.000Z");
    expect(late.action).toBe("after-soft-close");
    expect(await readReportRecords(file)).toEqual(before);
  });

  test("catch-up touches only the current Chicago day, never a historical missing period", async () => {
    const file = await storePath();
    const result = await ensureCurrentDailyReport(file, MORNING);
    expect(result.period.id).toBe("daily:2026-12-04:America/Chicago");
    const periods = new Set((await readReportRecords(file)).map((record) => record.period.id));
    expect(periods).toEqual(new Set(["daily:2026-12-04:America/Chicago"]));
  });
});
