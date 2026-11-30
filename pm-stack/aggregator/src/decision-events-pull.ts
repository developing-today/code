// Decision-set ANSWER PULL (#17084 — the inbound half of the
// decision-events sync, follow-on to #13491's edge answer write path).
//
// decision-events-sync.ts is the OUTBOUND half: this aggregator's
// locally recorded events travel to the decision-events Worker, which
// stores them in D1. Since #13491's answer write path (PR #17083),
// the edge can also record Drew's answers directly against the
// Worker's stored definitions: an applied ruling joins the stored
// definitions document AND lands in the set's D1 event log as one
// decision-set event per ruling — type submit / defer / request-info
// with the laptop's own payload shape (submissionEventPayload in
// server-pages.ts: { kind, optionId?, optionIds?, freeText?,
// customAnswer?, lean?, note?, comment? }).
//
// Until this module, nothing read those events back: the local
// decisions file never learned of an edge-recorded ruling, so the
// question still showed open on the laptop, and the aggregator's
// next definitions publish (projected from the local file) would
// have replaced the Worker's stored document and reverted the edge
// ruling's resolution summary — the event log kept the answer, but
// the read path stopped showing it as ruled.
//
// This module is the return leg. For each set it pages the Worker's
// event log (GET /sets/<setId>/events, the composite (ts, eventId)
// cursor from #9614), keeps the answer-bearing events it did NOT
// itself emit (an event whose id is in the local append-only log was
// emitted here and is already recorded), converts each to a
// DecisionSubmission, and applies the batch through
// recordResolutions — the same recording rules the laptop's own
// submit path uses: first resolution wins per question, each
// submission judged independently with the usual outcome reasons.
// A question already resolved locally is therefore a no-op
// ("already-resolved"), never overwritten by a later edge ruling.
//
// Consumption is marked by a per-set cursor state file (the pull
// twin of the outbound per-leg sync state): the cursor advances
// only over pages that were fetched and judged, so a re-run resumes
// where the last run stopped, and a lost cursor simply re-judges
// history — every re-applied ruling lands on an already-resolved
// question and no-ops. Idempotence is structural, not assumed.
//
// Note on timestamps: recordResolutions stamps a resolution with
// the recording clock, so an applied edge ruling carries the pull
// time as its `at`, not the edge event's ts. The ruling's content
// (kind, chosen options, lean) is the event's; only the local
// record time differs, which is also what the definitions
// projection's publishedAt derivation expects (content-derived,
// monotonic with local state).
import { mkdir, readFile, rename, writeFile } from "node:fs/promises";
import { dirname } from "node:path";
import { workerBaseFromWebhookUrl } from "./decision-definitions.ts";
import { defaultDecisionOutboxFile } from "./decision-events.ts";
import {
  validateDecisionEvent,
  type DecisionSetEvent,
  type FetchFn,
} from "./decision-events-sync.ts";
import {
  recordResolutions,
  type DecisionSubmission,
  type SubmissionOutcome,
} from "./decisions.ts";

/** The `via` stamped on resolutions this pull records. */
export const DECISION_EVENTS_PULL_VIA = "decision-events-worker";

/** Answer-bearing event types -> the resolution kind they record.
 * Bulk defer events (type "defer", payload {bulk: true, ...}) carry
 * no questionRef and are filtered out by the questionRef check, like
 * every other non-answer kind (draft, edit, set.created, ...). */
const KIND_BY_EVENT_TYPE: Readonly<Record<string, DecisionSubmission["kind"]>> = {
  submit: "answered",
  defer: "deferred",
  "request-info": "request-info",
};

const RESOLUTION_KINDS: readonly string[] = ["answered", "deferred", "request-info"];

function stringField(payload: Record<string, unknown>, key: string): string | undefined {
  const v = payload[key];
  return typeof v === "string" && v !== "" ? v : undefined;
}

function stringListField(payload: Record<string, unknown>, key: string): string[] | undefined {
  const v = payload[key];
  if (!Array.isArray(v)) return undefined;
  const out = v.filter((x): x is string => typeof x === "string" && x !== "");
  return out.length > 0 ? out : undefined;
}

