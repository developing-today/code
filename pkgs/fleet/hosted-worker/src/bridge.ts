// Bridge door engine (#14373; design §4.8; P1-5 full parity): the hosted door's
// path to the message bridge, shared with the PM console's edge Worker.
//
// Sends and admin reads go through the BRIDGE service binding presenting the PM
// stack's own bridge credential (BRIDGE_PM_TOKEN). Agent inbox operations
// (hello, inbox, ack, claim) use BRIDGE_FLEET_TOKEN when configured (or fall back
// to BRIDGE_PM_TOKEN and answer 403 bridge_inbox_scope_required if the bridge
// rejects the service credential). Notes writes use Authorization: Bearer with
// BRIDGE_NOTES_TOKEN (or caller-supplied note_token, never logged).

import type { AuthDeps } from "./auth.ts";
import { FailClosed } from "./errors.ts";

export interface BridgeSendInput {
  to: string[];
  body: string;
  kind: "message" | "command";
  limit?: number;
  broaden?: string;
  reply_to?: number;
}

export interface BridgeMessagesQuery {
  limit?: number;
  order?: "asc" | "desc";
  agent?: string;
  direction?: "inbound" | "outbound" | "all";
  kind?: "message" | "command" | "all";
  since_id?: number;
  before_id?: number;
  to?: string;
}

export interface BridgeOfferInput {
  to: string[];
  body: string;
  kind: "message" | "command";
  slots: number;
  ttl_seconds?: number;
}

export interface BridgeOffersQuery {
  agent?: string;
  groups?: string[];
}

export interface BridgePipelineQuery {
  surface?: "all" | "connector" | "fleet" | "notes";
  kind?: "all" | "message" | "command" | "instruction" | "note";
  work_state?: "all" | "received" | "acted" | "queued" | "done";
  sender?: string;
  receiver?: string;
  batch?: string;
  unread_only?: boolean;
  since_id?: number;
  before_id?: number;
  limit?: number;
  order?: "asc" | "desc";
}

export interface BridgeHelloInput {
  agent: string;
  groups?: string[];
  agent_token?: string;
}

export interface BridgeInboxQuery {
  agent: string;
  groups?: string[];
  kind?: "all" | "message" | "command";
  since_id?: number;
  unread_only?: boolean;
  mark_read?: boolean;
  limit?: number;
  agent_token?: string;
}

export interface BridgeAckInput {
  agent: string;
  up_to_id?: number;
  ids?: number[];
  agent_token?: string;
}

export interface BridgeClaimInput {
  agent: string;
  offer_id: number;
  agent_token?: string;
}

export interface BridgeNotesListQuery {
  mode?: "pipeline" | "inbox";
  sender?: string;
  receiver?: string;
  batch?: string;
  unread_only?: boolean;
  since_id?: number;
  before_id?: number;
  limit?: number;
  order?: "asc" | "desc";
  note_token?: string;
}

export interface BridgeNotesPostInput {
  to?: string;
  note?: string;
  kind?: "note" | "instruction";
  reply_to?: number;
  limit?: number;
  broaden?: string;
  note_token?: string;
}

/** The bridge surface this door calls. Behind an interface so tests stand in
 * their own bridge, as with every door's dependency. Parity methods are optional
 * on the interface so legacy 3-method test doubles remain valid; BindingBridgeSurface
 * implements all 17 operations concretely. */
export interface BridgeSurface {
  send(input: BridgeSendInput): Promise<unknown>;
  agents(): Promise<unknown>;
  messages(query: BridgeMessagesQuery): Promise<unknown>;
  health?(): Promise<unknown>;
  offer?(input: BridgeOfferInput): Promise<unknown>;
  offers?(query?: BridgeOffersQuery): Promise<unknown>;
  pipeline?(query?: BridgePipelineQuery): Promise<unknown>;
  directory?(): Promise<unknown>;
  credentials?(): Promise<unknown>;
  enrollTokens?(): Promise<unknown>;
  wakeHooks?(): Promise<unknown>;
  hello?(input: BridgeHelloInput): Promise<unknown>;
  inbox?(query: BridgeInboxQuery): Promise<unknown>;
  ack?(input: BridgeAckInput): Promise<unknown>;
  claim?(input: BridgeClaimInput): Promise<unknown>;
  notesList?(query?: BridgeNotesListQuery): Promise<unknown>;
  notesPost?(input: BridgeNotesPostInput): Promise<unknown>;
}

/** The name the PM stack's bridge credential is bound to: the bridge
 * fixes a credential's sends to its own name, and this door's sends
 * go out under it, as service:pm-stack. */
