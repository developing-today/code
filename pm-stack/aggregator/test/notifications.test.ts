import { describe, expect, test } from "bun:test";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import {
  buildNotificationCandidates,
  decideNotification,
  deriveSoleDoorPoolIds,
  nextNotificationDigestAt,
  NOTIFICATION_CLASS_DEFAULTS,
  NOTIFICATION_CLASSES,
  normalizeSendTimestamp,
  repairLegacySendRow,
  rollupNotificationSends,
  sendTimestamp,
  type ConsoleNotificationCandidate,
  type NotificationCandidate,
  type NotificationSnapshot,
} from "../src/notifications.ts";
import { AlertsStore, type NotificationSendRow } from "../src/alerts.ts";
import { renderNotifications } from "../src/render.ts";
import { JsonlNotificationHistory } from "../src/notification-history.ts";
import type { Provenance } from "../src/model.ts";
import type { SqlClient } from "../src/sql-client.ts";

const TASK_NOW = Date.parse("2026-11-03T18:00:00Z");

function snapshot(overrides: Partial<NotificationSnapshot> = {}): NotificationSnapshot {
  return {
    attention: { drew: [], drewExtra: [] } as unknown as NotificationSnapshot["attention"],
    quota: { pools: [] } as unknown as NotificationSnapshot["quota"],
    health: { services: [] },
    ...overrides,
  };
}