/**
 * Convert one Worker event to the DecisionSubmission it records, or
 * null when the event records no per-question ruling: a non-answer
 * kind, a set-level event (no questionRef), a bulk defer, or a qid
 * that does not carry its ledgerId (`<ledgerId>#<index>`). The
 * payload's own `kind` (the laptop payload shape always carries it)
 * wins when it names a resolution kind; the event type is the
 * fallback for producers that omit it. Field-level judgement
 * (bad-option, bad-lean, empty-answer, ...) is deliberately NOT
 * done here — recordResolutions owns it, so the edge's rulings are
 * judged by exactly the laptop's rules.
 */
export function submissionForWorkerEvent(event: DecisionSetEvent): DecisionSubmission | null {
  const typeKind = KIND_BY_EVENT_TYPE[event.type];
  if (!typeKind) return null;
  if (!event.questionRef) return null;
  const qid = event.questionRef;
  const hash = qid.lastIndexOf("#");
  if (hash <= 0 || hash === qid.length - 1) return null;
  const ledgerId = qid.slice(0, hash);
  const payloadKind = event.payload.kind;
  const kind =
    typeof payloadKind === "string" && RESOLUTION_KINDS.includes(payloadKind)
      ? (payloadKind as DecisionSubmission["kind"])
      : typeKind;
  const sub: DecisionSubmission = { ledgerId, qid, kind };
  const optionId = stringField(event.payload, "optionId");
  if (optionId) sub.optionId = optionId;
  const optionIds = stringListField(event.payload, "optionIds");
  if (optionIds) sub.optionIds = optionIds;
  const freeText = stringField(event.payload, "freeText");
  if (freeText) sub.freeText = freeText;
  const customAnswer = stringField(event.payload, "customAnswer");
  if (customAnswer) sub.customAnswer = customAnswer;
  const lean = stringField(event.payload, "lean");
  if (lean) sub.lean = lean as DecisionSubmission["lean"];
  const note = stringField(event.payload, "note");
  if (note) sub.note = note;
  const comment = stringField(event.payload, "comment");
  if (comment) sub.comment = comment;
  return sub;
}

// --- Worker read client (the definitions push's base-URL rule) ---

export interface WorkerEventsPage {
  events: DecisionSetEvent[];
  /** The Worker's composite cursor for the next page, or null. */
  nextAfter: string | null;
  /** Rows the Worker returned that failed local validation. */
  invalid: number;
}

/** GET one page of a set's events from the Worker. Throws on any
 * transport or shape failure — a page that cannot be read whole is
 * never partially consumed (the caller's cursor does not advance). */
export async function fetchWorkerSetEvents(
  webhookUrl: string,
  secret: string,
  setId: string,
  opts: { after?: string | null; limit?: number; fetchFn?: FetchFn } = {},
): Promise<WorkerEventsPage> {
  if (!webhookUrl || !secret) throw new Error("webhook url/secret unset");
  const fetchFn = opts.fetchFn ?? fetch;
  const base = workerBaseFromWebhookUrl(webhookUrl);
  const limit = opts.limit && opts.limit > 0 ? Math.min(Math.trunc(opts.limit), 1000) : 200;
  const params = new URLSearchParams({ limit: String(limit) });
  if (opts.after) params.set("after", opts.after);
  const res = await fetchFn(`${base}/sets/${encodeURIComponent(setId)}/events?${params.toString()}`, {
    method: "GET",
    headers: { Authorization: `Bearer ${secret}` },
    signal: AbortSignal.timeout(30_000),
  });
  if (!res.ok) throw new Error(`events pull failed: HTTP ${res.status}`);
  const out = (await res.json().catch(() => null)) as {
    events?: unknown;
    nextAfter?: unknown;
  } | null;
  if (!out || !Array.isArray(out.events)) throw new Error("events pull failed: malformed response");
  const events: DecisionSetEvent[] = [];
  let invalid = 0;
  for (const raw of out.events) {
    const v = validateDecisionEvent(raw);
    if (v.ok) events.push(v.value);
    else invalid += 1;
  }
  return {
    events,
    nextAfter: typeof out.nextAfter === "string" && out.nextAfter !== "" ? out.nextAfter : null,
    invalid,
  };
}

