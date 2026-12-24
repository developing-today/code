// The decisions door (#18224; slice of the #14866 Cloudflare-first
// programme, on the hosted-door construction of the queue door
// #17074 and the secrets door #17180).
//
// Decision-set submits (Decision Sets v2, #9335) ran only through
// the laptop PM aggregator (POST /api/decision-sets on the laptop,
// store ~/.local/state/pm-aggregator/decisions.json): when the
// laptop leg is down, no set can be raised and no set page link can
// be issued — the 2026-12-01 09:14 CST pending-questions batch went
// to Drew without its set link for exactly this reason. This door
// is the hosted producer path:
//
//   POST /v1/decisions/sets                 submit (create / refresh)
//   POST /v1/decisions/import               full-record import (migration)
//   GET  /v1/decisions/sets                 the set index (no tokens)
//   GET  /v1/decisions/sets/<setId>         one stored set, read back
//   GET  /v1/decisions/sets/<setId>/draft   one set's draft, read back
//   PUT  /v1/decisions/sets/<setId>/draft   store a set's draft verbatim
//   GET  /v1/decisions/drafts               the drafts index
//   GET  /v1/decisions/feed                 {decisionResolutions: [...]}
//   POST /v1/decisions/sets/<setId>/retire  retire a set (no deletes)
//   GET  /decisions/<setId>?t=<token>       the set page (public)
//   POST /decisions/<setId>/answers?t=<token>  page submissions (public)
//
// The import route and the drafts surface are the decisions-store
// Cloudflare migration's additive pieces (2026-12-10): the laptop
// aggregator store's sets — with their page tokens, createdAt and
// resolutions intact — move into this door, and drafts gain a
// hosted home, so no consumer has to read the laptop store first.
//
// The wire contract mirrors the aggregator's own
// (pm-stack/aggregator/src/decisions.ts — validateDecisionSet,
// raiseDecisionSet, refreshDecisionSet, recordResolutions): the
// same payload shape validates, create is idempotent on setId,
// refresh replaces contents while preserving token/createdAt/source
// and carrying resolutions over by qid, and a question resolves at
// most once (first resolution wins). The set's per-set token is the
// page authority, the aggregator page's own trust model (#8766).
//
// Posture, inherited from every door of this Worker:
//   - Its own door id (`decisions`): a service token is scoped to
//     this door only by the tenancy plane, and the router refuses a
//     token scoped anywhere else before this module runs.
//   - Fail closed: no store wired -> 503; a malformed set -> 400
//     before anything is stored; a page token that does not match
//     -> 403 with nothing about the set shown.
//   - The per-set page token is a credential: it appears only in
//     the pageUrl the submit answer returns to the authenticated
//     submitter (the submit API's own contract), never in the feed,
//     never in a log.
//
// STORAGE: the store below is an interface plus a fixture
// in-memory implementation — the SessionRegistry idiom of
// src/sessions.ts. The durable implementation is D1DecisionsStore
// (src/d1-decisions-store.ts) over the QUEUE_D1 binding's database,
// in namespaced decisions_* tables (the #15456 precedent), which
// buildDeps resolves whenever the binding is present
// (src/worker.ts); no caller changes.

import type { AuthDeps, CallerContext } from "./auth.ts";
import { readJsonBody } from "./body.ts";
import { FailClosed } from "./errors.ts";
import type { DecisionEventsPublisher, DecisionEventsPushNotifier } from "./decision-events-publish.ts";

/** This door's id in service-token route scopes (src/tenancy.ts). */
export const DECISIONS_DOOR_ID = "decisions";

/** The route name door answers carry, so a caller can report which
 * route served it (the secrets door's #17180 acceptance pattern). */
export const DECISIONS_ROUTE_NAME = "cloudflare-decisions-door";

// ---------------------------------------------------------------------
// The Decision Sets v2 contract, mirrored from
// pm-stack/aggregator/src/decisions.ts (#8766 / #9335). The two
// implementations are kept in lockstep by the shared shapes below;
// the aggregator stays the ledger's presentation copy on the laptop,
// this door is the hosted copy — a set lives in exactly one of them
// per raise, and the feed read-back is how door resolutions rejoin
// the ledger pipeline.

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
  token: string;
  createdAt: string;
  source: string;
  items: DecisionItem[];
}

/** A stored set: the set record plus the door's lifecycle mark.
 * Retire is a mark, never a delete — the record (and any ruling on
 * it) stays readable, the page closes. */
export interface StoredDecisionSet extends DecisionSet {
  retiredAt?: string;
}

/** One stored draft: the laptop store's draft shape verbatim —
 * Drew's in-progress answers on a set's page ({questions, bulk,
 * updatedAt}), keyed by setId. Drafts are watch-data, never
 * resolutions: the door stores and returns them verbatim and
 * interprets nothing in them. */
export interface DecisionDraft {
  questions: Record<string, unknown>;
  bulk: unknown[];
  updatedAt: string;
}

/** One row of the set index (GET /v1/decisions/sets): identity
 * plus counts for coverage consumers. The per-set token NEVER
 * appears here — it is a page credential, not index data. */
export interface DecisionSetIndexEntry {
  setId: string;
  title: string;
  createdAt: string;
  source: string;
  retiredAt?: string;
  items: number;
  questions: number;
  resolved: number;
}

/** One row of the drafts index (GET /v1/decisions/drafts):
 * presence and freshness only — hasContent is true when the draft
 * carries any in-progress answer (a non-empty questions object or
 * a non-empty bulk list). */
