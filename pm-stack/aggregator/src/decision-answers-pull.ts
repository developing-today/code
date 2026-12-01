// Applying edge-recorded decision answers on return (#17084, the
// #13491 follow-on): the inbound half of the decision-events sync.
//
// Since the answer write path landed at the edge (PR #17083), an
// answer given while this machine is away stands in two Worker-side
// places: the set's stored definitions (as the ruling's summary)
// and the set's event log in D1. This machine's own decisions file
// knows nothing of it — and worse, the sync's definitions publish
// projects from that file, so the next publish would replace the
// Worker's document and revert the edge ruling's summary.
//
// This module closes the loop on the webhook leg of
// scripts/sync-decision-events.ts, BEFORE the definitions publish
// of the same run:
//
//   1. Read the set's events back from the Worker
//      (GET /sets/<setId>/events, the read-back the Worker has
//      always offered).
//   2. Keep the answer-bearing ones this machine did not emit —
//      type submit / defer / request-info whose eventId is not in
//      the local event log — in the order the Worker recorded them.
//   3. Apply each to the local set through recordResolutions, the
//      same recording the laptop's own submit endpoint uses: first
//      resolution wins, so an answer for a question this machine
//      has since ruled is a reported no-op, never an overwrite.
//   4. Take every pulled event into the local event log verbatim
//      (appendDecisionEventsVerbatim — log only, never the outbox),
//      applied or not: the event is part of the set's history, and
//      its presence in the log is what makes the next pull a no-op.
//
// A republish in the same run then projects the local file WITH
// the edge rulings in it, so the Worker's definitions and this
// machine's store agree again.
import {
  appendDecisionEventsVerbatim,
  readAllDecisionEvents,
  type DecisionEvent,
  type DecisionEventType,
} from "./decision-events.ts";
import { validateDecisionEvent, type DecisionSetEvent, type FetchFn } from "./decision-events-sync.ts";
import { workerBaseFromWebhookUrl } from "./decision-definitions.ts";
import { recordResolutions, type DecisionSet, type DecisionSubmission, type SubmissionOutcome } from "./decisions.ts";

/** The event types an answer travels as (the laptop's own mapping:
 * an answer is the set's "submit" event), and the ruling kind each
 * carries in its payload. */
const ANSWER_EVENT_KINDS: Partial<Record<string, DecisionSubmission["kind"]>> = {
  submit: "answered",
  defer: "deferred",
  "request-info": "request-info",
};

const str = (value: unknown): string | undefined => (typeof value === "string" ? value : undefined);

/** Read one set's events back from the decision-events Worker, in
 * the Worker's (ts, event_id) order. Throws on any failure — the
 * caller (the sync) reports it per set and fails the run, like the
 * definitions push: a pull that silently did not happen would let
 * the same run's publish revert an edge ruling. */
export async function fetchWorkerSetEvents(
  webhookUrl: string,
  secret: string,
  setId: string,
  fetchFn: FetchFn = fetch,
): Promise<DecisionSetEvent[]> {
  const base = workerBaseFromWebhookUrl(webhookUrl);
  const res = await fetchFn(`${base}/sets/${encodeURIComponent(setId)}/events?limit=1000`, {
    method: "GET",
    headers: { Authorization: `Bearer ${secret}` },
    signal: AbortSignal.timeout(30_000),
  });
  if (!res.ok) throw new Error(`worker events read failed: HTTP ${res.status}`);
  const body = (await res.json().catch(() => null)) as { events?: unknown } | null;
  if (!body || !Array.isArray(body.events)) throw new Error("worker events read failed: malformed response");
  const events: DecisionSetEvent[] = [];
  for (const raw of body.events) {
    const valid = validateDecisionEvent(raw);
    if (valid.ok && valid.value.setId === setId) events.push(valid.value);
  }
  return events;
}

/** The submission one Worker event carries, or null when it is not
 * an answer this set can take: not an answer-bearing type, a kind
 * that does not match its type, or a question the local set does
 * not hold (its ledgerId is derived here, from the local set — the
 * wire questionRef is the qid alone). */