describe("dashboard notification candidate derivation", () => {
  test("console trouble candidate enters the unified candidate pipeline", () => {
    const consoleCandidate: ConsoleNotificationCandidate = {
      class: "trouble",
      objectRef: "console:trouble:unit-pm-aggregator.service",
      stateFingerprint: "failed:since:1733250000000",
      title: "A unit keeps failing",
      body: "pm-aggregator.service has stayed failed for five minutes.",
      url: "/console/#more/services",
      observedAt: new Date(TASK_NOW).toISOString(),
      breakthrough: true,
    };
    const input = snapshot({ consoleCandidates: [consoleCandidate] });

    expect(buildNotificationCandidates(input, TASK_NOW)).toEqual([consoleCandidate]);
    expect(NOTIFICATION_CLASS_DEFAULTS.trouble).toBe(true);
    expect(NOTIFICATION_CLASSES.some((entry) => entry.id === "trouble")).toBe(true);
  });

  test("includes non-session needs-drew items and emits the 48-hour breakthrough step", () => {
    const item = {
      id: "developing-today/code#3317",
      kind: "task",
      title: "Queue engine task",
      source: "github",
      reason: "Waiting for a decision",
      since: new Date(TASK_NOW - 49 * 60 * 60_000).toISOString(),
      lastSeenAt: new Date(TASK_NOW).toISOString(),
      ref: "developing-today/code#3317",
    };
    const candidates = buildNotificationCandidates(
      snapshot({ attention: { drew: [], drewExtra: [item] } as unknown as NotificationSnapshot["attention"] }),
      TASK_NOW,
    );

    expect(candidates.map((entry) => entry.class)).toEqual(["needs-user", "blocked-age"]);
    expect(candidates[0].objectRef).toBe("item:developing-today/code#3317");
    expect(candidates[1].escalationStep).toBe(48);
    expect(candidates[1].breakthrough).toBe(true);
  });

  test("a later Drew action/comment on the matched dashboard object stops the needs-Drew ladder", () => {
    const since = new Date(TASK_NOW - 3 * 24 * 60 * 60_000).toISOString();
    const item = {
      id: "developing-today/code#3317",
      kind: "task",
      title: "Queue engine task",
      since,
      ref: "developing-today/code#3317",
    };
    const acted = buildNotificationCandidates(
      snapshot({
        attention: { drew: [], drewExtra: [item] } as unknown as NotificationSnapshot["attention"],
        drewActivity: [{ objectRef: "gh:developing-today/code#3317", at: new Date(TASK_NOW - 60_000).toISOString() }],
      }),
      TASK_NOW,
    );
    const preEntry = buildNotificationCandidates(
      snapshot({
        attention: { drew: [], drewExtra: [item] } as unknown as NotificationSnapshot["attention"],
        drewActivity: [
          { objectRef: "gh:developing-today/code#3317", at: new Date(TASK_NOW - 4 * 24 * 60 * 60_000).toISOString() },
        ],
      }),
      TASK_NOW,
    );

    expect(acted).toHaveLength(0);
    expect(preEntry.some((entry) => entry.class === "blocked-age")).toBe(true);
  });

  test("emits one digest-only needs-Drew reminder per week after the 48-hour breakthrough", () => {
    const since = TASK_NOW - (48 * 60 * 60_000 + 8 * 24 * 60 * 60_000);
    const item = {
      id: "developing-today/code#3317",
      kind: "task",
      title: "Queue engine task",
      since: new Date(since).toISOString(),
      lastSeenAt: new Date(TASK_NOW).toISOString(),
      ref: "developing-today/code#3317",
    };
    const make = (now: number) =>
      buildNotificationCandidates(
        snapshot({ attention: { drew: [], drewExtra: [item] } as unknown as NotificationSnapshot["attention"] }),
        now,
      ).filter((entry) => entry.class === "blocked-age" && entry.escalationStep === "weekly");

    const first = make(TASK_NOW);
    const nextWeek = make(TASK_NOW + 7 * 24 * 60 * 60_000);
    expect(first).toHaveLength(1);
    expect(first[0]).toMatchObject({ digestOnly: true, breakthrough: false, escalationStep: "weekly" });
    expect(decideNotification(first[0], [], TASK_NOW, false)).toBe("digest");
    expect(nextWeek[0].stateFingerprint).not.toBe(first[0].stateFingerprint);
  });

  test("only an explicitly sole-door pool gets near-wall warnings; wall candidates need time before reset", () => {
    const quota = {
      pools: [
        {
          id: "sole",
          provider: "Example",
          plan: "Pro",
          state: "near",
          windows: [
            { name: "weekly", unit: "requests", limit: 100, used: 90, percent: 90, resetsAt: "2026-11-10T00:00:00Z" },
          ],
        },
        {
          id: "multi",
          provider: "Other",
          plan: "Plus",
          state: "walled",
          windows: [
            { name: "weekly", unit: "tokens", limit: 100, used: 100, percent: 100, resetsAt: "2026-11-05T00:00:00Z" },
          ],
        },
      ],
    };
    const candidates = buildNotificationCandidates(
      snapshot({ quota: quota as unknown as NotificationSnapshot["quota"], soleDoorPoolIds: new Set(["sole"]) }),
      TASK_NOW,
    );

    expect(candidates.map((entry) => [entry.class, entry.objectRef])).toEqual([
      ["quota-near-wall", "quota:sole"],
      ["quota-wall", "quota:multi"],
    ]);
  });

  test("reports failing stack services, not unknown health", () => {
    const health = {
      services: [
        { def: { id: "aggregator", name: "Aggregator" }, state: "down", ok: false, detail: "probe failed" },
        { def: { id: "unknown", name: "Unknown" }, state: "unknown", ok: null, detail: "not measured" },
      ],
    };
    const candidates = buildNotificationCandidates(
      snapshot({ health: health as unknown as NotificationSnapshot["health"] }),
      TASK_NOW,
    );

    expect(candidates).toHaveLength(1);
    expect(candidates[0]).toMatchObject({ class: "stack-health", objectRef: "health:aggregator" });
  });
});