export const BRIDGE_AGENT = "pm-stack";
/** Where the bridge is asked, over its service binding: the binding
 * answers for the bridge Worker whatever host the address names. */
const BRIDGE_BASE = "https://bridge.internal";

/** A service binding's fetch shape (a Fetcher in the Workers
 * runtime; a stand-in in tests). */
export interface BridgeBinding {
  fetch(request: Request): Promise<Response>;
}

export interface BindingBridgeOptions {
  fleetToken?: string;
  notesToken?: string;
}

function checkedPathToken(raw: string | undefined, label: string): string | undefined {
  if (raw === undefined) return undefined;
  const trimmed = raw.trim();
  if (trimmed.length < 32 || trimmed.length > 512 || /[\s/?#%\\\x00-\x1f\x7f]/.test(trimmed)) {
    throw new FailClosed(400, "invalid_body", `${label} must be a valid credential token (32..512 safe characters)`);
  }
  return trimmed;
}

function checkedBearerToken(raw: string | undefined, label: string): string | undefined {
  if (raw === undefined) return undefined;
  const trimmed = raw.trim();
  if (trimmed.length < 32 || trimmed.length > 512 || /[\s\x00-\x1f\x7f]/.test(trimmed)) {
    throw new FailClosed(400, "invalid_body", `${label} must be a valid Bearer token (32..512 safe characters)`);
  }
  return trimmed;
}

/** The bridge over its service binding, presenting the PM credential
 * in the path (the bridge's own way: /fleet/<credential>/...). */
export class BindingBridgeSurface implements BridgeSurface {
  private readonly fleetToken?: string;
  private readonly notesToken?: string;

  constructor(
    private binding: BridgeBinding,
    private token: string,
    opts?: BindingBridgeOptions,
  ) {
    this.fleetToken = opts?.fleetToken;
    this.notesToken = opts?.notesToken;
  }

  private async call(
    method: string,
    path: string,
    opts: {
      body?: unknown;
      bearerToken?: string;
      notFoundBehavior?: "credential_refused" | "inbox_scope_required" | "plain_failed";
    } = {},
  ): Promise<unknown> {
    let res: Response;
    const headers: Record<string, string> = {
      "user-agent": "fleet-hosted",
      ...(opts.body === undefined ? {} : { "content-type": "application/json" }),
      ...(opts.bearerToken ? { authorization: `Bearer ${opts.bearerToken}` } : {}),
    };
    try {
      res = await this.binding.fetch(
        new Request(`${BRIDGE_BASE}${path}`, {
          method,
          headers,
          ...(opts.body === undefined ? {} : { body: JSON.stringify(opts.body) }),
        }),
      );
    } catch (e) {
      throw new FailClosed(502, "bridge_unreachable", `the bridge could not be reached: ${(e as Error).message}`);
    }
    if (res.status === 404) {
      const behavior = opts.notFoundBehavior ?? "credential_refused";
      if (behavior === "inbox_scope_required") {
        throw new FailClosed(
          403,
          "bridge_inbox_scope_required",
          "message-bridge rejected agent inbox operation (configure BRIDGE_FLEET_TOKEN or an inbox-scoped credential)",
        );
      }
      if (behavior === "credential_refused") {
        // The bridge's one answer to a token it does not know: the PM
        // credential is unknown or revoked. Said plainly, because that
        // is the error the operator acts on (mint a new one).
        throw new FailClosed(
          502,
          "bridge_credential_refused",
          "the bridge turned the PM credential away (unknown or revoked); nothing was sent",
        );
      }
    }
    if (res.status === 401 || res.status === 403) {
      throw new FailClosed(
        res.status,
        "bridge_unauthorized",
        `the bridge refused authorization (HTTP ${res.status})`,
      );
    }
    if (!res.ok) {
      throw new FailClosed(502, "bridge_failed", `the bridge answered http ${res.status}`);
    }
    try {
      return await res.json();
    } catch {
      throw new FailClosed(502, "bridge_failed", "the bridge answered with no JSON body");
    }
  }

  private resolveInboxToken(override?: string): { token: string; usingPmFallback: boolean } {
    const explicit = checkedPathToken(override, "agent_token");
    if (explicit) return { token: explicit, usingPmFallback: false };
    if (this.fleetToken) return { token: this.fleetToken, usingPmFallback: false };
    return { token: this.token, usingPmFallback: true };
  }

  private resolveNotesToken(override?: string): string {
    const explicit = checkedBearerToken(override, "note_token");
    const resolved = explicit ?? this.notesToken;
    if (!resolved) {
      throw new FailClosed(
        503,
        "bridge_notes_unconfigured",
        "bridge notes token is not configured (set BRIDGE_NOTES_TOKEN or supply note_token)",
      );
    }
    return resolved;
  }

  async health(): Promise<unknown> {
    return this.call("GET", "/healthz", { notFoundBehavior: "plain_failed" });
  }

  async send(input: BridgeSendInput): Promise<unknown> {
    return this.call("POST", `/fleet/${this.token}/send`, {
      body: {
        agent: BRIDGE_AGENT,
        to: input.to,
        body: input.body,
        kind: input.kind,
        ...(input.limit !== undefined ? { limit: input.limit } : {}),
        ...(input.broaden !== undefined ? { broaden: input.broaden } : {}),
        ...(input.reply_to !== undefined ? { reply_to: input.reply_to } : {}),
      },
    });
  }

  async agents(): Promise<unknown> {
    return this.call("GET", `/fleet/${this.token}/agents`);
  }

  async messages(query: BridgeMessagesQuery): Promise<unknown> {
    const params = new URLSearchParams();
    if (query.agent !== undefined) params.set("agent", query.agent);
    if (query.direction !== undefined) params.set("direction", query.direction);
    if (query.kind !== undefined) params.set("kind", query.kind);
    if (query.since_id !== undefined) params.set("since_id", String(query.since_id));
    if (query.before_id !== undefined) params.set("before_id", String(query.before_id));
    if (query.limit !== undefined) params.set("limit", String(query.limit));
    if (query.order !== undefined) params.set("order", query.order);
    const qs = params.toString();
    return this.call("GET", `/fleet/${this.token}/messages${qs === "" ? "" : `?${qs}`}`);
  }

  async offer(input: BridgeOfferInput): Promise<unknown> {
    return this.call("POST", `/fleet/${this.token}/offer`, {
      body: {
        agent: BRIDGE_AGENT,
        to: input.to,
        body: input.body,
        kind: input.kind,
        slots: input.slots,
        ...(input.ttl_seconds !== undefined ? { ttl_seconds: input.ttl_seconds } : {}),
      },
    });
  }

  async offers(query: BridgeOffersQuery = {}): Promise<unknown> {
    const params = new URLSearchParams();
    if (query.agent) params.set("agent", query.agent);
    if (query.groups && query.groups.length > 0) params.set("groups", query.groups.join(","));
    const qs = params.toString();
    return this.call("GET", `/fleet/${this.token}/offers${qs === "" ? "" : `?${qs}`}`);
  }

  async pipeline(query: BridgePipelineQuery = {}): Promise<unknown> {
    const params = new URLSearchParams();
    if (query.surface) params.set("surface", query.surface);
    if (query.kind) params.set("kind", query.kind);
    if (query.work_state) params.set("work_state", query.work_state);
    if (query.sender) params.set("sender", query.sender);
    if (query.receiver) params.set("receiver", query.receiver);
    if (query.batch) params.set("batch", query.batch);
    if (query.unread_only !== undefined) params.set("unread_only", String(query.unread_only));
    if (query.since_id !== undefined) params.set("since_id", String(query.since_id));
    if (query.before_id !== undefined) params.set("before_id", String(query.before_id));
    if (query.limit !== undefined) params.set("limit", String(query.limit));
    if (query.order) params.set("order", query.order);
    const qs = params.toString();
    return this.call("GET", `/fleet/${this.token}/pipeline${qs === "" ? "" : `?${qs}`}`);
  }

  async directory(): Promise<unknown> {
    return this.call("GET", `/fleet/${this.token}/directory`);
  }

  async credentials(): Promise<unknown> {
    return this.call("GET", `/fleet/${this.token}/credentials`);
  }

  async enrollTokens(): Promise<unknown> {
    return this.call("GET", `/fleet/${this.token}/enroll-tokens`);
  }

  async wakeHooks(): Promise<unknown> {
    return this.call("GET", `/fleet/${this.token}/wake-hooks`);
  }

  async hello(input: BridgeHelloInput): Promise<unknown> {
    const { token, usingPmFallback } = this.resolveInboxToken(input.agent_token);
    return this.call("POST", `/fleet/${token}/hello`, {
      body: {
        agent: input.agent,
        ...(input.groups !== undefined ? { groups: input.groups } : {}),
      },
      notFoundBehavior: usingPmFallback ? "inbox_scope_required" : "credential_refused",
    });
  }

  async inbox(query: BridgeInboxQuery): Promise<unknown> {
    const { token, usingPmFallback } = this.resolveInboxToken(query.agent_token);
    const params = new URLSearchParams();
    params.set("agent", query.agent);
    if (query.groups && query.groups.length > 0) params.set("groups", query.groups.join(","));
    if (query.kind) params.set("kind", query.kind);
    if (query.since_id !== undefined) params.set("since_id", String(query.since_id));
    if (query.unread_only !== undefined) params.set("unread_only", String(query.unread_only));
    if (query.mark_read !== undefined) params.set("mark_read", String(query.mark_read));
    if (query.limit !== undefined) params.set("limit", String(query.limit));
    return this.call("GET", `/fleet/${token}/inbox?${params.toString()}`, {
      notFoundBehavior: usingPmFallback ? "inbox_scope_required" : "credential_refused",
    });
  }

  async ack(input: BridgeAckInput): Promise<unknown> {
    const { token, usingPmFallback } = this.resolveInboxToken(input.agent_token);
    return this.call("POST", `/fleet/${token}/ack`, {
      body: {
        agent: input.agent,
        ...(input.up_to_id !== undefined ? { up_to_id: input.up_to_id } : {}),
        ...(input.ids !== undefined ? { ids: input.ids } : {}),
      },
      notFoundBehavior: usingPmFallback ? "inbox_scope_required" : "credential_refused",
    });
  }

  async claim(input: BridgeClaimInput): Promise<unknown> {
    const { token, usingPmFallback } = this.resolveInboxToken(input.agent_token);
    return this.call("POST", `/fleet/${token}/claim`, {
      body: {
        agent: input.agent,
        offer_id: input.offer_id,
      },
      notFoundBehavior: usingPmFallback ? "inbox_scope_required" : "credential_refused",
    });
  }

  async notesList(query: BridgeNotesListQuery = {}): Promise<unknown> {
    if (query.mode === "inbox") {
      const notesToken = this.resolveNotesToken(query.note_token);
      const params = new URLSearchParams();
      if (query.since_id !== undefined) params.set("since_id", String(query.since_id));
      if (query.unread_only !== undefined) params.set("unread_only", String(query.unread_only));
      if (query.limit !== undefined) params.set("limit", String(query.limit));
      const qs = params.toString();
      return this.call("GET", `/notes/inbox${qs === "" ? "" : `?${qs}`}`, {
        bearerToken: notesToken,
        notFoundBehavior: "plain_failed",
      });
    }
    return this.pipeline({
      surface: "notes",
      ...(query.sender ? { sender: query.sender } : {}),
      ...(query.receiver ? { receiver: query.receiver } : {}),
      ...(query.batch ? { batch: query.batch } : {}),
      ...(query.unread_only !== undefined ? { unread_only: query.unread_only } : {}),
      ...(query.since_id !== undefined ? { since_id: query.since_id } : {}),
      ...(query.before_id !== undefined ? { before_id: query.before_id } : {}),
      ...(query.limit !== undefined ? { limit: query.limit } : {}),
      ...(query.order ? { order: query.order } : {}),
    });
  }

  async notesPost(input: BridgeNotesPostInput): Promise<unknown> {
    const notesToken = this.resolveNotesToken(input.note_token);
    return this.call("POST", "/notes/send", {
      bearerToken: notesToken,
      body: {
        ...(input.to !== undefined ? { to: input.to } : {}),
        ...(input.note !== undefined ? { note: input.note } : {}),
        ...(input.kind !== undefined ? { kind: input.kind } : {}),
        ...(input.reply_to !== undefined ? { reply_to: input.reply_to } : {}),
        ...(input.limit !== undefined ? { limit: input.limit } : {}),
        ...(input.broaden !== undefined ? { broaden: input.broaden } : {}),
      },
      notFoundBehavior: "plain_failed",
    });
  }
}

/** The door's bridge, or the door fails closed: no binding or no
 * credential configured is a 503, like every door's missing
 * dependency. */
export function bridgeSurfaceFrom(deps: AuthDeps): BridgeSurface {
  if (!deps.bridge) {
    throw new FailClosed(
      503,
      "bridge_unconfigured",
      "the bridge door is not configured (no BRIDGE service binding or BRIDGE_PM_TOKEN)",
    );
  }
  return deps.bridge;
}

export function requireBridgeOp<K extends keyof BridgeSurface>(
  bridge: BridgeSurface,
  op: K,
): NonNullable<BridgeSurface[K]> {
  const fn = bridge[op];
  if (typeof fn !== "function") {
    throw new FailClosed(
      503,
      "bridge_operation_unsupported",
      `configured bridge surface does not implement ${String(op)}`,
    );
  }
  return fn.bind(bridge) as NonNullable<BridgeSurface[K]>;
}

const TARGET = /^(all|(agent:|group:)?[A-Za-z0-9][A-Za-z0-9._-]{0,63})$/;
const AGENT_NAME = /^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$/;

function isObject(raw: unknown): raw is Record<string, unknown> {
  return typeof raw === "object" && raw !== null && !Array.isArray(raw);
}

function parseOptionalIntParam(raw: string | null, name: string, min: number, max?: number): number | undefined {
  if (raw === null || raw === "") return undefined;
  const n = Number(raw);
  if (!Number.isInteger(n) || n < min) {
    throw new FailClosed(400, "invalid_query", `${name}: expected integer >= ${min}`);
  }
  return max !== undefined ? Math.min(n, max) : n;
}

function parseOptionalBoolParam(raw: string | null, name: string): boolean | undefined {
  if (raw === null || raw === "") return undefined;
  if (raw === "true" || raw === "1") return true;
  if (raw === "false" || raw === "0") return false;
  throw new FailClosed(400, "invalid_query", `${name}: expected true or false`);
}

function parseAgentName(raw: unknown, code: "invalid_body" | "invalid_query" = "invalid_body"): string {
  if (typeof raw !== "string" || !AGENT_NAME.test(raw.trim())) {
    throw new FailClosed(400, code, "agent: required identifier (1..64 safe chars)");
  }
  return raw.trim();
}

function parseGroups(raw: unknown, code: "invalid_body" | "invalid_query" = "invalid_body"): string[] | undefined {
  if (raw === undefined || raw === null) return undefined;
  if (typeof raw === "string") {
    const items = raw
      .split(",")
      .map((s) => s.trim())
      .filter(Boolean);
    for (const g of items) {
      if (!AGENT_NAME.test(g)) throw new FailClosed(400, code, `groups: invalid group ${JSON.stringify(g)}`);
    }
    return items.length > 0 ? items : undefined;
  }
  if (Array.isArray(raw)) {
    const items: string[] = [];
    for (const item of raw) {
      if (typeof item !== "string" || !AGENT_NAME.test(item.trim())) {
        throw new FailClosed(400, code, "groups: must be valid group names");
      }
      items.push(item.trim());
    }
    return items;
  }
  throw new FailClosed(400, code, "groups: expected array or comma-separated string");
}

/** A send as the console's own validation shapes it: one to fifty
 * targets, a text of at most 16,000 characters, a kind of message
 * (the default) or command. */
export function parseBridgeSendRequest(raw: unknown): BridgeSendInput {
  if (!isObject(raw)) {
    throw new FailClosed(400, "invalid_body", "send body must be a JSON object");
  }
  const { to, body, kind, limit, broaden, reply_to } = raw;
  if (!Array.isArray(to) || to.length === 0 || to.length > 50) {
    throw new FailClosed(400, "invalid_body", "to: one to fifty targets");
  }
  for (const t of to) {
    if (typeof t !== "string" || !TARGET.test(t)) {
      throw new FailClosed(400, "invalid_body", `to: not a target: ${JSON.stringify(t)?.slice(0, 80)}`);
    }
  }
  if (typeof body !== "string" || body.trim() === "" || body.length > 16_000) {
    throw new FailClosed(400, "invalid_body", "body: required, at most 16000 characters");
  }
  if (kind !== undefined && kind !== "message" && kind !== "command") {
    throw new FailClosed(400, "invalid_body", "kind: message or command");
  }
  if (limit !== undefined && (typeof limit !== "number" || !Number.isInteger(limit) || limit < 1 || limit > 200)) {
    throw new FailClosed(400, "invalid_body", "limit: integer 1..200");
  }
  if (reply_to !== undefined && (typeof reply_to !== "number" || !Number.isInteger(reply_to) || reply_to < 1)) {
    throw new FailClosed(400, "invalid_body", "reply_to: positive integer");
  }
  return {
    to: to as string[],
    body,
    kind: kind ?? "message",
    ...(limit !== undefined ? { limit } : {}),
    ...(typeof broaden === "string" && broaden.trim() ? { broaden: broaden.trim() } : {}),
    ...(reply_to !== undefined ? { reply_to } : {}),
  };
}

/** The log read's query: a limit of at most 200 (the bridge's own
 * cap), an order of asc (its default) or desc. */
export function parseBridgeMessagesQuery(url: URL): BridgeMessagesQuery {
  const out: BridgeMessagesQuery = {};
  const agent = url.searchParams.get("agent");
  if (agent !== null && agent !== "") out.agent = parseAgentName(agent, "invalid_query");
  const direction = url.searchParams.get("direction");
  if (direction !== null && direction !== "") {
    if (direction !== "inbound" && direction !== "outbound" && direction !== "all") {
      throw new FailClosed(400, "invalid_query", "direction: inbound, outbound, or all");
    }
    out.direction = direction;
  }
  const kind = url.searchParams.get("kind");
  if (kind !== null && kind !== "") {
    if (kind !== "message" && kind !== "command" && kind !== "all") {
      throw new FailClosed(400, "invalid_query", "kind: message, command, or all");
    }
    out.kind = kind;
  }
  const sinceId = parseOptionalIntParam(url.searchParams.get("since_id"), "since_id", 0);
  if (sinceId !== undefined) out.since_id = sinceId;
  const beforeId = parseOptionalIntParam(url.searchParams.get("before_id"), "before_id", 1);
  if (beforeId !== undefined) out.before_id = beforeId;
  const limit = url.searchParams.get("limit");
  if (limit !== null && limit !== "") {
    const n = Number(limit);
    if (!Number.isInteger(n) || n < 1) throw new FailClosed(400, "invalid_query", "limit: a positive whole number");
    out.limit = Math.min(n, 200);
  }
  const order = url.searchParams.get("order");
  if (order !== null && order !== "") {
    if (order !== "asc" && order !== "desc") throw new FailClosed(400, "invalid_query", "order: asc or desc");
    out.order = order;
  }
  return out;
}

export function parseBridgeOfferRequest(raw: unknown): BridgeOfferInput {
  if (!isObject(raw)) {
    throw new FailClosed(400, "invalid_body", "offer body must be a JSON object");
  }
  const base = parseBridgeSendRequest({ to: raw.to, body: raw.body, kind: raw.kind });
  const slots = raw.slots === undefined ? 1 : raw.slots;
  if (typeof slots !== "number" || !Number.isInteger(slots) || slots < 1 || slots > 200) {
    throw new FailClosed(400, "invalid_body", "slots: integer 1..200");
  }
  let ttl_seconds: number | undefined;
  if (raw.ttl_seconds !== undefined) {
    if (
      typeof raw.ttl_seconds !== "number" ||
      !Number.isInteger(raw.ttl_seconds) ||
      raw.ttl_seconds < 1 ||
      raw.ttl_seconds > 2_592_000
    ) {
      throw new FailClosed(400, "invalid_body", "ttl_seconds: integer 1..2592000");
    }
    ttl_seconds = raw.ttl_seconds;
  }
  return {
    to: base.to,
    body: base.body,
    kind: base.kind,
    slots,
    ...(ttl_seconds !== undefined ? { ttl_seconds } : {}),
  };
}

export function parseBridgeOffersQuery(url: URL): BridgeOffersQuery {
  const out: BridgeOffersQuery = {};
  const agent = url.searchParams.get("agent");
  if (agent !== null && agent !== "") out.agent = parseAgentName(agent, "invalid_query");
  const groups = parseGroups(url.searchParams.get("groups") ?? undefined, "invalid_query");
  if (groups) out.groups = groups;
  return out;
}

export function parseBridgePipelineQuery(url: URL): BridgePipelineQuery {
  const out: BridgePipelineQuery = {};
  const surface = url.searchParams.get("surface");
  if (surface !== null && surface !== "") {
    if (!["all", "connector", "fleet", "notes"].includes(surface)) {
      throw new FailClosed(400, "invalid_query", "surface: all, connector, fleet, or notes");
    }
    out.surface = surface as BridgePipelineQuery["surface"];
  }
  const kind = url.searchParams.get("kind");
  if (kind !== null && kind !== "") {
    if (!["all", "message", "command", "instruction", "note"].includes(kind)) {
      throw new FailClosed(400, "invalid_query", "kind: all, message, command, instruction, or note");
    }
    out.kind = kind as BridgePipelineQuery["kind"];
  }
  const workState = url.searchParams.get("work_state");
  if (workState !== null && workState !== "") {
    if (!["all", "received", "acted", "queued", "done"].includes(workState)) {
      throw new FailClosed(400, "invalid_query", "work_state: all, received, acted, queued, or done");
    }
    out.work_state = workState as BridgePipelineQuery["work_state"];
  }
  const sender = url.searchParams.get("sender");
  if (sender !== null && sender !== "") out.sender = sender.trim();
  const receiver = url.searchParams.get("receiver");
  if (receiver !== null && receiver !== "") out.receiver = receiver.trim();
  const batch = url.searchParams.get("batch");
  if (batch !== null && batch !== "") out.batch = batch.trim();
  const unreadOnly = parseOptionalBoolParam(url.searchParams.get("unread_only"), "unread_only");
  if (unreadOnly !== undefined) out.unread_only = unreadOnly;
  const sinceId = parseOptionalIntParam(url.searchParams.get("since_id"), "since_id", 0);
  if (sinceId !== undefined) out.since_id = sinceId;
  const beforeId = parseOptionalIntParam(url.searchParams.get("before_id"), "before_id", 1);
  if (beforeId !== undefined) out.before_id = beforeId;
  const limit = parseOptionalIntParam(url.searchParams.get("limit"), "limit", 1, 200);
  if (limit !== undefined) out.limit = limit;
  const order = url.searchParams.get("order");
  if (order !== null && order !== "") {
    if (order !== "asc" && order !== "desc") throw new FailClosed(400, "invalid_query", "order: asc or desc");
    out.order = order;
  }
  return out;
}

export function parseBridgeHelloRequest(raw: unknown): BridgeHelloInput {
  if (!isObject(raw)) throw new FailClosed(400, "invalid_body", "hello body must be a JSON object");
  const agent = parseAgentName(raw.agent, "invalid_body");
  const groups = parseGroups(raw.groups, "invalid_body");
  const agentToken = typeof raw.agent_token === "string" ? raw.agent_token : undefined;
  return {
    agent,
    ...(groups !== undefined ? { groups } : {}),
    ...(agentToken !== undefined ? { agent_token: agentToken } : {}),
  };
}

export function parseBridgeInboxQuery(url: URL, agentTokenHeader?: string | null): BridgeInboxQuery {
  const agent = parseAgentName(url.searchParams.get("agent"), "invalid_query");
  const out: BridgeInboxQuery = { agent };
  const groups = parseGroups(url.searchParams.get("groups") ?? undefined, "invalid_query");
  if (groups) out.groups = groups;
  const kind = url.searchParams.get("kind");
  if (kind !== null && kind !== "") {
    if (kind !== "all" && kind !== "message" && kind !== "command") {
      throw new FailClosed(400, "invalid_query", "kind: all, message, or command");
    }
    out.kind = kind;
  }
  const sinceId = parseOptionalIntParam(url.searchParams.get("since_id"), "since_id", 0);
  if (sinceId !== undefined) out.since_id = sinceId;
  const unreadOnly = parseOptionalBoolParam(url.searchParams.get("unread_only"), "unread_only");
  if (unreadOnly !== undefined) out.unread_only = unreadOnly;
  const markRead = parseOptionalBoolParam(url.searchParams.get("mark_read"), "mark_read");
  if (markRead !== undefined) out.mark_read = markRead;
  const limit = parseOptionalIntParam(url.searchParams.get("limit"), "limit", 1, 200);
  if (limit !== undefined) out.limit = limit;
  if (agentTokenHeader && agentTokenHeader.trim()) out.agent_token = agentTokenHeader.trim();
  return out;
}

export function parseBridgeAckRequest(raw: unknown): BridgeAckInput {
  if (!isObject(raw)) throw new FailClosed(400, "invalid_body", "ack body must be a JSON object");
  const agent = parseAgentName(raw.agent, "invalid_body");
  let up_to_id: number | undefined;
  let ids: number[] | undefined;
  if (raw.up_to_id !== undefined) {
    if (typeof raw.up_to_id !== "number" || !Number.isInteger(raw.up_to_id) || raw.up_to_id < 0) {
      throw new FailClosed(400, "invalid_body", "up_to_id: integer >= 0");
    }
    up_to_id = raw.up_to_id;
  }
  if (raw.ids !== undefined) {
    if (
      !Array.isArray(raw.ids) ||
      raw.ids.length === 0 ||
      raw.ids.length > 500 ||
      !raw.ids.every((n) => typeof n === "number" && Number.isInteger(n) && n >= 1)
    ) {
      throw new FailClosed(400, "invalid_body", "ids: non-empty array of positive integers (max 500)");
    }
    ids = raw.ids as number[];
  }
  if (up_to_id === undefined && ids === undefined) {
    throw new FailClosed(400, "invalid_body", "ack requires up_to_id or ids");
  }
  const agentToken = typeof raw.agent_token === "string" ? raw.agent_token : undefined;
  return {
    agent,
    ...(up_to_id !== undefined ? { up_to_id } : {}),
    ...(ids !== undefined ? { ids } : {}),
    ...(agentToken !== undefined ? { agent_token: agentToken } : {}),
  };
}

export function parseBridgeClaimRequest(raw: unknown): BridgeClaimInput {
  if (!isObject(raw)) throw new FailClosed(400, "invalid_body", "claim body must be a JSON object");
  const agent = parseAgentName(raw.agent, "invalid_body");
  const offerId = raw.offer_id;
  if (typeof offerId !== "number" || !Number.isInteger(offerId) || offerId < 1) {
    throw new FailClosed(400, "invalid_body", "offer_id: positive integer");
  }
  const agentToken = typeof raw.agent_token === "string" ? raw.agent_token : undefined;
  return {
    agent,
    offer_id: offerId,
    ...(agentToken !== undefined ? { agent_token: agentToken } : {}),
  };
}

export function parseBridgeNotesListQuery(url: URL, noteTokenHeader?: string | null): BridgeNotesListQuery {
  const out: BridgeNotesListQuery = {};
  const mode = url.searchParams.get("mode");
  if (mode !== null && mode !== "") {
    if (mode !== "pipeline" && mode !== "inbox") {
      throw new FailClosed(400, "invalid_query", "mode: pipeline or inbox");
    }
    out.mode = mode;
  }
  const p = parseBridgePipelineQuery(url);
  if (p.sender) out.sender = p.sender;
  if (p.receiver) out.receiver = p.receiver;
  if (p.batch) out.batch = p.batch;
  if (p.unread_only !== undefined) out.unread_only = p.unread_only;
  if (p.since_id !== undefined) out.since_id = p.since_id;
  if (p.before_id !== undefined) out.before_id = p.before_id;
  if (p.limit !== undefined) out.limit = p.limit;
  if (p.order) out.order = p.order;
  if (noteTokenHeader && noteTokenHeader.trim()) out.note_token = noteTokenHeader.trim();
  return out;
}

export function parseBridgeNotesPostRequest(raw: unknown, noteTokenHeader?: string | null): BridgeNotesPostInput {
  if (!isObject(raw)) throw new FailClosed(400, "invalid_body", "notes body must be a JSON object");
  const broaden = typeof raw.broaden === "string" && raw.broaden.trim() ? raw.broaden.trim() : undefined;
  const to = typeof raw.to === "string" && raw.to.trim() ? raw.to.trim() : undefined;
  const note = typeof raw.note === "string" ? raw.note : typeof raw.body === "string" ? raw.body : undefined;
  if (!broaden) {
    if (!to) throw new FailClosed(400, "invalid_body", "to: required recipient address (or supply broaden)");
    if (!note || note.trim() === "" || note.length > 16_000) {
      throw new FailClosed(400, "invalid_body", "note: required text (1..16000 chars)");
    }
  }
  const kind = raw.kind;
  if (kind !== undefined && kind !== "note" && kind !== "instruction") {
    throw new FailClosed(400, "invalid_body", "kind: note or instruction");
  }
  if (
    raw.reply_to !== undefined &&
    (typeof raw.reply_to !== "number" || !Number.isInteger(raw.reply_to) || raw.reply_to < 1)
  ) {
    throw new FailClosed(400, "invalid_body", "reply_to: positive integer");
  }
  if (
    raw.limit !== undefined &&
    (typeof raw.limit !== "number" || !Number.isInteger(raw.limit) || raw.limit < 1 || raw.limit > 200)
  ) {
    throw new FailClosed(400, "invalid_body", "limit: integer 1..200");
  }
  const noteToken =
    typeof raw.note_token === "string" && raw.note_token.trim()
      ? raw.note_token.trim()
      : noteTokenHeader && noteTokenHeader.trim()
        ? noteTokenHeader.trim()
        : undefined;
  return {
    ...(to !== undefined ? { to } : {}),
    ...(note !== undefined ? { note } : {}),
    ...(kind !== undefined ? { kind } : {}),
    ...(raw.reply_to !== undefined ? { reply_to: raw.reply_to as number } : {}),
    ...(raw.limit !== undefined ? { limit: raw.limit as number } : {}),
    ...(broaden !== undefined ? { broaden } : {}),
    ...(noteToken !== undefined ? { note_token: noteToken } : {}),
  };
}
