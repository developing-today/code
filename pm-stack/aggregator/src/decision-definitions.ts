// Question definitions, published to the decision-events Worker
// (#13491): the outbound twin of the Worker's definitions contract
// (pm-stack/decision-events-worker/src/definitions.ts).
//
// A decision set's definitions — its items, questions, options and
// recommendations — live in this aggregator's decisions file. The
// set's EVENTS already travel to the Worker (decision-events-sync.ts),
// but its questions never did, so with the laptop away the edge
// could list sets yet never show what they ask. This module projects
// a stored DecisionSet into the definitions document the Worker
// stores, and pushes it there on the same sync that ships the
// set's events.
//
// The projection is the security boundary, and it is deliberate:
//   - the set's page `token` (per-set page authority) is never part
//     of the document;
//   - a resolution contributes only its kind, chosen option ids /
//     labels, lean and time — never the owner's free text
//     (freeText / customAnswer / comment / note), which stays in
//     the laptop store.
// The Worker's sanitizer enforces the same omissions on receipt, so
// a future field added here cannot leak by accident: it would be
// dropped there until both sides agree it crosses.
//
// The two implementations are deliberately independent (the Worker
// is a standalone package) and must be kept in step by the tests on
// both sides, not by a shared import — the rule the event contract
// already follows.
import type { DecisionSet } from "./decisions.ts";

export interface DefinitionOption {
  id: string;
  label: string;
  tags?: string[];
  combinationOf?: string[];
}

export interface DefinitionResolution {
  kind: "answered" | "deferred" | "request-info";
  optionId?: string;
  optionLabel?: string;
  optionIds?: string[];
  optionLabels?: string[];
  lean?: string;
  at: string;
}

export interface DefinitionQuestion {
  qid: string;
  question: string;
  context?: string;
  description?: string;
  tags?: string[];
  mode?: "single" | "multi";
  recommendedOptionIds?: string[];
  options: DefinitionOption[];
  resolution?: DefinitionResolution;
}

export interface DefinitionItem {
  ledgerId: string;
  title: string;
  group: string;
  links: string[];
  questions: DefinitionQuestion[];
}

export interface SetDefinitions {
  setId: string;
  title: string;
  createdAt: string | null;
  publishedAt: string;
  items: DefinitionItem[];
}

/** The publish time to stamp a set's definitions with: the newest
 * timestamp inside the set's own content (its creation, or its
 * latest resolution). Deriving it from content — never from the
 * sync's wall clock — keeps the projected document byte-identical
 * across sync runs while the set is unchanged, which is what makes
 * the Worker's unchanged-content no-op effective. Any content
 * change (a new resolution, a refresh) either advances this time
 * or changes the document's text, so a stale copy cannot survive. */
export function definitionsPublishedAt(set: DecisionSet): string {
  let latest = set.createdAt;
  for (const item of set.items) {
    for (const q of item.questions) {
      if (q.resolution && q.resolution.at > latest) latest = q.resolution.at;
    }
  }
  return latest;
}

/** Project a stored decision set into its publishable definitions
 * document. Pure: the same set always projects to the same document
 * for a given publishedAt, which is what makes the Worker's
 * unchanged-content no-op effective across sync runs. */
export function toSetDefinitions(set: DecisionSet, publishedAt: string): SetDefinitions {
  return {
    setId: set.setId,
    title: set.title,
    createdAt: set.createdAt,
    publishedAt,
    items: set.items.map((item) => ({
      ledgerId: item.ledgerId,
      title: item.title,
      group: item.group,
      links: [...item.links],
      questions: item.questions.map((q) => ({
        qid: q.qid,
        question: q.question,
        ...(q.context ? { context: q.context } : {}),
        ...(q.description ? { description: q.description } : {}),
        ...(q.tags ? { tags: [...q.tags] } : {}),
        ...(q.mode ? { mode: q.mode } : {}),
        ...(q.recommendedOptionIds ? { recommendedOptionIds: [...q.recommendedOptionIds] } : {}),
        options: q.options.map((o) => ({
          id: o.id,
          label: o.label,
          ...(o.tags ? { tags: [...o.tags] } : {}),
          ...(o.combinationOf ? { combinationOf: [...o.combinationOf] } : {}),
        })),
        ...(q.resolution
          ? {
              resolution: {
                kind: q.resolution.kind,
                ...(q.resolution.optionId ? { optionId: q.resolution.optionId } : {}),
                ...(q.resolution.optionLabel ? { optionLabel: q.resolution.optionLabel } : {}),
                ...(q.resolution.optionIds ? { optionIds: [...q.resolution.optionIds] } : {}),
                ...(q.resolution.optionLabels ? { optionLabels: [...q.resolution.optionLabels] } : {}),
                ...(q.resolution.lean ? { lean: q.resolution.lean } : {}),
                at: q.resolution.at,
              },
            }
          : {}),
      })),
    })),
  };
}

