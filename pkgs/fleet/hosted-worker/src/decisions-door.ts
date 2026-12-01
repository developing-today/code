// The decisions door (#18224; slice of the #14866 Cloudflare-first
// programme, following the hosted-door construction of the queue
// door #17074 and the secrets door #17180).
//
// Decision-set submits (Decision Sets v2, #9335) used to run only
// through the laptop PM aggregator (POST /api/decision-sets on
// 127.0.0.1:4870). When the laptop leg is down, no set can be
// raised and no set page link can be issued — the 2026-12-01 09:14
// CST pending-questions batch lost its set-page link that way,
// while the queue and secrets doors kept working from the seat
// through the same outage. This door is the decisions door those
// doors already had:
//
//   POST /v1/decisions/sets                 submit (create / refresh)
//   GET  /v1/decisions/sets/<setId>         read-back of one set
//   GET  /v1/decisions/feed                 resolutions, feed shape
//   POST /v1/decisions/sets/<setId>/retire  retire a set (no deletes)
//   GET  /decisions/<setId>?t=<token>       the set page (public)
//   POST /decisions/<setId>/answers?t=<token>  page submits (public)
//
// The submit contract mirrors the aggregator's exactly
// (pm-stack/aggregator/src/decisions.ts): the envelope
// {decisionSet, source?, refresh?} or the bare set shape,
// validateDecisionSet's rules, raise = idempotent create (a
// re-submit returns the existing set with created:false and
// records no second created event), refresh = #9354
// replace-with-carry-over (title/items replaced; token, createdAt
// and source preserved; resolutions and identical-wording version
// history carry over by qid). The set page's authority is the
// per-set token, the aggregator page's own trust model; page
// submissions record first-resolution-wins, exactly as the
// aggregator's recordResolutions does.
//
// Posture, inherited from every door of this Worker:
//   - Its own door id (`decisions`): a service token is scoped to
//     this door only by the tenancy plane (the additive
//     TENANCY_EXTRA_3_JSON source of this slice), and the router
//     refuses a token scoped anywhere else before this module runs.
//     The two page routes are public at the router (the per-set
//     token is their credential, checked here); every /v1 route
//     requires the door-scoped service token.
//   - Fail closed: no store wired -> 503, a malformed submit ->
//     400 before anything is written, an unknown set -> 404, a
//     wrong page token -> 404 (the page advertises nothing).
//
// STORAGE: the store below is an interface plus a fixture
// in-memory implementation — the SessionRegistry idiom of
// src/sessions.ts. The Cloudflare-side implementation is
// D1DecisionsStore over the QUEUE_D1 binding the Worker already
// carries (src/d1-decisions-store.ts): namespaced tables
// decisions_sets / decisions_events in the fleet-queue database,
// whole set records stored as JSON beside their key columns (the
// #15456 D1 metadata-store pattern). buildDeps resolves it
// whenever the binding is present (src/worker.ts); no caller
// changes.

import type { AuthDeps, CallerContext } from "./auth.ts";
import { readJsonBody } from "./body.ts";
import { FailClosed } from "./errors.ts";

/** This door's id in service-token route scopes (src/tenancy.ts). */
export const DECISIONS_DOOR_ID = "decisions";

/** The route name door answers carry, so a client can report which
 * route served a submit (the secrets door's SECRETS_ROUTE_NAME
 * precedent). */
export const DECISIONS_ROUTE_NAME = "cloudflare-decisions-door";

/** The Bitwarden Secrets name the door's service-token plaintext
 * lives under (secrets by name only, everywhere). The tenancy
 * record carries only the token's SHA-256 hex. */
export const DECISIONS_TOKEN_BWS_NAME = "fleet.hosted-decisions-token";

// ---------------------------------------------------------------------------
// The aggregator's decision-set shapes, mirrored
// (pm-stack/aggregator/src/decisions.ts). The door stores whole set
// records exactly as written, so these types are the wire contract
// on both sides of the store.

export type DeferLean = "none" | "skeptical" | "approve";
export const DEFER_LEANS: readonly DeferLean[] = ["none", "skeptical", "approve"];

export function isDeferLean(value: unknown): value is DeferLean {
  return typeof value === "string" && (DEFER_LEANS as readonly string[]).includes(value);
}

export interface DecisionOption {
  id: string;
  label: string;
  tags?: string[];
  combinationOf?: string[];
}

export type DecisionAnswerMode = "single" | "multi";

export function isDecisionAnswerMode(value: unknown): value is DecisionAnswerMode {
  return value === "single" || value === "multi";
}

export function effectiveQuestionMode(q: DecisionQuestion): DecisionAnswerMode {
  return q.mode === "multi" ? "multi" : "single";
}

export interface DecisionQuestionVersion {
  version: number;
  question: string;
  context?: string;
  description?: string;
  editedAt: string;
  note?: string;
}

export interface DecisionResolution {
  kind: "answered" | "deferred" | "request-info";
  optionId?: string;
  optionLabel?: string;
  optionIds?: string[];
  optionLabels?: string[];
  freeText?: string;
  customAnswer?: string;
  lean?: DeferLean;
  note?: string;
  comment?: string;
  at: string;
  via: string;
}

export interface DecisionQuestion {
  qid: string;
  question: string;
  context?: string;
  description?: string;
  tags?: string[];
  mode?: DecisionAnswerMode;
  recommendedOptionIds?: string[];
  order?: number;
  group?: string;
  versions?: DecisionQuestionVersion[];
  currentVersion?: number;
  infoProvided?: string;
  options: DecisionOption[];
  resolution?: DecisionResolution;
}

export interface DecisionItem {
  ledgerId: string;
  title: string;
  order?: number;
  group: string;
  links: string[];
  questions: DecisionQuestion[];
}

export interface DecisionSet {
  setId: string;
  title: string;
  /** Per-set page authority; minted at raise, never rotated. */
  token: string;
  createdAt: string;
  source: string;
  items: DecisionItem[];
}

/** A stored set: the aggregator's set record plus the door's
 * retirement mark (scope item 6: retire closes the page and flags
 * read-back; there are no hard deletes). */
export interface StoredDecisionSet extends DecisionSet {
  retiredAt?: string;
}

