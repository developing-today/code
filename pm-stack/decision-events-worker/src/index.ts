// decision-events Worker (#9335 Track B): the Cloudflare half of the
// decision-set event pipeline.
//
//   POST /events  (alias POST /webhook)
//     Authenticated webhook (shared secret, Worker secret
//     WEBHOOK_SECRET — vaulted in Bitwarden by name
//     `cloudflare.decision-events.webhook-secret`, installed as a
//     Worker secret outside the release workflow; never in this repo.
//     Accepts a batch of
//     decision-set events ({events: [...]}, a bare array, or one
//     event), stores them in D1 (INSERT OR IGNORE on event_id —
//     redelivery is a no-op), then hands each set's NEW events to that
//     set's Durable Object for per-set fan-out.
//   GET /sets?<limit>
//     Authenticated list of every set the Worker holds events for,
//     newest activity first: per set its event count and its latest
//     event (id, type, ts). The edge reads this to find open
//     questions without a machine (#13491): per-set reads need a
//     setId, and only the store knows which sets exist. Question
//     text itself still lives in the aggregator's decisions file —
//     this lists activity, not definitions.
//   GET /sets/<setId>/events?limit=<n>&after=<cursor>
//     Authenticated read-back of a set's events from D1, in
//     (ts, event_id) order. `after` is the composite cursor the
//     previous page returned as `nextAfter` (<ts>|<eventId>); a bare
//     <ts> is still accepted with its legacy meaning (ts > after).
//     The response's `nextAfter` is the cursor for the following
//     page, or null when the page is empty.
//   PUT /sets/<setId>/definitions
//     Authenticated: publish the set's question definitions (items,
//     questions, options, resolution summaries — never the set's
//     page token; src/definitions.ts is the contract and its
//     sanitizer drops anything unlisted). Stored in D1 as one
//     document per set; re-publishing identical content is a no-op.
//   GET /sets/<setId>/definitions
//     Authenticated read-back of the stored definitions document
//     (plus the Worker's `storedAt`), or 404 when the aggregator
//     has not published this set's definitions. The edge reads
//     this so a set's questions are readable with no machine
//     (#13491).
//   POST /sets/<setId>/answers
//     Authenticated: record a batch of answer submissions
//     ({submissions: [...]}, the laptop submit endpoint's shape)
//     against the set's stored definitions — the answer write path
//     at the edge (#13491). Each submission is judged independently
//     (src/answers.ts mirrors the laptop's rules); an applied ruling
//     joins the stored definitions as the question's resolution
//     summary and is appended to the set's events in D1 and fanned
//     out to its Durable Object, so the laptop reads the answer
//     back from the event log when it returns. 404 when no
//     definitions are stored for the set: without the questions
//     there is nothing to judge an answer against.
//   GET /sets/<setId>/state
//     Authenticated: the set's Durable Object state (events fanned
//     out, last event, live subscriber count) merged with D1's count.
//   GET /sets/<setId>/stream
//     Authenticated WebSocket upgrade, routed to the set's Durable
//     Object: subscribers receive every new event for that set as it
//     lands ({type:"decision-events", setId, events:[...]}).
//   GET /health — unauthenticated liveness only.
//
// The Durable Object is keyed by setId (idFromName(setId)): one object
// per decision set coordinates that set's fan-out — it counts the
// events it has broadcast, remembers the latest, and pushes new
// batches to the set's WebSocket subscribers (hibernatable sockets,
// so idle sets cost nothing). D1 stays the durable store; the object
// holds coordination state only.
import {
  encodeEventsCursor,
  groupBySet,
  isAuthorized,
  parseEventBatch,
  parseEventsCursor,
  type DecisionSetEvent,
} from "./events.ts";
import { countDefinitionQuestions, validateSetDefinitions, type SetDefinitions } from "./definitions.ts";
import { applyAnswerSubmissions, parseAnswerSubmissions } from "./answers.ts";

export interface Env {
  DB: D1Database;
  SET_EVENTS: DurableObjectNamespace;
  VERSION?: string;
  WEBHOOK_SECRET?: string;
}

interface SetState {
  setId: string;
  fannedOut: number;
  lastEventId: string | null;
  lastType: string | null;
  lastTs: string | null;
  updatedAt: string | null;
}

