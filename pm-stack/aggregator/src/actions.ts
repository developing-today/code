// The dashboard actions store (#1152/#1154/#1156, coherence design
// Cluster 3). Dashboard-native write actions — the dashboard's second
// write surface after comments (#906 §2), whose pattern this mirrors
// point for point: one JSON file in the aggregator's data directory
// (PM_AGG_ACTIONS_FILE), atomic temp+rename writes, the in-memory copy
// authoritative for the process, strict validation at the POST
// boundary, and authorship via the shared validateAuthor.
//
// The dashboard NEVER writes GitHub, the Project, Kaneo, or a session
// server. It writes only this store; the fleet jobs that already own
// those surfaces apply the actions and report back. One consumer per
// (kind, source) pair — two consumers never poll the same slice, so no
// claim/lease machinery exists:
//
// - kind "triage" — the orchestration pass, in the same run segment
//   where it polls new message comments: acknowledge (the item's next
//   published tier entry carries the ack), snooze (the pass omits the
//   item from the Needs User tier until payload.until; the dashboard
//   renders the suppression in a visible "snoozed by you" strip),
//   escalate / de-escalate (tier override with the reason recorded),
//   answer (the pass delivers payload text/option/answers like its own
//   classifications), delegate (sets the item's delegation mode —
//   execution semantics are #1292's), dismiss (recorded with its
//   reason + the resurface rule, addendum §1.5).
// - kind "status-request" — the orchestration pass again: it is the
//   Project's single writer (#910), so it performs the Status write
//   itself and its run log names "requested via dashboard, action
//   da-…".
// - kind "session" — routed by the action's sessionSource: the
//   fast session-action consumer (a dedicated minutely cron,
//   #10118) consumes the OpenCode laptop source
//   ("opencode-laptop") for poke/answer/stop, so an answer lands
//   inside the question tool's ~600 s live window; it also rejects
//   "opencode-sandbox" actions (that server is retired). The
//   orchestration pass no longer polls this slice. Sources with no
//   live control channel (claude-code, cron) render no enabled
//   controls.
// - kind "preference" — the orchestration pass: set-delegation-default
//   records the standing auto toggle (#1290; Drew's 2026-10-27 decision
//   is the initial record). The aggregator also reads these records to
//   compute the effective default for items the publisher has not yet
//   stamped with a delegation state.
//
// Consumers poll GET /api/actions.json?state=new (filtered by their
// slice) and report each outcome via POST /api/actions/result
// {id, outcome: "applied"|"rejected", byRun, note}. Anything a
// consumer cannot apply is rejected WITH a note — never silently
// dropped.
//
// Idempotency, three layers (design Cluster 3): (1) clientToken
// dedupe — a repost of the same token returns the existing record;
// (2) consume-once — markResult only transitions out of state "new",
// so a crashed-and-retried consumer cannot double-apply; (3)
// convergent verbs — an item's effective state derives from the latest
// non-superseded action per verb family, and undo is a superseding
// action (supersedes set), never a delete. Records are never deleted:
// the file is the audit log, alongside the applying run's published
// section actions[] entry and the change itself.
//
// Trust model: identical to comments — the aggregator binds loopback +
// tailnet only, so authorship is self-asserted (DashAuthor). #941
// tracks hardening that; it is accepted-risk here by design decision
// (the orchestrator still applies every action and can reject).
import { mkdir, readFile, rename, writeFile } from "node:fs/promises";
import { dirname } from "node:path";
import { isObjectRef, validateAuthor } from "./comments.ts";
import type { ViewFilters } from "./views.ts";
import { validateViewFilters, validateViewName } from "./views.ts";
import type { DashAuthor, RefKey, SessionSource } from "./model.ts";
import { isValidRef } from "./model.ts";
import { isNonEmptyString, isRecord, parseIsoDate } from "./validate.ts";
import {
  archiveStoreBytes,
  quarantineUnreadableStore,
  quarantineWholeStore,
  type InvalidStoreRecord,
  type StoreArchive,
} from "./store-recovery.ts";

export type DashActionKind = "triage" | "status-request" | "session" | "preference";

export type DashActionVerb =
  // triage (#1152)
  | "acknowledge"
  | "snooze"
  | "escalate"
  | "de-escalate"
  | "answer"
  // triage — needs-user action layer (addendum §4.3; UI lands #1290–#1293)
  | "delegate"
  | "dismiss"
  | "approve-proposal"
  | "reject-proposal"
  // triage — quick actions + restore (#1449/#1450): "mark-done" is the
  // one-tap "Already done" (the consumer closes the item out; for gh:
  // refs it performs the Done status write). "restore" undoes a
  // suppression — it MUST name the suppressing action in `supersedes`.
  | "mark-done"
  | "restore"
  // status-request (#1154)
  | "request-status"
  // session (#1156)
  | "poke"
  | "stop"
  // preference (#1290)
  | "set-delegation-default"
  // preference — Needs-you card order (#1456)
  | "set-needs-order"
  // preference — saved views (#1276): named per-person filter sets,
  // applied by the aggregator to the views store (src/views.ts).
  | "save-view"
  | "rename-view"
  | "delete-view"
  | "set-default-view";

