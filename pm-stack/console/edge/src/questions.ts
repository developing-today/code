// Questions discovery at the edge (#13491, slices 2–4): the decision
// sets' activity and their questions, read from the decision-events
// Worker itself.
//
// Decision sets live with the aggregator on the laptop, and their
// events already go to the decision-events Worker. That Worker
// enumerates what it holds (GET /sets, landed by PR #14616), says
// each set's fanned-out state (GET /sets/<setId>/state), and —
// since the definitions slice — stores each set's question
// definitions (GET /sets/<setId>/definitions), which the aggregator
// publishes on the same sync that ships the set's events. Reading
// all three here means the Questions screen can show which sets
// exist, what they ask, and what has been answered while the
// laptop is away — no machine report is in this path.
//
// Recording an answer lives here too now: submitQuestionAnswers
// posts a submission batch to the Worker's own answers endpoint
// (POST /sets/<setId>/answers), which judges it against the stored
// definitions and records the ruling in the set's definitions and
// event log — no laptop in that path either. A set the aggregator
// has not published definitions for (it predates the publisher, or
// its sync has not run) reads as activity only, exactly as slice 2
// left it, and cannot be answered at the edge: without the
// questions there is nothing to judge an answer against, and the
// discovery's note says so for that case.

/** Where the decision-events Worker is, and the shared secret it
 * takes: the same secret it accepts on its reads (a Bearer token, or
 * the X-Webhook-Secret header). The value is never logged or returned. */
export interface DecisionEventsSource {
  url: string;
  secret: string;
  /** The `decision-events` service binding's fetch, where the Worker is
   * reached by binding rather than over the internet (the url is then
   * only the binding's nominal origin). */
  fetch?: FetchLike;
}

/** One set as the Worker's enumeration names it: its activity, newest
 * first in the list the Worker returns. */
export interface QuestionSetListed {
  setId: string;
  events: number;
  firstTs: string | null;
  lastTs: string | null;
  lastEventId: string | null;
  lastType: string | null;
}

/** One set's state as its Durable Object and D1 together say it:
 * how many events were fanned out, the latest of them, and how many
 * events D1 holds for the set. */
export interface QuestionSetState {
  fannedOut: number | null;
  lastEventId: string | null;
  lastType: string | null;
  lastTs: string | null;
  updatedAt: string | null;
  subscribers: number | null;
  d1Events: number | null;
}

/** One option of a question, as the Worker stores it. */
export interface DefinitionOption {
  id: string;
  label: string;
  tags?: string[];
  combinationOf?: string[];
}

/** A question's ruling as the definitions carry it: the kind and
 * the chosen options' labels — never the owner's free text, which
 * the publisher does not send. Absent means the question is open. */
export interface DefinitionResolution {
  kind: "answered" | "deferred" | "request-info";
  optionId?: string;
  optionLabel?: string;
  optionIds?: string[];
  optionLabels?: string[];
  lean?: string;
  at: string;
}

/** One question as the Worker stores it: its text, its options,
 * and its ruling when it has one. */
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

/** One item of a set's definitions: the ledger item its questions
 * belong to. */
export interface DefinitionItem {
  ledgerId: string;
  title: string;
  group: string;
  links: string[];
  questions: DefinitionQuestion[];
}

/** One set's definitions document, as published by the aggregator
 * and stored by the Worker (which adds `storedAt` on read). */
export interface SetDefinitions {
  setId: string;
  title: string;
  createdAt: string | null;
  publishedAt: string;
  storedAt: string | null;
  items: DefinitionItem[];
}

/** One discovered set: the enumeration's row, with its state read
 * back (or the reason it could not be read) and its definitions
 * when the Worker holds them. `definitions` is null both when the
 * aggregator has not published this set and when the read failed;
 * `definitionsError` distinguishes the failure. */
export interface QuestionSetDiscovery {
  setId: string;
  events: number;
  firstTs: string | null;
  lastTs: string | null;
  lastEventId: string | null;
  lastType: string | null;
  state: QuestionSetState | null;
  stateError?: string;
  definitions: SetDefinitions | null;
  definitionsError?: string;
}

/** The Questions discovery section the edge reads itself: the sets
 * the Worker holds, in the order it named them (newest activity
 * first), each with its state and, when published, its questions.
 * `definitions` says where the questions come from: "worker" when
 * at least one set's definitions were read from the Worker here,
 * "unavailable" when none were (the section is then activity only,
 * as slice 2 left it). Where definitions were read, an answer is
 * recorded by the Worker itself; where none were, the questions
 * (and so answering them) still need the laptop, and the note says
 * which case this is. */
