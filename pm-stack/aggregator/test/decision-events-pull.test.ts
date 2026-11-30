import { afterEach, beforeEach, describe, expect, test } from "bun:test";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import {
  applyWorkerEvents,
  emptyPullState,
  fetchWorkerSetEvents,
  listWorkerSets,
  pullSetAnswers,
  submissionForWorkerEvent,
  type PullState,
} from "../src/decision-events-pull.ts";
import type { DecisionSetEvent, FetchFn } from "../src/decision-events-sync.ts";
import { definitionsPublishedAt, toSetDefinitions } from "../src/decision-definitions.ts";
import { getDecisionSet, raiseDecisionSet, recordResolutions, type DecisionSetInput } from "../src/decisions.ts";

// #17084: the aggregator's inbound pull of edge-recorded decision
// answers. The fake Worker below implements the real read contract
// (GET /sets, GET /sets/<id>/events with the #9614 composite
// (ts, eventId) cursor) over an in-memory event store, so the pull
// is judged against the same shapes it will meet in production.

const WEBHOOK_URL = "https://decision-events.example/events";
const SECRET = "test-secret";

let dir: string;
let file: string;

beforeEach(async () => {
  dir = await mkdtemp(join(tmpdir(), "decision-events-pull-"));
  file = join(dir, "decisions.json");
});
afterEach(async () => {
  await rm(dir, { recursive: true, force: true });
});

function setInput(setId = "set-pull-1"): DecisionSetInput {
  return {
    setId,
    title: "Pull set",
    items: [
      {
        ledgerId: "item-a",
        title: "Item A",
        links: [],
        questions: [
          {
            question: "Pick one?",
            options: [
              { id: "a", label: "Ship A" },
              { id: "b", label: "Ship B" },
            ],
          },
          {
            question: "Second question?",
            options: [
              { id: "y", label: "Yes" },
              { id: "n", label: "No" },
            ],
          },
        ],
      },
    ],
  };
}

const ev = (eventId: string, extra: Partial<DecisionSetEvent> = {}): DecisionSetEvent => ({
  eventId,
  setId: "set-pull-1",
  questionRef: "item-a#1",
  type: "submit",
  payload: { kind: "answered", optionId: "a" },
  ts: "2026-11-30T10:00:00.000Z",
  ...extra,
});

/** A minimal in-memory decision-events Worker with the real read
 * contract: sets list + per-set event pages ordered by
 * (ts, eventId), resumed strictly after the composite cursor. */
function fakeWorker(store: DecisionSetEvent[]): FetchFn {
  return async (url: string, init?: RequestInit) => {
    const u = new URL(url);
    if ((init?.headers as Record<string, string> | undefined)?.Authorization !== `Bearer ${SECRET}`) {
      return Response.json({ error: "unauthorized" }, { status: 401 });
    }
    if (u.pathname === "/sets") {
      const bySet = new Map<string, number>();
      for (const e of store) bySet.set(e.setId, (bySet.get(e.setId) ?? 0) + 1);
      const sets = [...bySet.entries()].map(([setId, n]) => ({ setId, events: n }));
      return Response.json({ count: sets.length, sets });
    }
    const m = /^\/sets\/([^/]+)\/events$/.exec(u.pathname);
    if (m) {
      const setId = decodeURIComponent(m[1] as string);
      const limit = Number(u.searchParams.get("limit") ?? "200");
      const after = u.searchParams.get("after");
      let rows = store
        .filter((e) => e.setId === setId)
        .sort((x, y) => (x.ts === y.ts ? (x.eventId < y.eventId ? -1 : 1) : x.ts < y.ts ? -1 : 1));
      if (after) {
        const sep = after.indexOf("|");
        const afterTs = after.slice(0, sep);
        const afterId = after.slice(sep + 1);
        rows = rows.filter((e) => e.ts > afterTs || (e.ts === afterTs && e.eventId > afterId));
      }
      const page = rows.slice(0, limit);
      const last = page[page.length - 1];
      return Response.json({
        setId,
        count: page.length,
        events: page,
        nextAfter: last ? `${last.ts}|${last.eventId}` : null,
      });
    }
    return Response.json({ error: "not found" }, { status: 404 });
  };
}