export const VERBS_BY_KIND: Record<DashActionKind, readonly DashActionVerb[]> = {
  triage: [
    "acknowledge",
    "snooze",
    "escalate",
    "de-escalate",
    "answer",
    "delegate",
    "dismiss",
    "approve-proposal",
    "reject-proposal",
    "mark-done",
    "restore",
  ],
  "status-request": ["request-status"],
  session: ["poke", "answer", "stop"],
  preference: [
    "set-delegation-default",
    "set-needs-order",
    "save-view",
    "rename-view",
    "delete-view",
    "set-default-view",
  ],
};

const ACTION_KINDS = new Set<DashActionKind>(["triage", "status-request", "session", "preference"]);
export const ACTION_STATES = new Set(["new", "applied", "rejected", "superseded"]);

export function actionRecordProblem(value: unknown): string | null {
  if (!isRecord(value)) return "record must be an object";
  if (!isNonEmptyString(value.id)) return "id must be a non-empty string";
  if (!isObjectRef(value.objectRef)) return "objectRef must be a non-empty ref string";
  if (typeof value.kind !== "string" || !ACTION_KINDS.has(value.kind as DashActionKind)) {
    return "kind must be triage, status-request, session, or preference";
  }
  const kind = value.kind as DashActionKind;
  if (typeof value.verb !== "string" || !VERBS_BY_KIND[kind].includes(value.verb as DashActionVerb)) {
    return "verb must be supported for the action kind";
  }
  if (parseIsoDate(value.createdAt) === null) return "createdAt must be a valid ISO date/time string";
  if (!isRecord(value.payload)) return "payload must be an object";
  if (!validateAuthor(value.author)) return "author must have a supported kind, id, and label";
  if (typeof value.state !== "string" || !ACTION_STATES.has(value.state)) {
    return "state must be new, applied, rejected, or superseded";
  }
  // Pre-token audit rows remain readable; when a token exists it must be
  // a string so dedupe comparisons have their intended semantics.
  if (value.clientToken !== undefined && !isNonEmptyString(value.clientToken)) {
    return "clientToken must be a non-empty string when present";
  }
  // Pre-origin audit rows remain readable; a present origin must carry
  // all three correlation IDs (#18559).
  if (value.origin !== undefined && !validateOrigin(value.origin)) {
    return "origin must have non-empty sessionId, turnId, and proposalId when present";
  }
  // Historical payloads are intentionally only required to be records;
  // individual verbs tolerate older payload shapes at their consumers.
  return null;
}

export interface DashActionPayload {
  /** snooze horizon (ISO). */
  until?: string;
  /** escalate / de-escalate target tier. */
  tier?: "needs-drew" | "needs-orchestrator";
  /** request-status target (a Project Status value). */
  status?: string;
  /** answer body. */
  text?: string;
  /** Optional on most verbs; REQUIRED for dismiss / reject-proposal. */
  reason?: string;
  /** delegate mode: first-pass | auto | user (take it back). The legacy
   *  spelling "drew" is accepted at the boundary and normalized to
   *  "user" — role-based naming (2026-10-27), no new Drew-named ids. */
  mode?: "first-pass" | "auto" | "user";
  /** answer: the published option the user picked (one content verb). */
  optionId?: string;
  /** Canonical survey question answered by an option shortcut. The server
   *  resolves this from the current published item before storing. */
  questionId?: string;
  /** answer: survey answers, keyed by the published question id. A
   *  multi-choice answer carries an array of option ids. */
  answers?: { questionId: string; value: string | string[] }[];
  /** approve-proposal / reject-proposal: the proposal identity the user
   *  reviewed (#1293) — (delegation runId, delegation updatedAt) of the
   *  item at render time. The consumer applies only on an exact match
   *  with the still-live proposal. */
  proposalRunId?: string;
  proposalUpdatedAt?: string;
  /** dismiss (#24434): the deterministic snapshot of the published
   *  item's decision-bearing material facts at dismissal time, plus
   *  its fingerprint (JSON of the snapshot). Captured by the action
   *  route from the current published TierItem — no store schema
   *  change, it rides the payload. A later render whose item
   *  fingerprint differs resurfaces the card with the changed fact
   *  cited; a dismiss WITHOUT these fields is a legacy dismissal and
   *  resurfaces once with that explained (see card-state.ts). */
  dismissedFacts?: Record<string, unknown>;
  dismissedFingerprint?: string;
  /** set-delegation-default: the standing auto toggle value. */
  standingAuto?: boolean;
  /** set-needs-order: the Needs-you card ordering (#1456). "urgency" is
   *  the orchestrator's published order; the rest sort at render. */
  needsOrder?: "urgency" | "newest" | "oldest" | "deadline";
  /** save-view / rename-view: the view's display name (#1276). */
  viewName?: string;
  /** save-view: the view's filter set (#1276). */
  viewFilters?: ViewFilters;
  /** rename-view / delete-view / set-default-view: the view id in the
   *  views store (#1276). Absent on set-default-view = clear default. */
  viewId?: string;
}

