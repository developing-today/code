import { afterAll, beforeAll, describe, expect, test } from "bun:test";
import { spawn, type Subprocess } from "bun";
import { mkdtempSync } from "node:fs";
import { readFile, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { appendReportRecord, makeReportRecord, readReportRecords } from "../src/report-records.ts";
import { loadFeed } from "../src/feed.ts";
import { loadConfig } from "../src/config.ts";
import { liveSource } from "../src/sources/live.ts";
import {
  dailyReportPeriod,
  monthlyReportPeriod,
  quarterlyReportPeriod,
  weeklyReportPeriod,
} from "../src/report-periods.ts";
import { SPACES, type ProjectSpace } from "../src/project-spaces-timeline.ts";
import type { TimelineIndex, TimelineIndexEntry } from "../src/project-spaces-timeline.ts";
import type { ProjectPoolItem } from "../src/model.ts";
import { buildProjectSpaces } from "../src/project-spaces-serving.ts";

// C7 leaf 4 serving integration (#12351): the pure spaces/timeline
// module (slice 1, PR #15887) read back through the aggregator's real
// serving paths, seeded from stored report records.
//
// Oracles:
// - read-back: one real-day page entry and its weekly parent are
//   served from the stored records — the seeded daily record's id
//   appears on its day node, nested under the seeded weekly record's
//   week, month, and quarter;
// - discoverability: the served timeline always marks exactly one
//   current quarter, and the spaces/timeline pages are registered
//   landings with the four stable space keys in order;
// - honesty: space sections with no source are served visibly
//   unavailable (available: false, "not available"), never invented;
// - links: every served timeline reference resolves — missingLinks
//   is empty and the C6/C8 reference entries name the seeded day and
//   its weekly parent.
let proc: Subprocess<"ignore", "pipe", "inherit"> | null = null;
let port = 0;
let recordsFile = "";
let feedFile = "";
let dailyRecordId = "";
const PROJECT_4_URL = "https://github.com/orgs/developing-today/projects/4";

function projectItem(
  number: number,
  area: string | null,
  status: string | null,
  title: string,
  projectUrl = PROJECT_4_URL,
): ProjectPoolItem {
  return {
    id: `project-item-${number}`,
    url: `${projectUrl}?pane=issue&itemId=${number}`,
    projectUrl,
    ref: `developing-today/code#${number}`,
    repo: "developing-today/code",
    number,
    issueUrl: `https://github.com/developing-today/code/issues/${number}`,
    title,
    state: "open",
    contentKind: "issue",
    status,
    area,
    horizon: null,
    kind: "Task",
  };
}

function record(kind: "daily" | "weekly" | "monthly" | "quarterly", id: string, cursor: string) {
  const period =
    kind === "daily"
      ? dailyReportPeriod(id)
      : kind === "weekly"
        ? weeklyReportPeriod(id)
        : kind === "monthly"
          ? monthlyReportPeriod(id)
          : quarterlyReportPeriod(id);
  return makeReportRecord(
    {
      period,
      asOf: "2026-11-24T18:00:00.000Z",
      templateVersion: "c7/v1",
      sourceCursor: cursor,
      sources: [],
      blocks: [{ id: `b-${cursor}`, text: `block ${cursor} <note>`, relatedAt: "2026-11-24T17:00:00.000Z" }],
    },
    "2026-11-24T18:00:00.000Z",
  );
}

async function get(path: string): Promise<Response> {
  return fetch(`http://127.0.0.1:${port}${path}`);
}

beforeAll(async () => {
  const dir = mkdtempSync(join(tmpdir(), "project-spaces-serving-"));
  recordsFile = join(dir, "report-records.jsonl");
  await appendReportRecord(recordsFile, record("quarterly", "2026-Q4", "q1"));
  await appendReportRecord(recordsFile, record("monthly", "2026-11", "m1"));
  await appendReportRecord(recordsFile, record("weekly", "2026-11-23", "w1"));
  const daily = await appendReportRecord(recordsFile, record("daily", "2026-11-24", "d1"));
  dailyRecordId = daily.record.id;
  const stored = await readReportRecords(recordsFile);
  expect(stored.map((r) => r.id)).toContain(dailyRecordId);

  feedFile = join(dir, "fleet-feed.json");
  const feedPauseFile = join(dir, "fleet-feed.pause");
  await writeFile(feedPauseFile, "test owns the seeded Project #4 feed");
  const now = new Date().toISOString();
  await writeFile(
    feedFile,
    JSON.stringify({
      version: 1,
      generatedAt: now,
      quota: { pools: [], burn: [], choices: { hasHeadroom: [], burnBeforeReset: [], doNotStart: [] } },
      attention: [],
      orchestration: {
        version: 1,
        generatedAt: now,
        runId: "project-spaces-serving-c7",
        provenance: { sources: ["project-spaces-serving-c7"], runId: "project-spaces-serving-c7" },
        tiers: { needsDrew: [], needsOrchestrator: [] },
        dependencies: [],
        goals: [],
        actions: [],
      },
      registry: [],
      projects: [
        projectItem(9501, "pm-dashboard", "In Progress", "Report source feed"),
        projectItem(9502, "pm-dashboard", "Done", "Completed report source feed"),
        projectItem(9503, "fleet-ops", "In Progress", "Unrelated fleet work"),
        projectItem(9504, "pm-dashboard", "In Review", "Report review"),
        projectItem(9505, "pm-dashboard", "In progress", "Noncanonical status"),
        projectItem(9506, "pm-dashboard", "In Progress", "Another project", "https://github.com/orgs/developing-today/projects/6"),
      ],
    }),
  );

  port = 6300 + Math.floor(Math.random() * 700);
  proc = spawn({
    cmd: ["bun", "run", "src/server.ts"],
    cwd: import.meta.dir + "/..",
    env: {
      ...Bun.env,
      PM_AGG_PORT: String(port),
      PM_AGG_FRESHNESS_PORT: String(port + 1000),
      PM_AGG_SOURCE: "live",
      PM_AGG_FEED_FILE: feedFile,
      PM_CORE_FEED_PAUSE_FILE: feedPauseFile,
      PM_PROJECTOR_URL: "off",
      PM_AGG_STORE_BACKEND: "file",
      PM_AGG_ACTIONS_FILE: join(dir, "actions.json"),
      PM_AGG_OUTAGE_QUEUE_FILE: join(dir, "outage-queue.json"),
      PM_AGG_EVENTS_FILE: join(dir, "events.json"),
      PM_AGG_IDENTITY_REGISTRY_FILE: join(dir, "identity-registry.json"),
      PM_AGG_BREAK_GLASS_FILE: join(dir, "break-glass-tokens.json"),
      PM_AGG_REPORT_RECORDS_FILE: recordsFile,
      FLEET_METADATA_DB: join(dir, "pm-metadata.sqlite"),
    },
    stdout: "pipe",
    stderr: "inherit",
  });
  const deadline = Date.now() + 20_000;
  let ready = false;
  while (Date.now() < deadline) {
    try {
      const res = await fetch(`http://127.0.0.1:${port}/api/health`);
      if (res.ok) {
        ready = true;
        break;
      }
    } catch {
      /* not up yet */
    }
    await Bun.sleep(120);
  }
  expect(ready).toBe(true);
}, 60_000);

afterAll(() => {
  proc?.kill();
});

describe("project spaces serving (#12351)", () => {
  test("PM stack in-progress space can be source-fed from its Project #4 area pool", () => {
    const spaces = buildProjectSpaces(
      [
        projectItem(9501, "pm-dashboard", "In Progress", "Report source feed"),
        projectItem(9502, "pm-dashboard", "Done", "Completed report source feed"),
        projectItem(9503, "fleet-ops", "In Progress", "Unrelated fleet work"),
      ],
      true,
    );
    const pmStack = spaces.find((space) => space.key === "PM stack")!;
    const inProgress = pmStack.sections.find((section) => section.name === "in-progress")!;

    expect(inProgress.available).toBe(true);
    expect(inProgress.text).toContain("GitHub Project #4");
    expect(inProgress.text).toContain("developing-today/code#9501");
    expect(inProgress.text).not.toContain("developing-today/code#9502");
    expect(inProgress.text).not.toContain("developing-today/code#9503");
  });

  test("the live source reads the seeded Project #4 pool", async () => {
    const raw = JSON.parse(await readFile(feedFile, "utf8")) as { projects?: unknown[] };
    expect(raw.projects).toHaveLength(6);

    const feed = await loadFeed(feedFile);
    expect(feed).not.toBeNull();
    expect(feed?.projects).toHaveLength(6);

    const src = liveSource(
      loadConfig({ ...Bun.env, PM_AGG_SOURCE: "live", PM_AGG_FEED_FILE: feedFile, PM_PROJECTOR_URL: "off" }),
    );
    expect(await src.projectsAvailable()).toBe(true);
    expect((await src.projects()).map((item) => item.ref)).toContain("developing-today/code#9501");
  });

  test("the spaces API serves only active pm-dashboard items from Project #4", async () => {
    const res = await get("/api/spaces.json");
    expect(res.status).toBe(200);
    const body = (await res.json()) as { spaces: ProjectSpace[] };
    const pmStack = body.spaces.find((space) => space.key === "PM stack")!;
    const inProgress = pmStack.sections.find((section) => section.name === "in-progress")!;

    expect(inProgress.available).toBe(true);
    expect(inProgress.text).toContain("developing-today/code#9501");
    expect(inProgress.text).toContain("developing-today/code#9504");
    expect(inProgress.text).not.toContain("developing-today/code#9502");
    expect(inProgress.text).not.toContain("developing-today/code#9503");
    expect(inProgress.text).not.toContain("developing-today/code#9505");
    expect(inProgress.text).not.toContain("developing-today/code#9506");
  });

  test("the four stable landings are served; missing sections stay visibly unavailable", async () => {
    const res = await get("/api/spaces.json");
    expect(res.status).toBe(200);
    const body = (await res.json()) as { spaces: ProjectSpace[] };
    expect(body.spaces.map((s) => s.key)).toEqual([...SPACES]);
    const fleet = body.spaces.find((s) => s.key === "Fleet")!;
    const exists = fleet.sections.find((s) => s.name === "exists")!;
    expect(exists.available).toBe(false);
    expect(exists.text).toBeNull();
    const related = fleet.sections.find((s) => s.name === "related")!;
    expect(related.available).toBe(true);
    expect(fleet.related).toEqual(["PM stack", "Atlas", "ID"]);
  });

  test("the spaces page renders every landing with not-available sections", async () => {
    const res = await get("/spaces");
    expect(res.status).toBe(200);
    const body = await res.text();
    expect(body).toContain("Project spaces");
    for (const key of SPACES) expect(body).toContain(key);
    expect(body).toContain("not available");
  });
});

describe("reports timeline serving (#12351)", () => {
  test("one real-day entry and its weekly parent read back from stored records", async () => {
    const res = await get("/api/timeline.json");
    expect(res.status).toBe(200);
    const body = (await res.json()) as {
      timeline: TimelineIndex;
      entries: TimelineIndexEntry[];
      missingLinks: string[];
    };
    const currents = body.timeline.quarters.filter((q) => q.current);
    expect(currents.length).toBe(1);
    expect(currents[0]!.quarter).toBe(body.timeline.currentQuarter);

    const quarter = body.timeline.quarters.find((q) => q.quarter === "2026-Q4")!;
    expect(quarter).toBeDefined();
    const month = quarter.months.find((m) => m.month === "2026-11")!;
    const week = month.weeks.find((w) => w.week === "2026-11-23")!;
    const day = week.days.find((d) => d.day === "2026-11-24")!;
    expect(day.recordIds).toContain(dailyRecordId);
    expect(JSON.stringify(day)).toContain("block d1 <note>");
    expect(JSON.stringify(week)).toContain("block w1 <note>");

    expect(body.missingLinks).toEqual([]);
    const entryIds = body.entries.map((e) => e.id);
    expect(entryIds).toContain("quarter:2026-Q4");
    expect(entryIds).toContain("week:2026-11-23");
    expect(entryIds).toContain("day:2026-11-24");
  });

  test("the timeline page renders the nested index with a marked current quarter", async () => {
    const res = await get("/timeline");
    expect(res.status).toBe(200);
    const body = await res.text();
    expect(body).toContain("Reports timeline");
    expect(body).toContain("Current quarter:");
    expect(body).toContain("(current)");
    expect(body).toContain("2026-Q4");
    expect(body).toContain("2026-11-24");
    expect(body).toContain("block d1 &lt;note&gt;");
    expect(body).toContain("block w1 &lt;note&gt;");
    expect(body).not.toContain("<note>");
  });
});