export interface DecisionQuestionInput {
  question: string;
  context?: string;
  description?: string;
  infoProvided?: string;
  options: DecisionOption[];
  mode?: DecisionAnswerMode;
  tags?: string[];
  recommendedOptionIds?: string[];
  order?: number;
  group?: string;
  versions?: DecisionQuestionVersion[];
}

export interface DecisionItemInput {
  ledgerId: string;
  title: string;
  group?: string;
  order?: number;
  links: string[];
  questions: DecisionQuestionInput[];
}

export interface DecisionSetInput {
  setId: string;
  title: string;
  items: DecisionItemInput[];
}

export interface DecisionSubmission {
  ledgerId: string;
  qid: string;
  kind: "answered" | "deferred" | "request-info";
  optionId?: string;
  optionIds?: string[];
  freeText?: string;
  customAnswer?: string;
  lean?: DeferLean;
  note?: string;
  comment?: string;
}

export interface SubmissionOutcome {
  qid: string;
  applied: boolean;
  reason?: string;
}

/** One resolution as published to the fleet feed (the
 * DecisionResolutionRecord shape the dropped-thread catcher and
 * the activity processor consume). */
export interface DecisionResolutionRecord {
  setId: string;
  ledgerId: string;
  qid: string;
  questionIndex: number;
  kind: "answered" | "deferred" | "request-info";
  optionId?: string;
  optionLabel?: string;
  optionIds?: string[];
  optionLabels?: string[];
  freeText?: string;
  customAnswer?: string;
  lean?: DeferLean;
  note?: string;
  comment?: string;
  at: string;
  via: string;
}

/** One door event: the audit trail behind the acceptance evidence
 * (a re-submit records no second `created` event). */
export interface DecisionEvent {
  setId: string;
  kind: "created" | "refreshed" | "resolution" | "retired";
  at: string;
  detail?: string;
}

// ---------------------------------------------------------------------------
// Validation — a step-for-step port of the aggregator's
// validateDecisionSet (pm-stack/aggregator/src/decisions.ts,
// #8766/#9335), so a set the aggregator would refuse is refused
// here with the same error text, and a set it would accept maps to
// the same stored shape (mapDecisionItems below).

const SET_ID_RE = /^[A-Za-z0-9][A-Za-z0-9._-]{0,79}$/;

export function checkedSetId(raw: unknown): string {
  if (typeof raw !== "string" || !SET_ID_RE.test(raw)) {
    throw new FailClosed(
      400,
      "invalid_set_id",
      "set id must be a slug of 1-80 characters: alphanumeric, dot, dash or underscore, starting alphanumeric",
    );
  }
  return raw;
}

function isHttpUrl(s: string): boolean {
  return /^https?:\/\//.test(s);
}

const TAG_MAX = 12;
const TAG_LEN_MAX = 40;

function parseTagList(raw: unknown): string[] | null {
  if (!Array.isArray(raw) || raw.length > TAG_MAX) return null;
  const out: string[] = [];
  for (const t of raw) {
    if (typeof t !== "string" || !t.trim() || t.length > TAG_LEN_MAX) return null;
    const v = t.trim();
    if (!out.includes(v)) out.push(v);
  }
  return out;
}

function sanitizeQuestionVersions(raw: unknown): DecisionQuestionVersion[] | null {
  if (!Array.isArray(raw) || raw.length < 1 || raw.length > 32) return null;
  const out: DecisionQuestionVersion[] = [];
  for (const rv of raw) {
    if (!rv || typeof rv !== "object" || Array.isArray(rv)) return null;
    const v = rv as Record<string, unknown>;
    if (typeof v.version !== "number" || !Number.isFinite(v.version)) return null;
    if (typeof v.question !== "string" || !v.question.trim()) return null;
    if (typeof v.editedAt !== "string" || !v.editedAt) return null;
    out.push({
      version: v.version,
      question: v.question,
      ...(typeof v.context === "string" ? { context: v.context } : {}),
      ...(typeof v.description === "string" ? { description: v.description } : {}),
      editedAt: v.editedAt,
      ...(typeof v.note === "string" ? { note: v.note } : {}),
    });
  }
  return out;
}

/**
 * Submit-API preparation (the aggregator's withGeneratedSetId): a
 * submit may omit setId — a UUID is minted for it. Accepts either
 * the bare set object or the `{ decisionSet: ... }` envelope.
 * Returns the (possibly new) object, ready for
 * validateDecisionSet; validateDecisionSet stays strict.
 */
export function withGeneratedSetId(raw: unknown): unknown {
  if (!raw || typeof raw !== "object" || Array.isArray(raw)) return raw;
  const b = raw as Record<string, unknown>;
  const inner =
    b.decisionSet && typeof b.decisionSet === "object" && !Array.isArray(b.decisionSet)
      ? (b.decisionSet as Record<string, unknown>)
      : b;
  if (typeof inner.setId === "string" && inner.setId.trim()) return raw;
  const filled = { ...inner, setId: crypto.randomUUID() };
  return inner === b ? filled : { ...b, decisionSet: filled };
}

/** Validate the intake decision-set object (the aggregator's
 * validateDecisionSet, verbatim rules and error text). */