describe("notification transition policy", () => {
  const base: NotificationCandidate = {
    class: "needs-user",
    objectRef: "item:task-1",
    stateFingerprint: "enter",
    title: "Task 1",
    body: "Waiting",
    url: "/attention#task-1",
    observedAt: new Date(TASK_NOW).toISOString(),
    breakthrough: false,
  };

  test("fires on entry once, suppresses a steady state, and permits a changed state after cooldown", () => {
    const history = [
      {
        at: new Date(TASK_NOW - 7 * 60 * 60_000).toISOString(),
        class: base.class,
        objectRef: base.objectRef,
        stateFingerprint: base.stateFingerprint,
        outcome: "sent" as const,
      },
    ];
    expect(decideNotification(base, [], TASK_NOW, false)).toBe("send");
    expect(decideNotification(base, history, TASK_NOW, false)).toBe("suppress-dedupe");
    expect(decideNotification({ ...base, stateFingerprint: "changed" }, history, TASK_NOW, false)).toBe("send");
  });

  test("applies cooldown and quiet-hours digest, but allows the breakthrough set", () => {
    const recent = [
      {
        at: new Date(TASK_NOW - 60 * 60_000).toISOString(),
        class: base.class,
        objectRef: base.objectRef,
        stateFingerprint: "older-state",
        outcome: "sent" as const,
      },
    ];
    expect(decideNotification({ ...base, stateFingerprint: "changed" }, recent, TASK_NOW, false)).toBe(
      "suppress-cooldown",
    );
    expect(decideNotification({ ...base, objectRef: "other" }, [], TASK_NOW, true)).toBe("digest");
    expect(decideNotification({ ...base, class: "quota-wall", breakthrough: true }, [], TASK_NOW, true)).toBe("send");
  });

  test("the 24-hour blocked-age reminder is digest-only; 48-hour escalation breaks through", () => {
    const age24: NotificationCandidate = {
      ...base,
      class: "blocked-age",
      stateFingerprint: '{"step":24}',
      digestOnly: true,
      escalationStep: 24 as const,
    };
    const age48: NotificationCandidate = {
      ...age24,
      stateFingerprint: '{"step":48}',
      digestOnly: false,
      escalationStep: 48 as const,
      breakthrough: true,
    };
    expect(decideNotification(age24, [], TASK_NOW, false)).toBe("digest");
    expect(decideNotification(age48, [], TASK_NOW, true)).toBe("send");
  });

  test("digest scheduling uses each subscription timezone and the next noon/window-end boundary", () => {
    const quiet = { start: "23:00", end: "07:00", tz: "America/Chicago" };
    expect(new Date(nextNotificationDigestAt(Date.parse("2026-11-04T12:00:00Z"), quiet)).toISOString()).toBe(
      "2026-11-04T13:00:00.000Z",
    );
    expect(new Date(nextNotificationDigestAt(Date.parse("2026-11-04T14:00:00Z"), quiet)).toISOString()).toBe(
      "2026-11-04T18:00:00.000Z",
    );
    expect(new Date(nextNotificationDigestAt(Date.parse("2026-11-04T20:00:00Z"), quiet)).toISOString()).toBe(
      "2026-11-05T13:00:00.000Z",
    );
  });

  test("sole-door near-wall class is enabled for new subscriptions by the recommended defaults", () => {
    expect(NOTIFICATION_CLASS_DEFAULTS["quota-near-wall"]).toBe(true);
  });
});

describe("JsonlNotificationHistory", () => {
  test("records a decision durably and reloads it after store recreation", async () => {
    const dir = await mkdtemp(join(tmpdir(), "notification-history-"));
    const file = join(dir, "notifications.jsonl");
    const entry = {
      at: "2026-11-04T12:00:00.000Z",
      class: "needs-user" as const,
      objectRef: "item:task-1",
      stateFingerprint: "entered-needs-drew",
      outcome: "sent" as const,
      subscriptionId: "sub-1",
    };
    try {
      const history = new JsonlNotificationHistory(file);
      await history.append(entry);

      expect(await new JsonlNotificationHistory(file).read()).toEqual([entry]);
    } finally {
      await rm(dir, { recursive: true, force: true });
    }
  });
});

const NOW = new Date("2026-11-03T12:00:00Z");
// Rolling window: [2026-10-06T12:00Z, 2026-11-03T12:00Z], buckets of
// 7 days starting Oct 6, Oct 13, Oct 20, Oct 27.

const PROV: Provenance = {
  board: "x",
  roadmap: "x",
  items: "x",
  comments: "x",
  quota: "x",
  usage: "x",
  attention: "x",
  orchestration: "x",
  dns: "x",
  registry: "x",
  aa: "x",
};

function send(partial: Partial<NotificationSendRow>): NotificationSendRow {
  return {
    class: "incident",
    object_ref: "incident:x",
    incident_id: "inc-1",
    outcome: "sent",
    created_at: "2026-11-01T00:00:00Z",
    acted_on_at: null,
    ...partial,
  };
}