export interface DecisionDraftIndexEntry {
  setId: string;
  updatedAt: string;
  hasContent: boolean;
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

/** One resolution as published for the catcher — the fleet feed's
 * decisionResolutions[] entry shape, verbatim. */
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

// ---------------------------------------------------------------------
// Validation: a faithful mirror of the aggregator's
// validateDecisionSet + withGeneratedSetId, so a payload the laptop
// accepts is accepted here with the same normalizations, and one it
// refuses is refused with the same error text.

const SET_ID_RE = /^[A-Za-z0-9][A-Za-z0-9._-]{0,79}$/;

export function isDecisionSetId(raw: unknown): raw is string {
  return typeof raw === "string" && SET_ID_RE.test(raw);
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

/** Submit-API preparation: a submit may omit setId — a UUID is
 * minted for it. Accepts either the bare set object or the
 * `{ decisionSet: ... }` envelope. */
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

/** Validate the intake `decisionSet` object (#8766 wire contract). */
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

// ---------------------------------------------------------------------
// Full-record validation for import, and draft validation. An
// import record is HISTORY, not intake: qids, the page token,
// createdAt, source and per-question resolutions ride verbatim, so
// these validators check shape only and normalize NOTHING — the
// value that passes is the value that is stored, byte for byte.

function isPlainObject(value: unknown): value is Record<string, unknown> {
  return !!value && typeof value === "object" && !Array.isArray(value);
}

function isStringArray(value: unknown): value is string[] {
  return Array.isArray(value) && value.every((v) => typeof v === "string");
}

/** Why a recorded resolution is malformed, or null when it is
 * well-formed: a known kind, the at/via stamps every recorded
 * ruling carries, and correctly-typed optional fields. */
function resolutionError(raw: unknown): string | null {
  if (!isPlainObject(raw)) return "must be an object";
  if (raw.kind !== "answered" && raw.kind !== "deferred" && raw.kind !== "request-info") {
    return "kind must be answered|deferred|request-info";
  }
  if (typeof raw.at !== "string" || !raw.at) return "requires at";
  if (typeof raw.via !== "string" || !raw.via) return "requires via";
  for (const field of ["optionId", "optionLabel", "freeText", "customAnswer", "note", "comment"] as const) {
    if (raw[field] !== undefined && typeof raw[field] !== "string") return `${field} must be a string`;
  }
  for (const field of ["optionIds", "optionLabels"] as const) {
    if (raw[field] !== undefined && !isStringArray(raw[field])) return `${field} must be an array of strings`;
  }
  if (raw.lean !== undefined && !isDeferLean(raw.lean)) return "lean must be none|skeptical|approve";
  return null;
}

/** Structural validation of one full stored record for import
 * (the laptop store's set shape): setId/title/token/createdAt/
 * source present, items with well-formed questions and options,
 * resolutions well-formed. Deliberately NOT the intake validator:
 * no qid minting, no version seeding, no trimming — the record is
 * stored verbatim. */
export function validateStoredDecisionSet(
  value: unknown,
): { ok: true; value: StoredDecisionSet } | { ok: false; error: string } {
  if (!isPlainObject(value)) return { ok: false, error: "import record must be an object" };
  const b = value;
  if (typeof b.setId !== "string" || !SET_ID_RE.test(b.setId)) {
    return { ok: false, error: "record.setId required (slug, <= 80 chars)" };
  }
  const at = `record ${b.setId}`;
  if (typeof b.title !== "string" || !b.title.trim()) return { ok: false, error: `${at} requires title` };
  if (typeof b.token !== "string" || !b.token) return { ok: false, error: `${at} requires token` };
  if (typeof b.createdAt !== "string" || !b.createdAt) return { ok: false, error: `${at} requires createdAt` };
  if (typeof b.source !== "string" || !b.source) return { ok: false, error: `${at} requires source` };
  if (b.retiredAt !== undefined && typeof b.retiredAt !== "string") {
    return { ok: false, error: `${at} retiredAt must be a string` };
  }
  if (!Array.isArray(b.items) || b.items.length < 1 || b.items.length > 64) {
    return { ok: false, error: `${at} items must be an array of 1-64 entries` };
  }
  const seenLedgerIds = new Set<string>();
  for (const rawItem of b.items) {
    if (!isPlainObject(rawItem)) return { ok: false, error: `${at} items entries must be objects` };
    const it = rawItem;
    const ledgerId = typeof it.ledgerId === "string" ? it.ledgerId : "";
    if (!ledgerId) return { ok: false, error: `${at} items entries require ledgerId` };
    if (seenLedgerIds.has(ledgerId)) return { ok: false, error: `${at} items duplicates ledgerId ${ledgerId}` };
    seenLedgerIds.add(ledgerId);
    const itemAt = `${at} item ${ledgerId}`;
    if (typeof it.title !== "string" || !it.title.trim()) return { ok: false, error: `${itemAt} requires title` };
    if (typeof it.group !== "string" || !it.group) return { ok: false, error: `${itemAt} requires group` };
    if (it.order !== undefined && (typeof it.order !== "number" || !Number.isFinite(it.order))) {
      return { ok: false, error: `${itemAt} order must be a number` };
    }
    if (!isStringArray(it.links)) return { ok: false, error: `${itemAt} links must be an array of strings` };
    if (!Array.isArray(it.questions) || it.questions.length < 1 || it.questions.length > 16) {
      return { ok: false, error: `${itemAt} questions must be an array of 1-16 entries` };
    }
    const seenQids = new Set<string>();
    for (const rawQ of it.questions) {
      if (!isPlainObject(rawQ)) return { ok: false, error: `${itemAt} questions entries must be objects` };
      const q = rawQ;
      if (typeof q.qid !== "string" || !q.qid) return { ok: false, error: `${itemAt} questions require qid` };
      if (seenQids.has(q.qid)) return { ok: false, error: `${itemAt} duplicates qid ${q.qid}` };
      seenQids.add(q.qid);
      const qAt = `${itemAt} question ${q.qid}`;
      if (typeof q.question !== "string" || !q.question.trim()) return { ok: false, error: `${qAt} has no text` };
      for (const field of ["context", "description", "infoProvided", "group"] as const) {
        if (q[field] !== undefined && typeof q[field] !== "string") {
          return { ok: false, error: `${qAt} ${field} must be a string` };
        }
      }
      if (q.mode !== undefined && !isDecisionAnswerMode(q.mode)) {
        return { ok: false, error: `${qAt} mode must be single|multi` };
      }
      if (q.order !== undefined && (typeof q.order !== "number" || !Number.isFinite(q.order))) {
        return { ok: false, error: `${qAt} order must be a number` };
      }
      if (
        q.currentVersion !== undefined &&
        (typeof q.currentVersion !== "number" || !Number.isFinite(q.currentVersion))
      ) {
        return { ok: false, error: `${qAt} currentVersion must be a number` };
      }
      if (q.tags !== undefined && !parseTagList(q.tags)) {
        return { ok: false, error: `${qAt} tags must be an array of up to ${TAG_MAX} short strings` };
      }
      if (q.recommendedOptionIds !== undefined && !isStringArray(q.recommendedOptionIds)) {
        return { ok: false, error: `${qAt} recommendedOptionIds must be an array of strings` };
      }
      if (q.versions !== undefined && !sanitizeQuestionVersions(q.versions)) {
        return { ok: false, error: `${qAt} versions must be an array of {version, question, editedAt}` };
      }
      if (!Array.isArray(q.options) || q.options.length > 12) {
        return { ok: false, error: `${qAt} options must be an array of 0-12 entries` };
      }
      const seenOptionIds = new Set<string>();
      for (const rawO of q.options) {
        if (!isPlainObject(rawO)) return { ok: false, error: `${qAt} options entries must be objects` };
        const o = rawO;
        if (typeof o.id !== "string" || !o.id.trim() || typeof o.label !== "string" || !o.label.trim()) {
          return { ok: false, error: `${qAt} options entries require id and label` };
        }
        if (seenOptionIds.has(o.id)) return { ok: false, error: `${qAt} duplicates option id ${o.id}` };
        seenOptionIds.add(o.id);
        if (o.tags !== undefined && !parseTagList(o.tags)) {
          return { ok: false, error: `${qAt} option ${o.id} tags must be an array of up to ${TAG_MAX} short strings` };
        }
        if (o.combinationOf !== undefined && !isStringArray(o.combinationOf)) {
          return { ok: false, error: `${qAt} option ${o.id} combinationOf must be an array of strings` };
        }
      }
      if (q.resolution !== undefined) {
        const err = resolutionError(q.resolution);
        if (err) return { ok: false, error: `${qAt} resolution ${err}` };
      }
    }
  }
  return { ok: true, value: value as unknown as StoredDecisionSet };
}

/** Validate one draft record (the laptop store's draft shape):
 * an object whose questions is a plain object, bulk an array and
 * updatedAt a string. The contents are watch-data — validated for
 * shape, stored verbatim, never interpreted. */
export function validateDecisionDraft(
  value: unknown,
): { ok: true; value: DecisionDraft } | { ok: false; error: string } {
  if (!isPlainObject(value)) return { ok: false, error: "draft must be an object" };
  if (!isPlainObject(value.questions)) return { ok: false, error: "draft.questions must be a plain object" };
  if (!Array.isArray(value.bulk)) return { ok: false, error: "draft.bulk must be an array" };
  if (typeof value.updatedAt !== "string" || !value.updatedAt) {
    return { ok: false, error: "draft.updatedAt required (string)" };
  }
  return { ok: true, value: value as unknown as DecisionDraft };
}

/** Whether a draft carries any in-progress answer. */
export function draftHasContent(draft: DecisionDraft): boolean {
  return Object.keys(draft.questions).length > 0 || draft.bulk.length > 0;
}

/** Canonical JSON for content comparison: object keys sorted
 * recursively (undefined fields dropped, as JSON storage drops
 * them), so two records with identical content compare — and
 * hash — alike regardless of key order. */
export function canonicalJson(value: unknown): string {
  if (value === null || typeof value !== "object") return JSON.stringify(value) ?? "null";
  if (Array.isArray(value)) return `[${value.map((v) => canonicalJson(v)).join(",")}]`;
  const entries = Object.entries(value as Record<string, unknown>)
    .filter(([, v]) => v !== undefined)
    .sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0));
  return `{${entries.map(([k, v]) => `${JSON.stringify(k)}:${canonicalJson(v)}`).join(",")}}`;
}