const emptyState = (setId: string): SetState => ({
  setId,
  fannedOut: 0,
  lastEventId: null,
  lastType: null,
  lastTs: null,
  updatedAt: null,
});

// Seen-event storage (#14865): one key per event id (`seen/<eventId>`,
// value = fan-out sequence number). The previous shape kept every seen
// id in a single "seenEventIds" array and rewrote the whole array — up
// to SEEN_CAP ids — on every batch that carried even one new event:
// O(cap) write volume per event. Per-id keys make an ingest write
// O(new events); the cap is enforced by deleting only the overflow
// entries, oldest sequence first. The fixed-size "state" object is
// O(1) and is still rewritten per batch, as before.
const SEEN_PREFIX = "seen/";
const SEEN_CAP = 1000;
const LEGACY_SEEN_KEY = "seenEventIds";
const seenKey = (eventId: string): string => `${SEEN_PREFIX}${eventId}`;

// GET /sets/<id>/state is polled by the console edge's questions
// discovery (once per set per board load): every poll was one Durable
// Object request plus one D1 count. Measured 2027-01-02 this worker
// was the top DO consumer (~1.2-1.7k DO req/hour, DO pace 114%+).
// A short per-isolate cache coalesces poll bursts; 15s staleness on a
// coordination-state readout is immaterial (events themselves are
// read from D1 / pushed over the stream, never from this cache).
const STATE_CACHE_TTL_MS = 15_000;
const stateCache = new Map<string, { at: number; body: unknown }>();

export class DecisionSetEvents {
  private state: DurableObjectState;
  private setId = "";

  constructor(state: DurableObjectState) {
    this.state = state;
    // A subscriber's keepalive "ping" is answered by the platform
    // itself, without waking this object or counting a Durable
    // Object request (metric census D, #37353; the PmEdge precedent).
    // webSocketMessage still answers non-exact pings as a fallback.
    if (typeof state.setWebSocketAutoResponse === "function" && typeof WebSocketRequestResponsePair === "function") {
      state.setWebSocketAutoResponse(
        new WebSocketRequestResponsePair("ping", JSON.stringify({ type: "pong" })),
      );
    }
  }

  private async loadState(): Promise<SetState> {
    const stored = await this.state.storage.get<SetState>("state");
    if (stored) {
      this.setId = stored.setId;
      return stored;
    }
    return emptyState(this.setId);
  }