describe("rollupNotificationSends", () => {
  test("hand-checked fixture week: per-class, per-week sent/acted/ratio", () => {
    const rows: NotificationSendRow[] = [];
    // Week of Oct 27 (newest bucket): 10 incident sends, 3 acked in 24h.
    for (let i = 0; i < 10; i++) {
      rows.push(
        send({
          created_at: "2026-10-28T08:00:00Z",
          acted_on_at: i < 3 ? "2026-10-28T20:00:00Z" : null,
        }),
      );
    }
    // Week of Oct 6 (oldest bucket): 2 incident sends, 1 acked.
    rows.push(send({ created_at: "2026-10-07T08:00:00Z", acted_on_at: "2026-10-07T09:00:00Z" }));
    rows.push(send({ created_at: "2026-10-07T10:00:00Z" }));
    const rollup = rollupNotificationSends(rows, NOW);
    expect(rollup.windowStart).toBe("2026-10-06T12:00:00.000Z");
    expect(rollup.classes).toHaveLength(1);
    const incident = rollup.classes[0];
    expect(incident.class).toBe("incident");
    expect(incident.weeks.map((w) => w.sent)).toEqual([2, 0, 0, 10]);
    expect(incident.weeks.map((w) => w.acted)).toEqual([1, 0, 0, 3]);
    expect(incident.weeks[0].start).toBe("2026-10-06T12:00:00.000Z");
    expect(incident.weeks[3].start).toBe("2026-10-27T12:00:00.000Z");
    expect(incident.sent).toBe(12);
    expect(incident.acted).toBe(4);
    expect(incident.ratio).toBeCloseTo(4 / 12);
    expect(incident.proposal).toBe(false);
  });

  test("only outcome=sent counts; suppressed/gone/error never enter the denominator", () => {
    const rows = [
      send({ outcome: "suppressed-quiet", created_at: "2026-11-01T00:00:00Z" }),
      send({ outcome: "suppressed-dedupe", created_at: "2026-11-01T00:00:00Z" }),
      send({ outcome: "gone", created_at: "2026-11-01T00:00:00Z" }),
      send({ outcome: "error", created_at: "2026-11-01T00:00:00Z" }),
      send({ outcome: "sent", created_at: "2026-11-01T00:00:00Z", acted_on_at: "2026-11-01T01:00:00Z" }),
    ];
    const rollup = rollupNotificationSends(rows, NOW);
    expect(rollup.classes).toHaveLength(1);
    expect(rollup.classes[0].sent).toBe(1);
    expect(rollup.classes[0].acted).toBe(1);
    expect(rollup.classes[0].ratio).toBe(1);
  });

  test("the 24-hour acted window is inclusive at exactly 24h and closed after it", () => {
    const at = "2026-11-01T00:00:00Z";
    const rows = [
      send({ created_at: at, acted_on_at: "2026-11-02T00:00:00Z" }), // exactly 24h — counts
      send({ created_at: at, acted_on_at: "2026-11-02T00:00:01Z" }), // 24h + 1s — does not
      send({ created_at: at, acted_on_at: "2026-10-31T23:59:59Z" }), // before the send — does not
      send({ created_at: at, acted_on_at: null }), // never acked — does not
    ];
    const rollup = rollupNotificationSends(rows, NOW);
    expect(rollup.classes[0].sent).toBe(4);
    expect(rollup.classes[0].acted).toBe(1);
  });

  test("the rolling four-week window excludes older sends and future sends", () => {
    const rows = [
      send({ created_at: "2026-10-06T11:59:59Z", acted_on_at: "2026-10-06T12:30:00Z" }), // just before the window
      send({ created_at: "2026-10-06T12:00:00Z" }), // window start — included, oldest bucket
      send({ created_at: "2026-11-03T12:00:01Z" }), // after `now` — excluded
    ];
    const rollup = rollupNotificationSends(rows, NOW);
    expect(rollup.classes[0].sent).toBe(1);
    expect(rollup.classes[0].weeks[0].sent).toBe(1);
  });

  test("classes group separately; an undated sent row is counted as excluded, not as a send", () => {
    const rows = [
      send({ class: "test", object_ref: "test:push", incident_id: null, created_at: "2026-11-02T00:00:00Z" }),
      send({ class: "incident", created_at: null, sent_at: null }),
    ];
    const rollup = rollupNotificationSends(rows, NOW);
    expect(rollup.classes.map((c) => c.class)).toEqual(["test"]);
    expect(rollup.undated).toBe(1);
  });

  test("proposal: under 10% over the window proposes; exactly 10% and zero sends do not", () => {
    const rows: NotificationSendRow[] = [];
    for (let i = 0; i < 20; i++) {
      rows.push(
        send({
          class: "digest",
          created_at: "2026-11-01T00:00:00Z",
          acted_on_at: i === 0 ? "2026-11-01T01:00:00Z" : null,
        }),
      );
    }
    for (let i = 0; i < 10; i++) {
      rows.push(
        send({
          class: "edge",
          created_at: "2026-11-01T00:00:00Z",
          acted_on_at: i === 0 ? "2026-11-01T01:00:00Z" : null,
        }),
      );
    }
    const rollup = rollupNotificationSends(rows, NOW);
    const digest = rollup.classes.find((c) => c.class === "digest")!;
    const edge = rollup.classes.find((c) => c.class === "edge")!;
    expect(digest.ratio).toBeCloseTo(0.05);
    expect(digest.proposal).toBe(true);
    expect(edge.ratio).toBeCloseTo(0.1);
    expect(edge.proposal).toBe(false);
  });

  test("sent_at wins over created_at when a row carries both", () => {
    const row = send({ sent_at: "2026-10-07T00:00:00Z", created_at: "2026-11-02T00:00:00Z" });
    expect(sendTimestamp(row)).toBe("2026-10-07T00:00:00Z");
    const rollup = rollupNotificationSends([row], NOW);
    expect(rollup.classes[0].weeks[0].sent).toBe(1);
  });

  test("an at-only row (the live ledger's shape) is dated by its at column", () => {
    const row = send({ sent_at: null, created_at: null, at: "2026-10-07T00:00:00Z" });
    expect(sendTimestamp(row)).toBe("2026-10-07T00:00:00Z");
    const rollup = rollupNotificationSends([row], NOW);
    expect(rollup.undated).toBe(0);
    expect(rollup.classes[0].weeks[0].sent).toBe(1);
  });

  test("created_at wins over at when a row carries both", () => {
    const row = send({ created_at: "2026-11-02T00:00:00Z", at: "2026-10-07T00:00:00Z" });
    expect(sendTimestamp(row)).toBe("2026-11-02T00:00:00Z");
    const rollup = rollupNotificationSends([row], NOW);
    expect(rollup.classes[0].weeks[3].sent).toBe(1);
  });
});