export function validateDecisionSet(
  value: unknown,
): { ok: true; value: DecisionSetInput } | { ok: false; error: string } {
  if (!value || typeof value !== "object" || Array.isArray(value)) {
    return { ok: false, error: "decisionSet must be an object" };
  }
  const b = value as Record<string, unknown>;
  const setId = typeof b.setId === "string" ? b.setId.trim() : "";
  if (!SET_ID_RE.test(setId)) return { ok: false, error: "decisionSet.setId required (slug, <= 80 chars)" };
  const title = typeof b.title === "string" ? b.title.trim() : "";
  if (!title) return { ok: false, error: "decisionSet.title required" };
  if (!Array.isArray(b.items) || b.items.length < 1 || b.items.length > 64) {
    return { ok: false, error: "decisionSet.items must be an array of 1-64 entries" };
  }
  const seenLedgerIds = new Set<string>();
  const items: DecisionItemInput[] = [];
  for (const rawItem of b.items) {
    if (!rawItem || typeof rawItem !== "object" || Array.isArray(rawItem)) {
      return { ok: false, error: "decisionSet.items entries must be objects" };
    }
    const it = rawItem as Record<string, unknown>;
    const ledgerId = typeof it.ledgerId === "string" ? it.ledgerId.trim() : "";
    if (!ledgerId) return { ok: false, error: "decisionSet.items entries require ledgerId" };
    if (seenLedgerIds.has(ledgerId)) {
      return { ok: false, error: `decisionSet.items duplicates ledgerId ${ledgerId}` };
    }
    seenLedgerIds.add(ledgerId);
    const itemTitle = typeof it.title === "string" ? it.title.trim() : "";
    if (!itemTitle) return { ok: false, error: `decisionSet item ${ledgerId} requires title` };
    if (it.group !== undefined && typeof it.group !== "string") {
      return { ok: false, error: `decisionSet item ${ledgerId} group must be a string` };
    }
    if (it.order !== undefined && (typeof it.order !== "number" || !Number.isFinite(it.order))) {
      return { ok: false, error: `decisionSet item ${ledgerId} order must be a number` };
    }
    let links: string[] = [];
    if (it.links !== undefined) {
      if (!Array.isArray(it.links) || it.links.some((l) => typeof l !== "string" || !isHttpUrl(l))) {
        return { ok: false, error: `decisionSet item ${ledgerId} links must be an array of http(s) URLs` };
      }
      links = [...(it.links as string[])];
    }
    if (!Array.isArray(it.questions) || it.questions.length < 1 || it.questions.length > 16) {
      return { ok: false, error: `decisionSet item ${ledgerId} questions must be an array of 1-16 entries` };
    }
    const questions: DecisionQuestionInput[] = [];
    for (const rawQ of it.questions) {
      if (!rawQ || typeof rawQ !== "object" || Array.isArray(rawQ)) {
        return { ok: false, error: `decisionSet item ${ledgerId} questions entries must be objects` };
      }
      const q = rawQ as Record<string, unknown>;
      const question = typeof q.question === "string" ? q.question.trim() : "";
      if (!question) return { ok: false, error: `decisionSet item ${ledgerId} has a question with no text` };
      if (q.context !== undefined && typeof q.context !== "string") {
        return { ok: false, error: `decisionSet item ${ledgerId} question context must be a string` };
      }
      if (q.infoProvided !== undefined && typeof q.infoProvided !== "string") {
        return { ok: false, error: `decisionSet item ${ledgerId} question infoProvided must be a string` };
      }
      // Options may be empty: a free-text-only question is legitimate
      // (the ledger carries questions with no recorded options).
      if (!Array.isArray(q.options) || q.options.length > 12) {
        return { ok: false, error: `decisionSet item ${ledgerId} question options must be an array of 0-12 entries` };
      }
      const options: DecisionOption[] = [];
      const seenOptionIds = new Set<string>();
      for (const rawO of q.options) {
        if (!rawO || typeof rawO !== "object" || Array.isArray(rawO)) {
          return { ok: false, error: `decisionSet item ${ledgerId} question options entries must be objects` };
        }
        const o = rawO as Record<string, unknown>;
        const id = typeof o.id === "string" ? o.id.trim() : "";
        const label = typeof o.label === "string" ? o.label.trim() : "";
        if (!id || !label) {
          return { ok: false, error: `decisionSet item ${ledgerId} question options entries require id and label` };
        }
        if (seenOptionIds.has(id)) {
          return { ok: false, error: `decisionSet item ${ledgerId} question duplicates option id ${id}` };
        }
        seenOptionIds.add(id);
        let optTags: string[] | undefined;
        if (o.tags !== undefined) {
          const parsed = parseTagList(o.tags);
          if (!parsed) {
            return {
              ok: false,
              error: `decisionSet item ${ledgerId} question option ${id} tags must be an array of up to ${TAG_MAX} short strings`,
            };
          }
          optTags = parsed;
        }
        let combinationOf: string[] | undefined;
        if (o.combinationOf !== undefined) {
          if (
            !Array.isArray(o.combinationOf) ||
            o.combinationOf.length < 2 ||
            o.combinationOf.some((c) => typeof c !== "string" || !c.trim())
          ) {
            return {
              ok: false,
              error: `decisionSet item ${ledgerId} question option ${id} combinationOf must be an array of 2+ option ids`,
            };
          }
          combinationOf = [...(o.combinationOf as string[])];
        }
        options.push({ id, label, ...(optTags ? { tags: optTags } : {}), ...(combinationOf ? { combinationOf } : {}) });
      }
      // Combination options must reference real sibling options (#9335).
      for (const o of options) {
        for (const cid of o.combinationOf ?? []) {
          if (cid === o.id || !seenOptionIds.has(cid)) {
            return {
              ok: false,
              error: `decisionSet item ${ledgerId} question option ${o.id} combinationOf references unknown option ${cid}`,
            };
          }
        }
      }
      if (q.description !== undefined && typeof q.description !== "string") {
        return { ok: false, error: `decisionSet item ${ledgerId} question description must be a string` };
      }
      if (q.detail !== undefined && typeof q.detail !== "string") {
        return { ok: false, error: `decisionSet item ${ledgerId} question detail must be a string` };
      }
      const description =
        typeof q.description === "string" && q.description.trim()
          ? q.description
          : typeof q.detail === "string" && q.detail.trim()
            ? q.detail
            : undefined;
      let mode: DecisionAnswerMode | undefined;
      if (q.mode !== undefined) {
        if (!isDecisionAnswerMode(q.mode)) {
          return { ok: false, error: `decisionSet item ${ledgerId} question mode must be single|multi` };
        }
        mode = q.mode;
      }
      let qTags: string[] | undefined;
      if (q.tags !== undefined) {
        const parsed = parseTagList(q.tags);
        if (!parsed) {
          return {
            ok: false,
            error: `decisionSet item ${ledgerId} question tags must be an array of up to ${TAG_MAX} short strings`,
          };
        }
        qTags = parsed;
      }
      let recommendedOptionIds: string[] | undefined;
      if (q.recommendedOptionIds !== undefined) {
        if (
          !Array.isArray(q.recommendedOptionIds) ||
          q.recommendedOptionIds.some((r) => typeof r !== "string" || !seenOptionIds.has(r))
        ) {
          return {
            ok: false,
            error: `decisionSet item ${ledgerId} question recommendedOptionIds must be ids of its options`,
          };
        }
        if (mode !== "multi" && q.recommendedOptionIds.length > 1) {
          return {
            ok: false,
            error: `decisionSet item ${ledgerId} question recommendedOptionIds allows one id unless mode is multi`,
          };
        }
        recommendedOptionIds = [...(q.recommendedOptionIds as string[])];
      }
      if (q.order !== undefined && (typeof q.order !== "number" || !Number.isFinite(q.order))) {
        return { ok: false, error: `decisionSet item ${ledgerId} question order must be a number` };
      }
      if (q.group !== undefined && typeof q.group !== "string") {
        return { ok: false, error: `decisionSet item ${ledgerId} question group must be a string` };
      }
      let versions: DecisionQuestionVersion[] | undefined;
      if (q.versions !== undefined) {
        const parsed = sanitizeQuestionVersions(q.versions);
        if (!parsed) {
          return {
            ok: false,
            error: `decisionSet item ${ledgerId} question versions must be an array of {version, question, editedAt}`,
          };
        }
        versions = parsed;
      }
      questions.push({
        question,
        ...(typeof q.context === "string" && q.context.trim() ? { context: q.context } : {}),
        ...(description ? { description } : {}),
        ...(typeof q.infoProvided === "string" && q.infoProvided.trim() ? { infoProvided: q.infoProvided } : {}),
        options,
        ...(mode ? { mode } : {}),
        ...(qTags ? { tags: qTags } : {}),
        ...(recommendedOptionIds ? { recommendedOptionIds } : {}),
        ...(typeof q.order === "number" ? { order: q.order } : {}),
        ...(typeof q.group === "string" && q.group.trim() ? { group: q.group.trim() } : {}),
        ...(versions ? { versions } : {}),
      });
    }
    items.push({
      ledgerId,
      title: itemTitle,
      ...(typeof it.group === "string" && it.group.trim() ? { group: it.group.trim() } : {}),
      ...(typeof it.order === "number" ? { order: it.order } : {}),
      links,
      questions,
    });
  }
  return { ok: true, value: { setId, title, items } };
}