describe("submissionForWorkerEvent", () => {
  test("converts a submit event, deriving ledgerId from the qid", () => {
    const sub = submissionForWorkerEvent(ev("e1"));
    expect(sub).toEqual({ ledgerId: "item-a", qid: "item-a#1", kind: "answered", optionId: "a" });
  });

  test("converts defer and request-info events, carrying lean/note", () => {
    expect(
      submissionForWorkerEvent(
        ev("e2", { type: "defer", payload: { kind: "deferred", lean: "approve", optionId: "b" } }),
      ),
    ).toEqual({ ledgerId: "item-a", qid: "item-a#1", kind: "deferred", lean: "approve", optionId: "b" });
    expect(
      submissionForWorkerEvent(ev("e3", { type: "request-info", payload: { kind: "request-info", note: "need costs" } })),
    ).toEqual({ ledgerId: "item-a", qid: "item-a#1", kind: "request-info", note: "need costs" });
  });

  test("falls back to the event type when the payload omits kind", () => {
    const sub = submissionForWorkerEvent(ev("e4", { payload: { optionId: "b" } }));
    expect(sub?.kind).toBe("answered");
    expect(sub?.optionId).toBe("b");
  });

  test("returns null for non-answer kinds, set-level events, bulk defers, and qids without a ledger prefix", () => {
    expect(submissionForWorkerEvent(ev("e5", { type: "draft", payload: { kind: "answered" } }))).toBeNull();
    expect(submissionForWorkerEvent(ev("e6", { questionRef: null }))).toBeNull();
    expect(
      submissionForWorkerEvent(ev("e7", { type: "defer", questionRef: null, payload: { bulk: true, deferredCount: 3 } })),
    ).toBeNull();
    expect(submissionForWorkerEvent(ev("e8", { questionRef: "no-hash" }))).toBeNull();
  });
});

describe("worker read client", () => {
  test("lists sets and pages events with the composite cursor", async () => {
    const store = [
      ev("e1", { ts: "2026-11-30T10:00:00.000Z" }),
      ev("e2", { ts: "2026-11-30T10:00:00.000Z", questionRef: "item-a#2" }),
      ev("e3", { ts: "2026-11-30T11:00:00.000Z", questionRef: "item-a#2" }),
    ];
    const fetchFn = fakeWorker(store);
    expect(await listWorkerSets(WEBHOOK_URL, SECRET, fetchFn)).toEqual(["set-pull-1"]);
    const p1 = await fetchWorkerSetEvents(WEBHOOK_URL, SECRET, "set-pull-1", { limit: 2, fetchFn });
    expect(p1.events.map((e) => e.eventId)).toEqual(["e1", "e2"]);
    expect(p1.nextAfter).toBe("2026-11-30T10:00:00.000Z|e2");
    const p2 = await fetchWorkerSetEvents(WEBHOOK_URL, SECRET, "set-pull-1", {
      limit: 2,
      after: p1.nextAfter,
      fetchFn,
    });
    expect(p2.events.map((e) => e.eventId)).toEqual(["e3"]);
  });

  test("rejects a bad secret instead of reading it as an empty log", async () => {
    const fetchFn = fakeWorker([]);
    await expect(fetchWorkerSetEvents(WEBHOOK_URL, "wrong", "set-pull-1", { fetchFn })).rejects.toThrow("HTTP 401");
  });
});

