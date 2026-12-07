// Question definitions for a decision set (#13491): the set's items
// and questions — text, context, options, recommendations, and a
// compact resolution summary per question — as a document the
// decision-events Worker stores and the edge reads.
//
// Until this module, definitions lived only in the aggregator's
// decisions file on the laptop: the Worker held a set's events
// (activity) but never its questions, so with the laptop away the
// edge could list sets yet never show what they ask. The aggregator
// publishes this document (PUT /sets/<setId>/definitions) on the same
// outbound sync that ships the set's events; the edge reads it back
// (GET /sets/<setId>/definitions) beside the set's state.
//
// The shape mirrors the aggregator's DecisionSet
// (pm-stack/aggregator/src/decisions.ts) with two deliberate
// omissions, enforced by the sanitizer below rather than by trust:
//   - the set's page `token` (per-set page authority on the laptop)
//     never travels — it is not a known field, so it is dropped;
//   - a resolution's free text (freeText / customAnswer / comment /
//     note — the owner's own words) stays on the laptop; only the
//     ruling's kind and chosen option labels cross, which is what
//     the edge needs to tell an open question from an answered one.
//
// Kept free of Cloudflare runtime types so the contract is
// unit-testable anywhere (bun test); src/index.ts wires it to D1.
// The aggregator's copy (pm-stack/aggregator/src/decision-definitions.ts)
// is deliberately independent and must be kept in step by the tests
// on both sides, not by a shared import — the same rule the event
// contract follows.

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

/** One set's definitions as published by the aggregator and stored
 * by the Worker. `publishedAt` is the publisher's clock at publish
 * time; the Worker adds its own `storedAt` when it answers a read. */
export interface SetDefinitions {
  setId: string;
  title: string;
  createdAt: string | null;
  publishedAt: string;
  items: DefinitionItem[];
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

function sanitizeOption(raw: unknown): DefinitionOption | null {
  if (!raw || typeof raw !== "object" || Array.isArray(raw)) return null;
  const o = raw as Record<string, unknown>;
  const id = shortString(o.id);
  const label = shortString(o.label);
  if (id === null || label === null) return null;
  const out: DefinitionOption = { id, label };
  if (o.tags !== undefined) {
    const tags = stringList(o.tags, 20);
    if (tags === null) return null;
    out.tags = tags;
  }
  if (o.combinationOf !== undefined) {
    const combinationOf = stringList(o.combinationOf, 20);
    if (combinationOf === null) return null;
    out.combinationOf = combinationOf;
  }
  return out;
}

function sanitizeResolution(raw: unknown): DefinitionResolution | null | undefined {
  if (raw === undefined) return undefined;
  if (!raw || typeof raw !== "object" || Array.isArray(raw)) return null;
  const r = raw as Record<string, unknown>;
  if (!(RESOLUTION_KINDS as readonly string[]).includes(r.kind as string)) return null;
  if (!isIsoTimestamp(r.at)) return null;
  const out: DefinitionResolution = { kind: r.kind as DefinitionResolution["kind"], at: r.at };
  const optionId = shortString(r.optionId);
  if (optionId !== null) out.optionId = optionId;
  const optionLabel = shortString(r.optionLabel);
  if (optionLabel !== null) out.optionLabel = optionLabel;
  if (r.optionIds !== undefined) {
    const ids = stringList(r.optionIds, MAX_OPTIONS_PER_QUESTION);
    if (ids === null) return null;
    out.optionIds = ids;
  }
  if (r.optionLabels !== undefined) {
    const labels = stringList(r.optionLabels, MAX_OPTIONS_PER_QUESTION);
    if (labels === null) return null;
    out.optionLabels = labels;
  }
  const lean = shortString(r.lean);
  if (lean !== null) out.lean = lean;
  return out;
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
    const option = sanitizeOption(rawOption);
    if (option === null) return null;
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
  const resolution = sanitizeResolution(q.resolution);
  if (resolution === null) return null;
  if (resolution !== undefined) out.resolution = resolution;
  return out;
}

function sanitizeItem(raw: unknown): DefinitionItem | null {
  if (!raw || typeof raw !== "object" || Array.isArray(raw)) return null;
  const item = raw as Record<string, unknown>;
  const ledgerId = shortString(item.ledgerId);
  const title = shortString(item.title);
  if (ledgerId === null || title === null) return null;
  const group = typeof item.group === "string" ? item.group : "";
  const links = item.links === undefined ? [] : stringList(item.links, 50);
  if (links === null) return null;
  if (!Array.isArray(item.questions) || item.questions.length > MAX_QUESTIONS_PER_ITEM) return null;
  const questions: DefinitionQuestion[] = [];
  for (const rawQuestion of item.questions) {
    const question = sanitizeQuestion(rawQuestion);
    if (question === null) return null;
    questions.push(question);
  }
  return { ledgerId, title, group, links, questions };
}

/** Validate a published definitions document and return the clean
 * document — known fields only, so a publisher can never smuggle
 * the set's token (or anything else unlisted) into the store. One
 * malformed item or question fails the whole document: a partial
 * set of questions shown as the set's questions would be worse
 * than none. */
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
    const item = sanitizeItem(rawItem);
    if (item === null) return { ok: false, error: "definitions.items contains a malformed item or question" };
    items.push(item);
  }
  const doc: SetDefinitions = { setId, title, createdAt, publishedAt: body.publishedAt, items };
  if (JSON.stringify(doc).length > MAX_DEFINITIONS_BYTES) {
    return { ok: false, error: `definitions document exceeds ${MAX_DEFINITIONS_BYTES} bytes` };
  }
  return { ok: true, value: doc };
}

/** How many questions a definitions document carries, across items. */
export function countDefinitionQuestions(doc: SetDefinitions): number {
  return doc.items.reduce((n, item) => n + item.questions.length, 0);
}