/** Map validated input items to stored items — the aggregator's
 * mapDecisionItems, shared by raise and refresh: qid is
 * `<ledgerId>#<1-based index>`, and every question starts its
 * version history at v1 (or keeps the history the raiser
 * supplied). When `existingByQid` is given (the refresh path), a
 * question carries its prior resolution over by qid, and — when
 * its wording is identical to the prior question with the same
 * qid — its prior versions/currentVersion too. */
export function mapDecisionItems(
  input: DecisionSetInput,
  stamp: string,
  existingByQid?: Map<string, DecisionQuestion>,
): DecisionItem[] {
  return input.items.map((item) => ({
    ledgerId: item.ledgerId,
    title: item.title,
    group: item.group ?? "Decisions",
    ...(item.order !== undefined ? { order: item.order } : {}),
    links: item.links,
    questions: item.questions.map((q, i) => {
      const qid = `${item.ledgerId}#${i + 1}`;
      const prior = existingByQid?.get(qid);
      const carryVersions =
        prior && prior.question === q.question && prior.versions && prior.versions.length ? prior : undefined;
      const versions: DecisionQuestionVersion[] = carryVersions
        ? (carryVersions.versions as DecisionQuestionVersion[])
        : q.versions && q.versions.length
          ? q.versions
          : [
              {
                version: 1,
                question: q.question,
                ...(q.context !== undefined ? { context: q.context } : {}),
                ...(q.description !== undefined ? { description: q.description } : {}),
                editedAt: stamp,
                note: "initial version",
              },
            ];
      return {
        qid,
        question: q.question,
        ...(q.context !== undefined ? { context: q.context } : {}),
        ...(q.description !== undefined ? { description: q.description } : {}),
        ...(q.infoProvided !== undefined ? { infoProvided: q.infoProvided } : {}),
        ...(q.mode !== undefined ? { mode: q.mode } : {}),
        ...(q.tags !== undefined ? { tags: q.tags } : {}),
        ...(q.recommendedOptionIds !== undefined ? { recommendedOptionIds: q.recommendedOptionIds } : {}),
        ...(q.order !== undefined ? { order: q.order } : {}),
        ...(q.group !== undefined ? { group: q.group } : {}),
        options: q.options,
        versions,
        currentVersion: carryVersions?.currentVersion ?? Math.max(...versions.map((v) => v.version)),
        ...(prior?.resolution ? { resolution: prior.resolution } : {}),
      };
    }),
  }));
}

// ---------------------------------------------------------------------------
// The store seam and the resolution engine.

/** The door's storage contract: whole set records plus the event
 * trail. Records are stored exactly as written; no implementation
 * rewrites a set's fields. */
export interface DecisionsStore {
  getSet(setId: string): Promise<StoredDecisionSet | null>;
  putSet(set: StoredDecisionSet): Promise<void>;
  listSets(): Promise<StoredDecisionSet[]>;
  appendEvent(event: DecisionEvent): Promise<void>;
  listEvents(setId: string): Promise<DecisionEvent[]>;
}

function cloneSet(set: StoredDecisionSet): StoredDecisionSet {
  return JSON.parse(JSON.stringify(set)) as StoredDecisionSet;
}

/** Fixture-backed store (see the seam note above): the isolate's
 * maps, with the local / dev lifetime of the other fixture seams.
 * Records are cloned in and out, so a caller can never mutate the
 * stored record through a reference it holds. */
export class FixtureDecisionsStore implements DecisionsStore {
  private readonly sets = new Map<string, StoredDecisionSet>();
  private readonly events: DecisionEvent[] = [];

  async getSet(setId: string): Promise<StoredDecisionSet | null> {
    const set = this.sets.get(setId);
    return set ? cloneSet(set) : null;
  }

  async putSet(set: StoredDecisionSet): Promise<void> {
    this.sets.set(set.setId, cloneSet(set));
  }

  async listSets(): Promise<StoredDecisionSet[]> {
    return [...this.sets.values()].map(cloneSet);
  }

  async appendEvent(event: DecisionEvent): Promise<void> {
    this.events.push({ ...event });
  }

  async listEvents(setId: string): Promise<DecisionEvent[]> {
    return this.events.filter((e) => e.setId === setId).map((e) => ({ ...e }));
  }
}

function findQuestion(set: DecisionSet, ledgerId: string, qid: string): DecisionQuestion | null {
  const item = set.items.find((i) => i.ledgerId === ledgerId);
  if (!item) return null;
  return item.questions.find((q) => q.qid === qid) ?? null;
}

