import { describe, expect, test } from "bun:test";
import {
  buildAttention,
  chicagoYmd,
  deriveToday,
  monthTimeline,
  partitionFresh,
  roadmapDayGrain,
  sessionChildren,
  sessionRoots,
  timeline,
} from "../src/derive.ts";
import {
  type BoardItem,
  type OrchestrationSection,
  type RoadmapRow,
  type SessionFeedEntry,
  type TierItem,
} from "../src/model.ts";
import { renderAttention, renderRoadmap, renderToday } from "../src/render.ts";
import {
  FIXTURE_ATTENTION,
  FIXTURE_BOARD,
  FIXTURE_ITEMS,
  FIXTURE_ROADMAP,
  fixtureSource,
} from "../src/sources/fixtures.ts";

const NOW = Date.parse("2026-10-25T15:00:00Z");
const iso = (ms: number) => new Date(ms).toISOString();

const tierItem = (over: Partial<TierItem>): TierItem => ({
  id: "x",
  kind: "task",
  title: "Item",
  source: "github",
  reason: "Because.",
  since: iso(NOW),
  lastSeenAt: iso(NOW),
  ...over,
});

const section = (over: Partial<OrchestrationSection>): OrchestrationSection => ({
  version: 1,
  generatedAt: iso(NOW),
  runId: "orch-test",
  provenance: { sources: ["test run"] },
  tiers: { needsDrew: [], needsOrchestrator: [] },
  dependencies: [],
  goals: [],
  actions: [],
  ...over,
});

/** The fixture-feed section: ses_h_connect escalated to Drew by #899. */
const SECTION = section({
  tiers: {
    needsDrew: [
      tierItem({
        id: "ses_h_connect",
        kind: "session",
        sessionId: "ses_h_connect",
        title: "Connect the app",
        source: "opencode-laptop",
        reason: "Only Drew can pick which repo installs the developing.today app first.",
      }),
      tierItem({
        id: "goal_plaid",
        kind: "task",
        title: "Link the Citi accounts in Plaid",
        source: "tracked",
        reason: "Only Drew can complete the bank sign-in in his own browser.",
      }),
    ],
    needsOrchestrator: [],
  },
});

describe("freshness expiry (#898 §2/§5)", () => {
  test("finished runs expire after 2h; anything after 24h; fresh stays", () => {
    const feed: SessionFeedEntry[] = [
      { sessionId: "fresh-err", lastActivityAt: iso(NOW - 10 * 60_000), lastTurnError: "boom", activeToolCalls: 0 },
      { sessionId: "done-3h", lastActivityAt: iso(NOW - 3 * 3_600_000), outcome: "succeeded", activeToolCalls: 0 },
      {
        sessionId: "done-1h",
        lastActivityAt: iso(NOW - 1 * 3_600_000),
        outcome: "failed",
        lastTurnError: "x",
        activeToolCalls: 0,
      },
      { sessionId: "ancient", lastActivityAt: iso(NOW - 30 * 3_600_000), activeToolCalls: 1 },
      { sessionId: "no-time", lastActivityAt: null, lastTurnError: "boom", activeToolCalls: 0 },
    ];
    const { current, expired } = partitionFresh(feed, NOW);
    expect(current.map((e) => e.sessionId).sort()).toEqual(["done-1h", "fresh-err", "no-time"]);
    expect(expired.map((e) => e.sessionId).sort()).toEqual(["ancient", "done-3h"]);
  });
});

