// Tenant routes over the bridge log's commit order and its consumer
// groups (#22870, slice 2; design doc/2026-12-23T21-08-00Z_design_
// hosted_journal_fanout_cursors). The UserDO calls this after the
// front door has authenticated the caller as the binding that owns the
// log, so every route reads and moves only that tenant's own cursors
// over events it could already fetch through sync.
//
//   GET  /v1/log                          head and readiness
//   GET  /v1/log/groups                   every group with its lag
//   PUT  /v1/log/groups/{group}           create ({from?}); 201, or 200 if it existed
//   GET  /v1/log/groups/{group}           one group's state
//   POST /v1/log/groups/{group}/poll      {member, max?, lease_ms?}
//   POST /v1/log/groups/{group}/commit    {member, lease_id, to}
//   POST /v1/log/groups/{group}/seek      {offset}
//
// A leased poll returns each entry's offset, kind, author and seq, and
// for an event its id and signed bytes (base64). A fork entry carries
// no bytes: the conflict report already has its proof.

import { bytesToBase64 } from "../../../hosted-primitives/src/encoding.ts";
import { FailClosed } from "./routing.ts";
import { ConsumerError, type CommitOrderReader, type ConsumerSql, LogConsumers } from "./log-consumers.ts";

/** Entries a poll returns at most when it carries event bytes. */
export const MAX_POLL_WITH_BYTES = 64;
const MAX_BODY = 4096;

export interface LogRouteStore extends CommitOrderReader {
  /** The signed bytes of the stored event at (author, seq), if any. */
  eventAt(author: string, seq: number): Promise<{ id: string; bytes: Uint8Array } | null>;
  /** The stored events numbered `from`..`to`, by offset. A store with a
   * round trip per read (D1) provides it so a poll reads its leased
   * range in one query; without it, each entry is read by `eventAt`. */
  eventsInOffsetRange?(from: number, to: number): Promise<Map<number, { id: string; bytes: Uint8Array }>>;
}

const json = (body: unknown, status = 200) =>
  new Response(JSON.stringify(body), { status, headers: { "content-type": "application/json" } });

async function readObject(req: Request): Promise<Record<string, unknown>> {
  const declared = Number(req.headers.get("content-length") ?? "0");
  if (declared > MAX_BODY) throw new FailClosed(413, "body_too_large", `the body exceeds ${MAX_BODY} bytes`);
  const text = await req.text();
  if (text.length > MAX_BODY) throw new FailClosed(413, "body_too_large", `the body exceeds ${MAX_BODY} bytes`);
  if (text.trim() === "") return {};
  let parsed: unknown;
  try {
    parsed = JSON.parse(text);
  } catch {
    throw new FailClosed(400, "invalid_json", "the body is not JSON");
  }
  if (typeof parsed !== "object" || parsed === null || Array.isArray(parsed)) {
    throw new FailClosed(400, "invalid_json", "the body must be a JSON object");
  }
  return parsed as Record<string, unknown>;
}

function intField(body: Record<string, unknown>, name: string, fallback?: number): number {
  const v = body[name];
  if (v === undefined && fallback !== undefined) return fallback;
  if (typeof v !== "number" || !Number.isSafeInteger(v)) {
    throw new FailClosed(400, `invalid_${name}`, `${name} must be an integer`);
  }
  return v;
}

function strField(body: Record<string, unknown>, name: string): string {
  const v = body[name];
  if (typeof v !== "string") throw new FailClosed(400, `invalid_${name}`, `${name} must be a string`);
  return v;
}