export interface QuestionsDiscovery {
  source: "decision-events";
  laptopRequired: false;
  definitions: "worker" | "unavailable";
  note: string;
  sets: QuestionSetDiscovery[];
}

export const QUESTIONS_DISCOVERY_NOTE =
  "These are the decision sets the decision-events Worker holds, read by Cloudflare itself: " +
  "a set's questions and answering them still need the laptop, whose report brings them when it is back.";

export const QUESTIONS_DISCOVERY_NOTE_WITH_DEFINITIONS =
  "These are the decision sets the decision-events Worker holds, read by Cloudflare itself, " +
  "with their questions as the laptop last published them: an answer is recorded by the Worker " +
  "itself, in the set's definitions and event log, with no laptop in the path.";

const str = (value: unknown): string | null => (typeof value === "string" && value !== "" ? value : null);
const num = (value: unknown): number | null => (typeof value === "number" && Number.isFinite(value) ? value : null);

/** A set row as the Worker lists it, or null when what came back is
 * not one: a row that cannot be read is left out rather than shown
 * half-made, and a list that is not a list fails the whole read. */
function listedSet(raw: unknown): QuestionSetListed | null {
  const row = raw as Record<string, unknown> | null;
  if (!row || typeof row !== "object") return null;
  if (typeof row.setId !== "string" || row.setId === "") return null;
  const events = num(row.events);
  if (events === null) return null;
  return {
    setId: row.setId,
    events,
    firstTs: str(row.firstTs),
    lastTs: str(row.lastTs),
    lastEventId: str(row.lastEventId),
    lastType: str(row.lastType),
  };
}

/** A set's state as the Worker answers GET /sets/<setId>/state: the
 * Durable Object's own state under `object`, merged there with D1's
 * count as `d1Events`. Anything missing reads as null, never as 0. */
function setState(raw: unknown): QuestionSetState {
  const body = (raw ?? {}) as Record<string, unknown>;
  const object = (body.object ?? {}) as Record<string, unknown>;
  return {
    fannedOut: num(object.fannedOut),
    lastEventId: str(object.lastEventId),
    lastType: str(object.lastType),
    lastTs: str(object.lastTs),
    updatedAt: str(object.updatedAt),
    subscribers: num(object.subscribers),
    d1Events: num(body.d1Events),
  };
}

const strList = (value: unknown): string[] | null => {
  if (!Array.isArray(value)) return null;
  const out: string[] = [];
  for (const entry of value) {
    if (typeof entry !== "string") return null;
    out.push(entry);
  }
  return out;
};

/** A set's definitions as the Worker answers GET
 * /sets/<setId>/definitions, or null when what came back is not a
 * definitions document for this set: the Worker sanitizes on
 * publish, so anything unreadable here means the store and this
 * reader disagree — the set is shown without its questions rather
 * than with half-read ones. Known fields only, as published. */