describe("tiering (#898 §2)", () => {
  const entry = (extra: Partial<SessionFeedEntry>): SessionFeedEntry => ({
    sessionId: "s",
    lastActivityAt: iso(NOW - 60_000),
    activeToolCalls: 0,
    ...extra,
  });

  test("decision-shaped questions need Drew, with the reason stated", () => {
    const view = buildAttention([entry({ awaitingQuestion: "Should I merge this now, or wait?" })], null, NOW);
    expect(view.drew).toHaveLength(1);
    expect(view.drew[0].drewReason).toContain("Waiting on your decision");
  });

  test("routine questions and errors are the orchestrator's", () => {
    const view = buildAttention(
      [
        entry({ sessionId: "q", awaitingQuestion: "What is the capital of France?" }),
        entry({ sessionId: "e", lastTurnError: "429 subscription quota exhausted" }),
        entry({ sessionId: "p", awaitingQuestion: "Permission pending: bash: bun test" }),
      ],
      null,
      NOW,
    );
    expect(view.drew).toHaveLength(0);
    expect(view.orchestrator).toHaveLength(3);
    expect(view.orchestrator.every((e) => (e.orchestratorNote ?? "").length > 0)).toBe(true);
  });

  test("destructive permission requests need Drew", () => {
    const view = buildAttention([entry({ awaitingQuestion: "Permission pending: bash: rm -rf build" })], null, NOW);
    expect(view.drew).toHaveLength(1);
    expect(view.drew[0].drewReason).toContain("destructive");
  });

  test("credential walls need Drew", () => {
    const view = buildAttention(
      [entry({ lastTurnError: "sign-in required: verification code sent to your email" })],
      null,
      NOW,
    );
    expect(view.drew).toHaveLength(1);
    expect(view.drew[0].drewReason).toContain("sign-in only you can complete");
  });

  test("the orchestration section's classification overrides local rules, reason verbatim", () => {
    const sec = section({
      tiers: {
        needsDrew: [tierItem({ id: "s", kind: "session", sessionId: "s", reason: "Only Drew can do this thing." })],
        needsOrchestrator: [],
      },
    });
    const view = buildAttention([entry({ lastTurnError: "plain error" })], sec, NOW);
    expect(view.drew).toHaveLength(1);
    expect(view.drew[0].drewReason).toBe("Only Drew can do this thing.");
    // Section items not backed by a live session in this feed (a task,
    // or a session on a server outside the feed) render as tier cards.
    const withExtra = buildAttention([entry({ lastTurnError: "plain error" })], SECTION, NOW);
    expect(withExtra.drewExtra.map((i) => i.id)).toEqual(["ses_h_connect", "goal_plaid"]);
  });

  test("Jules questions belong to the keeper, not Drew", () => {
    const view = buildAttention(
      [
        entry({
          sessionId: "4259424002214698449",
          source: "jules",
          awaitingQuestion: "Does this look good, and should I proceed?",
        }),
      ],
      null,
      NOW,
    );
    expect(view.drew).toHaveLength(0);
    expect(view.orchestrator).toHaveLength(1);
  });

  test("in-motion sessions are in neither queue", () => {
    const view = buildAttention([entry({ activeToolCalls: 2 })], null, NOW);
    expect(view.drew).toHaveLength(0);
    expect(view.orchestrator).toHaveLength(0);
    expect(view.all[0].tier).toBe("in-motion");
  });
});

describe("session hierarchy (#898 §5)", () => {
  test("children group under parents; roots exclude them", () => {
    const view = buildAttention(FIXTURE_ATTENTION, SECTION);
    const originalChild = view.all.find((e) => e.sessionId === "ses_k_wip_explore")!;
    const children = sessionChildren([...view.all, { ...originalChild, sessionId: "ses_k_wip_audit" }]);
    const roots = sessionRoots(view.all);
    expect(children.get("ses_k_wip")?.map((e) => e.sessionId)).toEqual(["ses_k_wip_explore", "ses_k_wip_audit"]);
    expect(roots.some((e) => e.sessionId === "ses_k_wip_explore")).toBe(false);
    expect(roots.some((e) => e.sessionId === "ses_k_wip")).toBe(true);
    // The finished fixture probe expired out entirely.
    expect(view.all.some((e) => e.sessionId === "ses_old_probe")).toBe(false);
    expect(view.expiredCount).toBeGreaterThanOrEqual(1);
    // The section's classification puts ses_h_connect in NEEDS DREW.
    expect(view.drew.some((e) => e.sessionId === "ses_h_connect")).toBe(true);
  });
});