/** Handle a /v1/log route, or return null when the path is not one. */
export async function handleLogRoute(
  req: Request,
  url: URL,
  store: LogRouteStore,
  sql: ConsumerSql,
  now: () => number = Date.now,
): Promise<Response | null> {
  if (url.pathname !== "/v1/log" && !url.pathname.startsWith("/v1/log/")) return null;
  const consumers = new LogConsumers(sql, store, now);
  try {
    if (url.pathname === "/v1/log" && req.method === "GET") {
      return json({ head: await store.logHead(), ready: await store.logOffsetsReady() });
    }
    if (url.pathname === "/v1/log/groups" && req.method === "GET") {
      return json({ groups: (await consumers.list()).map(groupJson) });
    }
    const m = url.pathname.match(/^\/v1\/log\/groups\/([^/]+)(?:\/(poll|commit|seek))?$/);
    if (m === null) throw new FailClosed(404, "not_found", "no such log route");
    let group: string;
    try {
      group = decodeURIComponent(m[1]!);
    } catch {
      throw new FailClosed(400, "invalid_group", "group name has malformed percent-encoding");
    }
    const action = m[2];
    if (action === undefined && req.method === "PUT") {
      const body = await readObject(req);
      const created = await consumers.create(group, intField(body, "from", 0));
      const state = await consumers.state(group);
      return json({ created, group: state ? groupJson(state) : null }, created ? 201 : 200);
    }
    if (action === undefined && req.method === "GET") {
      const state = await consumers.state(group);
      if (state === null) throw new FailClosed(404, "unknown_group", "no such consumer group");
      return json({ group: groupJson(state) });
    }
    if (req.method !== "POST") throw new FailClosed(405, "method_not_allowed", "use POST");
    const body = await readObject(req);
    if (action === "poll") {
      const max = intField(body, "max", MAX_POLL_WITH_BYTES);
      if (max > MAX_POLL_WITH_BYTES) {
        throw new FailClosed(400, "invalid_max", `max must be at most ${MAX_POLL_WITH_BYTES}`);
      }
      const result = await consumers.poll(group, strField(body, "member"), max, intField(body, "lease_ms", 30_000));
      switch (result.status) {
        case "not_ready":
          throw new FailClosed(503, "log_not_ready", "the log's commit order is still being numbered; retry");
        case "unknown_group":
          throw new FailClosed(404, "unknown_group", "no such consumer group");
        case "busy":
          return json({ status: "busy", holder: result.holder, until: result.until }, 409);
        case "caught_up":
          return json({ status: "caught_up", committed: result.committed, head: result.head });
        case "leased": {
          const entries = [];
          const ranged = store.eventsInOffsetRange ? await store.eventsInOffsetRange(result.from, result.to) : null;
          for (const e of result.entries) {
            if (e.kind === "event") {
              const event = ranged ? (ranged.get(e.offset) ?? null) : await store.eventAt(e.author, e.seq);
              entries.push({
                offset: e.offset,
                kind: e.kind,
                author: e.author,
                seq: e.seq,
                id: event?.id ?? null,
                bytes: event ? bytesToBase64(event.bytes) : null,
              });
            } else {
              entries.push({ offset: e.offset, kind: e.kind, author: e.author, seq: e.seq });
            }
          }
          return json({
            status: "leased",
            lease_id: result.leaseId,
            from: result.from,
            to: result.to,
            until: result.until,
            entries,
          });
        }
      }
    }
    if (action === "commit") {
      const result = await consumers.commit(
        group,
        strField(body, "member"),
        strField(body, "lease_id"),
        intField(body, "to"),
      );
      if (result.status === "unknown_group") throw new FailClosed(404, "unknown_group", "no such consumer group");
      return json(result, result.status === "committed" ? 200 : 409);
    }
    if (action === "seek") {
      if (!(await consumers.seek(group, intField(body, "offset")))) {
        throw new FailClosed(404, "unknown_group", "no such consumer group");
      }
      const state = await consumers.state(group);
      return json({ group: state ? groupJson(state) : null });
    }
    throw new FailClosed(404, "not_found", "no such log route");
  } catch (e) {
    if (e instanceof ConsumerError) throw new FailClosed(400, e.code, e.message);
    throw e;
  }
}

function groupJson(g: {
  group: string;
  committed: number;
  head: number;
  lag: number;
  leaseHolder: string | null;
  leaseUntil: number | null;
}) {
  return {
    group: g.group,
    committed: g.committed,
    head: g.head,
    lag: g.lag,
    lease_holder: g.leaseHolder,
    lease_until: g.leaseUntil,
  };
}

/** Serialized consumer group snapshot returned by /v1/log/groups. */
export interface LogGroupSnapshot {
  group: string;
  committed: number;
  head: number;
  lag: number;
  lease_holder: string | null;
  lease_until: number | null;
}

/** Fleet-facing lag and lease health summary across a tenant's consumer groups. */
export interface LogGroupsSummary {
  groupCount: number;
  totalLag: number;
  maxLag: number;
  laggingGroups: number;
  activeLeases: number;
  expiredLeases: number;
}

/** Summarize lag and lease state across consumer group snapshots without throwing. */
export function summarizeLogGroups(
  groups: readonly LogGroupSnapshot[],
  nowMs: number = Date.now(),
): LogGroupsSummary {
  let totalLag = 0;
  let maxLag = 0;
  let laggingGroups = 0;
  let activeLeases = 0;
  let expiredLeases = 0;
  for (const g of groups) {
    const lag = typeof g.lag === "number" && Number.isFinite(g.lag) && g.lag > 0 ? g.lag : 0;
    totalLag += lag;
    if (lag > maxLag) maxLag = lag;
    if (lag > 0) laggingGroups++;
    if (g.lease_until !== null && typeof g.lease_until === "number" && Number.isFinite(g.lease_until)) {
      if (g.lease_until > nowMs) activeLeases++;
      else expiredLeases++;
    }
  }
  return {
    groupCount: groups.length,
    totalLag,
    maxLag,
    laggingGroups,
    activeLeases,
    expiredLeases,
  };
}