/**
 * Record a batch of per-question resolutions against a stored set
 * (the aggregator's recordResolutions, same judgement per
 * submission): first resolution wins per question; each submission
 * is judged independently and its outcome reported, so one stale
 * or malformed entry never fails the batch. Mutates `set` in
 * place; the caller persists it when any outcome applied.
 */
export function recordResolutionsInto(
  set: StoredDecisionSet,
  submissions: DecisionSubmission[],
  via = "decisions-door-page",
  now = new Date().toISOString(),
): SubmissionOutcome[] {
  const outcomes: SubmissionOutcome[] = [];
  for (const sub of submissions) {
    const q = findQuestion(set, sub.ledgerId, sub.qid);
    if (!q) {
      outcomes.push({ qid: sub.qid, applied: false, reason: "unknown-question" });
      continue;
    }
    if (q.resolution) {
      outcomes.push({ qid: sub.qid, applied: false, reason: "already-resolved" });
      continue;
    }
    if (sub.kind === "deferred") {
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
      const comment = typeof sub.comment === "string" ? sub.comment.trim() : "";
      q.resolution = {
        kind: "deferred",
        lean: sub.lean,
        ...(guide ? { optionId: guide.id, optionLabel: guide.label } : {}),
        ...(guides.length > 1 ? { optionIds: guideIds, optionLabels: guides.map((g) => g!.label) } : {}),
        ...(comment ? { comment } : {}),
        at: now,
        via,
      };
      outcomes.push({ qid: sub.qid, applied: true });
      continue;
    }
    if (sub.kind === "request-info") {
      // Not a ruling: the note is optional, an empty request still
      // sends the question back for enrichment.
      const note = typeof sub.note === "string" ? sub.note.trim() : "";
      const comment = typeof sub.comment === "string" ? sub.comment.trim() : "";
      q.resolution = {
        kind: "request-info",
        ...(note ? { note } : {}),
        ...(comment ? { comment } : {}),
        at: now,
        via,
      };
      outcomes.push({ qid: sub.qid, applied: true });
      continue;
    }
    // kind === "answered" (#9335 v2: multi-select + custom answer)
    const pickedIds = [
      ...(sub.optionId ? [sub.optionId] : []),
      ...(sub.optionIds ?? []).filter((id) => id !== sub.optionId),
    ];
    const picked = pickedIds.map((id) => q.options.find((o) => o.id === id));
    if (picked.some((o) => !o)) {
      outcomes.push({ qid: sub.qid, applied: false, reason: "bad-option" });
      continue;
    }
    if (pickedIds.length > 1 && effectiveQuestionMode(q) !== "multi") {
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
    const comment = typeof sub.comment === "string" ? sub.comment.trim() : "";
    q.resolution = {
      kind: "answered",
      ...(first ? { optionId: first.id, optionLabel: first.label } : {}),
      ...(picked.length ? { optionIds: pickedIds, optionLabels: picked.map((o) => o!.label) } : {}),
      ...(freeText ? { freeText } : {}),
      ...(customAnswer ? { customAnswer } : {}),
      ...(comment ? { comment } : {}),
      at: now,
      via,
    };
    outcomes.push({ qid: sub.qid, applied: true });
  }
  return outcomes;
}

/** Every resolution in the store, in the fleet feed's
 * decisionResolutions shape (store order, then item/question
 * order — the aggregator's collect order). */
export function decisionResolutionsOf(sets: StoredDecisionSet[]): DecisionResolutionRecord[] {
  const records: DecisionResolutionRecord[] = [];
  for (const set of sets) {
    for (const item of set.items) {
      item.questions.forEach((q, i) => {
        if (!q.resolution) return;
        const r = q.resolution;
        records.push({
          setId: set.setId,
          ledgerId: item.ledgerId,
          qid: q.qid,
          questionIndex: i + 1,
          kind: r.kind,
          ...(r.optionId !== undefined ? { optionId: r.optionId } : {}),
          ...(r.optionLabel !== undefined ? { optionLabel: r.optionLabel } : {}),
          ...(r.optionIds !== undefined ? { optionIds: r.optionIds } : {}),
          ...(r.optionLabels !== undefined ? { optionLabels: r.optionLabels } : {}),
          ...(r.freeText !== undefined ? { freeText: r.freeText } : {}),
          ...(r.customAnswer !== undefined ? { customAnswer: r.customAnswer } : {}),
          ...(r.lean !== undefined ? { lean: r.lean } : {}),
          ...(r.note !== undefined ? { note: r.note } : {}),
          ...(r.comment !== undefined ? { comment: r.comment } : {}),
          at: r.at,
          via: r.via,
        });
      });
    }
  }
  return records;
}

/** The page/submit-response view of what is still open, per item
 * (the aggregator's decisionSetOpenState). */
export function decisionSetOpenState(set: DecisionSet): {
  setId: string;
  remainingOpenQuestions: number;
  items: Array<{ ledgerId: string; openQids: string[]; fullyResolved: boolean }>;
} {
  let remainingOpenQuestions = 0;
  const items = set.items.map((item) => {
    const openQids = item.questions.filter((q) => !q.resolution).map((q) => q.qid);
    remainingOpenQuestions += openQids.length;
    return { ledgerId: item.ledgerId, openQids, fullyResolved: openQids.length === 0 };
  });
  return { setId: set.setId, remainingOpenQuestions, items };
}

// ---------------------------------------------------------------------------
// Handlers.

function json(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "content-type": "application/json" },
  });
}

function requireStore(deps: AuthDeps): DecisionsStore {
  if (!deps.decisionsStore) {
    throw new FailClosed(
      503,
      "decisions_store_not_configured",
      "this deployment has no decisions store wired; failing closed",
    );
  }
  return deps.decisionsStore;
}

/** The set's page URL on this door: the page route on the same
 * origin that served the submit, carrying the per-set token. */
export function pageUrlFor(req: Request, set: StoredDecisionSet): string {
  const origin = new URL(req.url).origin;
  return `${origin}/decisions/${encodeURIComponent(set.setId)}?t=${encodeURIComponent(set.token)}`;
}

/** The read-back view of one set: the stored record (its token
 * withheld — read-back callers hold the door credential, not the
 * page authority) plus the page URL and the retirement flag. */