/** #18559 (#1255 v1 slice 2): where a confirmed action came from, when
 *  it was confirmed from a conversational proposal. Carries only the
 *  correlation IDs — never the raw transcript — so an auditor can move
 *  from the action to the turn's cited source references. */
export interface DashActionOrigin {
  /** Conversation session ID (browser-owned, #1255 design). */
  sessionId: string;
  /** The turn that produced the proposal. */
  turnId: string;
  /** The proposal that was confirmed. */
  proposalId: string;
}

export function validateOrigin(value: unknown): DashActionOrigin | null {
  if (typeof value !== "object" || value === null) return null;
  const o = value as Record<string, unknown>;
  for (const key of ["sessionId", "turnId", "proposalId"] as const) {
    if (!isNonEmptyString(o[key]) || (o[key] as string).length > 200) return null;
  }
  return {
    sessionId: o.sessionId as string,
    turnId: o.turnId as string,
    proposalId: o.proposalId as string,
  };
}

export interface DashAction {
  id: string;
  /** Per-form-render dedupe key; unique across the store. */
  clientToken: string;
  kind: DashActionKind;
  verb: DashActionVerb;
  /** orch:<tierItemId> | gh:<owner/repo#N> | session:<registryId>. */
  objectRef: string;
  /** The GitHub item, when the action concerns one. */
  targetRef?: RefKey;
  /** Merged registry identity for session actions. */
  sessionId?: string;
  /** Registry source recorded at render time; routes session actions. */
  sessionSource?: SessionSource | "cron";
  payload: DashActionPayload;
  author: DashAuthor;
  createdAt: string;
  state: "new" | "applied" | "rejected" | "superseded";
  appliedAt?: string;
  /** runId of the consuming orchestration/keeper run. */
  appliedByRun?: string;
  /** What was done, or why rejected. */
  resultNote?: string;
  /** Id of the action this one replaces (undo = supersede). */
  supersedes?: string;
  /** Existing answer action this rejected attempt duplicates. */
  duplicateOf?: string;
  /** #18559: conversational origin, when confirmed from an /ask proposal. */
  origin?: DashActionOrigin;
}

export interface ActionsFile {
  version: 1;
  actions: DashAction[];
}

export interface NewAction {
  clientToken: string;
  kind: DashActionKind;
  verb: DashActionVerb;
  objectRef: string;
  targetRef?: RefKey;
  sessionId?: string;
  sessionSource?: SessionSource | "cron";
  payload: DashActionPayload;
  author: DashAuthor;
  supersedes?: string;
  /** #18559: conversational origin, when confirmed from an /ask proposal. */
  origin?: DashActionOrigin;
}

/** The question slots an answer action claims. Survey and option answers
 *  claim their published question ids (an option with no resolved question
 *  uses the reserved "$options" slot). A text-only answer claims the
 *  reserved "$answer" slot, which duplicate detection treats as
 *  pending-only (see add()): a session reply or free-text decision is a
 *  conversation turn, not a published question, so once the previous turn
 *  is applied the next one must be able to land. Persisted records can
 *  carry malformed payload shapes (load() retains them; see the
 *  malformed-payload test), so every extraction here is shape-guarded
 *  exactly as cardState()'s is. */
function answerQuestionIds(action: Pick<NewAction, "verb" | "payload">): string[] {
  if (action.verb !== "answer" || !isRecord(action.payload)) return [];
  const ids = new Set<string>();
  if (Array.isArray(action.payload.answers)) {
    for (const entry of action.payload.answers) {
      if (isRecord(entry) && typeof entry.questionId === "string") ids.add(entry.questionId);
    }
  }
  if (typeof action.payload.optionId === "string" && action.payload.optionId) {
    ids.add(
      typeof action.payload.questionId === "string" && action.payload.questionId
        ? action.payload.questionId
        : "$options",
    );
  }
  if (typeof action.payload.text === "string" && action.payload.text && !ids.size) ids.add("$answer");
  return [...ids];
}

const SESSION_SOURCES = new Set(["opencode-sandbox", "opencode-laptop", "claude-code", "cron"]);

// Cap `t` at `max` UTF-16 code units, but never leave half of a surrogate
// pair at the cut (#7694, mirroring the #3178 guard in pm-dispatch
// validate.ts): an astral character straddling the cap is dropped whole.
function capUnits(t: string, max: number): string {
  if (t.length <= max) return t;
  let end = max;
  const before = t.charCodeAt(end - 1);
  const after = t.charCodeAt(end);
  if (before >= 0xd800 && before <= 0xdbff && after >= 0xdc00 && after <= 0xdfff) end--;
  return t.slice(0, end);
}

function cleanText(v: unknown, max: number): string | undefined {
  if (typeof v !== "string") return undefined;
  const t = v.trim();
  if (t === "") return undefined;
  return capUnits(t, max);
}

