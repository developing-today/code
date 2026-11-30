// Answer submissions at the edge (#13491): recording a decision
// set's answers in the decision-events Worker, against the set's
// stored definitions, while the laptop is away.
//
// Until this module, the Worker held a set's questions (the
// definitions slice, src/definitions.ts) and its activity (events),
// but an answer could only be recorded by the laptop's endpoint
// (POST /api/decisions/<setId>/submit in the aggregator): with the
// laptop away, an answer was held until it came back. Here the
// Worker judges a submission batch against the definitions it
// already stores — the same questions, the same options — using
// the aggregator's own rules, and records what it accepts two ways:
//
//   - the question's resolution summary joins the stored
//     definitions document, so the edge's next read shows the
//     question as ruled (kind and chosen option labels only — the
//     owner's free text never enters the definitions document,
//     exactly the rule src/definitions.ts already enforces);
//   - one decision-set event per applied submission, in the wire
//     shape the aggregator's submit path emits (type submit / defer
//     / request-info, questionRef the qid, payload the submission's
//     fields with free text truncated to 2000 chars), stored in D1
//     and fanned out like any other event — so the laptop, when it
//     returns, reads the answer back from the set's event log.
//
// The judging rules mirror the aggregator's recordResolutions
// (pm-stack/aggregator/src/decisions.ts) and parseDecisionSubmissions
// (pm-stack/aggregator/src/server-pages.ts): first resolution wins,
// each submission is judged independently and its outcome reported,
// one stale or malformed entry never fails the batch. The two
// implementations are deliberately independent (the Worker is a
// standalone package) and must be kept in step by the tests on both
// sides, not by a shared import — the same rule the event and
// definitions contracts follow.
//
// Kept free of Cloudflare runtime types so the contract is
// unit-testable anywhere (bun test); src/index.ts wires it to D1
// and the Durable Object.

import type { DefinitionQuestion, SetDefinitions } from "./definitions.ts";
import type { DecisionSetEvent } from "./events.ts";

export type AnswerKind = "answered" | "deferred" | "request-info";

export const DEFER_LEANS = ["none", "skeptical", "approve"] as const;
export type DeferLean = (typeof DEFER_LEANS)[number];

export function isDeferLean(value: unknown): value is DeferLean {
  return typeof value === "string" && (DEFER_LEANS as readonly string[]).includes(value);
}

/** One answer for one question, in the shape the laptop's submit
 * endpoint accepts: the ruling's kind, the chosen option(s), and
 * the owner's own words where the kind carries them. */
export interface AnswerSubmission {
  ledgerId: string;
  qid: string;
  kind: AnswerKind;
  optionId?: string;
  /** Multi mode: every chosen option id. */
  optionIds?: string[];
  freeText?: string;
  /** The "my own answer" field; an alias source for the answer text. */
  customAnswer?: string;
  lean?: DeferLean;
  /** Request-info only: what the owner says is missing (optional). */
  note?: string;
  /** Any kind: a remark to attach to the resolution. */
  comment?: string;
}

/** How one submission was judged: applied, or the reason it was
 * not — the same reason strings the laptop's endpoint reports. */
export interface AnswerOutcome {
  qid: string;
  applied: boolean;
  reason?: string;
}

const ANSWER_KINDS: readonly string[] = ["answered", "deferred", "request-info"];
const EVENT_PAYLOAD_TEXT_MAX = 2000;

/** Parse a submissions array — the same contract as the laptop's
 * parseDecisionSubmissions: 1–256 entries, each naming its item,
 * question and kind; a deferred entry must carry its lean. One
 * malformed entry fails the parse (the batch is the caller's own
 * form post, not a sync stream), as on the laptop. */