  async fetch(request: Request): Promise<Response> {
    const url = new URL(request.url);
    if (url.pathname === "/subscribe" && request.headers.get("Upgrade") === "websocket") {
      const pair = new WebSocketPair();
      const [client, server] = Object.values(pair) as [WebSocket, WebSocket];
      this.state.acceptWebSocket(server);
      const state = await this.loadState();
      server.send(JSON.stringify({ type: "decision-set-state", ...state }));
      return new Response(null, { status: 101, webSocket: client });
    }
    if (url.pathname === "/ingest" && request.method === "POST") {
      const body = (await request.json().catch(() => null)) as { setId?: string; events?: DecisionSetEvent[] } | null;
      if (!body || typeof body.setId !== "string" || !Array.isArray(body.events)) {
        return Response.json({ error: "expected {setId, events}" }, { status: 400 });
      }
      this.setId = body.setId;
      const state = await this.loadState();
      state.setId = body.setId;
      // Dedup lookup: one storage read of just this batch's per-id keys,
      // plus the legacy whole-array key until it is migrated below.
      const batchKeys = body.events.map((e) => seenKey(e.eventId));
      const stored = await this.state.storage.get<number>(batchKeys);
      const legacySeen = (await this.state.storage.get<string[]>(LEGACY_SEEN_KEY)) ?? null;
      const seen = new Set<string>(legacySeen ?? []);
      const newEvents: DecisionSetEvent[] = [];
      const newEntries: Record<string, number> = {};
      for (const e of body.events) {
        if (seen.has(e.eventId) || stored.has(seenKey(e.eventId))) continue;
        seen.add(e.eventId);
        newEvents.push(e);
        state.fannedOut += 1;
        newEntries[seenKey(e.eventId)] = state.fannedOut;
        state.lastEventId = e.eventId;
        state.lastType = e.type;
        state.lastTs = e.ts;
      }
      let delivered = 0;
      if (newEvents.length > 0) {
        state.updatedAt = new Date().toISOString();
        if (legacySeen !== null) {
          // One-time migration off the legacy array: its ids are the most
          // recent arrivals, so their sequences sit immediately below the
          // ids fanned out before this batch. After this put the legacy
          // key is deleted and never written again.
          const base = state.fannedOut - newEvents.length - legacySeen.length;
          legacySeen.forEach((id, i) => {
            const key = seenKey(id);
            if (!(key in newEntries)) newEntries[key] = base + i + 1;
          });
          await this.state.storage.delete(LEGACY_SEEN_KEY);
        }
        // One put carrying only this batch's new ids (plus, on the
        // migration batch, the legacy ids) — never the whole seen set.
        await this.state.storage.put(newEntries);
        if (state.fannedOut > SEEN_CAP) {
          // Enforce the cap by deleting only the overflow, oldest first.
          const all = await this.state.storage.list<number>({ prefix: SEEN_PREFIX });
          const excess = all.size - SEEN_CAP;
          if (excess > 0) {
            const oldest = [...all.entries()].sort((a, b) => a[1] - b[1]).slice(0, excess);
            await this.state.storage.delete(oldest.map(([key]) => key));
          }
        }
        await this.state.storage.put("state", state);
        const message = JSON.stringify({ type: "decision-events", setId: body.setId, events: newEvents });
        for (const ws of this.state.getWebSockets()) {
          try {
            ws.send(message);
            delivered += 1;
          } catch {
            // A dead socket drops out of getWebSockets on its own.
          }
        }
      }
      return Response.json({
        ...state,
        subscribers: this.state.getWebSockets().length,
        delivered,
        deduplicated: body.events.length - newEvents.length,
      });
    }
    if (url.pathname === "/state") {
      const state = await this.loadState();
      return Response.json({ ...state, subscribers: this.state.getWebSockets().length });
    }
    return Response.json({ error: "not found" }, { status: 404 });
  }

  async webSocketMessage(ws: WebSocket, message: string | ArrayBuffer): Promise<void> {
    if (typeof message === "string" && message.trim() === "ping") {
      ws.send(JSON.stringify({ type: "pong", at: new Date().toISOString() }));
      return;
    }
    if (typeof message === "string" && message.trim() === "state") {
      const state = await this.loadState();
      ws.send(JSON.stringify({ type: "decision-set-state", ...state }));
    }
  }

  async webSocketClose(ws: WebSocket): Promise<void> {
    try {
      ws.close();
    } catch {
      // Already closed.
    }
  }
}

function jsonError(status: number, error: string): Response {
  return Response.json({ error }, { status });
}

async function handlePostEvents(request: Request, env: Env): Promise<Response> {
  if (!env.WEBHOOK_SECRET) return jsonError(503, "webhook secret not configured");
  if (!isAuthorized(request.headers, env.WEBHOOK_SECRET)) return jsonError(401, "unauthorized");
  const body: unknown = await request.json().catch(() => null);
  if (body === null) return jsonError(400, "body must be JSON");
  const parsed = parseEventBatch(body);
  if (!parsed.ok) return jsonError(400, parsed.error);
  const { events, errors } = parsed.value;
  if (events.length === 0) {
    return Response.json({ accepted: 0, inserted: 0, duplicates: 0, errors });
  }

  // Store first (D1, idempotent), then fan out to each set's Durable Object.
  // Fan out all valid events (not just insertedEvents) because DO /ingest
  // deduplicates by eventId; if DO ingest failed on an earlier attempt, a retry
  // will report 0 D1 changes but still needs to reach the DO.
  const statements = events.map((e) =>
    env.DB.prepare(
      "INSERT OR IGNORE INTO decision_set_events (event_id, set_id, question_ref, type, payload, ts) VALUES (?, ?, ?, ?, ?, ?)",
    ).bind(e.eventId, e.setId, e.questionRef, e.type, JSON.stringify(e.payload), e.ts),
  );
  const results = await env.DB.batch(statements);
  let inserted = 0;
  results.forEach((r) => {
    inserted += r.meta?.changes ?? 0;
  });

  const fanout: Record<string, unknown> = {};
  let fanoutFailed = false;
  for (const [setId, setEvents] of groupBySet(events)) {
    const stub = env.SET_EVENTS.get(env.SET_EVENTS.idFromName(setId));
    try {
      const res = await stub.fetch("https://do/ingest", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ setId, events: setEvents }),
      });
      if (!res.ok) {
        fanoutFailed = true;
        fanout[setId] = { error: `do ingest HTTP ${res.status}` };
      } else {
        fanout[setId] = await res.json().catch(() => null);
      }
    } catch (err) {
      fanoutFailed = true;
      fanout[setId] = { error: err instanceof Error ? err.message : String(err) };
    }
  }

  return Response.json(
    {
      accepted: events.length,
      inserted,
      duplicates: events.length - inserted,
      errors,
      fanout,
    },
    { status: fanoutFailed ? 502 : 200 },
  );
}