export function setReadBack(req: Request, set: StoredDecisionSet): Record<string, unknown> {
  const { token: _token, ...rest } = set;
  return {
    ...rest,
    pageUrl: pageUrlFor(req, set),
    retired: set.retiredAt !== undefined,
    route: DECISIONS_ROUTE_NAME,
  };
}

interface SubmitEnvelope {
  input: DecisionSetInput;
  source?: string;
  refresh: boolean;
}

/** Parse one submit body: the aggregator envelope
 * `{decisionSet, source?, refresh?}` or the bare set shape. A
 * malformed body refuses before the store is consulted. */
export function parseSubmitBody(body: unknown): SubmitEnvelope {
  const prepared = withGeneratedSetId(body);
  if (!prepared || typeof prepared !== "object" || Array.isArray(prepared)) {
    throw new FailClosed(400, "decisions_submit_malformed", "submit body must be a JSON object");
  }
  const b = prepared as Record<string, unknown>;
  const hasEnvelope = b.decisionSet !== undefined;
  const rawSet = hasEnvelope ? b.decisionSet : b;
  const validated = validateDecisionSet(rawSet);
  if (!validated.ok) {
    throw new FailClosed(400, "decisions_submit_invalid", validated.error);
  }
  let source: string | undefined;
  if (hasEnvelope && b.source !== undefined) {
    if (typeof b.source !== "string" || !b.source.trim()) {
      throw new FailClosed(400, "decisions_submit_malformed", "source must be a non-empty string when present");
    }
    source = b.source.trim();
  }
  let refresh = false;
  if (hasEnvelope && b.refresh !== undefined) {
    if (typeof b.refresh !== "boolean") {
      throw new FailClosed(400, "decisions_submit_malformed", "refresh must be a boolean when present");
    }
    refresh = b.refresh;
  }
  return { input: validated.value, ...(source ? { source } : {}), refresh };
}

/** POST /v1/decisions/sets — the producer-side submit path the
 * jobs call. Create is idempotent on setId: a re-submit of an
 * existing set returns it with created:false and records no
 * second created event (the one push-equivalent per fresh set).
 * With refresh:true the set's title/items are replaced while its
 * token, createdAt and source are preserved and resolutions carry
 * over by qid (#9354). A retired set refuses both paths — retire
 * is the end of a set's life, and a silent resurrection would
 * reopen a page its raiser closed. */
export async function handleDecisionsSubmit(req: Request, _ctx: CallerContext, deps: AuthDeps): Promise<Response> {
  const store = requireStore(deps);
  const { input, source, refresh } = parseSubmitBody(await readJsonBody(req));
  const existing = await store.getSet(input.setId);
  if (existing?.retiredAt) {
    throw new FailClosed(409, "decisions_set_retired", `decision set ${input.setId} is retired`);
  }
  if (existing && !refresh) {
    return json({
      setId: existing.setId,
      pageUrl: pageUrlFor(req, existing),
      created: false,
      route: DECISIONS_ROUTE_NAME,
    });
  }
  const now = new Date().toISOString();
  if (existing && refresh) {
    const existingByQid = new Map<string, DecisionQuestion>();
    for (const item of existing.items) {
      for (const q of item.questions) existingByQid.set(q.qid, q);
    }
    const refreshed: StoredDecisionSet = {
      setId: existing.setId,
      title: input.title,
      token: existing.token,
      createdAt: existing.createdAt,
      source: existing.source,
      items: mapDecisionItems(input, now, existingByQid),
    };
    await store.putSet(refreshed);
    await store.appendEvent({ setId: refreshed.setId, kind: "refreshed", at: now });
    return json({
      setId: refreshed.setId,
      pageUrl: pageUrlFor(req, refreshed),
      created: false,
      refreshed: true,
      route: DECISIONS_ROUTE_NAME,
    });
  }
  const set: StoredDecisionSet = {
    setId: input.setId,
    title: input.title,
    token: crypto.randomUUID(),
    createdAt: now,
    source: source ?? "decisions-door",
    items: mapDecisionItems(input, now),
  };
  await store.putSet(set);
  await store.appendEvent({ setId: set.setId, kind: "created", at: now });
  return json({
    setId: set.setId,
    pageUrl: pageUrlFor(req, set),
    created: true,
    route: DECISIONS_ROUTE_NAME,
  });
}

/** The setId a /v1/decisions/sets/<setId>[/retire] path names. */
export function setIdFromPath(pathname: string): string {
  const match = /^\/v1\/decisions\/sets\/([^/]+)(\/retire)?$/.exec(pathname);
  if (!match) {
    throw new FailClosed(404, "not_found", "no such route");
  }
  return checkedSetId(decodeURIComponent(match[1] as string));
}

/** GET /v1/decisions/sets/<setId> — the stored set, with pageUrl. */
export async function handleDecisionsGetSet(req: Request, _ctx: CallerContext, deps: AuthDeps): Promise<Response> {
  const store = requireStore(deps);
  const setId = setIdFromPath(new URL(req.url).pathname);
  const set = await store.getSet(setId);
  if (!set) {
    throw new FailClosed(404, "decisions_set_not_found", `no decision set ${setId}`);
  }
  return json(setReadBack(req, set));
}

/** GET /v1/decisions/feed — every recorded resolution in the
 * DecisionResolutionRecord shape, so the dropped-thread catcher
 * and the activity processor can source door-set resolutions when
 * the laptop is down. (The feed's answers[] section is the
 * needs-drew push path, a different ledger system; it is not part
 * of this door.) */
export async function handleDecisionsFeed(_req: Request, _ctx: CallerContext, deps: AuthDeps): Promise<Response> {
  const store = requireStore(deps);
  const sets = await store.listSets();
  return json({ decisionResolutions: decisionResolutionsOf(sets), route: DECISIONS_ROUTE_NAME });
}

/** POST /v1/decisions/sets/<setId>/retire — marks a set retired:
 * the page closes and read-back flags it. The probe-cleanup path;
 * no hard deletes. Retiring twice is a no-op answer, not an
 * error, so a cleanup pass can be re-run safely. */