describe("#14419 send ledger sent_at stamping and legacy repair", () => {
  test("logSend stamps sent_at explicitly in ISO-8601 UTC and sendTimestamp reads it back", async () => {
    const queries: string[] = [];
    const db: SqlClient = {
      ref: "test",
      async query<T>(sql: string): Promise<T[]> {
        queries.push(sql);
        // #14084 S2: logSend dual-writes the unified ledger, whose
        // insert ... returning * yields the inserted row on a real store.
        if (sql.includes("insert into push_sends")) return [{ id: 1 }] as T[];
        return [] as T[];
      },
    };
    const store = new AlertsStore(db);
    await store.logSend({
      class: "incident",
      objectRef: "incident:x",
      outcome: "sent",
      sentAt: "2026-11-01T08:00:00.000Z",
    });
    const legacy = queries.filter((q) => q.includes("insert into alerts.notification_sends"));
    expect(legacy).toHaveLength(1);
    expect(legacy[0]).toContain("sent_at");
    expect(legacy[0]).toContain("'2026-11-01T08:00:00.000Z'");
    expect(queries.some((q) => q.includes("insert into push_sends"))).toBe(true);
    // Read back: a row carrying exactly what the writer stamped.
    const row = send({ sent_at: "2026-11-01T08:00:00.000Z", created_at: null });
    expect(sendTimestamp(row)).toBe("2026-11-01T08:00:00.000Z");
    const rollup = rollupNotificationSends([row], NOW);
    expect(rollup.classes[0].sent).toBe(1);
    expect(rollup.undated).toBe(0);
    expect(rollup.alarm).toBe(false);
  });

  test("logSend's default stamp is ISO-8601 UTC", async () => {
    const queries: string[] = [];
    const db: SqlClient = {
      ref: "test",
      async query<T>(q: string): Promise<T[]> {
        queries.push(q);
        // #14084 S2 dual-write: the unified insert ... returning *.
        if (q.includes("insert into push_sends")) return [{ id: 1 }] as T[];
        return [] as T[];
      },
    };
    await new AlertsStore(db).logSend({ class: "test", objectRef: "test:push", outcome: "sent" });
    const stamped = /'(\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}\.\d{3}Z)'/.exec(queries.join("\n"));
    expect(stamped).not.toBeNull();
  });

  test("legacy space-format created_at is normalized and repairLegacySendRow backfills sent_at", () => {
    expect(normalizeSendTimestamp("2026-11-01 08:00:00")).toBe("2026-11-01T08:00:00.000Z");
    expect(normalizeSendTimestamp("2026-11-01 08:00:00.123")).toBe("2026-11-01T08:00:00.123Z");
    expect(normalizeSendTimestamp("not-a-date")).toBeNull();
    const legacy = send({ sent_at: null, created_at: "2026-11-01 08:00:00" });
    expect(sendTimestamp(legacy)).toBe("2026-11-01T08:00:00.000Z");
    expect(repairLegacySendRow(legacy).sent_at).toBe("2026-11-01T08:00:00.000Z");
    const rollup = rollupNotificationSends([legacy], NOW);
    expect(rollup.classes[0].sent).toBe(1);
    expect(rollup.undated).toBe(0);
  });

  test("an all-undated ledger triggers the alarm (excluded == total)", () => {
    const rows = [send({ created_at: null, sent_at: null }), send({ created_at: "garbage", sent_at: null })];
    const rollup = rollupNotificationSends(rows, NOW);
    expect(rollup.total).toBe(2);
    expect(rollup.undated).toBe(2);
    expect(rollup.alarm).toBe(true);
    const mixed = rollupNotificationSends([...rows, send({})], NOW);
    expect(mixed.alarm).toBe(false);
    expect(rollupNotificationSends([], NOW).alarm).toBe(false);
  });
});