async function handleListSets(url: URL, env: Env): Promise<Response> {
  const limitRaw = Number(url.searchParams.get("limit") ?? "200");
  const limit = Number.isFinite(limitRaw) ? Math.min(Math.max(Math.trunc(limitRaw), 1), 1000) : 200;
  const { results } = await env.DB.prepare(
    `WITH ranked AS (
      SELECT set_id, COUNT(*) OVER (PARTITION BY set_id) AS n,
        MIN(ts) OVER (PARTITION BY set_id) AS first_ts,
        ts AS last_ts, event_id AS last_event_id, type AS last_type,
        ROW_NUMBER() OVER (PARTITION BY set_id ORDER BY ts DESC, event_id DESC) AS row_num
      FROM decision_set_events
    )
    SELECT set_id, n, first_ts, last_ts, last_event_id, last_type
    FROM ranked WHERE row_num = 1
    ORDER BY last_ts DESC, set_id ASC LIMIT ?`,
  )
    .bind(limit)
    .all<Record<string, unknown>>();
  const sets = (results ?? []).map((row) => ({
    setId: row.set_id,
    events: row.n,
    firstTs: row.first_ts,
    lastTs: row.last_ts,
    lastEventId: row.last_event_id,
    lastType: row.last_type,
  }));
  return Response.json({ count: sets.length, sets });
}

async function handleGetEvents(url: URL, env: Env, setId: string): Promise<Response> {
  const limitRaw = Number(url.searchParams.get("limit") ?? "200");
  const limit = Number.isFinite(limitRaw) ? Math.min(Math.max(Math.trunc(limitRaw), 1), 1000) : 200;
  const afterRaw = url.searchParams.get("after");
  const select = "SELECT event_id, set_id, question_ref, type, payload, ts FROM decision_set_events WHERE set_id = ?";
  let query = `${select} ORDER BY ts, event_id LIMIT ?`;
  let bound = env.DB.prepare(query).bind(setId, limit);
  if (afterRaw) {
    const parsed = parseEventsCursor(afterRaw);
    if (!parsed.ok) return jsonError(400, parsed.error);
    const { ts, eventId } = parsed.value;
    if (eventId !== null) {
      // Composite cursor (#9614): resume strictly after the (ts,
      // event_id) pair, so events sharing the page-boundary ts are
      // not skipped.
      query = `${select} AND (ts > ? OR (ts = ? AND event_id > ?)) ORDER BY ts, event_id LIMIT ?`;
      bound = env.DB.prepare(query).bind(setId, ts, ts, eventId, limit);
    } else {
      // Legacy bare-ts cursor: original meaning, ts strictly after.
      query = `${select} AND ts > ? ORDER BY ts, event_id LIMIT ?`;
      bound = env.DB.prepare(query).bind(setId, ts, limit);
    }
  }
  const { results } = await bound.all<Record<string, unknown>>();
  const events = (results ?? []).map((row) => ({
    eventId: row.event_id,
    setId: row.set_id,
    questionRef: row.question_ref,
    type: row.type,
    payload: typeof row.payload === "string" ? JSON.parse(row.payload) : row.payload,
    ts: row.ts,
  }));
  const last = events[events.length - 1];
  const nextAfter = last ? encodeEventsCursor({ ts: last.ts as string, eventId: last.eventId as string }) : null;
  return Response.json({ setId, count: events.length, events, nextAfter });
}