export function submissionForWorkerEvent(
  set: DecisionSet,
  event: DecisionSetEvent,
): { submission: DecisionSubmission; questionIndex: number } | null {
  const kind = ANSWER_EVENT_KINDS[event.type];
  if (!kind || event.questionRef === null) return null;
  if (event.payload.kind !== kind) return null;
  for (const item of set.items) {
    const index = item.questions.findIndex((q) => q.qid === event.questionRef);
    if (index === -1) continue;
    const p = event.payload;
    const optionIds = Array.isArray(p.optionIds)
      ? p.optionIds.filter((x): x is string => typeof x === "string")
      : undefined;
    return {
      questionIndex: index + 1,
      submission: {
        ledgerId: item.ledgerId,
        qid: event.questionRef,
        kind,
        ...(str(p.optionId) ? { optionId: str(p.optionId) } : {}),
        ...(optionIds && optionIds.length > 0 ? { optionIds } : {}),
        ...(str(p.freeText) ? { freeText: str(p.freeText) } : {}),
        ...(str(p.customAnswer) ? { customAnswer: str(p.customAnswer) } : {}),
        ...(str(p.lean) === "none" || str(p.lean) === "skeptical" || str(p.lean) === "approve"
          ? { lean: str(p.lean) as DecisionSubmission["lean"] }
          : {}),
        ...(str(p.note) ? { note: str(p.note) } : {}),
        ...(str(p.comment) ? { comment: str(p.comment) } : {}),
      },
    };
  }
  return null;
}

export interface EdgeAnswersReport {
  setId: string;
  /** Answer-bearing Worker events not already in the local log. */
  considered: number;
  /** Of those, the submissions recordResolutions applied. */
  applied: number;
  outcomes: SubmissionOutcome[];
}

/** Pull one set's edge-recorded answers into the local store: apply
 * what the Worker holds that the local event log does not, through
 * the laptop's own recording rules, then take the pulled events
 * into the local log verbatim so the pull never repeats. The set
 * is judged as the caller read it; recordResolutions re-reads the
 * store itself, so a set that changed since is still safe (first
 * resolution wins there, not here). */
export async function applyEdgeAnswers(opts: {
  decisionsFile: string;
  eventsFile: string;
  set: DecisionSet;
  workerEvents: DecisionSetEvent[];
}): Promise<EdgeAnswersReport> {
  const local = await readAllDecisionEvents(opts.eventsFile);
  const known = new Set(local.filter((e) => e.setId === opts.set.setId).map((e) => e.eventId));
  const pulled = opts.workerEvents
    .filter((e) => !known.has(e.eventId))
    .sort((a, b) => (a.ts === b.ts ? a.eventId.localeCompare(b.eventId) : a.ts.localeCompare(b.ts)));
  const submissions: DecisionSubmission[] = [];
  const taken: DecisionEvent[] = [];
  for (const event of pulled) {
    const found = submissionForWorkerEvent(opts.set, event);
    if (!found) continue;
    submissions.push(found.submission);
    taken.push({
      eventId: event.eventId,
      setId: event.setId,
      questionRef: {
        ledgerId: found.submission.ledgerId,
        qid: found.submission.qid,
        questionIndex: found.questionIndex,
      },
      type: event.type as DecisionEventType,
      payload: event.payload,
      ts: event.ts,
    });
  }
  if (taken.length === 0) return { setId: opts.set.setId, considered: 0, applied: 0, outcomes: [] };
  const result = await recordResolutions(opts.decisionsFile, opts.set.setId, submissions, "edge-answer");
  const outcomes =
    result?.outcomes ?? taken.map((e) => ({ qid: e.questionRef!.qid, applied: false, reason: "unknown-set" }));
  await appendDecisionEventsVerbatim(opts.eventsFile, taken);
  return {
    setId: opts.set.setId,
    considered: taken.length,
    applied: outcomes.filter((o) => o.applied).length,
    outcomes,
  };
}