export function parseAnswerSubmissions(
  raw: unknown,
): { ok: true; value: AnswerSubmission[] } | { ok: false; error: string } {
  if (!Array.isArray(raw) || raw.length < 1 || raw.length > 256) {
    return { ok: false, error: "submissions must be an array of 1-256 entries" };
  }
  const submissions: AnswerSubmission[] = [];
  for (const entry of raw) {
    if (!entry || typeof entry !== "object" || Array.isArray(entry)) {
      return { ok: false, error: "submissions entries must be objects" };
    }
    const s = entry as Record<string, unknown>;
    const ledgerId = typeof s.ledgerId === "string" ? s.ledgerId : "";
    const qid = typeof s.qid === "string" ? s.qid : "";
    const kind = s.kind;
    if (!ledgerId || !qid || typeof kind !== "string" || !ANSWER_KINDS.includes(kind)) {
      return { ok: false, error: "submissions entries require ledgerId, qid and kind answered|deferred|request-info" };
    }
    if (kind === "deferred" && !isDeferLean(s.lean)) {
      return { ok: false, error: "deferred submissions require a lean of none|skeptical|approve" };
    }
    submissions.push({
      ledgerId,
      qid,
      kind: kind as AnswerKind,
      ...(typeof s.optionId === "string" ? { optionId: s.optionId } : {}),
      ...(Array.isArray(s.optionIds)
        ? { optionIds: s.optionIds.filter((x): x is string => typeof x === "string") }
        : {}),
      ...(typeof s.freeText === "string" ? { freeText: s.freeText } : {}),
      ...(typeof s.customAnswer === "string" ? { customAnswer: s.customAnswer } : {}),
      ...(isDeferLean(s.lean) ? { lean: s.lean } : {}),
      ...(typeof s.note === "string" ? { note: s.note } : {}),
      ...(typeof s.comment === "string" ? { comment: s.comment } : {}),
    });
  }
  return { ok: true, value: submissions };
}

/** The event type a ruling kind travels as — the laptop's mapping
 * (its eventTypeForKind): an answer is the set's "submit" event. */
export function eventTypeForKind(kind: AnswerKind): "submit" | "defer" | "request-info" {
  return kind === "answered" ? "submit" : kind === "deferred" ? "defer" : "request-info";
}

/** The event payload a submission travels with — the laptop's
 * submissionEventPayload: the submission's own fields, free text
 * truncated. This is the one place the owner's words are recorded
 * at the edge, in the event log, as on the laptop. */
export function answerEventPayload(sub: AnswerSubmission): Record<string, unknown> {
  return {
    kind: sub.kind,
    ...(sub.optionId ? { optionId: sub.optionId } : {}),
    ...(sub.optionIds ? { optionIds: sub.optionIds } : {}),
    ...(sub.freeText ? { freeText: sub.freeText.slice(0, EVENT_PAYLOAD_TEXT_MAX) } : {}),
    ...(sub.customAnswer ? { customAnswer: sub.customAnswer.slice(0, EVENT_PAYLOAD_TEXT_MAX) } : {}),
    ...(sub.lean ? { lean: sub.lean } : {}),
    ...(sub.note ? { note: sub.note.slice(0, EVENT_PAYLOAD_TEXT_MAX) } : {}),
    ...(sub.comment ? { comment: sub.comment.slice(0, EVENT_PAYLOAD_TEXT_MAX) } : {}),
  };
}

function findQuestion(doc: SetDefinitions, ledgerId: string, qid: string): DefinitionQuestion | null {
  const item = doc.items.find((i) => i.ledgerId === ledgerId);
  if (!item) return null;
  return item.questions.find((q) => q.qid === qid) ?? null;
}

export interface AppliedAnswers {
  /** The definitions document with each applied ruling recorded as
   * the question's resolution summary. The input document is not
   * mutated; this is a new document (unchanged in content when no
   * submission applied). */
  definitions: SetDefinitions;
  outcomes: AnswerOutcome[];
  /** One event per applied submission, in submission order. */
  events: DecisionSetEvent[];
}

/** Judge a batch of submissions against a set's definitions and
 * record the rulings that apply. Mirrors recordResolutions on the
 * laptop: first resolution wins per question (a question already
 * ruled — by the laptop's last publish, or by an earlier entry in
 * this same batch — is reported already-resolved), a deferred
 * ruling may carry tentative option picks as guidance, an answered
 * ruling needs a valid option pick or the owner's own text, and
 * multi picks need a multi-mode question. `now` is the ruling
 * time and `newEventId` mints each recorded event's id; both are
 * the caller's so the judging is deterministic under test. */