describe("roadmap grains (#898 §3)", () => {
  test("month timeline places dated rows by month and keeps quarter grain", () => {
    const tl = monthTimeline(FIXTURE_ROADMAP);
    const keys = tl.lanes.map((l) => l.key);
    expect(keys).toContain("2026-10");
    expect(keys).toContain("2026-Q4");
  });

  test("month timeline sorts quarter and month lanes on one chronological scale (#3952)", () => {
    const mk = (id: number, horizon: string): RoadmapRow => ({
      id,
      subject: `grist:doc/Roadmap/${id}`,
      title: `Row ${id}`,
      area: "PM stack",
      status: "Planned",
      horizon,
      source: "",
      notes: "",
      links: [],
    });
    // Deliberately scrambled input order: the lane sequence must come from
    // the order scale, not from insertion order / sort stability.
    const tl = monthTimeline([
      mk(1, "Q1 2030"),
      mk(2, "Ongoing"),
      mk(3, "2027-01-15"),
      mk(4, "Q4 2026"),
      mk(5, "Unscheduled"),
      mk(6, "2026-10-24"),
      mk(7, "Q1 2027"),
      mk(8, "Someday"),
    ]);
    expect(tl.lanes.map((l) => l.key)).toEqual([
      "2026-10",
      "2026-Q4",
      "2027-01",
      "2027-Q1",
      "2030-Q1",
      "ongoing",
      "other:Someday",
      "unscheduled",
    ]);
    // The quarter view is unchanged: timeline() still uses laneFor orders
    // on the year*4+quarter scale.
    const qt = timeline([mk(9, "Q1 2030"), mk(10, "Q4 2026"), mk(11, "Q1 2027")]);
    expect(qt.lanes.map((l) => l.key)).toEqual(["2026-Q4", "2027-Q1", "2030-Q1"]);
    expect(qt.lanes.map((l) => l.order)).toEqual([8108, 8109, 8121]);
  });

  test("day grains window the dated rows and count the rest honestly", () => {
    const now = new Date("2026-10-24T18:00:00Z"); // Sat Oct 24, Chicago
    expect(chicagoYmd(now)).toBe("2026-10-24");
    const today = roadmapDayGrain(FIXTURE_ROADMAP, "today", now);
    expect(today.lanes).toHaveLength(1);
    expect(today.lanes[0].rows.length).toBeGreaterThan(0); // the 2026-10-24 seed row
    expect(today.coarse.length).toBeGreaterThan(0); // quarter-grain rows
    const week = roadmapDayGrain(FIXTURE_ROADMAP, "week", now);
    expect(week.lanes).toHaveLength(7);
  });

  test("roadmap renders the horizon switcher at day grain", async () => {
    const src = fixtureSource();
    const row: RoadmapRow = {
      id: 99,
      subject: "grist:doc/Roadmap/99",
      title: "Dated today row",
      area: "PM stack",
      status: "Planned",
      horizon: chicagoYmd(),
      source: "",
      notes: "",
      links: [],
    };
    const html = renderRoadmap([...FIXTURE_ROADMAP, row], await src.items([]), src.provenance(), "today");
    expect(html).toContain("Next 3 days");
    expect(html).toContain("Dated today row");
    expect(html).toContain("Undated or coarse horizons");
  });
});