/** GET the Worker's set list ({count, sets: [{setId, ...}]}). */
export async function listWorkerSets(
  webhookUrl: string,
  secret: string,
  fetchFn: FetchFn = fetch,
): Promise<string[]> {
  if (!webhookUrl || !secret) throw new Error("webhook url/secret unset");
  const base = workerBaseFromWebhookUrl(webhookUrl);
  const res = await fetchFn(`${base}/sets`, {
    method: "GET",
    headers: { Authorization: `Bearer ${secret}` },
    signal: AbortSignal.timeout(30_000),
  });
  if (!res.ok) throw new Error(`set list failed: HTTP ${res.status}`);
  const out = (await res.json().catch(() => null)) as { sets?: unknown } | null;
  if (!out || !Array.isArray(out.sets)) throw new Error("set list failed: malformed response");
  const setIds: string[] = [];
  for (const entry of out.sets) {
    if (entry && typeof entry === "object" && typeof (entry as { setId?: unknown }).setId === "string") {
      setIds.push((entry as { setId: string }).setId);
    }
  }
  return setIds;
}

// --- Per-set consumption state (which Worker events are consumed) ---

export interface PullState {
  version: 1;
  /** setId -> the Worker cursor (nextAfter) of the last judged page. */
  cursors: Record<string, string>;
  updatedAt: string;
}

export function emptyPullState(): PullState {
  return { version: 1, cursors: {}, updatedAt: new Date(0).toISOString() };
}

/** Default pull-state path: beside the outbox, mirroring the
 * outbound sync state (`<outbox>.sync-state.json`). */
export function defaultDecisionEventsPullStateFile(
  env: Record<string, string | undefined> = process.env,
): string {
  const v = env.DECISION_EVENTS_PULL_STATE_FILE?.trim();
  return v ? v : `${defaultDecisionOutboxFile(env)}.pull-state.json`;
}

export async function loadPullState(path: string): Promise<PullState> {
  try {
    const raw = JSON.parse(await readFile(path, "utf8")) as Partial<PullState>;
    if (raw.version !== 1 || !raw.cursors || typeof raw.cursors !== "object") return emptyPullState();
    const cursors: Record<string, string> = {};
    for (const [k, v] of Object.entries(raw.cursors)) {
      if (typeof v === "string" && v !== "") cursors[k] = v;
    }
    return {
      version: 1,
      cursors,
      updatedAt: typeof raw.updatedAt === "string" ? raw.updatedAt : new Date(0).toISOString(),
    };
  } catch {
    return emptyPullState(); // missing/corrupt state re-judges; application no-ops
  }
}

export async function savePullState(path: string, state: PullState): Promise<void> {
  await mkdir(dirname(path), { recursive: true });
  const tmp = `${path}.tmp-${process.pid}`;
  await writeFile(tmp, `${JSON.stringify(state, null, 2)}\n`, "utf8");
  await rename(tmp, path);
}

// --- Applying a set's events through the recording rules ---

export interface AppliedEventOutcome extends SubmissionOutcome {
  eventId: string;
}

export interface ApplyReport {
  setId: string;
  /** Answer-bearing, not-self-emitted events judged this call. */
  judged: number;
  applied: number;
  outcomes: AppliedEventOutcome[];
  /** Events skipped without judging, by reason. */
  skippedOwn: number;
  skippedNotAnswer: number;
}

/**
 * Judge one batch of a set's Worker events against the local store:
 * drop the ones this aggregator emitted itself (their ids are in
 * the local event log — they are already recorded) and the ones
 * that record no per-question ruling, convert the rest, and apply
 * them through recordResolutions in page order. Pure judgement is
 * recordResolutions' alone: an edge ruling for a question already
 * resolved locally comes back applied=false / "already-resolved"
 * and the local ruling stands.
 */