describe("AlertsStore.listSends", () => {
  test("reads the notification_sends ledger", async () => {
    const rows = [send({})];
    const db: SqlClient = {
      ref: "test",
      async query<T>(sql: string): Promise<T[]> {
        expect(sql).toContain("alerts.notification_sends");
        return rows as T[];
      },
    };
    const store = new AlertsStore(db);
    expect(await store.listSends()).toEqual(rows);
  });
});

describe("renderNotifications", () => {
  test("renders the roll-up, the attribution note, and a display-only proposal", () => {
    const rows: NotificationSendRow[] = [];
    for (let i = 0; i < 20; i++) {
      rows.push(
        send({
          class: "digest",
          created_at: "2026-11-01T00:00:00Z",
          acted_on_at: i === 0 ? "2026-11-01T01:00:00Z" : null,
        }),
      );
    }
    const html = renderNotifications({ available: true, rollup: rollupNotificationSends(rows, NOW) }, PROV);
    expect(html).toContain("digest");
    expect(html).toContain("Proposal: default class");
    expect(html).toContain("never changes a preference or a default");
    expect(html).toContain("acted_on_at");
    expect(html).toContain("/api/notifications.json");
  });

  test("unavailable renders the paused message, not an empty roll-up", () => {
    const html = renderNotifications({ available: false, rollup: null }, PROV);
    expect(html).toContain("unreachable");
  });
});