export const MAX_DEFINITIONS_BYTES = 256 * 1024;
const MAX_ITEMS = 200;
const MAX_QUESTIONS_PER_ITEM = 200;
const MAX_OPTIONS_PER_QUESTION = 50;
const MAX_STRING = 8192;
const ID_RE = /^\S{1,128}$/;
const RESOLUTION_KINDS = ["answered", "deferred", "request-info"] as const;

function isIsoTimestamp(v: unknown): v is string {
  if (typeof v !== "string") return false;
  if (!v.includes("T")) return false;
  return !Number.isNaN(Date.parse(v));
}

function shortString(v: unknown): string | null {
  if (typeof v !== "string") return null;
  const s = v.trim();
  if (s === "" || s.length > MAX_STRING) return null;
  return s;
}

function stringList(v: unknown, max: number): string[] | null {
  if (!Array.isArray(v) || v.length > max) return null;
  const out: string[] = [];
  for (const entry of v) {
    const s = shortString(entry);
    if (s === null) return null;
    out.push(s);
  }
  return out;
}

/** Mirror of the Worker's validator (kept in step by tests on both
 * sides): validates a definitions document and returns the clean
 * document — known fields only. The sync validates before pushing
 * so a document the Worker would refuse fails here, with the set
 * named, instead of as an opaque 400 from the Worker. */
export function validateSetDefinitions(
  value: unknown,
): { ok: true; value: SetDefinitions } | { ok: false; error: string } {
  if (!value || typeof value !== "object" || Array.isArray(value)) {
    return { ok: false, error: "definitions must be an object" };
  }
  const body = value as Record<string, unknown>;
  const setId = typeof body.setId === "string" ? body.setId.trim() : "";
  if (!ID_RE.test(setId)) return { ok: false, error: "definitions.setId required (no whitespace, <= 128 chars)" };
  const title = shortString(body.title);
  if (title === null) return { ok: false, error: "definitions.title required" };
  if (!isIsoTimestamp(body.publishedAt)) {
    return { ok: false, error: "definitions.publishedAt must be an ISO timestamp string" };
  }
  let createdAt: string | null = null;
  if (body.createdAt !== undefined && body.createdAt !== null) {
    if (!isIsoTimestamp(body.createdAt)) {
      return { ok: false, error: "definitions.createdAt must be an ISO timestamp string or null" };
    }
    createdAt = body.createdAt;
  }
  if (!Array.isArray(body.items) || body.items.length > MAX_ITEMS) {
    return { ok: false, error: `definitions.items must be an array of at most ${MAX_ITEMS} items` };
  }
  const items: DefinitionItem[] = [];
  for (const rawItem of body.items) {
    if (!rawItem || typeof rawItem !== "object" || Array.isArray(rawItem)) {
      return { ok: false, error: "definitions.items contains a malformed item or question" };
    }
    const item = rawItem as Record<string, unknown>;
    const ledgerId = shortString(item.ledgerId);
    const itemTitle = shortString(item.title);
    if (ledgerId === null || itemTitle === null) {
      return { ok: false, error: "definitions.items contains a malformed item or question" };
    }
    const links = item.links === undefined ? [] : stringList(item.links, 50);
    if (links === null) return { ok: false, error: "definitions.items contains a malformed item or question" };
    if (!Array.isArray(item.questions) || item.questions.length > MAX_QUESTIONS_PER_ITEM) {
      return { ok: false, error: "definitions.items contains a malformed item or question" };
    }
    const questions: DefinitionQuestion[] = [];
    for (const rawQuestion of item.questions) {
      const question = sanitizeQuestion(rawQuestion);
      if (question === null) return { ok: false, error: "definitions.items contains a malformed item or question" };
      questions.push(question);
    }
    items.push({
      ledgerId,
      title: itemTitle,
      group: typeof item.group === "string" ? item.group : "",
      links,
      questions,
    });
  }
  const doc: SetDefinitions = { setId, title, createdAt, publishedAt: body.publishedAt, items };
  if (JSON.stringify(doc).length > MAX_DEFINITIONS_BYTES) {
    return { ok: false, error: `definitions document exceeds ${MAX_DEFINITIONS_BYTES} bytes` };
  }
  return { ok: true, value: doc };
}