/** Validate an untrusted POST body into a NewAction, or explain why not. */
export function validateNewAction(body: unknown): { ok: true; value: NewAction } | { ok: false; error: string } {
  if (typeof body !== "object" || body === null) return { ok: false, error: "body must be a JSON object" };
  const b = body as Record<string, unknown>;
  if (
    typeof b.clientToken !== "string" ||
    b.clientToken.length < 8 ||
    b.clientToken.length > 200 ||
    /\s/.test(b.clientToken)
  ) {
    return { ok: false, error: "clientToken must be an 8–200 char token without whitespace" };
  }
  if (b.kind !== "triage" && b.kind !== "status-request" && b.kind !== "session" && b.kind !== "preference") {
    return { ok: false, error: "kind must be triage | status-request | session | preference" };
  }
  const kind = b.kind as DashActionKind;
  if (typeof b.verb !== "string" || !VERBS_BY_KIND[kind].includes(b.verb as DashActionVerb)) {
    return { ok: false, error: `verb must be one of ${VERBS_BY_KIND[kind].join(" | ")} for kind ${kind}` };
  }
  const verb = b.verb as DashActionVerb;
  if (!isObjectRef(b.objectRef)) return { ok: false, error: "objectRef must be a non-empty ref string" };
  const author = validateAuthor(b.author);
  if (!author) return { ok: false, error: "author must be {kind: drew|muse|agent, id, label}" };

  const rawPayload = (typeof b.payload === "object" && b.payload !== null ? b.payload : {}) as Record<string, unknown>;
  const payload: DashActionPayload = {};
  const until = cleanText(rawPayload.until, 64);
  if (until !== undefined) {
    if (parseIsoDate(until) === null) return { ok: false, error: "payload.until must be an ISO date/time" };
    payload.until = until;
  }
  if (rawPayload.tier !== undefined) {
    if (rawPayload.tier !== "needs-drew" && rawPayload.tier !== "needs-orchestrator") {
      return { ok: false, error: "payload.tier must be needs-drew | needs-orchestrator" };
    }
    payload.tier = rawPayload.tier;
  }
  const status = cleanText(rawPayload.status, 60);
  if (status !== undefined) payload.status = status;
  const text = cleanText(rawPayload.text, 20_000);
  if (text !== undefined) payload.text = text;
  const reason = cleanText(rawPayload.reason, 2_000);
  if (reason !== undefined) payload.reason = reason;
  if (rawPayload.mode !== undefined) {
    if (
      rawPayload.mode !== "first-pass" &&
      rawPayload.mode !== "auto" &&
      rawPayload.mode !== "user" &&
      rawPayload.mode !== "drew"
    ) {
      return { ok: false, error: "payload.mode must be first-pass | auto | user" };
    }
    payload.mode = rawPayload.mode === "drew" ? "user" : rawPayload.mode;
  }
  const optionId = cleanText(rawPayload.optionId, 200);
  if (optionId !== undefined) payload.optionId = optionId;
  const questionId = cleanText(rawPayload.questionId, 200);
  if (questionId !== undefined) payload.questionId = questionId;
  if (rawPayload.answers !== undefined) {
    if (!Array.isArray(rawPayload.answers) || rawPayload.answers.length > 50) {
      return { ok: false, error: "payload.answers must be an array of at most 50 {questionId, value}" };
    }
    const answers: { questionId: string; value: string | string[] }[] = [];
    const seenQuestionIds = new Set<string>();
    for (const entry of rawPayload.answers) {
      if (typeof entry !== "object" || entry === null) {
        return { ok: false, error: "payload.answers entries must be {questionId, value}" };
      }
      const q = cleanText((entry as Record<string, unknown>).questionId, 200);
      const rawValue = (entry as Record<string, unknown>).value;
      let v: string | string[] | undefined;
      if (Array.isArray(rawValue)) {
        if (rawValue.length < 1 || rawValue.length > 10) {
          return { ok: false, error: "payload.answers array values must hold 1–10 choices" };
        }
        const parts = rawValue.map((x) => cleanText(x, 200));
        if (parts.some((x) => x === undefined)) {
          return { ok: false, error: "payload.answers entries need non-empty questionId and value" };
        }
        v = parts as string[];
      } else {
        v = cleanText(rawValue, 2_000);
      }
      if (q === undefined || v === undefined) {
        return { ok: false, error: "payload.answers entries need non-empty questionId and value" };
      }
      // #4291: one action answers each question at most once — a
      // repeated questionId (same or contradictory value) resolves
      // differently per reader (cardState merges latest-wins, a raw
      // payload consumer sees both), so reject it here.
      if (seenQuestionIds.has(q)) {
        return { ok: false, error: `payload.answers answers question "${q}" more than once` };
      }
      seenQuestionIds.add(q);
      answers.push({ questionId: q, value: v });
    }
    if (answers.length) payload.answers = answers;
  }
  const proposalRunId = cleanText(rawPayload.proposalRunId, 80);
  if (proposalRunId !== undefined) payload.proposalRunId = proposalRunId;
  const proposalUpdatedAt = cleanText(rawPayload.proposalUpdatedAt, 64);
  if (proposalUpdatedAt !== undefined) {
    if (parseIsoDate(proposalUpdatedAt) === null) {
      return { ok: false, error: "payload.proposalUpdatedAt must be an ISO date/time" };
    }
    payload.proposalUpdatedAt = proposalUpdatedAt;
  }
  if (rawPayload.standingAuto !== undefined) {
    if (typeof rawPayload.standingAuto !== "boolean") {
      return { ok: false, error: "payload.standingAuto must be a boolean" };
    }
    payload.standingAuto = rawPayload.standingAuto;
  }
  if (rawPayload.needsOrder !== undefined) {
    if (
      rawPayload.needsOrder !== "urgency" &&
      rawPayload.needsOrder !== "newest" &&
      rawPayload.needsOrder !== "oldest" &&
      rawPayload.needsOrder !== "deadline"
    ) {
      return { ok: false, error: "payload.needsOrder must be urgency | newest | oldest | deadline" };
    }
    payload.needsOrder = rawPayload.needsOrder;
  }
  const viewName = cleanText(rawPayload.viewName, 120);
  if (viewName !== undefined) payload.viewName = viewName;
  const viewId = cleanText(rawPayload.viewId, 120);
  if (viewId !== undefined) payload.viewId = viewId;
  if (rawPayload.viewFilters !== undefined) {
    const vf = validateViewFilters(rawPayload.viewFilters);
    if (!vf.ok) return { ok: false, error: `payload.viewFilters: ${vf.error}` };
    payload.viewFilters = vf.value;
  }

  let targetRef: RefKey | undefined;
  if (b.targetRef !== undefined) {
    if (!isValidRef(b.targetRef)) {
      return { ok: false, error: "targetRef must be owner/repo#N" };
    }
    targetRef = b.targetRef;
  }
  let sessionId: string | undefined;
  if (b.sessionId !== undefined) {
    if (typeof b.sessionId !== "string" || b.sessionId === "" || b.sessionId.length > 300 || /\s/.test(b.sessionId)) {
      return { ok: false, error: "sessionId must be a non-empty id string" };
    }
    sessionId = b.sessionId;
  }
  let sessionSource: NewAction["sessionSource"];
  if (b.sessionSource !== undefined) {
    if (typeof b.sessionSource !== "string" || !SESSION_SOURCES.has(b.sessionSource)) {
      return { ok: false, error: "sessionSource must be a registry source" };
    }
    sessionSource = b.sessionSource as NewAction["sessionSource"];
  }
  const supersedes = cleanText(b.supersedes, 200);
  // #18559: a conversational origin is optional, but when present it
  // must carry all three correlation IDs.
  let origin: DashActionOrigin | undefined;
  if (b.origin !== undefined) {
    const parsed = validateOrigin(b.origin);
    if (!parsed) {
      return { ok: false, error: "origin must have non-empty sessionId, turnId, and proposalId" };
    }
    origin = parsed;
  }

  // Per-verb required payload — the boundary rules the consumers rely on.
  if (verb === "snooze" && payload.until === undefined) {
    return { ok: false, error: "snooze requires payload.until (ISO)" };
  }
  if ((verb === "escalate" || verb === "de-escalate") && payload.tier === undefined) {
    return { ok: false, error: `${verb} requires payload.tier` };
  }
  if (
    verb === "answer" &&
    payload.text === undefined &&
    payload.optionId === undefined &&
    payload.answers === undefined
  ) {
    return { ok: false, error: "answer requires payload.text, payload.optionId, or payload.answers" };
  }
  if (verb === "delegate" && payload.mode === undefined) {
    return { ok: false, error: "delegate requires payload.mode (first-pass | auto | user)" };
  }
  if (verb === "set-delegation-default" && payload.standingAuto === undefined) {
    return { ok: false, error: "set-delegation-default requires payload.standingAuto (boolean)" };
  }
  if (verb === "set-needs-order" && payload.needsOrder === undefined) {
    return { ok: false, error: "set-needs-order requires payload.needsOrder" };
  }
  if (verb === "save-view") {
    if (payload.viewName === undefined || validateViewName(payload.viewName) === null) {
      return { ok: false, error: "save-view requires payload.viewName" };
    }
    if (payload.viewFilters === undefined) {
      return { ok: false, error: "save-view requires payload.viewFilters (at least one filter)" };
    }
  }
  if (verb === "rename-view") {
    if (payload.viewId === undefined) return { ok: false, error: "rename-view requires payload.viewId" };
    if (payload.viewName === undefined || validateViewName(payload.viewName) === null) {
      return { ok: false, error: "rename-view requires payload.viewName" };
    }
  }
  if (verb === "delete-view" && payload.viewId === undefined) {
    return { ok: false, error: "delete-view requires payload.viewId" };
  }
  if (verb === "restore" && supersedes === undefined) {
    return { ok: false, error: "restore requires supersedes (the id of the action it undoes)" };
  }
  if ((verb === "dismiss" || verb === "reject-proposal") && payload.reason === undefined) {
    return { ok: false, error: `${verb} requires payload.reason` };
  }
  if (verb === "request-status") {
    if (payload.status === undefined) return { ok: false, error: "request-status requires payload.status" };
    if (!b.objectRef.startsWith("gh:")) {
      return { ok: false, error: "request-status objectRef must be gh:<owner/repo#N>" };
    }
    targetRef ??= b.objectRef.slice(3);
    if (!isValidRef(targetRef)) return { ok: false, error: "request-status target must be owner/repo#N" };
  }
  if (kind === "session") {
    if (sessionId === undefined) return { ok: false, error: "session actions require sessionId" };
    if (b.objectRef !== `session:${sessionId}`) {
      return { ok: false, error: "session objectRef must be session:<sessionId>" };
    }
    if (verb === "answer" && payload.text === undefined) {
      return { ok: false, error: "a session answer requires payload.text" };
    }
  }

  return {
    ok: true,
    value: {
      clientToken: b.clientToken,
      kind,
      verb,
      objectRef: b.objectRef,
      ...(targetRef ? { targetRef } : {}),
      ...(sessionId ? { sessionId } : {}),
      ...(sessionSource ? { sessionSource } : {}),
      payload,
      author,
      ...(supersedes ? { supersedes } : {}),
      ...(origin ? { origin } : {}),
    },
  };
}