async function handlePutDefinitions(request: Request, env: Env, setId: string): Promise<Response> {
  const body: unknown = await request.json().catch(() => null);
  if (body === null) return jsonError(400, "body must be JSON");
  const parsed = validateSetDefinitions(body);
  if (!parsed.ok) return jsonError(400, parsed.error);
  if (parsed.value.setId !== setId) return jsonError(400, "definitions.setId must match the path setId");
  const doc = JSON.stringify(parsed.value);
  const summary = {
    setId,
    publishedAt: parsed.value.publishedAt,
    items: parsed.value.items.length,
    questions: countDefinitionQuestions(parsed.value),
  };
  const existing = await env.DB.prepare("SELECT definitions FROM decision_set_definitions WHERE set_id = ?")
    .bind(setId)
    .first<{ definitions: string }>()
    .catch(() => null);
  if (existing && existing.definitions === doc) {
    // The sync re-publishes every set on every run; identical
    // content is answered, not rewritten, so storedAt stays the
    // moment the content actually changed.
    return Response.json({ ...summary, unchanged: true });
  }
  await env.DB.prepare(
    `INSERT INTO decision_set_definitions (set_id, definitions, stored_at) VALUES (?, ?, ?)
     ON CONFLICT(set_id) DO UPDATE SET definitions = excluded.definitions, stored_at = excluded.stored_at`,
  )
    .bind(setId, doc, new Date().toISOString())
    .run();
  return Response.json({ ...summary, unchanged: false });
}

async function handleGetDefinitions(env: Env, setId: string): Promise<Response> {
  const row = await env.DB.prepare("SELECT definitions, stored_at FROM decision_set_definitions WHERE set_id = ?")
    .bind(setId)
    .first<{ definitions: string; stored_at: string }>()
    .catch(() => null);
  if (!row) return jsonError(404, "no definitions stored for this set");
  const doc = JSON.parse(row.definitions) as Record<string, unknown>;
  return Response.json({ ...doc, storedAt: row.stored_at });
}

async function handlePostAnswers(request: Request, env: Env, setId: string): Promise<Response> {
  const body: unknown = await request.json().catch(() => null);
  if (body === null) return jsonError(400, "body must be JSON");
  const parsed = parseAnswerSubmissions((body as { submissions?: unknown }).submissions);
  if (!parsed.ok) return jsonError(400, parsed.error);
  const row = await env.DB.prepare("SELECT definitions FROM decision_set_definitions WHERE set_id = ?")
    .bind(setId)
    .first<{ definitions: string }>()
    .catch(() => null);
  if (!row) return jsonError(404, "no definitions stored for this set");
  const stored = validateSetDefinitions(JSON.parse(row.definitions) as unknown);
  if (!stored.ok) return jsonError(500, "stored definitions for this set could not be read");
  const now = new Date().toISOString();
  const applied = applyAnswerSubmissions(stored.value as SetDefinitions, parsed.value, now, () => crypto.randomUUID());
  const appliedCount = applied.outcomes.filter((o) => o.applied).length;
  if (applied.events.length === 0) {
    return Response.json({ setId, outcomes: applied.outcomes, applied: 0, eventIds: [] });
  }
  // The judged document must still be a valid definitions document
  // before anything is stored: a ruling summary that broke the
  // contract would poison every later read of this set.
  const judged = validateSetDefinitions(applied.definitions);
  if (!judged.ok) return jsonError(500, "the judged definitions could not be stored");
  // Store the answer events first (D1, idempotent), then the judged
  // definitions, then fan the events out to the set's Durable
  // Object. D1 is the durable store and the object holds
  // coordination state only, so a fan-out failure is reported in
  // the response, not failed as the answer: the answer stands.
  const statements = applied.events.map((e) =>
    env.DB.prepare(
      "INSERT OR IGNORE INTO decision_set_events (event_id, set_id, question_ref, type, payload, ts) VALUES (?, ?, ?, ?, ?, ?)",
    ).bind(e.eventId, e.setId, e.questionRef, e.type, JSON.stringify(e.payload), e.ts),
  );
  await env.DB.batch(statements);
  await env.DB.prepare(
    `INSERT INTO decision_set_definitions (set_id, definitions, stored_at) VALUES (?, ?, ?)
     ON CONFLICT(set_id) DO UPDATE SET definitions = excluded.definitions, stored_at = excluded.stored_at`,
  )
    .bind(setId, JSON.stringify(judged.value), now)
    .run();
  let fanout: unknown = null;
  try {
    const stub = env.SET_EVENTS.get(env.SET_EVENTS.idFromName(setId));
    const res = await stub.fetch("https://do/ingest", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ setId, events: applied.events }),
    });
    fanout = res.ok ? await res.json().catch(() => null) : { error: `do ingest HTTP ${res.status}` };
  } catch (err) {
    fanout = { error: err instanceof Error ? err.message : String(err) };
  }
  return Response.json({
    setId,
    outcomes: applied.outcomes,
    applied: appliedCount,
    eventIds: applied.events.map((e) => e.eventId),
    fanout,
  });
}