function sanitizeQuestion(raw: unknown): DefinitionQuestion | null {
  if (!raw || typeof raw !== "object" || Array.isArray(raw)) return null;
  const q = raw as Record<string, unknown>;
  const qid = typeof q.qid === "string" ? q.qid.trim() : "";
  if (!ID_RE.test(qid)) return null;
  const question = shortString(q.question);
  if (question === null) return null;
  if (!Array.isArray(q.options) || q.options.length > MAX_OPTIONS_PER_QUESTION) return null;
  const options: DefinitionOption[] = [];
  for (const rawOption of q.options) {
    if (!rawOption || typeof rawOption !== "object" || Array.isArray(rawOption)) return null;
    const o = rawOption as Record<string, unknown>;
    const id = shortString(o.id);
    const label = shortString(o.label);
    if (id === null || label === null) return null;
    const option: DefinitionOption = { id, label };
    if (o.tags !== undefined) {
      const tags = stringList(o.tags, 20);
      if (tags === null) return null;
      option.tags = tags;
    }
    if (o.combinationOf !== undefined) {
      const combinationOf = stringList(o.combinationOf, 20);
      if (combinationOf === null) return null;
      option.combinationOf = combinationOf;
    }
    options.push(option);
  }
  const out: DefinitionQuestion = { qid, question, options };
  const context = shortString(q.context);
  if (context !== null) out.context = context;
  const description = shortString(q.description);
  if (description !== null) out.description = description;
  if (q.tags !== undefined) {
    const tags = stringList(q.tags, 20);
    if (tags === null) return null;
    out.tags = tags;
  }
  if (q.mode !== undefined) {
    if (q.mode !== "single" && q.mode !== "multi") return null;
    out.mode = q.mode;
  }
  if (q.recommendedOptionIds !== undefined) {
    const ids = stringList(q.recommendedOptionIds, MAX_OPTIONS_PER_QUESTION);
    if (ids === null) return null;
    out.recommendedOptionIds = ids;
  }
  if (q.resolution !== undefined) {
    const r = q.resolution as Record<string, unknown> | null;
    if (!r || typeof r !== "object" || Array.isArray(r)) return null;
    if (!(RESOLUTION_KINDS as readonly string[]).includes(r.kind as string)) return null;
    if (!isIsoTimestamp(r.at)) return null;
    const resolution: DefinitionResolution = { kind: r.kind as DefinitionResolution["kind"], at: r.at };
    const optionId = shortString(r.optionId);
    if (optionId !== null) resolution.optionId = optionId;
    const optionLabel = shortString(r.optionLabel);
    if (optionLabel !== null) resolution.optionLabel = optionLabel;
    if (r.optionIds !== undefined) {
      const ids = stringList(r.optionIds, MAX_OPTIONS_PER_QUESTION);
      if (ids === null) return null;
      resolution.optionIds = ids;
    }
    if (r.optionLabels !== undefined) {
      const labels = stringList(r.optionLabels, MAX_OPTIONS_PER_QUESTION);
      if (labels === null) return null;
      resolution.optionLabels = labels;
    }
    const lean = shortString(r.lean);
    if (lean !== null) resolution.lean = lean;
    out.resolution = resolution;
  }
  return out;
}

type FetchFn = (url: string, init?: RequestInit) => Promise<Response>;

/** The Worker's base URL from its webhook URL: the sync is
 * configured with the /events endpoint (DECISION_EVENTS_WEBHOOK_URL);
 * the definitions routes live beside it on the same Worker. */
export function workerBaseFromWebhookUrl(webhookUrl: string): string {
  return webhookUrl.replace(/\/(events|webhook)\/?$/, "").replace(/\/+$/, "");
}

export interface PushDefinitionsResult {
  setId: string;
  unchanged: boolean;
  questions: number;
}

/** PUT one set's definitions document to the Worker. Throws on any
 * failure — the caller (the sync) reports it per set and fails the
 * run, because a definitions push that silently did not happen
 * leaves the edge showing a set without its questions. */
export async function pushSetDefinitions(
  webhookUrl: string,
  secret: string,
  definitions: SetDefinitions,
  fetchFn: FetchFn = fetch,
): Promise<PushDefinitionsResult> {
  if (!webhookUrl || !secret) throw new Error("webhook url/secret unset");
  const base = workerBaseFromWebhookUrl(webhookUrl);
  const res = await fetchFn(`${base}/sets/${encodeURIComponent(definitions.setId)}/definitions`, {
    method: "PUT",
    headers: { Authorization: `Bearer ${secret}`, "Content-Type": "application/json" },
    body: JSON.stringify(definitions),
    signal: AbortSignal.timeout(30_000),
  });
  if (!res.ok) {
    const detail = (await res.text().catch(() => "")).slice(0, 200);
    throw new Error(`definitions push failed: HTTP ${res.status}${detail ? ` ${detail}` : ""}`);
  }
  const out = (await res.json().catch(() => null)) as { unchanged?: unknown; questions?: unknown } | null;
  if (!out || typeof out.unchanged !== "boolean" || typeof out.questions !== "number") {
    throw new Error("definitions push failed: malformed response");
  }
  return { setId: definitions.setId, unchanged: out.unchanged, questions: out.questions };
}