let counter = 0;
export function newActionId(now = new Date()): string {
  counter = (counter + 1) % 46656;
  const rand = Math.random().toString(36).slice(2, 7);
  return `da-${now.getTime().toString(36)}-${counter.toString(36)}${rand}`;
}

/** A per-render form token (client-side dedupe key). */
export function newClientToken(): string {
  const rand = Math.random().toString(36).slice(2, 10) + Math.random().toString(36).slice(2, 10);
  return `ct-${Date.now().toString(36)}-${rand}`;
}

export interface ActionsRemote {
  loadAll(): Promise<DashAction[]>;
  /** Upsert the store's full current record set. History is never
   *  deleted; state transitions ride the same rows. */
  saveAll(actions: readonly DashAction[]): Promise<void>;
}

export class ActionsStore {
  private actions: DashAction[] = [];
  private fileExtras: Record<string, unknown> = {};
  private loadPromise: Promise<void> | null = null;
  private writeChain: Promise<void> = Promise.resolve();
  private writeSeq = 0;
  // Serializes add() so a candidate built from the current state cannot
  // be committed over a concurrent add built from the same base (#24807).
  private addChain: Promise<void> = Promise.resolve();

  constructor(
    private readonly file: string,
    private readonly archive: StoreArchive = archiveStoreBytes,
    /** #6815: when set, the store uses this backend instead of the file.
     *  The file is then never read or written (no dual write). */
    private readonly remote?: ActionsRemote,
  ) {}