export async function handleDecisionsRetire(req: Request, _ctx: CallerContext, deps: AuthDeps): Promise<Response> {
  const store = requireStore(deps);
  const setId = setIdFromPath(new URL(req.url).pathname);
  const set = await store.getSet(setId);
  if (!set) {
    throw new FailClosed(404, "decisions_set_not_found", `no decision set ${setId}`);
  }
  if (set.retiredAt) {
    return json({ setId, retired: true, retiredAt: set.retiredAt, route: DECISIONS_ROUTE_NAME });
  }
  const now = new Date().toISOString();
  set.retiredAt = now;
  await store.putSet(set);
  await store.appendEvent({ setId, kind: "retired", at: now });
  return json({ setId, retired: true, retiredAt: now, route: DECISIONS_ROUTE_NAME });
}

// ---------------------------------------------------------------------------
// The set page (scope item 4): a minimal hosted page on the door
// itself. The per-set token in the query string is the authority —
// the aggregator page's own trust model — so these routes are
// public at the router and the token is checked here, against the
// stored set. A wrong or missing token answers the same 404 as an
// unknown set: the page advertises nothing.

/** The setId a /decisions/<setId>[/answers] path names, or null
 * when the path is not a page path. */
export function pageSetIdFromPath(pathname: string): string | null {
  const match = /^\/decisions\/([^/]+)(\/answers)?$/.exec(pathname);
  if (!match) return null;
  try {
    return checkedSetId(decodeURIComponent(match[1] as string));
  } catch {
    return null;
  }
}