/** SHA-256 over a record's canonical JSON — the content hash the
 * set.imported event records (never the record, never its token). */
export async function contentHashHex(value: unknown): Promise<string> {
  const digest = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(canonicalJson(value)));
  return [...new Uint8Array(digest)].map((byte) => byte.toString(16).padStart(2, "0")).join("");
}

/** The counts the set index and the import answers report. */
export function setCounts(set: StoredDecisionSet): { items: number; questions: number; resolved: number } {
  let questions = 0;
  let resolved = 0;
  for (const item of set.items) {
    questions += item.questions.length;
    for (const q of item.questions) if (q.resolution) resolved++;
  }
  return { items: set.items.length, questions, resolved };
}

// ---------------------------------------------------------------------
// Raise / refresh mapping: the aggregator's mapDecisionItems,
// raiseDecisionSet and refreshDecisionSet semantics over a stored
// record instead of the laptop file.

/** Map validated input items to stored items: qid is
 * `<ledgerId>#<1-based index>`; every question starts its version
 * history at v1 (or keeps the history the raiser supplied). With
 * `existingByQid` (the refresh path), a question carries its prior
 * resolution over by qid, and — when its wording is identical to
 * the prior question with the same qid — its versions too. */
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

/** Raise a set record from validated input (a fresh create). */
export function raiseDecisionSetRecord(input: DecisionSetInput, source: string, now: string): StoredDecisionSet {
  return {
    setId: input.setId,
    title: input.title,
    token: crypto.randomUUID(),
    createdAt: now,
    source,
    items: mapDecisionItems(input, now),
  };
}

/** Refresh a stored set from validated input (#9354): the existing
 * set keeps its setId, token, createdAt, original source and any
 * retired mark; title and items are replaced, with resolutions and
 * identical-wording version history carried over by qid. */
export function refreshDecisionSetRecord(
  existing: StoredDecisionSet,
  input: DecisionSetInput,
  now: string,
): StoredDecisionSet {
  const existingByQid = new Map<string, DecisionQuestion>();
  for (const item of existing.items) {
    for (const q of item.questions) existingByQid.set(q.qid, q);
  }
  return {
    setId: existing.setId,
    title: input.title,
    token: existing.token,
    createdAt: existing.createdAt,
    source: existing.source,
    items: mapDecisionItems(input, now, existingByQid),
    ...(existing.retiredAt ? { retiredAt: existing.retiredAt } : {}),
  };
}

// ---------------------------------------------------------------------
// Resolution recording: the aggregator's recordResolutions judgment,
// applied to one stored set in memory. First resolution wins per
// question; each submission is judged independently, so one stale
// or malformed entry never fails the batch. The caller persists
// the set when any submission applied.

function findQuestion(set: DecisionSet, ledgerId: string, qid: string): DecisionQuestion | null {
  const item = set.items.find((i) => i.ledgerId === ledgerId);
  if (!item) return null;
  return item.questions.find((q) => q.qid === qid) ?? null;
}