  // The load is memoized as a single promise (#1509): the old
  // loaded-flag version let concurrent first callers proceed before
  // the read finished, and the read's completion then reset the
  // in-memory array, wiping records those callers had just pushed.
  async load(): Promise<void> {
    if (!this.loadPromise) this.loadPromise = this.doLoad();
    return this.loadPromise;
  }

  private async doLoad(): Promise<void> {
    if (this.remote) {
      this.actions = await this.remote.loadAll();
      this.fileExtras = {};
      return;
    }
    // #1452: a missing file is the only silent empty start ("no store
    // yet"). An unparseable or wrongly-shaped file is NOT an empty
    // store: it is the append-only audit history, so quarantine the
    // original bytes to <file>.corrupt-<timestamp>, start empty, and
    // log loudly — the next persist then writes a fresh valid file and
    // never touches the quarantined copy.
    let raw: Buffer;
    try {
      raw = await readFile(this.file);
    } catch (err) {
      if ((err as { code?: unknown })?.code === "ENOENT") {
        this.actions = []; // no store yet — the first write creates it
        this.fileExtras = {};
        return;
      }
      // #2980: a non-ENOENT read failure (EACCES, a transient I/O error,
      // a directory in place of the file, ...) is NOT "no store yet":
      // the on-disk audit history may be intact but unread. Handle it
      // like the corrupt case below — quarantine the original bytes
      // before starting empty, and log loudly — so the next persist
      // cannot silently overwrite history the read never saw.
      let quarantined: string;
      try {
        quarantined = await quarantineUnreadableStore(this.file);
      } catch (renameErr) {
        throw new Error(
          `[actions] refusing to continue because ${this.file} could not be read or quarantined: ${renameErr instanceof Error ? renameErr.message : String(renameErr)}`,
          { cause: err },
        );
      }
      this.actions = [];
      this.fileExtras = {};
      console.error(
        `[actions] WARNING: actions store ${this.file} could not be read (${err instanceof Error ? err.message : String(err)}); ` +
          `quarantined the original to ${quarantined} and started empty. The quarantined item holds the prior audit history — do not delete it.`,
      );
      return;
    }

    let parsed: unknown;
    try {
      parsed = JSON.parse(raw.toString("utf8"));
    } catch (err) {
      const quarantined = await quarantineWholeStore(this.file, raw, this.archive);
      this.actions = [];
      this.fileExtras = {};
      console.error(
        `[actions] WARNING: actions store ${this.file} is unparseable (${err instanceof Error ? err.message : String(err)}); quarantined original bytes to ${quarantined} and started empty.`,
      );
      return;
    }
    if (!isRecord(parsed) || !Array.isArray(parsed.actions)) {
      const quarantined = await quarantineWholeStore(this.file, raw, this.archive);
      this.actions = [];
      this.fileExtras = {};
      console.error(
        `[actions] WARNING: actions store ${this.file} has the wrong envelope shape; quarantined original bytes to ${quarantined} and started empty.`,
      );
      return;
    }

    this.fileExtras = Object.fromEntries(
      Object.entries(parsed).filter(([key]) => key !== "version" && key !== "actions"),
    );
    const valid: DashAction[] = [];
    const invalid: InvalidStoreRecord[] = [];
    // Cross-row check (#9580, following the ViewsStore precedent in
    // views.ts): the per-record validator cannot see that two valid
    // rows share one id. Id-addressed consumers use find-first, so a
    // duplicate silently shadows the later row while counts include
    // both. Treat each later duplicate as an invalid record: it goes
    // through the same #4151 quarantine (archive + diagnostics naming
    // the row index and id) and never reaches the active store.
    const firstIndexById = new Map<string, number>();
    parsed.actions.forEach((action, index) => {
      const reason = actionRecordProblem(action);
      if (reason) {
        invalid.push({ index, reason });
        return;
      }
      const id = (action as DashAction).id;
      const firstIndex = firstIndexById.get(id);
      if (firstIndex !== undefined) {
        invalid.push({ index, reason: `duplicates id "${id}" (first occurrence at row ${firstIndex})` });
        return;
      }
      firstIndexById.set(id, index);
      valid.push(action as DashAction);
    });
    this.actions = valid;
    if (invalid.length > 0) {
      const quarantined = await this.archive(this.file, raw, invalid);
      console.error(
        `[actions] WARNING: quarantined ${invalid.length} malformed record(s) from ${this.file}; ` +
          `original bytes: ${quarantined}; index/reason diagnostics: ${quarantined}.diagnostics.json.`,
      );
      // Do not rewrite the active audit log until the original bytes and
      // the per-record diagnostics are durable.
      await this.persist();
    }
  }