function escapeHtml(raw: string): string {
  return raw
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;")
    .replace(/'/g, "&#39;");
}

function html(body: string, status = 200): Response {
  return new Response(body, {
    status,
    headers: { "content-type": "text/html; charset=utf-8" },
  });
}

function pageShell(title: string, inner: string): string {
  return `<!doctype html>
<html lang="en"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>${escapeHtml(title)}</title>
<style>body{font-family:system-ui,sans-serif;max-width:52rem;margin:2rem auto;padding:0 1rem;line-height:1.45}fieldset{margin:1rem 0}legend{font-weight:600}.resolved{opacity:.75}.meta{color:#555;font-size:.9em}</style>
</head><body>${inner}</body></html>`;
}

/** Load the set a page request names, enforcing the page token.
 * Any failure — unknown set, malformed id, wrong token — is the
 * same 404, so the page surface cannot be probed for set ids. */
async function loadPageSet(req: Request, deps: AuthDeps): Promise<StoredDecisionSet> {
  const store = requireStore(deps);
  const url = new URL(req.url);
  const setId = pageSetIdFromPath(url.pathname);
  const token = url.searchParams.get("t");
  const set = setId ? await store.getSet(setId) : null;
  if (!set || !token || token !== set.token) {
    throw new FailClosed(404, "not_found", "no such page");
  }
  return set;
}

function renderResolution(resolution: DecisionResolution): string {
  const parts: string[] = [`<strong>${escapeHtml(resolution.kind)}</strong>`];
  if (resolution.optionLabel) parts.push(`— ${escapeHtml(resolution.optionLabel)}`);
  if (resolution.optionLabels && resolution.optionLabels.length > 1) {
    parts.push(`(${resolution.optionLabels.map(escapeHtml).join(", ")})`);
  }
  if (resolution.lean) parts.push(`· lean: ${escapeHtml(resolution.lean)}`);
  if (resolution.freeText) parts.push(`<br>${escapeHtml(resolution.freeText)}`);
  if (resolution.note) parts.push(`<br>missing: ${escapeHtml(resolution.note)}`);
  if (resolution.comment) parts.push(`<br>${escapeHtml(resolution.comment)}`);
  parts.push(`<span class="meta">(${escapeHtml(resolution.at)} via ${escapeHtml(resolution.via)})</span>`);
  return parts.join(" ");
}

function renderQuestion(set: StoredDecisionSet, item: DecisionItem, q: DecisionQuestion): string {
  const lines: string[] = [];
  lines.push(`<fieldset><legend>${escapeHtml(q.question)}</legend>`);
  if (q.context) lines.push(`<p>${escapeHtml(q.context)}</p>`);
  if (q.description) lines.push(`<p>${escapeHtml(q.description)}</p>`);
  if (q.infoProvided) {
    lines.push(`<p><em>Information you requested:</em> ${escapeHtml(q.infoProvided)}</p>`);
  }
  if (q.resolution) {
    lines.push(`<p class="resolved">Resolved: ${renderResolution(q.resolution)}</p></fieldset>`);
    return lines.join("\n");
  }
  const multi = effectiveQuestionMode(q) === "multi";
  for (const option of q.options) {
    const inputType = multi ? "checkbox" : "radio";
    const checked = q.recommendedOptionIds?.includes(option.id) ? " checked" : "";
    const tags = option.tags?.length ? ` <span class="meta">${option.tags.map(escapeHtml).join(" · ")}</span>` : "";
    lines.push(
      `<label><input type="${inputType}" name="opt:${escapeHtml(q.qid)}" value="${escapeHtml(option.id)}"${checked}> ${escapeHtml(option.label)}${tags}</label><br>`,
    );
  }
  const qid = escapeHtml(q.qid);
  lines.push(
    `<label>Action <select name="kind:${qid}">` +
      `<option value="">— choose —</option><option value="answered">answer</option>` +
      `<option value="deferred">defer</option><option value="request-info">request info</option></select></label> `,
    `<label>Defer lean <select name="lean:${qid}"><option value="none">none</option>` +
      `<option value="skeptical">skeptical</option><option value="approve">approve</option></select></label><br>`,
    `<label>Your answer / remark<br><textarea name="text:${qid}" rows="2" cols="60"></textarea></label><br>`,
    `<label>What is missing (request-info)<br><input type="text" name="note:${qid}" size="60"></label>`,
    `</fieldset>`,
  );
  void set;
  void item;
  return lines.join("\n");
}

/** Render the set page. A retired set's page is closed: it names
 * the set and its retirement, and offers no form. */
export function renderSetPage(set: StoredDecisionSet): string {
  if (set.retiredAt) {
    return pageShell(
      set.title,
      `<h1>${escapeHtml(set.title)}</h1><p>This decision set is retired; its page is closed.</p>`,
    );
  }
  const open = decisionSetOpenState(set);
  const parts: string[] = [
    `<h1>${escapeHtml(set.title)}</h1>`,
    `<p class="meta">Set ${escapeHtml(set.setId)} · raised ${escapeHtml(set.createdAt)} · ${open.remainingOpenQuestions} question(s) open</p>`,
    `<form method="post" action="/decisions/${encodeURIComponent(set.setId)}/answers?t=${encodeURIComponent(set.token)}">`,
  ];
  for (const item of set.items) {
    parts.push(`<h2>${escapeHtml(item.title)}</h2>`);
    if (item.group) parts.push(`<p class="meta">${escapeHtml(item.group)}</p>`);
    for (const link of item.links) {
      parts.push(`<p><a href="${escapeHtml(link)}">${escapeHtml(link)}</a></p>`);
    }
    for (const q of item.questions) {
      parts.push(renderQuestion(set, item, q));
    }
  }
  parts.push(`<p><button type="submit">Submit answers</button></p></form>`);
  return pageShell(set.title, parts.join("\n"));
}

/** GET /decisions/<setId>?t=<token> — the set page. */
export async function handleDecisionsPage(req: Request, deps: AuthDeps): Promise<Response> {
  const set = await loadPageSet(req, deps);
  return html(renderSetPage(set));
}

/** Build the submissions one page form post carries. A question
 * contributes a submission when its action is chosen — or, with
 * no action chosen, when it carries a pick or text (an answer Drew
 * filled in but did not flag is still an answer, the aggregator
 * page's filled-fields-win rule). Field names are keyed by qid;
 * the ledgerId is recovered from the qid's own prefix and checked
 * against the set when the submission is judged. */
export function parsePageForm(form: FormData): DecisionSubmission[] {
  const byQid = new Map<string, DecisionSubmission & { optionIds: string[] }>();
  const entryFor = (qid: string) => {
    let entry = byQid.get(qid);
    if (!entry) {
      entry = { ledgerId: qid.split("#")[0] ?? "", qid, kind: "answered", optionIds: [] };
      byQid.set(qid, entry);
    }
    return entry;
  };
  for (const [name, value] of form.entries()) {
    if (typeof value !== "string") continue;
    const match = /^(kind|opt|text|lean|note|comment):(.+)$/.exec(name);
    if (!match) continue;
    const field = match[1] as string;
    const qid = match[2] as string;
    const entry = entryFor(qid);
    if (field === "kind") {
      if (value === "answered" || value === "deferred" || value === "request-info") entry.kind = value;
    } else if (field === "opt") {
      if (value) entry.optionIds.push(value);
    } else if (field === "text") {
      if (value.trim()) entry.freeText = value;
    } else if (field === "lean") {
      if (isDeferLean(value)) entry.lean = value;
    } else if (field === "note") {
      if (value.trim()) entry.note = value;
    } else if (field === "comment") {
      if (value.trim()) entry.comment = value;
    }
  }
  const submissions: DecisionSubmission[] = [];
  for (const entry of byQid.values()) {
    const hasPick = entry.optionIds.length > 0;
    const hasText = typeof entry.freeText === "string" && entry.freeText.trim() !== "";
    const flagged = form.get(`kind:${entry.qid}`);
    if (!flagged && !hasPick && !hasText && entry.kind === "answered") continue;
    submissions.push({
      ledgerId: entry.ledgerId,
      qid: entry.qid,
      kind: entry.kind,
      ...(entry.optionIds[0] ? { optionId: entry.optionIds[0] } : {}),
      ...(entry.optionIds.length > 1 ? { optionIds: entry.optionIds } : {}),
      ...(entry.freeText ? { freeText: entry.freeText } : {}),
      ...(entry.lean ? { lean: entry.lean } : {}),
      ...(entry.note ? { note: entry.note } : {}),
      ...(entry.comment ? { comment: entry.comment } : {}),
    });
  }
  return submissions;
}

/** POST /decisions/<setId>/answers?t=<token> — the page's submit.
 * Accepts the page's form encoding, or a JSON body
 * `{submissions: [...]}` for programmatic callers holding the set
 * token. Submissions record first-resolution-wins into the door
 * store; the answer re-renders the page with the outcomes named,
 * so the submitter sees exactly what landed. A retired set's page
 * is closed: its answers route refuses. */
export async function handleDecisionsAnswers(req: Request, deps: AuthDeps): Promise<Response> {
  const store = requireStore(deps);
  const set = await loadPageSet(req, deps);
  if (set.retiredAt) {
    throw new FailClosed(410, "decisions_set_retired", `decision set ${set.setId} is retired; its page is closed`);
  }
  let submissions: DecisionSubmission[];
  const contentType = req.headers.get("content-type") ?? "";
  if (contentType.includes("application/json")) {
    const body = (await readJsonBody(req)) as { submissions?: unknown };
    if (!Array.isArray(body?.submissions)) {
      throw new FailClosed(400, "decisions_answers_malformed", "answers body must carry a submissions array");
    }
    submissions = body.submissions as DecisionSubmission[];
  } else {
    submissions = parsePageForm(await req.formData());
  }
  if (submissions.length === 0) {
    throw new FailClosed(400, "decisions_answers_empty", "the submit carries no answers");
  }
  const now = new Date().toISOString();
  const outcomes = recordResolutionsInto(set, submissions, "decisions-door-page", now);
  if (outcomes.some((o) => o.applied)) {
    await store.putSet(set);
    await store.appendEvent({
      setId: set.setId,
      kind: "resolution",
      at: now,
      detail: outcomes
        .filter((o) => o.applied)
        .map((o) => o.qid)
        .join(","),
    });
  }
  if (contentType.includes("application/json")) {
    return json({ setId: set.setId, outcomes, open: decisionSetOpenState(set), route: DECISIONS_ROUTE_NAME });
  }
  const outcomeLines = outcomes
    .map(
      (o) =>
        `<li>${escapeHtml(o.qid)}: ${o.applied ? "recorded" : `not recorded (${escapeHtml(o.reason ?? "rejected")})`}</li>`,
    )
    .join("\n");
  return html(
    pageShell(
      set.title,
      `<h1>${escapeHtml(set.title)}</h1><p>Submitted:</p><ul>${outcomeLines}</ul>` +
        `<p>${decisionSetOpenState(set).remainingOpenQuestions} question(s) still open.</p>` +
        `<p><a href="/decisions/${encodeURIComponent(set.setId)}?t=${encodeURIComponent(set.token)}">Back to the set page</a></p>`,
    ),
  );
}