describe("#7193 Codex regression fixes", () => {
  const pool = (over: Record<string, unknown>) => ({
    id: "p1",
    provider: "Example",
    plan: "Pro",
    state: "ok",
    windows: [],
    ...over,
  });

  test("decision-set push candidates link to the canonical credential-free page — oracle: candidate URL", () => {
    const candidates = buildNotificationCandidates(
      snapshot({
        decisionSets: [
          {
            setId: "set/with space?&",
            title: "A decision",
            token: "must-not-appear",
            createdAt: "2026-11-03T17:00:00Z",
            source: "test",
            items: [{ ledgerId: "item-1", title: "Item", group: "G", links: [], questions: [{}] }],
          } as unknown as NonNullable<NotificationSnapshot["decisionSets"]>[number],
        ],
      }),
      TASK_NOW,
    );

    expect(candidates.find((candidate) => candidate.objectRef === "decision-set:set/with space?&")?.url).toBe(
      "https://pm.security.cab/decisions?set=set%2Fwith%20space%3F%26",
    );
  });

  test("stale and errored quota reads never produce wall candidates", () => {
    for (const state of ["stale", "error"]) {
      const quota = {
        pools: [
          pool({
            state,
            windows: [
              { name: "weekly", unit: "tokens", limit: 100, used: 100, percent: 100, resetsAt: "2026-11-20T00:00:00Z" },
            ],
          }),
        ],
      };
      const candidates = buildNotificationCandidates(
        snapshot({ quota: quota as unknown as NotificationSnapshot["quota"], soleDoorPoolIds: new Set(["p1"]) }),
        TASK_NOW,
      );
      expect(candidates.filter((c) => c.class.startsWith("quota"))).toEqual([]);
    }
  });

  test("wall reset comes from the exhausted window, not a healthy short window", () => {
    const quota = {
      pools: [
        pool({
          windows: [
            { name: "5h", unit: "tokens", limit: 100, used: 10, percent: 10, resetsAt: "2026-11-03T19:00:00Z" },
            { name: "weekly", unit: "tokens", limit: 100, used: 100, percent: 100, resetsAt: "2026-11-06T18:00:00Z" },
          ],
        }),
      ],
    };
    const candidates = buildNotificationCandidates(
      snapshot({ quota: quota as unknown as NotificationSnapshot["quota"] }),
      TASK_NOW,
    );
    expect(candidates.map((c) => c.class)).toEqual(["quota-wall"]);
  });

  test("dedupe resets after a recovery marker, and only then", () => {
    const candidate: NotificationCandidate = {
      class: "stack-health",
      objectRef: "health:aggregator",
      stateFingerprint: '{"state":"down"}',
      title: "t",
      body: "b",
      url: "/health",
      observedAt: new Date(TASK_NOW).toISOString(),
      breakthrough: false,
    };
    const sent = {
      at: new Date(TASK_NOW - 7 * 24 * 60 * 60_000).toISOString(),
      class: "stack-health" as const,
      objectRef: "health:aggregator",
      stateFingerprint: '{"state":"down"}',
      outcome: "sent" as const,
    };
    expect(decideNotification(candidate, [sent], TASK_NOW, false)).toBe("suppress-dedupe");
    const recovered = {
      ...sent,
      at: new Date(TASK_NOW - 6 * 24 * 60 * 60_000).toISOString(),
      outcome: "recovered" as const,
    };
    expect(decideNotification(candidate, [sent, recovered], TASK_NOW, false)).toBe("send");
  });

  test("deriveSoleDoorPoolIds marks only single-pool providers", () => {
    const quota = {
      pools: [
        pool({ id: "a", provider: "Solo" }),
        pool({ id: "b", provider: "Duo" }),
        pool({ id: "c", provider: "Duo" }),
      ],
    } as unknown as NotificationSnapshot["quota"];
    expect([...deriveSoleDoorPoolIds(quota)]).toEqual(["a"]);
  });

  test("filterAttentionViewByRefs keeps only the named entries", async () => {
    const { filterAttentionViewByRefs } = await import("../src/derive.ts");
    const entry = (sessionId: string) => ({
      sessionId,
      state: "errored",
      order: 1,
      evidence: "",
      tier: "needs-drew",
      lastActivityAt: null,
    });
    const view = {
      drew: [entry("s1"), entry("s2")],
      orchestrator: [],
      drewExtra: [
        {
          id: "i1",
          kind: "task",
          title: "t",
          source: "github",
          reason: "r",
          since: "2026-11-03T00:00:00Z",
          lastSeenAt: "2026-11-03T00:00:00Z",
          ref: "developing-today/code#1",
        },
      ],
      orchestratorExtra: [],
      watchdog: [],
      all: [entry("s1"), entry("s2")],
      expiredCount: 0,
      tierSource: { present: true, state: "fresh" },
    } as unknown as Parameters<typeof filterAttentionViewByRefs>[0];
    const filtered = filterAttentionViewByRefs(view, ["session:s2", "gh:developing-today/code#1"]);
    expect(filtered.drew.map((e) => e.sessionId)).toEqual(["s2"]);
    expect(filtered.drewExtra.map((i) => i.id)).toEqual(["i1"]);
    expect(filtered.all.map((e) => e.sessionId)).toEqual(["s2"]);
  });
});