  // Serialized persists + unique temp path per write - see
  // CommentsStore.persist (#1509). The record set is snapshotted at
  // call time (#24807): a persist queued behind another write must not
  // pick up records that have not themselves been committed yet — the
  // caller passes its candidate set explicitly when the live set is
  // not yet the committed one.
  private persist(snapshot?: readonly DashAction[]): Promise<void> {
    const records = [...(snapshot ?? this.actions)];
    const run = this.writeChain.then(async () => {
      if (this.remote) {
        await this.remote.saveAll(records);
        return;
      }
      const data = { ...this.fileExtras, version: 1 as const, actions: records };
      await mkdir(dirname(this.file), { recursive: true });
      const tmp = `${this.file}.tmp-${process.pid}-${++this.writeSeq}`;
      await writeFile(tmp, JSON.stringify(data, null, 2));
      await rename(tmp, this.file);
    });
    this.writeChain = run.catch(() => {});
    return run;
  }

  async all(): Promise<DashAction[]> {
    await this.load();
    return [...this.actions].sort((a, b) => a.createdAt.localeCompare(b.createdAt));
  }

  async byClientToken(clientToken: string): Promise<DashAction | null> {
    await this.load();
    return this.actions.find((action) => action.clientToken === clientToken) ?? null;
  }

  async forObject(objectRef: string): Promise<DashAction[]> {
    return (await this.all()).filter((a) => a.objectRef === objectRef);
  }

  /** Actions grouped by object ref, oldest first — the badge/form data. */
  async byObject(): Promise<Map<string, DashAction[]>> {
    const out = new Map<string, DashAction[]>();
    for (const a of await this.all()) out.set(a.objectRef, [...(out.get(a.objectRef) ?? []), a]);
    return out;
  }

  /** Pending (state "new") counts per kind, for /api/actions.json. */
  async pendingCounts(): Promise<{ triage: number; statusRequests: number; session: number; preference: number }> {
    const pending = (await this.all()).filter((a) => a.state === "new");
    return {
      triage: pending.filter((a) => a.kind === "triage").length,
      statusRequests: pending.filter((a) => a.kind === "status-request").length,
      session: pending.filter((a) => a.kind === "session").length,
      preference: pending.filter((a) => a.kind === "preference").length,
    };
  }

  /**
   * Add an action. A repost of an existing clientToken returns the
   * existing record with created:false (submit dedupe). Naming a
   * still-new action in `supersedes` transitions it to "superseded" —
   * undo is a superseding action, never a delete; an already-applied
   * action stays in history and the newer action wins by recency in
   * the effective-state derivation. A distinct answer for an occupied
   * question slot is itself persisted as rejected with `duplicateOf`
   * pointing to the pending/applied answer that owns that slot. The
   * text-only "$answer" slot is the exception: it dedupes only against
   * still-pending answers, because a session (or free-text) reply is a
   * conversation turn — once the previous turn is applied, the next
   * reply is new work, not a duplicate (Codex P1 on PR #4024).
   */
  async add(input: NewAction): Promise<{ action: DashAction; created: boolean; duplicateOf?: string }> {
    const run = this.addChain.then(() => this.doAdd(input));
    this.addChain = run.then(
      () => {},
      () => {},
    );
    return run;
  }