describe("today view (#898 §4)", () => {
  const items = new Map(FIXTURE_ITEMS.map((i) => [i.ref, i]));

  test("renders the orchestration section when present", () => {
    const sec = section({
      goals: [
        {
          goalId: null,
          goal: "Keep the four repos healthy",
          momentum: "blocked",
          summary: "Waiting on the GitHub App route.",
          linedUp: [
            {
              title: "Ship aggregator slice 2",
              status: "in-progress",
              horizon: "today",
              horizonWhy: "Drew asked for it today",
              blockedBy: [{ task: "CI green", status: "in-progress" }],
            },
          ],
          progressedSinceLastRun: ["PR #892 merged"],
          stalled: [],
          gaps: [],
        },
      ],
    });
    const today = deriveToday(FIXTURE_BOARD, FIXTURE_ROADMAP, items, sec);
    expect(today.fromOrchestrator).toBe(true);
    expect(today.objectives[0].title).toBe("Ship aggregator slice 2");
    expect(today.objectives[0].chip).toContain("orchestrator");
    expect(today.objectives[0].detail).toContain("blocked by CI green");
    expect(today.momentum[0].state).toBe("blocked");
    expect(today.momentum[0].accomplished).toEqual(["PR #892 merged"]);
  });

  test("tolerates a string-shaped progressedSinceLastRun and renders it", async () => {
    // Regression for the /today 500: the orchestrator published each
    // goal's progressedSinceLastRun as a single string, and renderToday
    // called .map on it. The section type declares string[], so the
    // string shape arrives via a cast, exactly as it does at runtime.
    const sec = section({
      goals: [
        {
          goalId: null,
          goal: "Keep the four repos healthy",
          momentum: "moving",
          summary: "Sweeps are landing.",
          linedUp: [],
          progressedSinceLastRun: "PR #892 merged" as unknown as string[],
          stalled: [],
          gaps: [],
        },
      ],
    });
    const today = deriveToday(FIXTURE_BOARD, FIXTURE_ROADMAP, items, sec);
    expect(today.momentum[0].accomplished).toEqual(["PR #892 merged"]);
    const src = fixtureSource();
    const attention = buildAttention(await src.attention(), null);
    const html = renderToday(today, attention, await src.quota(), await src.coverage(), src.provenance());
    expect(html).toContain("Recently accomplished");
    expect(html).toContain("PR #892 merged");
  });

  test("renderToday coerces a non-array accomplished instead of crashing", async () => {
    // Belt-and-braces for the same regression: a TodayView that bypasses
    // derive.ts normalization must still render.
    const today = {
      fromOrchestrator: true,
      generatedAt: iso(NOW),
      objectives: [],
      momentum: [
        {
          project: "Keep the four repos healthy",
          state: "moving" as const,
          accomplished: "PR #892 merged" as unknown as string[],
        },
      ],
    };
    const src = fixtureSource();
    const attention = buildAttention(await src.attention(), null);
    const html = renderToday(today, attention, await src.quota(), await src.coverage(), src.provenance());
    expect(html).toContain("Recently accomplished");
    expect(html).toContain("PR #892 merged");
  });

  test("derives objectives + momentum without a summary, and says so on the page", async () => {
    const today = deriveToday(FIXTURE_BOARD, FIXTURE_ROADMAP, items, null);
    expect(today.fromOrchestrator).toBe(false);
    expect(today.objectives.length).toBeGreaterThan(0);
    expect(today.momentum.length).toBeGreaterThan(0);
    const src = fixtureSource();
    const attention = buildAttention(await src.attention(), null);
    const html = renderToday(today, attention, await src.quota(), await src.coverage(), src.provenance());
    expect(html).toContain("Top objectives");
    expect(html).toContain("Project momentum");
    expect(html).toContain("has not published a goal-measurement section yet");
  });

  test("prototype-spelling priorities use the unknown-priority rank", () => {
    const item = (title: string, priority: string): BoardItem => ({
      id: title,
      title,
      repo: "example/repo",
      source: "kaneo",
      status: "in-progress",
      priority,
      updatedAt: "2026-10-25T15:00:00.000Z",
      links: [],
    });
    const derivedOrder = (priorities: string[]) =>
      deriveToday(
        priorities.map((priority) => item(priority, priority)),
        [],
        new Map(),
        null,
        new Date(NOW),
      ).objectives.map((objective) => objective.title);

    // The known-priority anchor is "critical" (rank 0 in the ratified
    // four-band vocabulary, doc/agents/priority-model.md). This test
    // previously anchored on "urgent", which #16860 removed as a band:
    // priorityRank now ranks it as an unrecognized value (normal), so
    // it can no longer outrank an unknown priority and the old
    // expectations could never hold (#17532).
    for (const key of ["constructor", "__proto__", "toString", "hasOwnProperty", "valueOf"]) {
      const prototypeOrder = derivedOrder([key, "critical"]);
      const unknownOrder = derivedOrder(["unknown-a", "critical"]).map((title) =>
        title === "unknown-a" ? key : title,
      );
      expect(prototypeOrder).toEqual(unknownOrder);
      expect(prototypeOrder).toEqual(["critical", key]);
    }
    expect(derivedOrder(["normal", "critical"])).toEqual(["critical", "normal"]);
  });
});