export function applyAnswerSubmissions(
  doc: SetDefinitions,
  submissions: AnswerSubmission[],
  now: string,
  newEventId: () => string,
): AppliedAnswers {
  const next: SetDefinitions = JSON.parse(JSON.stringify(doc)) as SetDefinitions;
  const outcomes: AnswerOutcome[] = [];
  const events: DecisionSetEvent[] = [];
  const applied = (sub: AnswerSubmission) => {
    outcomes.push({ qid: sub.qid, applied: true });
    events.push({
      eventId: newEventId(),
      setId: doc.setId,
      questionRef: sub.qid,
      type: eventTypeForKind(sub.kind),
      payload: answerEventPayload(sub),
      ts: now,
    });
  };
  for (const sub of submissions) {
    const q = findQuestion(next, sub.ledgerId, sub.qid);
    if (!q) {
      outcomes.push({ qid: sub.qid, applied: false, reason: "unknown-question" });
      continue;
    }
    if (q.resolution) {
      outcomes.push({ qid: sub.qid, applied: false, reason: "already-resolved" });
      continue;
    }
    if (sub.kind === "deferred") {
      // The lean was required at parse; the check stays so this
      // function is safe on unparsed input too.
      if (!isDeferLean(sub.lean)) {
        outcomes.push({ qid: sub.qid, applied: false, reason: "bad-lean" });
        continue;
      }
      // Guided defer: tentative option pick(s) may ride along as
      // guidance. They never change the resolution kind.
      const guideIds = [
        ...(sub.optionId ? [sub.optionId] : []),
        ...(sub.optionIds ?? []).filter((id) => id !== sub.optionId),
      ];
      const guides = guideIds.map((id) => q.options.find((o) => o.id === id));
      if (guides.some((g) => !g)) {
        outcomes.push({ qid: sub.qid, applied: false, reason: "bad-option" });
        continue;
      }
      const guide = guides[0];
      q.resolution = {
        kind: "deferred",
        lean: sub.lean,
        ...(guide ? { optionId: guide.id, optionLabel: guide.label } : {}),
        ...(guides.length > 1 ? { optionIds: guideIds, optionLabels: guides.map((g) => g!.label) } : {}),
        at: now,
      };
      applied(sub);
      continue;
    }
    if (sub.kind === "request-info") {
      // Not a ruling: the note is optional, an empty request still
      // sends the question back for enrichment.
      q.resolution = { kind: "request-info", at: now };
      applied(sub);
      continue;
    }
    // kind === "answered": multi-select + custom answer.
    const pickedIds = [
      ...(sub.optionId ? [sub.optionId] : []),
      ...(sub.optionIds ?? []).filter((id) => id !== sub.optionId),
    ];
    const picked = pickedIds.map((id) => q.options.find((o) => o.id === id));
    if (picked.some((o) => !o)) {
      outcomes.push({ qid: sub.qid, applied: false, reason: "bad-option" });
      continue;
    }
    if (pickedIds.length > 1 && q.mode !== "multi") {
      outcomes.push({ qid: sub.qid, applied: false, reason: "too-many-options" });
      continue;
    }
    const customAnswer = typeof sub.customAnswer === "string" ? sub.customAnswer.trim() : "";
    const freeText = (typeof sub.freeText === "string" ? sub.freeText.trim() : "") || customAnswer;
    if (picked.length === 0 && !freeText) {
      outcomes.push({ qid: sub.qid, applied: false, reason: "empty-answer" });
      continue;
    }
    const first = picked[0];
    q.resolution = {
      kind: "answered",
      ...(first ? { optionId: first.id, optionLabel: first.label } : {}),
      ...(picked.length ? { optionIds: pickedIds, optionLabels: picked.map((o) => o!.label) } : {}),
      at: now,
    };
    applied(sub);
  }
  return { definitions: next, outcomes, events };
}