function definitionsDoc(raw: unknown, setId: string): SetDefinitions | null {
  const body = raw as Record<string, unknown> | null;
  if (!body || typeof body !== "object") return null;
  if (body.setId !== setId) return null;
  const title = str(body.title);
  const publishedAt = str(body.publishedAt);
  if (title === null || publishedAt === null) return null;
  if (!Array.isArray(body.items)) return null;
  const items: DefinitionItem[] = [];
  for (const rawItem of body.items) {
    const item = rawItem as Record<string, unknown> | null;
    if (!item || typeof item !== "object") return null;
    const ledgerId = str(item.ledgerId);
    const itemTitle = str(item.title);
    if (ledgerId === null || itemTitle === null) return null;
    const links = item.links === undefined ? [] : strList(item.links);
    if (links === null) return null;
    if (!Array.isArray(item.questions)) return null;
    const questions: DefinitionQuestion[] = [];
    for (const rawQuestion of item.questions) {
      const q = rawQuestion as Record<string, unknown> | null;
      if (!q || typeof q !== "object") return null;
      if (typeof q.qid !== "string" || q.qid === "") return null;
      const questionText = str(q.question);
      if (questionText === null) return null;
      if (!Array.isArray(q.options)) return null;
      const options: DefinitionOption[] = [];
      for (const rawOption of q.options) {
        const o = rawOption as Record<string, unknown> | null;
        if (!o || typeof o !== "object") return null;
        if (typeof o.id !== "string" || typeof o.label !== "string") return null;
        const option: DefinitionOption = { id: o.id, label: o.label };
        const tags = o.tags === undefined ? null : strList(o.tags);
        if (tags !== null) option.tags = tags;
        const combinationOf = o.combinationOf === undefined ? null : strList(o.combinationOf);
        if (combinationOf !== null) option.combinationOf = combinationOf;
        options.push(option);
      }
      const question: DefinitionQuestion = { qid: q.qid, question: questionText, options };
      const context = str(q.context);
      if (context !== null) question.context = context;
      const description = str(q.description);
      if (description !== null) question.description = description;
      const qTags = q.tags === undefined ? null : strList(q.tags);
      if (qTags !== null) question.tags = qTags;
      if (q.mode === "single" || q.mode === "multi") question.mode = q.mode;
      const recommended = q.recommendedOptionIds === undefined ? null : strList(q.recommendedOptionIds);
      if (recommended !== null) question.recommendedOptionIds = recommended;
      const resolution = definitionResolution(q.resolution);
      if (resolution !== null) question.resolution = resolution;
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
  return {
    setId,
    title,
    createdAt: str(body.createdAt),
    publishedAt,
    storedAt: str(body.storedAt),
    items,
  };
}

function definitionResolution(raw: unknown): DefinitionResolution | null {
  const r = raw as Record<string, unknown> | null;
  if (!r || typeof r !== "object") return null;
  if (r.kind !== "answered" && r.kind !== "deferred" && r.kind !== "request-info") return null;
  const at = str(r.at);
  if (at === null) return null;
  const out: DefinitionResolution = { kind: r.kind, at };
  const optionId = str(r.optionId);
  if (optionId !== null) out.optionId = optionId;
  const optionLabel = str(r.optionLabel);
  if (optionLabel !== null) out.optionLabel = optionLabel;
  const optionIds = r.optionIds === undefined ? null : strList(r.optionIds);
  if (optionIds !== null) out.optionIds = optionIds;
  const optionLabels = r.optionLabels === undefined ? null : strList(r.optionLabels);
  if (optionLabels !== null) out.optionLabels = optionLabels;
  const lean = str(r.lean);
  if (lean !== null) out.lean = lean;
  return out;
}

type FetchLike = (
  url: string,
  init?: { method?: string; headers?: Record<string, string>; body?: string },
) => Promise<{
  ok: boolean;
  status: number;
  json: () => Promise<unknown>;
}>;

/** One answer for one question, in the shape the Worker's answers
 * endpoint (and the laptop's submit endpoint) accepts: the
 * ruling's kind, the chosen option(s), and the owner's own words
 * where the kind carries them. */
export interface AnswerSubmission {
  ledgerId: string;
  qid: string;
  kind: "answered" | "deferred" | "request-info";
  optionId?: string;
  optionIds?: string[];
  freeText?: string;
  customAnswer?: string;
  lean?: "none" | "skeptical" | "approve";
  note?: string;
  comment?: string;
}

/** How the Worker judged one submission: applied, or the reason
 * it was not (unknown-question, already-resolved, bad-option,
 * too-many-options, empty-answer, bad-lean). */
export interface AnswerOutcome {
  qid: string;
  applied: boolean;
  reason?: string;
}

/** The Worker's answer to a submission batch: every submission's
 * outcome, how many applied, and the ids of the events recorded
 * for the applied ones, in submission order. */
export interface AnswerSubmitResult {
  setId: string;
  outcomes: AnswerOutcome[];
  applied: number;
  eventIds: string[];
}

function answerOutcome(raw: unknown): AnswerOutcome | null {
  const o = raw as Record<string, unknown> | null;
  if (!o || typeof o !== "object") return null;
  if (typeof o.qid !== "string" || o.qid === "") return null;
  if (typeof o.applied !== "boolean") return null;
  const out: AnswerOutcome = { qid: o.qid, applied: o.applied };
  const reason = str(o.reason);
  if (reason !== null) out.reason = reason;
  return out;
}

/** Record a batch of answers for one set at the edge: POST the
 * submissions to the decision-events Worker's answers endpoint,
 * which judges them against the set's stored definitions and
 * records each ruling that applies — in the definitions, so the
 * next discovery read shows the question as ruled, and as an event
 * in the set's log, where the laptop reads it back when it
 * returns. No machine is in this path. A failed POST (the Worker
 * unreachable, or answering 401/404/400) throws, and the caller
 * keeps the answers it gathered: nothing was recorded. A set the
 * Worker holds no definitions for answers 404 — it cannot be
 * answered at the edge until the aggregator publishes it. */
export async function submitQuestionAnswers(
  source: DecisionEventsSource,
  setId: string,
  submissions: AnswerSubmission[],
  fetchImpl: FetchLike,
): Promise<AnswerSubmitResult> {
  const base = source.url.replace(/\/+$/, "");
  const res = await fetchImpl(`${base}/sets/${encodeURIComponent(setId)}/answers`, {
    method: "POST",
    headers: { Authorization: `Bearer ${source.secret}`, "Content-Type": "application/json" },
    body: JSON.stringify({ submissions }),
  });
  if (!res.ok) {
    throw new Error(`the decision-events Worker answered ${res.status} when asked to record answers for this set`);
  }
  const body = (await res.json().catch(() => null)) as Record<string, unknown> | null;
  if (!body || !Array.isArray(body.outcomes)) {
    throw new Error("the decision-events Worker did not answer with the outcomes of the answers it was given");
  }
  const outcomes = body.outcomes.map(answerOutcome).filter((o): o is AnswerOutcome => o !== null);
  const eventIds = Array.isArray(body.eventIds)
    ? body.eventIds.filter((id): id is string => typeof id === "string")
    : [];
  return {
    setId,
    outcomes,
    applied:
      typeof body.applied === "number" && Number.isFinite(body.applied)
        ? body.applied
        : outcomes.filter((o) => o.applied).length,
    eventIds,
  };
}

/** Read the Questions discovery from the decision-events Worker:
 * list the sets it holds, then read each set's state and its
 * definitions. The list is the read that matters — if it fails, the
 * whole read fails and the caller keeps its last good copy. One
 * set's state or definitions failing leaves that set listed, with
 * the reason beside it: discovery does not hide a set because one
 * of its reads could not be made. A set with no definitions stored
 * (404) is not a failure — the aggregator has not published it —
 * and reads as activity only. */
/** Where the edge reads questions from: the decision-events Worker's
 * address where one is given, else its service binding (#13503: the
 * console binds to decision-events as a service, as the decision pages
 * do); neither without the shared secret. */
export function decisionEventsSource(env: {
  DECISION_EVENTS?: { fetch(request: Request): Promise<Response> };
  DECISION_EVENTS_URL?: string;
  DECISION_EVENTS_SECRET?: string;
}): DecisionEventsSource | undefined {
  if (!env.DECISION_EVENTS_SECRET) return undefined;
  if (env.DECISION_EVENTS_URL) return { url: env.DECISION_EVENTS_URL, secret: env.DECISION_EVENTS_SECRET };
  const binding = env.DECISION_EVENTS;
  if (!binding) return undefined;
  return {
    url: "https://decision-events.internal",
    secret: env.DECISION_EVENTS_SECRET,
    fetch: ((url: string, init?: RequestInit) => binding.fetch(new Request(url, init))) as unknown as FetchLike,
  };
}

export async function readQuestionSets(
  source: DecisionEventsSource,
  fetchImpl: FetchLike,
): Promise<QuestionsDiscovery> {
  const base = source.url.replace(/\/+$/, "");
  const headers = { Authorization: `Bearer ${source.secret}` };
  const listRes = await fetchImpl(`${base}/sets`, { headers });
  if (!listRes.ok) {
    throw new Error(`the decision-events Worker answered ${listRes.status} when asked for its sets`);
  }
  const listBody = (await listRes.json().catch(() => null)) as { sets?: unknown } | null;
  if (!listBody || !Array.isArray(listBody.sets)) {
    throw new Error("the decision-events Worker did not answer with a list of sets");
  }
  const listed = listBody.sets.map(listedSet).filter((s): s is QuestionSetListed => s !== null);
  const sets: QuestionSetDiscovery[] = [];
  for (const set of listed) {
    const found: QuestionSetDiscovery = { ...set, state: null, definitions: null };
    try {
      const res = await fetchImpl(`${base}/sets/${encodeURIComponent(set.setId)}/state`, { headers });
      if (!res.ok) throw new Error(`the decision-events Worker answered ${res.status} for this set's state`);
      found.state = setState(await res.json().catch(() => null));
    } catch (error) {
      found.stateError = (error as Error).message.slice(0, 200);
    }
    try {
      const res = await fetchImpl(`${base}/sets/${encodeURIComponent(set.setId)}/definitions`, { headers });
      if (res.status === 404) {
        // Not published yet: activity only, no error.
      } else if (!res.ok) {
        throw new Error(`the decision-events Worker answered ${res.status} for this set's definitions`);
      } else {
        const doc = definitionsDoc(await res.json().catch(() => null), set.setId);
        if (doc === null) {
          found.definitionsError = "the decision-events Worker answered with definitions that could not be read";
        } else {
          found.definitions = doc;
        }
      }
    } catch (error) {
      found.definitionsError = (error as Error).message.slice(0, 200);
    }
    sets.push(found);
  }
  const withDefinitions = sets.some((s) => s.definitions !== null);
  return {
    source: "decision-events",
    laptopRequired: false,
    definitions: withDefinitions ? "worker" : "unavailable",
    note: withDefinitions ? QUESTIONS_DISCOVERY_NOTE_WITH_DEFINITIONS : QUESTIONS_DISCOVERY_NOTE,
    sets,
  };
}