export default {
  async fetch(request: Request, env: Env): Promise<Response> {
    const url = new URL(request.url);
    if (url.pathname === "/health") {
      return Response.json({
        ok: true,
        service: "decision-events",
        webhookConfigured: Boolean(env.WEBHOOK_SECRET),
        version: env.VERSION ?? "unknown",
      });
    }
    if ((url.pathname === "/events" || url.pathname === "/webhook") && request.method === "POST") {
      return handlePostEvents(request, env);
    }
    if (url.pathname === "/sets" && request.method === "GET") {
      if (!env.WEBHOOK_SECRET) return jsonError(503, "webhook secret not configured");
      if (!isAuthorized(request.headers, env.WEBHOOK_SECRET)) return jsonError(401, "unauthorized");
      return handleListSets(url, env);
    }
    const definitionsMatch = /^\/sets\/([^/]+)\/definitions$/.exec(url.pathname);
    if (definitionsMatch && (request.method === "GET" || request.method === "PUT")) {
      if (!env.WEBHOOK_SECRET) return jsonError(503, "webhook secret not configured");
      if (!isAuthorized(request.headers, env.WEBHOOK_SECRET)) return jsonError(401, "unauthorized");
      const setId = decodeURIComponent(definitionsMatch[1] as string);
      if (request.method === "PUT") return handlePutDefinitions(request, env, setId);
      return handleGetDefinitions(env, setId);
    }
    const answersMatch = /^\/sets\/([^/]+)\/answers$/.exec(url.pathname);
    if (answersMatch && request.method === "POST") {
      if (!env.WEBHOOK_SECRET) return jsonError(503, "webhook secret not configured");
      if (!isAuthorized(request.headers, env.WEBHOOK_SECRET)) return jsonError(401, "unauthorized");
      const setId = decodeURIComponent(answersMatch[1] as string);
      return handlePostAnswers(request, env, setId);
    }
    const setMatch = /^\/sets\/([^/]+)\/(events|state|stream)$/.exec(url.pathname);
    if (setMatch && request.method === "GET") {
      if (!env.WEBHOOK_SECRET) return jsonError(503, "webhook secret not configured");
      if (!isAuthorized(request.headers, env.WEBHOOK_SECRET)) return jsonError(401, "unauthorized");
      const setId = decodeURIComponent(setMatch[1] as string);
      const kind = setMatch[2] as string;
      if (kind === "events") return handleGetEvents(url, env, setId);
      const stub = env.SET_EVENTS.get(env.SET_EVENTS.idFromName(setId));
      if (kind === "stream") {
        if (request.headers.get("Upgrade") !== "websocket") return jsonError(426, "websocket upgrade required");
        return stub.fetch("https://do/subscribe", { headers: request.headers });
      }
      const cached = stateCache.get(setId);
      if (cached && Date.now() - cached.at < STATE_CACHE_TTL_MS) {
        return Response.json(cached.body);
      }
      const doState = await stub.fetch("https://do/state").then((r) => r.json().catch(() => null));
      const countRow = await env.DB.prepare("SELECT COUNT(*) AS n FROM decision_set_events WHERE set_id = ?")
        .bind(setId)
        .first<{ n: number }>()
        .catch(() => null);
      const body = { setId, d1Events: countRow?.n ?? null, object: doState };
      stateCache.set(setId, { at: Date.now(), body });
      return Response.json(body);
    }
    return jsonError(404, "not found");
  },
};
