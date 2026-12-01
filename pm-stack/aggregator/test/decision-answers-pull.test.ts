// Applying edge-recorded decision answers on return (#17084):
// the aggregator pulls a set's answer-bearing events back from the
// decision-events Worker and applies them to the local store.
//
// Oracle: an answer recorded at the edge (PR #17083) stands in the
// local decisions file after the pull — recorded through the
// laptop's own rules, via "edge-answer", with the owner's free text
// intact — and in the local event log verbatim, so a second pull
// is a no-op; an answer for a question the laptop has since ruled
// changes nothing (first resolution wins) yet still joins the log;
// and the definitions the sync publishes afterwards carry the edge
// ruling instead of reverting it.
import { afterEach, beforeEach, describe, expect, test } from "bun:test";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { applyEdgeAnswers, fetchWorkerSetEvents } from "../src/decision-answers-pull.ts";
import { readAllDecisionEvents } from "../src/decision-events.ts";
import type { DecisionSetEvent } from "../src/decision-events-sync.ts";
import { toSetDefinitions } from "../src/decision-definitions.ts";
import { getDecisionSet, raiseDecisionSet, recordResolutions, type DecisionSet } from "../src/decisions.ts";

let dir: string;
let file: string;
let eventsFile: string;

beforeEach(async () => {
  dir = await mkdtemp(join(tmpdir(), "decision-answers-pull-test-"));
  file = join(dir, "decisions.json");
  eventsFile = join(dir, "decision-events.jsonl");
});

afterEach(async () => {
  await rm(dir, { recursive: true, force: true });
});

async function raiseSet(): Promise<DecisionSet> {
  await raiseDecisionSet(file, {
    setId: "set-edge-1",
    title: "Edge answers set",
    items: [
      {
        ledgerId: "ledger-1",
        title: "First item",
        links: [],
        questions: [
          {
            question: "Ship it?",
            options: [
              { id: "yes", label: "Yes" },
              { id: "no", label: "No" },
            ],
          },
          {
            question: "Name it?",
            options: [{ id: "a", label: "Alpha" }],
          },
        ],
      },
    ],
  });
  const set = await getDecisionSet(file, "set-edge-1");
  if (!set) throw new Error("set was not stored");
  return set;
}

const workerEvent = (over: Partial<DecisionSetEvent>): DecisionSetEvent => ({
  eventId: "edge-event-1",
  setId: "set-edge-1",
  questionRef: "ledger-1#1",
  type: "submit",
  payload: { kind: "answered", optionId: "yes", freeText: "ship it today" },
  ts: "2026-11-30T05:00:00.000Z",
  ...over,
});

describe("applyEdgeAnswers", () => {
  test("an edge answer is applied to the local set, via edge-answer, free text intact", async () => {
    const set = await raiseSet();
    const report = await applyEdgeAnswers({ decisionsFile: file, eventsFile, set, workerEvents: [workerEvent({})] });
    expect(report).toMatchObject({ considered: 1, applied: 1 });
    const after = await getDecisionSet(file, "set-edge-1");
    const q = after?.items[0]?.questions[0];
    expect(q?.resolution).toMatchObject({
      kind: "answered",
      optionId: "yes",
      optionLabel: "Yes",
      freeText: "ship it today",
      via: "edge-answer",
    });
    // And the definitions the sync would now publish carry the
    // ruling's summary — the publish no longer reverts it.
    const doc = toSetDefinitions(after!, "2026-11-30T06:00:00.000Z");
    expect(doc.items[0]?.questions[0]?.resolution).toMatchObject({ kind: "answered", optionId: "yes" });
  });

  test("the pulled event joins the local log verbatim, and a second pull is a no-op", async () => {
    const set = await raiseSet();
    await applyEdgeAnswers({ decisionsFile: file, eventsFile, set, workerEvents: [workerEvent({})] });
    const logged = await readAllDecisionEvents(eventsFile);
    expect(logged).toHaveLength(1);
    expect(logged[0]).toMatchObject({
      eventId: "edge-event-1",
      setId: "set-edge-1",
      type: "submit",
      questionRef: { ledgerId: "ledger-1", qid: "ledger-1#1", questionIndex: 1 },
      ts: "2026-11-30T05:00:00.000Z",
    });
    const again = await applyEdgeAnswers({ decisionsFile: file, eventsFile, set, workerEvents: [workerEvent({})] });
    expect(again).toMatchObject({ considered: 0, applied: 0 });
    expect(await readAllDecisionEvents(eventsFile)).toHaveLength(1);
  });

  test("first resolution wins: an edge answer for a locally ruled question changes nothing but still joins the log", async () => {
    const set = await raiseSet();
    await recordResolutions(file, "set-edge-1", [
      { ledgerId: "ledger-1", qid: "ledger-1#1", kind: "answered", optionId: "no" },
    ]);
    const report = await applyEdgeAnswers({ decisionsFile: file, eventsFile, set, workerEvents: [workerEvent({})] });
    expect(report.considered).toBe(1);
    expect(report.applied).toBe(0);
    expect(report.outcomes).toEqual([{ qid: "ledger-1#1", applied: false, reason: "already-resolved" }]);
    const after = await getDecisionSet(file, "set-edge-1");
    expect(after?.items[0]?.questions[0]?.resolution).toMatchObject({ kind: "answered", optionId: "no" });
    expect(await readAllDecisionEvents(eventsFile)).toHaveLength(1);
  });

  test("non-answer events and answers for unknown questions are not pulled", async () => {
    const set = await raiseSet();
    const report = await applyEdgeAnswers({
      decisionsFile: file,
      eventsFile,
      set,
      workerEvents: [
        workerEvent({ eventId: "edge-event-2", type: "set.created", payload: {} }),
        workerEvent({ eventId: "edge-event-3", questionRef: "ledger-9#1" }),
        workerEvent({ eventId: "edge-event-4", type: "defer", payload: { kind: "answered", optionId: "yes" } }),
        workerEvent({
          eventId: "edge-event-5",
          questionRef: "ledger-1#2",
          type: "defer",
          payload: { kind: "deferred", lean: "approve" },
        }),
      ],
    });
    expect(report).toMatchObject({ considered: 1, applied: 1 });
    const after = await getDecisionSet(file, "set-edge-1");
    expect(after?.items[0]?.questions[1]?.resolution).toMatchObject({ kind: "deferred", lean: "approve" });
    expect(after?.items[0]?.questions[0]?.resolution).toBeUndefined();
  });
});

describe("fetchWorkerSetEvents", () => {
  test("it reads the set's events beside the /events endpoint, secret in hand", async () => {
    const asked: { url: string; authorization?: string }[] = [];
    const fetchFn = (async (url: string, init?: { headers?: Record<string, string> }) => {
      asked.push({ url, authorization: init?.headers?.Authorization });
      return {
        ok: true,
        status: 200,
        json: async () => ({ setId: "set-edge-1", count: 1, events: [workerEvent({})], nextAfter: null }),
      };
    }) as never;
    const events = await fetchWorkerSetEvents("https://worker.test/events", "pull-secret", "set-edge-1", fetchFn);
    expect(asked).toEqual([
      { url: "https://worker.test/sets/set-edge-1/events?limit=1000", authorization: "Bearer pull-secret" },
    ]);
    expect(events).toEqual([workerEvent({})]);
  });
});
