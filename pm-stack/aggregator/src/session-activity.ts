// Client for the OpenCode server's session-activity read
// (GET /api/experimental/session/activity,
// developing-today-forks/opencode#2967).
//
// The /quota activity counts (sessions, turns, tool calls, skill use,
// inferred fleet use) used to open opencode.db and run their own SQL
// over session_message + session_v2. The server now owns those tables'
// read surface, so the aggregator asks it instead — the same move the
// route_attempt aggregates made in #2795 (see route-rollup.ts). The
// server's queries mirror the aggregator's old SQL verbatim, so the
// counts are unchanged; the one piece still computed here is the fleet
// subcommand extraction, because the server serves the raw shell
// commands and the regex lives with the consumer that labels them
// "inferred".

import type { OpenCodeTarget } from "./sources/opencode.ts";

export interface SessionActivityNameCount {
  name: string;
  count: number;
}

export interface SessionActivity {
  tools: SessionActivityNameCount[];
  skills: SessionActivityNameCount[];
  /** Raw `shell` tool commands that mention fleet, in window order. */
  fleetShellCommands: string[];
  sessions: { total: number; roots: number; subs: number };
  userTurns: number;
}

export interface SessionActivityQuery {
  since: number;
  /** Exclusive; bounds the tool/skill/shell aggregates only. Session
   * and user-turn counts are at-or-after `since`, as the aggregator's
   * own queries always were. */
  until?: number;
}

/** One session-activity read. Throws on any failure so the caller's
 * refresh keeps the stale copy. */
export async function fetchSessionActivity(
  target: OpenCodeTarget,
  q: SessionActivityQuery,
  timeoutMs = 30_000,
): Promise<SessionActivity> {
  const params = new URLSearchParams({ since: String(q.since) });
  if (q.until !== undefined) params.set("until", String(q.until));
  const res = await fetch(`${target.baseUrl}/api/experimental/session/activity?${params}`, {
    headers: { Authorization: `Basic ${Buffer.from(`opencode:${target.password}`).toString("base64")}` },
    signal: AbortSignal.timeout(timeoutMs),
  });
  if (!res.ok) throw new Error(`session activity: HTTP ${res.status}`);
  const body = (await res.json()) as { data?: unknown };
  if (!body.data || typeof body.data !== "object") throw new Error("session activity: response has no data object");
  return body.data as SessionActivity;
}