  private async doAdd(input: NewAction): Promise<{ action: DashAction; created: boolean; duplicateOf?: string }> {
    await this.load();
    const existing = this.actions.find((a) => a.clientToken === input.clientToken);
    if (existing) return { action: existing, created: false };
    const questionIds = answerQuestionIds(input);
    const publishedIds = questionIds.filter((questionId) => questionId !== "$answer");
    const sameAnswerTarget = (candidate: DashAction) =>
      candidate.objectRef === input.objectRef && candidate.verb === "answer";
    const duplicate =
      (publishedIds.length
        ? this.actions.find(
            (candidate) =>
              sameAnswerTarget(candidate) &&
              candidate.state !== "rejected" &&
              candidate.state !== "superseded" &&
              answerQuestionIds(candidate).some((questionId) => publishedIds.includes(questionId)),
          )
        : undefined) ??
      (questionIds.includes("$answer")
        ? this.actions.find(
            (candidate) =>
              sameAnswerTarget(candidate) &&
              candidate.state === "new" &&
              answerQuestionIds(candidate).includes("$answer"),
          )
        : undefined);
    const action: DashAction = {
      id: newActionId(),
      clientToken: input.clientToken,
      kind: input.kind,
      verb: input.verb,
      objectRef: input.objectRef,
      ...(input.targetRef ? { targetRef: input.targetRef } : {}),
      ...(input.sessionId ? { sessionId: input.sessionId } : {}),
      ...(input.sessionSource ? { sessionSource: input.sessionSource } : {}),
      payload: input.payload,
      author: input.author,
      createdAt: new Date().toISOString(),
      state: duplicate ? "rejected" : "new",
      ...(input.supersedes ? { supersedes: input.supersedes } : {}),
      ...(input.origin ? { origin: input.origin } : {}),
      ...(duplicate
        ? {
            duplicateOf: duplicate.id,
            resultNote: `Duplicate answer; existing action ${duplicate.id} is ${duplicate.state}.`,
          }
        : {}),
    };
    // #24807: build the candidate state and persist IT before it
    // becomes visible. The live array is only replaced after the
    // persist succeeds, so a failed add is never readable, never
    // supersedes its predecessor, and can never be written by a later
    // successful persist; retrying the same clientToken afterwards
    // starts from the un-published state and creates exactly one
    // record.
    const candidate: DashAction[] = [...this.actions, action];
    if (!duplicate && input.supersedes) {
      const idx = candidate.findIndex((a) => a.id === input.supersedes);
      const old = candidate[idx];
      if (old && old.state === "new") candidate[idx] = { ...old, state: "superseded" };
    }
    await this.persist(candidate);
    this.actions = candidate;
    return { action, created: true, ...(duplicate ? { duplicateOf: duplicate.id } : {}) };
  }

  /**
   * Consume-once result transition: only a "new" action transitions.
   * A repeat result for the same id returns the current record
   * unchanged, so a retried consumer report is a safe no-op.
   */
  async markResult(
    id: string,
    result: { outcome: "applied" | "rejected"; byRun: string; note?: string },
  ): Promise<DashAction | null> {
    return (await this.markResultTransition(id, result))?.action ?? null;
  }

  /** Like markResult, but tells audit writers whether this call consumed
   *  the action or merely observed an already-terminal record. */
  async markResultTransition(
    id: string,
    result: { outcome: "applied" | "rejected"; byRun: string; note?: string },
  ): Promise<{ action: DashAction; transitioned: boolean } | null> {
    await this.load();
    const a = this.actions.find((x) => x.id === id);
    if (!a) return null;
    if (a.state !== "new") return { action: a, transitioned: false };
    a.state = result.outcome;
    a.appliedAt = new Date().toISOString();
    // Same surrogate-safe cap as cleanText (#7711): a raw slice here stored
    // a lone high surrogate in appliedByRun/resultNote whenever an astral
    // character straddled the cap.
    a.appliedByRun = capUnits(result.byRun, 200);
    if (result.note) a.resultNote = capUnits(result.note, 2_000);
    if (result.outcome === "rejected" && a.verb === "restore" && a.supersedes) {
      const target = this.actions.find((candidate) => candidate.id === a.supersedes);
      const independentlySuperseded = this.actions.some(
        (candidate) =>
          candidate.id !== a.id &&
          candidate.supersedes === a.supersedes &&
          candidate.state !== "rejected" &&
          candidate.state !== "superseded",
      );
      if (target?.state === "superseded" && !independentlySuperseded) target.state = "new";
    }
    await this.persist();
    return { action: a, transitioned: true };
  }
}

/** Verb families for the convergent effective-state derivation. */
export const VERB_FAMILIES: Partial<Record<DashActionVerb, string>> = {
  acknowledge: "ack",
  snooze: "snooze",
  escalate: "tier",
  "de-escalate": "tier",
  delegate: "delegation",
  dismiss: "dismiss",
  "mark-done": "done",
  "request-status": "status",
  poke: "poke",
  stop: "stop",
};

/** The latest non-superseded action of one verb family on one object. */
export function latestInFamily(actions: DashAction[], family: string): DashAction | undefined {
  const inFamily = actions.filter((a) => a.state !== "superseded" && VERB_FAMILIES[a.verb] === family);
  return inFamily[inFamily.length - 1];
}