describe("attention render (slice 2)", () => {
  test("tiers, reasons, source labels, collapse, coverage, expiry all render", async () => {
    const src = fixtureSource();
    const view = buildAttention(await src.attention(), SECTION);
    const html = renderAttention(view, await src.coverage(), src.provenance());
    expect(html).toContain("Needs User");
    // Section present: counts render as numbers and the tier header
    // carries the section's run id — no honesty banner (#1139).
    expect(html).not.toContain("Needs User (unknown)");
    expect(html).not.toContain("Tier source missing");
    expect(html).toContain("orch-test");
    expect(html).toContain("Why you:");
    expect(html).toContain("Only Drew can pick which repo installs");
    expect(html).toContain("OpenCode · laptop");
    expect(html).not.toContain("Jules"); // source retired (code#5098): no Jules coverage row or cards
    expect(html).toContain("sub-session");
    expect(html).toContain("Session coverage");
    expect(html).toContain("not wired");
    expect(html).toContain("expired out of this view");
    expect(html).not.toContain("one-shot probe"); // the expired fixture entry
  });
});

describe("attention honesty (#1139)", () => {
  test("absent section: banner renders, counts are unknown, never a confident zero", async () => {
    const src = fixtureSource();
    const view = buildAttention(await src.attention(), null);
    expect(view.tierSource.present).toBe(false);
    expect(view.tierSource.state).toBe("absent");
    const html = renderAttention(view, await src.coverage(), src.provenance());
    expect(html).toContain("Tier source missing");
    expect(html).toContain("the orchestrator's published queues are NOT reflected");
    expect(html).toContain("Needs User (unknown)");
    expect(html).toContain("Needs Orchestrator (unknown)");
    expect(html).not.toContain("Needs User (0)");
    // The false-reassurance empty copy is suppressed in this state.
    expect(html).not.toContain("Nothing in the user queue right now.");
  });

  test("invalid section: the banner names the failed check", async () => {
    const src = fixtureSource();
    const view = buildAttention(await src.attention(), null, Date.now(), {
      state: "invalid",
      failedChecks: ["provenance"],
    });
    expect(view.tierSource.present).toBe(false);
    const html = renderAttention(view, await src.coverage(), src.provenance());
    expect(html).toContain("Tier source invalid");
    expect(html).toContain("provenance");
    expect(html).toContain("Needs User (unknown)");
  });

  test("stale section: counts render, badged with a stale banner and the run stamp", async () => {
    const src = fixtureSource();
    const view = buildAttention(await src.attention(), SECTION, Date.now(), {
      state: "stale",
      runId: SECTION.runId,
      generatedAt: SECTION.generatedAt,
    });
    expect(view.tierSource.present).toBe(true);
    const html = renderAttention(view, await src.coverage(), src.provenance());
    expect(html).toContain("Tier source stale");
    expect(html).not.toContain("Needs User (unknown)");
    expect(html).toContain("orch-test");
  });

  test("today's derived banner names an invalid section instead of 'not published'", async () => {
    const src = fixtureSource();
    const items = new Map(FIXTURE_ITEMS.map((i) => [i.ref, i]));
    const today = deriveToday(FIXTURE_BOARD, FIXTURE_ROADMAP, items, null, new Date(), {
      state: "invalid",
      failedChecks: ["tiers.needsDrew"],
    });
    const attention = buildAttention(await src.attention(), null);
    const html = renderToday(today, attention, await src.quota(), await src.coverage(), src.provenance());
    expect(html).toContain("failed validation");
    expect(html).toContain("tiers.needsDrew");
    expect(html).not.toContain("has not published a goal-measurement section yet");
  });
});