export function recordResolutionsOnSet(
  set: StoredDecisionSet,
  submissions: DecisionSubmission[],
  via = "decisions-page",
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

/** The feed projection: every stored resolution as a
 * DecisionResolutionRecord, in set-then-question order — the shape
 * the dropped-thread catcher and the activity processor consume
 * from the fleet feed's decisionResolutions[] section. */
export function resolutionRecords(sets: StoredDecisionSet[]): DecisionResolutionRecord[] {
  const out: DecisionResolutionRecord[] = [];
  for (const set of sets) {
    for (const item of set.items) {
      item.questions.forEach((q, i) => {
        if (!q.resolution) return;
        const r = q.resolution;
        out.push({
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
  return out;
}

// ---------------------------------------------------------------------
// Storage seam.

/** One door event: the audit trail of the door's own lifecycle —
 * set.created is recorded exactly once per fresh set (the one
 * push-equivalent the submit contract promises), set.refreshed and
 * set.retired when they happen, set.imported per import that
 * stores a record (its record carries the content hash and
 * counts), resolutions.recorded per applied batch. Records never
 * carry the set's page token. */
export interface DecisionsDoorEvent {
  setId: string;
  kind:
    | "set.created"
    | "set.refreshed"
    | "set.retired"
    | "set.imported"
    | "resolutions.recorded"
    | "definitions.published"
    | "definitions.publish_failed"
    | "push.published"
    | "push.publish_failed";
  at: string;
  record: Record<string, unknown>;
}

export interface DecisionsStore {
  getSet(setId: string): Promise<StoredDecisionSet | null>;
  putSet(set: StoredDecisionSet): Promise<void>;
  listSets(): Promise<StoredDecisionSet[]>;
  getDraft(setId: string): Promise<DecisionDraft | null>;
  putDraft(setId: string, draft: DecisionDraft): Promise<void>;
  listDrafts(): Promise<{ setId: string; draft: DecisionDraft }[]>;
  appendEvent(event: DecisionsDoorEvent): Promise<void>;
  listEvents(setId?: string): Promise<DecisionsDoorEvent[]>;
}

function cloneSet(set: StoredDecisionSet): StoredDecisionSet {
  return JSON.parse(JSON.stringify(set)) as StoredDecisionSet;
}

function cloneDraft(draft: DecisionDraft): DecisionDraft {
  return JSON.parse(JSON.stringify(draft)) as DecisionDraft;
}

/** Fixture-backed store (see the seam note above): records are
 * copied in and out as JSON, so a caller can never mutate the
 * store's copy through a returned record — the D1 store's
 * read-from-storage semantics, in memory. */
export class FixtureDecisionsStore implements DecisionsStore {
  private readonly sets = new Map<string, StoredDecisionSet>();
  private readonly drafts = new Map<string, DecisionDraft>();
  private readonly events: DecisionsDoorEvent[] = [];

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

  async getDraft(setId: string): Promise<DecisionDraft | null> {
    const draft = this.drafts.get(setId);
    return draft ? cloneDraft(draft) : null;
  }

  async putDraft(setId: string, draft: DecisionDraft): Promise<void> {
    this.drafts.set(setId, cloneDraft(draft));
  }

  async listDrafts(): Promise<{ setId: string; draft: DecisionDraft }[]> {
    return [...this.drafts.entries()].map(([setId, draft]) => ({ setId, draft: cloneDraft(draft) }));
  }

  async appendEvent(event: DecisionsDoorEvent): Promise<void> {
    this.events.push(JSON.parse(JSON.stringify(event)) as DecisionsDoorEvent);
  }

  async listEvents(setId?: string): Promise<DecisionsDoorEvent[]> {
    return this.events
      .filter((e) => setId === undefined || e.setId === setId)
      .map((e) => JSON.parse(JSON.stringify(e)) as DecisionsDoorEvent);
  }
}

// ---------------------------------------------------------------------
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

/** The token-carrying page URL for a stored set, on this Worker's
 * own origin — the aggregator's decisionsPageUrl with the door as
 * the public origin. The token appears here and nowhere else in a
 * door answer: this URL is returned only to the authenticated
 * submitter (and to the authenticated read-back), exactly as the
 * laptop submit API returns it. */
export function decisionsPageUrl(req: Request, set: DecisionSet): string {
  const origin = new URL(req.url).origin;
  return `${origin}/decisions/${encodeURIComponent(set.setId)}?t=${set.token}`;
}

/** Extract the <setId> segment from a door path of the given shape. */
export function pathSetId(pathname: string, prefix: string, suffix = ""): string | null {
  if (!pathname.startsWith(prefix) || (suffix && !pathname.endsWith(suffix))) return null;
  const raw = pathname.slice(prefix.length, suffix ? pathname.length - suffix.length : undefined);
  if (!raw || raw.includes("/")) return null;
  try {
    return decodeURIComponent(raw);
  } catch {
    return null;
  }
}

function checkedPathSetId(pathname: string, prefix: string, suffix = ""): string {
  const setId = pathSetId(pathname, prefix, suffix);
  if (!isDecisionSetId(setId)) {
    throw new FailClosed(404, "not_found", "no such decision set");
  }
  return setId;
}

/** Publish a stored set's definitions to the decision-events
 * pipeline (#18231 item 2), the aggregator sync's outbound leg
 * (src/decision-events-publish.ts): without it a door-raised set
 * never reaches the D1 definitions store the console edge renders
 * the Questions surface from. Fail-soft by design: the set is
 * already durably stored at this door when this runs, so a
 * definitions outage must not fail the caller's submit or answer —
 * the outcome is recorded as a door event instead (published, with
 * the Worker's unchanged/questions answer, or publish_failed), and
 * a later refresh or resolution re-publishes. Unconfigured (no
 * publisher wired) is the local/dev posture: no event, no call. */
async function publishDefinitions(
  publisher: DecisionEventsPublisher | undefined,
  store: DecisionsStore,
  set: StoredDecisionSet,
  at: string,
): Promise<void> {
  if (!publisher) return;
  try {
    const r = await publisher.publishDefinitions(set);
    await store.appendEvent({
      setId: set.setId,
      kind: "definitions.published",
      at,
      record: { route: DECISIONS_ROUTE_NAME, unchanged: r.unchanged, questions: r.questions },
    });
  } catch {
    await store.appendEvent({
      setId: set.setId,
      kind: "definitions.publish_failed",
      at,
      record: { route: DECISIONS_ROUTE_NAME },
    });
  }
}

/** Publish a fresh door set's set.created event to the
 * decision-events pipeline (#18231 item 3), the push leg: the
 * aggregator's alert tick candidates a phone push from a set's
 * raise, but a door-raised set's set.created lived only in this
 * door's own store, where no push path could see it. Shipping the
 * event onto the shared pipeline is what makes a door-raised batch
 * notify like an aggregator-raised one. Called ONLY on the fresh
 * create path — the one place set.created is recorded — so the
 * push fires exactly once per fresh set; an idempotent re-submit
 * and a refresh record no set.created and ship no push. Fail-soft
 * by design, like definitions publishing: the outcome is recorded
 * as a door event (push.published with the Worker's inserted
 * count, or push.publish_failed). Unconfigured (no notifier
 * wired) is the local/dev posture: no event, no call. */
async function publishSetCreated(
  notifier: DecisionEventsPushNotifier | undefined,
  store: DecisionsStore,
  set: StoredDecisionSet,
  at: string,
): Promise<void> {
  if (!notifier) return;
  try {
    const r = await notifier.notifySetCreated(set);
    await store.appendEvent({
      setId: set.setId,
      kind: "push.published",
      at,
      record: { route: DECISIONS_ROUTE_NAME, inserted: r.inserted },
    });
  } catch {
    await store.appendEvent({
      setId: set.setId,
      kind: "push.publish_failed",
      at,
      record: { route: DECISIONS_ROUTE_NAME },
    });
  }
}

/** POST /v1/decisions/sets — the submit. Accepts the aggregator's
 * envelope ({decisionSet, source?, refresh?}) or the bare set
 * shape. Create is idempotent: an existing setId returns its set
 * unchanged with created:false and records no second created
 * event. With refresh:true an existing set is replaced per the
 * #9354 semantics; refreshing an unknown setId is a normal create. */
export async function handleDecisionsSubmit(req: Request, _ctx: CallerContext, deps: AuthDeps): Promise<Response> {
  const store = requireStore(deps);
  const body = await readJsonBody(req);
  const prepared = withGeneratedSetId(body);
  const envelope =
    prepared && typeof prepared === "object" && !Array.isArray(prepared) ? (prepared as Record<string, unknown>) : {};
  const candidate = envelope.decisionSet !== undefined ? envelope.decisionSet : prepared;
  const v = validateDecisionSet(candidate);
  if (!v.ok) {
    throw new FailClosed(400, "decision_set_invalid", v.error);
  }
  const refresh = envelope.refresh === true;
  const source =
    typeof envelope.source === "string" && envelope.source.trim() ? envelope.source.trim() : "decisions-ledger";
  const now = new Date().toISOString();
  const existing = await store.getSet(v.value.setId);
  if (existing && !refresh) {
    const pageUrl = decisionsPageUrl(req, existing);
    return json({ setId: existing.setId, pageUrl, url: pageUrl, created: false, route: DECISIONS_ROUTE_NAME });
  }
  if (existing && refresh) {
    const refreshed = refreshDecisionSetRecord(existing, v.value, now);
    await store.putSet(refreshed);
    await store.appendEvent({
      setId: refreshed.setId,
      kind: "set.refreshed",
      at: now,
      record: { route: DECISIONS_ROUTE_NAME },
    });
    await publishDefinitions(deps.decisionEvents, store, refreshed, now);
    const pageUrl = decisionsPageUrl(req, refreshed);
    return json({
      setId: refreshed.setId,
      pageUrl,
      url: pageUrl,
      created: false,
      refreshed: true,
      route: DECISIONS_ROUTE_NAME,
    });
  }
  const created = raiseDecisionSetRecord(v.value, source, now);
  await store.putSet(created);
  await store.appendEvent({
    setId: created.setId,
    kind: "set.created",
    at: now,
    record: { route: DECISIONS_ROUTE_NAME, source: created.source, title: created.title },
  });
  await publishDefinitions(deps.decisionEvents, store, created, now);
  await publishSetCreated(deps.decisionEventsPush, store, created, now);
  const pageUrl = decisionsPageUrl(req, created);
  return json({ setId: created.setId, pageUrl, url: pageUrl, created: true, route: DECISIONS_ROUTE_NAME }, 201);
}

/** GET /v1/decisions/sets/<setId> — the stored set, read back for
 * the jobs. Carries the pageUrl (the submitter's own credential,
 * to an authenticated door caller — the aggregator's store reads
 * are the same trust level); the raw token field is not repeated
 * as its own field. */
export async function handleDecisionsGetSet(req: Request, _ctx: CallerContext, deps: AuthDeps): Promise<Response> {
  const store = requireStore(deps);
  const setId = checkedPathSetId(new URL(req.url).pathname, "/v1/decisions/sets/");
  const set = await store.getSet(setId);
  if (!set) {
    throw new FailClosed(404, "decision_set_not_found", `no decision set ${setId} at this door`);
  }
  const { token: _token, ...rest } = set;
  return json({ route: DECISIONS_ROUTE_NAME, pageUrl: decisionsPageUrl(req, set), set: rest });
}

/** GET /v1/decisions/feed — the read-back the ledger pipeline
 * consumes: every door-set resolution as a DecisionResolutionRecord
 * (the fleet feed's decisionResolutions[] shape), so the catcher
 * and the activity processor can source door sets when the laptop
 * is down. */
export async function handleDecisionsFeed(_req: Request, _ctx: CallerContext, deps: AuthDeps): Promise<Response> {
  const store = requireStore(deps);
  const sets = await store.listSets();
  return json({
    route: DECISIONS_ROUTE_NAME,
    generatedAt: new Date().toISOString(),
    sets: sets.length,
    decisionResolutions: resolutionRecords(sets),
  });
}

/** POST /v1/decisions/sets/<setId>/retire — the lifecycle mark
 * that closes a set (the probe-cleanup path). Idempotent; the
 * record is never deleted. */
export async function handleDecisionsRetire(req: Request, _ctx: CallerContext, deps: AuthDeps): Promise<Response> {
  const store = requireStore(deps);
  const setId = checkedPathSetId(new URL(req.url).pathname, "/v1/decisions/sets/", "/retire");
  const set = await store.getSet(setId);
  if (!set) {
    throw new FailClosed(404, "decision_set_not_found", `no decision set ${setId} at this door`);
  }
  if (set.retiredAt) {
    return json({ route: DECISIONS_ROUTE_NAME, setId, retired: true, retiredAt: set.retiredAt });
  }
  const now = new Date().toISOString();
  set.retiredAt = now;
  await store.putSet(set);
  await store.appendEvent({ setId, kind: "set.retired", at: now, record: { route: DECISIONS_ROUTE_NAME } });
  return json({ route: DECISIONS_ROUTE_NAME, setId, retired: true, retiredAt: now });
}

/** One part descriptor of a chunked (parted) import: a set too
 * large for the Worker's request-body limit is landed in slices,
 * each slice a full header + a subset of the set's items, carried
 * in a `{record, part}` envelope. Parts are order-independent by
 * design: a part is just a create (for an unknown setId) or a
 * merge-append (for a known one), so any arrival order converges
 * to the same stored record; `final` marks the part whose arrival
 * completes the import for reporting purposes — the set.imported
 * event and the definitions publish happen only on that part. */
export interface DecisionImportPart {
  index: number;
  of: number;
  final: boolean;
}

function parseImportPart(raw: unknown): { ok: true; value: DecisionImportPart } | { ok: false; error: string } {
  if (!isPlainObject(raw)) return { ok: false, error: "import part must be an object {index, of, final}" };
  const { index, of, final } = raw;
  if (typeof index !== "number" || !Number.isInteger(index) || index < 0) {
    return { ok: false, error: "import part.index must be a 0-based integer" };
  }
  if (typeof of !== "number" || !Number.isInteger(of) || of < 1) {
    return { ok: false, error: "import part.of must be a positive integer" };
  }
  if (index >= of) return { ok: false, error: "import part.index must be less than part.of" };
  if (typeof final !== "boolean") return { ok: false, error: "import part.final must be a boolean" };
  return { ok: true, value: { index, of, final } };
}

/** POST /v1/decisions/import — the full-record import (migration
 * decision 2a, refined 2026-12-10 against the live stores). The
 * body is one StoredDecisionSet record (the laptop store's set
 * shape), bare or in a `{decisionSet}` envelope — or, for a set
 * too large for the request-body limit, one slice of it in a
 * `{record, part}` envelope (see DecisionImportPart above). A
 * malformed record is refused 400 before anything is stored;
 * content divergence is never refused — it is merged or reported:
 *
 * - No set at the door with this setId: the record is stored
 *   VERBATIM (result "imported") — its own token (existing page
 *   links keep working), createdAt, source and per-question
 *   resolutions are the history being moved, so no
 *   first-resolution-wins is re-run and NO push is sent — but
 *   definitions ARE published through the same seam a raise uses,
 *   so the /decisions index sees imported sets.
 * - A set with this setId already exists (a dual-held set: raised
 *   on both sides): identical content is a no-op success (result
 *   "exists"). Differing content is a RESOLUTION MERGE, never a
 *   replacement — the door record is the live one (its token is
 *   what current page links carry), so its token, createdAt and
 *   items stay untouched and only resolutions move: for each
 *   imported question (matched by ledgerId + qid) carrying a
 *   resolution, the resolution is copied in when the door's
 *   question has none; when the door's question has a DIFFERENT
 *   resolution (or no such question exists at the door), that is
 *   a conflict — reported in the answer, never overwritten, and
 *   the non-conflicting copies still land. Result "merged" when
 *   anything was copied or any conflict was found, else "exists".
 *
 * Each import that stores or merges a record appends a
 * set.imported event carrying the stored record's content hash
 * and counts (merges add their resolutionsCopied/conflicts
 * counts) — never the token.
 *
 * Parted imports (the `{record, part}` envelope) differ from the
 * unparted rules above in exactly the ways landing a set in
 * slices requires, and nowhere else:
 * - A part for an unknown setId creates the record verbatim
 *   from that part's header fields + items (in the normal flow
 *   that is part 0; order-independence means whichever part
 *   arrives first creates it, with its own header).
 * - A part for an existing setId — including one created by an
 *   earlier part of the same import — is a MERGE-APPEND: items
 *   whose ledgerId is absent are appended verbatim (questions
 *   and resolutions included); items already present get the
 *   resolution-merge treatment above. The stored record's
 *   header fields are never changed by a later part.
 * - The set.imported event and the definitions publish happen
 *   ONLY on the part marked final:true (an unparted import is
 *   its own final, as before). A non-final part answers result
 *   "part" (with a `created` flag when it created the record)
 *   and records no event; the final part's answer reports the
 *   whole-set totals as stored after its merge. */
export async function handleDecisionsImport(req: Request, _ctx: CallerContext, deps: AuthDeps): Promise<Response> {
  const store = requireStore(deps);
  const body = await readJsonBody(req);
  const envelope = isPlainObject(body) ? body : {};
  let candidate: unknown = body;
  let part: DecisionImportPart | undefined;
  if ("record" in envelope || "part" in envelope) {
    candidate = envelope.record;
    if (envelope.part !== undefined) {
      const pv = parseImportPart(envelope.part);
      if (!pv.ok) {
        throw new FailClosed(400, "decision_set_import_invalid", pv.error);
      }
      part = pv.value;
    }
  } else if (envelope.decisionSet !== undefined) {
    candidate = envelope.decisionSet;
  }
  const v = validateStoredDecisionSet(candidate);
  if (!v.ok) {
    throw new FailClosed(400, "decision_set_import_invalid", v.error);
  }
  const incoming = v.value;
  const now = new Date().toISOString();
  const existing = await store.getSet(incoming.setId);
  if (!existing) {
    await store.putSet(incoming);
    const counts = setCounts(incoming);
    if (part && !part.final) {
      return json(
        {
          route: DECISIONS_ROUTE_NAME,
          setId: incoming.setId,
          result: "part",
          created: true,
          part,
          itemsAppended: incoming.items.length,
          resolutionsCopied: 0,
          conflicts: [],
          ...counts,
        },
        200,
      );
    }
    await store.appendEvent({
      setId: incoming.setId,
      kind: "set.imported",
      at: now,
      record: {
        route: DECISIONS_ROUTE_NAME,
        ...(part ? { parted: true, part } : {}),
        contentHash: await contentHashHex(incoming),
        ...counts,
      },
    });
    await publishDefinitions(deps.decisionEvents, store, incoming, now);
    return json(
      {
        route: DECISIONS_ROUTE_NAME,
        setId: incoming.setId,
        result: "imported",
        ...(part ? { created: true, part } : {}),
        ...counts,
      },
      201,
    );
  }
  if (part) {
    // Merge-append (parted imports only; the unparted path below
    // keeps its resolution-only merge exactly as before). Parts
    // are order-independent by design: each part is judged
    // against whatever the door already holds, so a later part
    // is just another merge-append.
    const merged = cloneSet(existing);
    const doorItems = new Map<string, DecisionItem>();
    for (const item of merged.items) doorItems.set(item.ledgerId, item);
    let itemsAppended = 0;
    let partResolutionsCopied = 0;
    const partConflicts: { ledgerId: string; qid: string }[] = [];
    for (const item of incoming.items) {
      const doorItem = doorItems.get(item.ledgerId);
      if (!doorItem) {
        const appended = JSON.parse(JSON.stringify(item)) as DecisionItem;
        merged.items.push(appended);
        doorItems.set(appended.ledgerId, appended);
        itemsAppended++;
        continue;
      }
      const doorQuestions = new Map<string, DecisionQuestion>();
      for (const q of doorItem.questions) doorQuestions.set(q.qid, q);
      for (const q of item.questions) {
        if (!q.resolution) continue;
        const doorQuestion = doorQuestions.get(q.qid);
        if (!doorQuestion) {
          partConflicts.push({ ledgerId: item.ledgerId, qid: q.qid });
          continue;
        }
        if (!doorQuestion.resolution) {
          doorQuestion.resolution = q.resolution;
          partResolutionsCopied++;
          continue;
        }
        if (canonicalJson(doorQuestion.resolution) !== canonicalJson(q.resolution)) {
          partConflicts.push({ ledgerId: item.ledgerId, qid: q.qid });
        }
      }
    }
    const changed = itemsAppended > 0 || partResolutionsCopied > 0;
    if (changed) await store.putSet(merged);
    const counts = setCounts(merged);
    if (!part.final) {
      return json({
        route: DECISIONS_ROUTE_NAME,
        setId: merged.setId,
        result: "part",
        created: false,
        part,
        itemsAppended,
        resolutionsCopied: partResolutionsCopied,
        conflicts: partConflicts,
        ...counts,
      });
    }
    if (!changed && partConflicts.length === 0) {
      return json({
        route: DECISIONS_ROUTE_NAME,
        setId: merged.setId,
        result: "exists",
        created: false,
        part,
        itemsAppended,
        resolutionsCopied: partResolutionsCopied,
        conflicts: partConflicts,
        ...counts,
      });
    }
    if (changed) await publishDefinitions(deps.decisionEvents, store, merged, now);
    await store.appendEvent({
      setId: merged.setId,
      kind: "set.imported",
      at: now,
      record: {
        route: DECISIONS_ROUTE_NAME,
        parted: true,
        part,
        merged: true,
        itemsAppended,
        resolutionsCopied: partResolutionsCopied,
        conflicts: partConflicts.length,
        contentHash: await contentHashHex(merged),
        ...counts,
      },
    });
    return json({
      route: DECISIONS_ROUTE_NAME,
      setId: merged.setId,
      result: "merged",
      created: false,
      part,
      itemsAppended,
      resolutionsCopied: partResolutionsCopied,
      conflicts: partConflicts,
      ...counts,
    });
  }
  if (canonicalJson(existing) === canonicalJson(incoming)) {
    return json({ route: DECISIONS_ROUTE_NAME, setId: incoming.setId, result: "exists", ...setCounts(existing) });
  }
  // Dual-held: merge resolutions into the door record, which is
  // otherwise left exactly as it stands.
  const merged = cloneSet(existing);
  const doorQuestions = new Map<string, DecisionQuestion>();
  for (const item of merged.items) {
    for (const q of item.questions) doorQuestions.set(`${item.ledgerId}\n${q.qid}`, q);
  }
  let resolutionsCopied = 0;
  const conflicts: { ledgerId: string; qid: string }[] = [];
  for (const item of incoming.items) {
    for (const q of item.questions) {
      if (!q.resolution) continue;
      const doorQuestion = doorQuestions.get(`${item.ledgerId}\n${q.qid}`);
      if (!doorQuestion) {
        conflicts.push({ ledgerId: item.ledgerId, qid: q.qid });
        continue;
      }
      if (!doorQuestion.resolution) {
        doorQuestion.resolution = q.resolution;
        resolutionsCopied++;
        continue;
      }
      if (canonicalJson(doorQuestion.resolution) !== canonicalJson(q.resolution)) {
        conflicts.push({ ledgerId: item.ledgerId, qid: q.qid });
      }
    }
  }
  if (resolutionsCopied === 0 && conflicts.length === 0) {
    return json({ route: DECISIONS_ROUTE_NAME, setId: incoming.setId, result: "exists", ...setCounts(existing) });
  }
  if (resolutionsCopied > 0) {
    await store.putSet(merged);
    await publishDefinitions(deps.decisionEvents, store, merged, now);
  }
  const counts = setCounts(merged);
  await store.appendEvent({
    setId: merged.setId,
    kind: "set.imported",
    at: now,
    record: {
      route: DECISIONS_ROUTE_NAME,
      merged: true,
      resolutionsCopied,
      conflicts: conflicts.length,
      contentHash: await contentHashHex(merged),
      ...counts,
    },
  });
  return json({
    route: DECISIONS_ROUTE_NAME,
    setId: merged.setId,
    result: "merged",
    resolutionsCopied,
    conflicts,
    ...counts,
  });
}

/** GET /v1/decisions/sets — the set index: every stored set's
 * identity plus counts, for coverage consumers enumerating the
 * door store without the laptop. The per-set token NEVER appears. */
export async function handleDecisionsListSets(_req: Request, _ctx: CallerContext, deps: AuthDeps): Promise<Response> {
  const store = requireStore(deps);
  const sets = await store.listSets();
  const index: DecisionSetIndexEntry[] = sets.map((set) => ({
    setId: set.setId,
    title: set.title,
    createdAt: set.createdAt,
    source: set.source,
    ...(set.retiredAt ? { retiredAt: set.retiredAt } : {}),
    ...setCounts(set),
  }));
  return json({ route: DECISIONS_ROUTE_NAME, sets: index });
}

/** GET /v1/decisions/sets/<setId>/draft — one set's stored draft,
 * verbatim, or 404 when the door holds none for it. */
export async function handleDecisionsGetDraft(req: Request, _ctx: CallerContext, deps: AuthDeps): Promise<Response> {
  const store = requireStore(deps);
  const setId = checkedPathSetId(new URL(req.url).pathname, "/v1/decisions/sets/", "/draft");
  const draft = await store.getDraft(setId);
  if (!draft) {
    throw new FailClosed(404, "decision_draft_not_found", `no draft for set ${setId} at this door`);
  }
  return json({ route: DECISIONS_ROUTE_NAME, setId, draft });
}

/** PUT /v1/decisions/sets/<setId>/draft — store a set's draft
 * verbatim (shape-validated only). The set itself need not exist
 * at the door: drafts are keyed by setId, exactly as the laptop
 * store keys them. */
export async function handleDecisionsPutDraft(req: Request, _ctx: CallerContext, deps: AuthDeps): Promise<Response> {
  const store = requireStore(deps);
  const setId = checkedPathSetId(new URL(req.url).pathname, "/v1/decisions/sets/", "/draft");
  const body = await readJsonBody(req);
  const v = validateDecisionDraft(body);
  if (!v.ok) {
    throw new FailClosed(400, "decision_draft_invalid", v.error);
  }
  await store.putDraft(setId, v.value);
  return json({
    route: DECISIONS_ROUTE_NAME,
    setId,
    updatedAt: v.value.updatedAt,
    hasContent: draftHasContent(v.value),
  });
}

/** GET /v1/decisions/drafts — the drafts index: {setId, updatedAt,
 * hasContent} per stored draft, so draft watchers can poll
 * freshness without pulling every draft body. */
export async function handleDecisionsListDrafts(_req: Request, _ctx: CallerContext, deps: AuthDeps): Promise<Response> {
  const store = requireStore(deps);
  const drafts = await store.listDrafts();
  const index: DecisionDraftIndexEntry[] = drafts.map(({ setId, draft }) => ({
    setId,
    updatedAt: draft.updatedAt,
    hasContent: draftHasContent(draft),
  }));
  return json({ route: DECISIONS_ROUTE_NAME, drafts: index });
}

// ---------------------------------------------------------------------
// The set page (public routes): the per-set token is the authority,
// the aggregator page's trust model. A token that does not match —
// or an unknown set — shows nothing about the set.

function esc(s: string): string {
  return s.replace(
    /[&<>"']/g,
    (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c] as string,
  );
}

function tokenMatches(given: string | null, expected: string): boolean {
  if (!given || given.length !== expected.length) return false;
  let diff = 0;
  for (let i = 0; i < given.length; i++) diff |= given.charCodeAt(i) ^ expected.charCodeAt(i);
  return diff === 0;
}

async function pageSet(req: Request, deps: AuthDeps): Promise<StoredDecisionSet> {
  const store = requireStore(deps);
  const url = new URL(req.url);
  const setId = pathSetId(url.pathname, "/decisions/", url.pathname.endsWith("/answers") ? "/answers" : "");
  const set = setId ? await store.getSet(setId) : null;
  if (!set || !tokenMatches(url.searchParams.get("t"), set.token)) {
    throw new FailClosed(403, "forbidden", "this answer link is unknown or its token does not match");
  }
  return set;
}

function resolutionSummary(r: DecisionResolution): string {
  if (r.kind === "deferred") {
    const guide = r.optionLabel ? ` (guidance: ${r.optionLabel})` : "";
    return `Deferred to the orchestrator${r.lean && r.lean !== "none" ? ` — lean: ${r.lean}` : ""}${guide}`;
  }
  if (r.kind === "request-info") {
    return `More information requested${r.note ? `: ${r.note}` : ""}`;
  }
  const labels = r.optionLabels?.length ? r.optionLabels.join(", ") : (r.optionLabel ?? "");
  const words = r.freeText ?? r.customAnswer ?? "";
  return `Answered${labels ? `: ${labels}` : ""}${words ? ` — ${words}` : ""}`;
}

const PAGE_STYLE = `<style>
body{font-family:system-ui,sans-serif;margin:0;padding:16px;background:#111;color:#eee}
main{max-width:760px;margin:0 auto}
.card{background:#1c1c1e;border:1px solid #333;border-radius:10px;padding:14px;margin:12px 0}
.context{color:#aaa;font-size:.92em;white-space:pre-wrap}
.desc{white-space:pre-wrap}
.info{background:#14331c;border-radius:8px;padding:10px;white-space:pre-wrap}
.resolved{color:#8fd18f}
label{display:block;margin:8px 0}
textarea,input[type=text],select{width:100%;box-sizing:border-box;background:#222;color:#eee;border:1px solid #444;border-radius:6px;padding:8px}
button{background:#2f6fed;color:#fff;border:0;border-radius:8px;padding:10px 16px;font-size:1em;cursor:pointer}
button:disabled{opacity:.5}
a{color:#7db4ff}
</style>`;

/** GET /decisions/<setId>?t=<token> — the minimal hosted set page:
 * every item and question, options as radios (single) or
 * checkboxes (multi) with the raiser's recommendations preselected,
 * a free-text field per question, and one submit that posts every
 * filled question's chosen action (answer / defer / request info)
 * to the answers route. Resolved questions show their ruling. */
export async function handleDecisionsPage(req: Request, deps: AuthDeps): Promise<Response> {
  let set: StoredDecisionSet;
  try {
    set = await pageSet(req, deps);
  } catch (e) {
    if (e instanceof FailClosed && e.status === 403) {
      return new Response(
        `<!doctype html><html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1"><title>Not available</title>${PAGE_STYLE}</head><body><main><h1>Answer link not available</h1><p class="context">This answer link is unknown or its token does not match. Nothing about the question is shown without the correct link.</p></main></body></html>`,
        { status: 403, headers: { "content-type": "text/html; charset=utf-8" } },
      );
    }
    throw e;
  }
  const parts: string[] = [];
  parts.push(
    `<!doctype html><html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1"><title>${esc(set.title)}</title>${PAGE_STYLE}</head><body><main>`,
  );
  parts.push(`<h1>${esc(set.title)}</h1>`);
  if (set.retiredAt) {
    parts.push(`<p class="context">This set is closed. Answers are no longer recorded on it.</p>`);
  }
  for (const item of set.items) {
    parts.push(`<section class="card"><h2>${esc(item.title)}</h2>`);
    for (const link of item.links) {
      parts.push(`<p><a href="${esc(link)}">${esc(link)}</a></p>`);
    }
    for (const q of item.questions) {
      parts.push(`<div class="q" data-qid="${esc(q.qid)}" data-ledger="${esc(item.ledgerId)}">`);
      parts.push(`<h3>${esc(q.question)}</h3>`);
      if (q.context) parts.push(`<p class="context">${esc(q.context)}</p>`);
      if (q.description) parts.push(`<p class="desc">${esc(q.description)}</p>`);
      if (q.infoProvided) parts.push(`<p class="info">Information you requested:\n${esc(q.infoProvided)}</p>`);
      if (q.resolution) {
        parts.push(`<p class="resolved">${esc(resolutionSummary(q.resolution))}</p>`);
      } else if (!set.retiredAt) {
        const multi = effectiveQuestionMode(q) === "multi";
        for (const o of q.options) {
          const checked = q.recommendedOptionIds?.includes(o.id) ? " checked" : "";
          parts.push(
            `<label><input type="${multi ? "checkbox" : "radio"}" name="${esc(q.qid)}" value="${esc(o.id)}"${checked}> ${esc(o.label)}${o.tags?.length ? ` <span class="context">${esc(o.tags.join(", "))}</span>` : ""}</label>`,
          );
        }
        parts.push(`<label>Your own words (optional)<textarea data-role="freetext" rows="2"></textarea></label>`);
        parts.push(
          `<label>Action <select data-role="kind"><option value="answered">Answer</option><option value="deferred">Defer to the orchestrator</option><option value="request-info">Request more information</option></select></label>`,
        );
        parts.push(
          `<label>Defer lean <select data-role="lean"><option value="none">none</option><option value="skeptical">skeptical</option><option value="approve">approve</option></select></label>`,
        );
        parts.push(`<label>Note (for request-info) / comment<input type="text" data-role="note"></label>`);
      }
      parts.push(`</div>`);
    }
    parts.push(`</section>`);
  }
  if (!set.retiredAt) {
    parts.push(`<button id="send" type="button">Submit answers</button><p id="status" class="context"></p>`);
    parts.push(`<script>
const token = new URLSearchParams(location.search).get("t");
document.getElementById("send").addEventListener("click", async () => {
  const status = document.getElementById("status");
  const submissions = [];
  for (const div of document.querySelectorAll(".q")) {
    const kind = div.querySelector('[data-role="kind"]');
    if (!kind) continue;
    const picked = [...div.querySelectorAll('input[type="radio"]:checked, input[type="checkbox"]:checked')].map((i) => i.value);
    const freeText = div.querySelector('[data-role="freetext"]').value.trim();
    const note = div.querySelector('[data-role="note"]').value.trim();
    const lean = div.querySelector('[data-role="lean"]').value;
    const action = kind.value;
    if (action === "answered" && picked.length === 0 && !freeText) continue;
    const sub = { ledgerId: div.dataset.ledger, qid: div.dataset.qid, kind: action };
    if (picked.length) { sub.optionId = picked[0]; if (picked.length > 1) sub.optionIds = picked; }
    if (freeText) sub.freeText = freeText;
    if (action === "deferred") sub.lean = lean;
    if (action === "request-info" && note) sub.note = note;
    if (action !== "request-info" && note) sub.comment = note;
    submissions.push(sub);
  }
  if (!submissions.length) { status.textContent = "Nothing filled in yet."; return; }
  status.textContent = "Sending…";
  try {
    const res = await fetch(location.pathname + "/answers?t=" + encodeURIComponent(token), {
      method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ submissions }),
    });
    if (!res.ok) throw new Error("HTTP " + res.status);
    const out = await res.json();
    const applied = out.outcomes.filter((o) => o.applied).length;
    status.textContent = "Recorded " + applied + " of " + out.outcomes.length + " — thank you.";
    if (applied) document.getElementById("send").disabled = true;
  } catch { status.textContent = "Sending failed — please try again."; }
});
</script>`);
  }
  parts.push(`</main></body></html>`);
  return new Response(parts.join("\n"), { headers: { "content-type": "text/html; charset=utf-8" } });
}

/** POST /decisions/<setId>/answers?t=<token> — the page's submit:
 * a batch of DecisionSubmission records, judged first-resolution-
 * wins and recorded into the door store. A retired set records
 * nothing. */
export async function handleDecisionsPageAnswers(req: Request, deps: AuthDeps): Promise<Response> {
  const store = requireStore(deps);
  const set = await pageSet(req, deps);
  if (set.retiredAt) {
    throw new FailClosed(410, "decision_set_retired", "this set is closed; answers are no longer recorded on it");
  }
  const body = await readJsonBody(req);
  const raw =
    body && typeof body === "object" && !Array.isArray(body)
      ? (body as Record<string, unknown>).submissions
      : undefined;
  if (!Array.isArray(raw) || raw.length < 1 || raw.length > 64) {
    throw new FailClosed(400, "submissions_malformed", "body must carry a submissions array of 1-64 entries");
  }
  const submissions: DecisionSubmission[] = [];
  for (const entry of raw) {
    if (!entry || typeof entry !== "object" || Array.isArray(entry)) {
      throw new FailClosed(400, "submissions_malformed", "each submission must be an object");
    }
    const s = entry as Record<string, unknown>;
    if (
      typeof s.ledgerId !== "string" ||
      typeof s.qid !== "string" ||
      (s.kind !== "answered" && s.kind !== "deferred" && s.kind !== "request-info")
    ) {
      throw new FailClosed(400, "submissions_malformed", "each submission requires ledgerId, qid and a valid kind");
    }
    submissions.push(s as unknown as DecisionSubmission);
  }
  const now = new Date().toISOString();
  const outcomes = recordResolutionsOnSet(set, submissions, "decisions-page", now);
  const applied = outcomes.filter((o) => o.applied);
  if (applied.length) {
    await store.putSet(set);
    await store.appendEvent({
      setId: set.setId,
      kind: "resolutions.recorded",
      at: now,
      record: { route: DECISIONS_ROUTE_NAME, qids: applied.map((o) => o.qid) },
    });
    await publishDefinitions(deps.decisionEvents, store, set, now);
  }
  return json({ route: DECISIONS_ROUTE_NAME, setId: set.setId, outcomes });
}
