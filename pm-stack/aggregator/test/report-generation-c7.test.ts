import { afterEach, describe, expect, test } from "bun:test";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { generateReportFromStoredRecords } from "../src/report-composer.ts";
import {
  appendReportRecord,
  makeReportRecord,
  readCurrentReportRecords,
  type ReportRecord,
} from "../src/report-records.ts";
import { dailyReportPeriod, weeklyReportPeriod } from "../src/report-periods.ts";

const tempDirs: string[] = [];

async function storePath(): Promise<string> {
  const dir = await mkdtemp(join(tmpdir(), "report-generation-c7-"));
  tempDirs.push(dir);
  return join(dir, "reports.jsonl");
}

afterEach(async () => {
  await Promise.all(tempDirs.splice(0).map((dir) => rm(dir, { recursive: true, force: true })));
});

const SOURCE_AT = "2026-12-04T05:27:39.000Z";
const AS_OF = "2026-12-04T05:30:00.000Z";
const SOURCE_URL = "https://github.com/developing-today/code/pull/19492";
const SOURCE_TEXT = "PR #19492 wired the Project #4 pm-dashboard in-progress source.";

function sourceEvidenceRecord(): ReportRecord {
  const period = dailyReportPeriod("2026-12-03");
  return makeReportRecord(
    {
      period,
      asOf: SOURCE_AT,
      templateVersion: "daily-source-v1",
      sourceCursor: "github:pull:19492:merge:f0e2f9739e05",
      sources: [{ id: "pr-19492-merge", uri: SOURCE_URL, observedAt: SOURCE_AT }],
      blocks: [
        {
          id: "pr-19492-merge",
          text: SOURCE_TEXT,
          relatedAt: SOURCE_AT,
          links: [SOURCE_URL],
          importance: ["daily", "weekly"],
          classification: "implemented",
        },
      ],
    },
    SOURCE_AT,
  );
}

describe("C7 report generation from stored source evidence", () => {
  test("generates a real-day report and its weekly parent from persisted evidence", async () => {
    const file = await storePath();
    const source = sourceEvidenceRecord();
    await appendReportRecord(file, source);

    const daily = await generateReportFromStoredRecords(file, dailyReportPeriod("2026-12-03"), {
      asOf: AS_OF,
      generatedAt: "2026-12-04T05:30:01.000Z",
    });
    const weekly = await generateReportFromStoredRecords(file, weeklyReportPeriod("2026-11-30"), {
      asOf: AS_OF,
      generatedAt: "2026-12-04T05:30:02.000Z",
    });
    const persisted = await readCurrentReportRecords(file);
    const storedDaily = persisted.find((record) => record.id === daily.record.id);
    const storedWeekly = persisted.find((record) => record.id === weekly.record.id);

    expect(daily.inserted).toBe(true);
    expect(weekly.inserted).toBe(true);
    expect(storedDaily?.period.id).toBe("daily:2026-12-03:America/Chicago");
    expect(storedWeekly?.period.id).toBe("weekly:2026-11-30:America/Chicago");
    expect(storedDaily?.sources).toContainEqual({ id: "pr-19492-merge", uri: SOURCE_URL, observedAt: SOURCE_AT });
    expect(storedWeekly?.sources).toContainEqual({ id: "pr-19492-merge", uri: SOURCE_URL, observedAt: SOURCE_AT });
    expect(storedDaily?.blocks.some((block) => block.text === SOURCE_TEXT && block.links?.includes(SOURCE_URL))).toBe(
      true,
    );
    expect(storedWeekly?.blocks.some((block) => block.text === SOURCE_TEXT && block.links?.includes(SOURCE_URL))).toBe(
      true,
    );

    const weeklyRerun = await generateReportFromStoredRecords(file, weeklyReportPeriod("2026-11-30"), {
      asOf: AS_OF,
      generatedAt: "2026-12-04T05:45:00.000Z",
    });
    expect(weeklyRerun.inserted).toBe(false);
    expect(weeklyRerun.record.id).toBe(weekly.record.id);
  });
});