describe("pullSetAnswers (#17084 acceptance)", () => {
  test("an edge-recorded answer is applied on return", async () => {
    await raiseDecisionSet(file, setInput());
    const store = [ev("edge-1")];
    const state: PullState = emptyPullState();
    const report = await pullSetAnswers({
      decisionsFile: file,
      setId: "set-pull-1",
      webhookUrl: WEBHOOK_URL,
      webhookSecret: SECRET,
      state,
      fetchFn: fakeWorker(store),
    });
    expect(report.error).toBeUndefined();
    expect(report.fetched).toBe(1);
    expect(report.applied).toBe(1);
    const set = await getDecisionSet(file, "set-pull-1");
    const q1 = set!.items[0]!.questions[0]!;
    expect(q1.resolution).toMatchObject({ kind: "answered", optionId: "a", optionLabel: "Ship A", via: "decision-events-worker" });
    expect(set!.items[0]!.questions[1]!.resolution).toBeUndefined();
    // Consumed: the cursor advanced past the judged page.
    expect(state.cursors["set-pull-1"]).toBe("2026-11-30T10:00:00.000Z|edge-1");
  });

  test("a locally-resolved question is untouched; other edge rulings still apply", async () => {
    await raiseDecisionSet(file, setInput());
    // The laptop resolved q1 first, while it was home.
    const local = await recordResolutions(file, "set-pull-1", [
      { ledgerId: "item-a", qid: "item-a#1", kind: "answered", optionId: "b" },
    ]);
    expect(local!.outcomes).toEqual([{ qid: "item-a#1", applied: true }]);
    const store = [
      // The edge recorded a DIFFERENT ruling for q1 afterwards.
      ev("edge-1", { ts: "2026-11-30T10:00:00.000Z" }),
      ev("edge-2", {
        ts: "2026-11-30T10:05:00.000Z",
        questionRef: "item-a#2",
        type: "defer",
        payload: { kind: "deferred", lean: "skeptical" },
      }),
    ];
    const report = await pullSetAnswers({
      decisionsFile: file,
      setId: "set-pull-1",
      webhookUrl: WEBHOOK_URL,
      webhookSecret: SECRET,
      state: emptyPullState(),
      fetchFn: fakeWorker(store),
    });
    expect(report.applied).toBe(1);
    expect(report.outcomes.find((o) => o.eventId === "edge-1")).toMatchObject({
      applied: false,
      reason: "already-resolved",
    });
    const set = await getDecisionSet(file, "set-pull-1");
    // First resolution wins: the local ruling stands, word for word.
    expect(set!.items[0]!.questions[0]!.resolution).toMatchObject({ kind: "answered", optionId: "b", optionLabel: "Ship B" });
    expect(set!.items[0]!.questions[1]!.resolution).toMatchObject({ kind: "deferred", lean: "skeptical" });
  });

  test("re-runs are idempotent and the republished definitions keep the edge ruling", async () => {
    await raiseDecisionSet(file, setInput());
    const store = [ev("edge-1")];
    const fetchFn = fakeWorker(store);
    const state: PullState = emptyPullState();
    const first = await pullSetAnswers({
      decisionsFile: file,
      setId: "set-pull-1",
      webhookUrl: WEBHOOK_URL,
      webhookSecret: SECRET,
      state,
      fetchFn,
    });
    expect(first.applied).toBe(1);
    // Second run with the saved cursor: nothing new is even fetched
    // as a candidate (the page after the cursor is empty).
    const second = await pullSetAnswers({
      decisionsFile: file,
      setId: "set-pull-1",
      webhookUrl: WEBHOOK_URL,
      webhookSecret: SECRET,
      state,
      fetchFn,
    });
    expect(second.applied).toBe(0);
    expect(second.judged).toBe(0);
    // Cursor lost entirely: history is re-judged and every ruling
    // no-ops against the already-resolved question.
    const third = await pullSetAnswers({
      decisionsFile: file,
      setId: "set-pull-1",
      webhookUrl: WEBHOOK_URL,
      webhookSecret: SECRET,
      state: emptyPullState(),
      fetchFn,
    });
    expect(third.applied).toBe(0);
    expect(third.outcomes).toEqual([
      { eventId: "edge-1", qid: "item-a#1", applied: false, reason: "already-resolved" },
    ]);
    // The republish leg: definitions projected from the local file
    // after the pull carry the edge ruling's summary, so publishing
    // them back to the Worker keeps the question shown as ruled.
    const set = await getDecisionSet(file, "set-pull-1");
    const doc = toSetDefinitions(set!, definitionsPublishedAt(set!));
    expect(doc.items[0]!.questions[0]!.resolution).toMatchObject({
      kind: "answered",
      optionId: "a",
      optionLabel: "Ship A",
    });
    expect(doc.items[0]!.questions[1]!.resolution).toBeUndefined();
  });

  test("events this aggregator emitted itself are skipped, never re-judged", async () => {
    await raiseDecisionSet(file, setInput());
    const store = [
      // Own outbound event (already recorded locally when emitted).
      ev("own-1", { payload: { kind: "answered", optionId: "b" } }),
      ev("edge-1", { ts: "2026-11-30T10:01:00.000Z" }),
    ];
    const report = await pullSetAnswers({
      decisionsFile: file,
      setId: "set-pull-1",
      webhookUrl: WEBHOOK_URL,
      webhookSecret: SECRET,
      state: emptyPullState(),
      ownEventIds: new Set(["own-1"]),
      fetchFn: fakeWorker(store),
    });
    expect(report.skippedOwn).toBe(1);
    expect(report.applied).toBe(1);
    const set = await getDecisionSet(file, "set-pull-1");
    expect(set!.items[0]!.questions[0]!.resolution).toMatchObject({ optionId: "a" });
  });

  test("applyWorkerEvents reports unknown-set instead of consuming silently", async () => {
    const report = await applyWorkerEvents({
      decisionsFile: file,
      setId: "set-pull-1",
      events: [ev("edge-1")],
    });
    expect(report.judged).toBe(1);
    expect(report.applied).toBe(0);
    expect(report.outcomes).toEqual([
      { eventId: "edge-1", qid: "item-a#1", applied: false, reason: "unknown-set" },
    ]);
  });
});