export async function applyWorkerEvents(opts: {
  decisionsFile: string;
  setId: string;
  events: DecisionSetEvent[];
  ownEventIds?: ReadonlySet<string>;
  via?: string;
}): Promise<ApplyReport> {
  const report: ApplyReport = {
    setId: opts.setId,
    judged: 0,
    applied: 0,
    outcomes: [],
    skippedOwn: 0,
    skippedNotAnswer: 0,
  };
  const subs: { eventId: string; sub: DecisionSubmission }[] = [];
  for (const event of opts.events) {
    if (event.setId !== opts.setId) {
      report.skippedNotAnswer += 1;
      continue;
    }
    if (opts.ownEventIds?.has(event.eventId)) {
      report.skippedOwn += 1;
      continue;
    }
    const sub = submissionForWorkerEvent(event);
    if (!sub) {
      report.skippedNotAnswer += 1;
      continue;
    }
    subs.push({ eventId: event.eventId, sub });
  }
  report.judged = subs.length;
  if (subs.length === 0) return report;
  const result = await recordResolutions(
    opts.decisionsFile,
    opts.setId,
    subs.map((s) => s.sub),
    opts.via ?? DECISION_EVENTS_PULL_VIA,
  );
  if (!result) {
    // The set is not in the local store: nothing can be judged
    // against questions that are not here. Report every submission
    // as unknown rather than pretending consumption.
    for (const s of subs) {
      report.outcomes.push({ eventId: s.eventId, qid: s.sub.qid, applied: false, reason: "unknown-set" });
    }
    return report;
  }
  result.outcomes.forEach((outcome, i) => {
    report.outcomes.push({ ...outcome, eventId: subs[i]!.eventId });
    if (outcome.applied) report.applied += 1;
  });
  return report;
}

// --- Orchestration: page one set's Worker log and apply it ---

export interface PullSetReport extends ApplyReport {
  /** Events fetched from the Worker across all pages. */
  fetched: number;
  /** Worker rows that failed local validation. */
  invalid: number;
  /** Pages read before the log was exhausted (or the page cap hit). */
  pages: number;
  /** True when the page cap stopped the pull with more to read. */
  truncated: boolean;
  error?: string;
}

const MAX_PULL_PAGES = 50;

/**
 * Pull one set: page the Worker's event log from the state's
 * cursor, apply each page, and advance the cursor past a page only
 * after it was judged (the caller persists the state). A fetch
 * failure stops the pull with the cursor left at the last judged
 * page — the report carries the error, never a silent skip.
 */
export async function pullSetAnswers(opts: {
  decisionsFile: string;
  setId: string;
  webhookUrl: string;
  webhookSecret: string;
  state: PullState;
  ownEventIds?: ReadonlySet<string>;
  fetchFn?: FetchFn;
  limit?: number;
  maxPages?: number;
  via?: string;
}): Promise<PullSetReport> {
  const report: PullSetReport = {
    setId: opts.setId,
    judged: 0,
    applied: 0,
    outcomes: [],
    skippedOwn: 0,
    skippedNotAnswer: 0,
    fetched: 0,
    invalid: 0,
    pages: 0,
    truncated: false,
  };
  const maxPages = opts.maxPages && opts.maxPages > 0 ? opts.maxPages : MAX_PULL_PAGES;
  let after: string | null = opts.state.cursors[opts.setId] ?? null;
  try {
    for (;;) {
      const page = await fetchWorkerSetEvents(opts.webhookUrl, opts.webhookSecret, opts.setId, {
        after,
        limit: opts.limit,
        fetchFn: opts.fetchFn,
      });
      report.pages += 1;
      report.fetched += page.events.length;
      report.invalid += page.invalid;
      const applied = await applyWorkerEvents({
        decisionsFile: opts.decisionsFile,
        setId: opts.setId,
        events: page.events,
        ownEventIds: opts.ownEventIds,
        via: opts.via,
      });
      report.judged += applied.judged;
      report.applied += applied.applied;
      report.outcomes.push(...applied.outcomes);
      report.skippedOwn += applied.skippedOwn;
      report.skippedNotAnswer += applied.skippedNotAnswer;
      if (page.nextAfter === null || page.events.length === 0) {
        // Log exhausted. A null nextAfter on a non-empty page still
        // consumed that page (it was judged above); with no cursor
        // to advance to, the stored cursor is dropped so the next
        // pull re-judges from the start — safe, because judging is
        // idempotent.
        if (page.events.length > 0 && page.nextAfter === null) delete opts.state.cursors[opts.setId];
        break;
      }
      opts.state.cursors[opts.setId] = page.nextAfter;
      opts.state.updatedAt = new Date().toISOString();
      after = page.nextAfter;
      if (report.pages >= maxPages) {
        report.truncated = true;
        break;
      }
    }
  } catch (err) {
    report.error = err instanceof Error ? err.message : String(err);
  }
  return report;
}
