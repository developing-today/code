// The queue door's verb engine (#12589): the broker protocol of
// the one fleet queue, implemented over the QueueStore interface —
// a faithful port of the native broker's verbs
// (pkgs/fleet/crates/fleet-queue/src/turso_queue + queue_broker.rs
// + disposition.rs + work_identity.rs + label_enrich.rs). The
// hosted door and the native door are peers over the same backend
// contract (design §6): same packet validation, same dedupe and
// work-identity rules, same lane ledger, same agent.events stream,
// same envelopes ({ok:true, ...} / {ok:false, exit, error}).
//
// Two deliberate divergences, both from the design:
//  - Authentication: the hosted door sits behind the worker's
//    authenticate → tenancy → service-scope pipeline and refuses
//    anonymous claims (acceptance 3); the native door keeps its
//    local trust model. Provenance: every event this door writes
//    carries the caller's credential-resolved binding_id in its
//    detail (an additive field; the native facade writes none).
//  - The claim guard's staleness retire (#10626) probes the landing
//    page over HTTP in the native broker; with no probe configured
//    it fails open and the claim proceeds. This door has no probe,
//    so it behaves exactly like a probe-less native broker.
//
// Not ported (other stacks / background machinery, named in the
// PR): the claim-flow composite (a client-side composite of
// claim+lane+bind, all present here), the sweep and
// quarantine-recheck background verbs (dep-recheck IS ported,
// including wake's forced recheck),
// the creation-outbox WRITE verbs (the read-only pair
// outbox-list/outbox-metrics IS ported, #18257), signal-count,
// coverage. The sweep's
// absence does not extend to claim eligibility: #13091's
// parked-term exclusion IS ported in eligibleDefault (#16424) —
// broker-owned-condition and person_answer parks are withheld
// from the timer release and leave only via wake.

import {
  asI64,
  isObj,
  iso,
  labelBandPriority,
  parseRfc3339Epoch,
  PRIORITY_MAX,
  PRIORITY_MIN,
  taskFromPacket,
  validateNotBeforeAt,
  validatePacket,
  type Json,
  type JsonObject,
} from "./queue-validate.ts";
import {
  NO_DEP_PROBE,
  type DepObs,
  type EventRow,
  type LedgerRow,
  type OutboxRow,
  type LinkRow,
  type NoteRow,
  type StackRow,
  type LaneRow,
  type QueueDepProbe,
  type QueueStore,
  type TaskRow,
} from "./queue-store.ts";
import {
  canTransition,
  nextBaseBranch,
  nextPosition,
  parseIntentState,
  planAppend,
  planRestack,
  replayPrefix,
  validateAppend,
  validateAppendAgainstStack,
  type AppendRequest,
  type IntentState,
  type MergeIntent,
  type RestackRequest,
} from "./merge-intent.ts";
import { executeActionsExecVerb, type ActionsExecEnv } from "./actions-exec.ts";
import type { ActionsExecStore } from "./actions-exec-store.ts";

/** The actions-exec family's wiring on the queue door (#18230):
 * its own session store (D1 tables beside the queue's) plus the
 * engine environment. Absent = the actions-exec seat verbs refuse
 * with a named exit-4 envelope. */
export interface QueueActionsExec {
  store: ActionsExecStore;
  env: ActionsExecEnv;
}

export interface QueueEnv {
  /** Service clock, epoch seconds (the native broker's clock). */
  nowEpoch: () => number;
  depProbe: QueueDepProbe;
  /** Credential-resolved tenancy binding; stamped into event
   * detail as claim provenance. Null for the native facade. */
  bindingId: string | null;
  /** The actions-exec family (#18230), when this door serves it. */
  actionsExec?: QueueActionsExec;
}

export function nativeQueueEnv(nowEpoch: () => number): QueueEnv {
  return { nowEpoch, depProbe: NO_DEP_PROBE, bindingId: null };
}

type Req = JsonObject;
type Resp = JsonObject;

export class QueueFail extends Error {
  constructor(
    readonly exit: number,
    message: string,
  ) {
    super(message);
  }
}

function fail(exit: number, message: string): never {
  throw new QueueFail(exit, message);
}

function ok(fields: Record<string, unknown>): Resp {
  return { ok: true, ...fields } as Resp;
}

function nowIso(env: QueueEnv): string {
  return iso(env.nowEpoch());
}

function clone<T extends Json>(v: T): T {
  return JSON.parse(JSON.stringify(v)) as T;
}

function obj(v: Json | undefined): JsonObject {
  return isObj(v) ? clone(v) : {};
}

function str(v: Json | undefined): string | undefined {
  return typeof v === "string" ? v : undefined;
}

function rawStr(v: Json | undefined): string | null {
  return typeof v === "string" ? v : null;
}

function intOrNull(v: Json | undefined): number | null {
  return v === undefined ? null : asI64(v);
}

function intOr(v: Json | undefined, dflt: number): number {
  return intOrNull(v) ?? dflt;
}

function mergeObj(a: JsonObject, b: JsonObject): JsonObject {
  return { ...a, ...b };
}

export const LIVE_STATUSES = ["queued", "claimed", "parked", "handed_off", "blocked"];
export const TERMINAL_STATUSES = ["done", "cancelled", "failed"];
const PLATFORM_FAMILIES = ["openchamber", "muse"];

export function parsePlatform(v: Json | undefined): string | null {
  if (v === undefined || v === null) return null;
  if (typeof v !== "string") {
    throw new Error(`invalid platform ${JSON.stringify(v)} (expected "openchamber" or "muse")`);
  }
  const p = v.trim();
  if (p === "") return null;
  if (PLATFORM_FAMILIES.includes(p)) return p;
  throw new Error(`invalid platform ${JSON.stringify(p)} (expected "openchamber" or "muse")`);
}

// ---------------------------------------------------------------------------
// Events and audit marks
// ---------------------------------------------------------------------------

async function emit(
  store: QueueStore,
  env: QueueEnv,
  worker: string | null,
  taskId: number | null,
  kind: string,
  detail: JsonObject,
): Promise<void> {
  const d = env.bindingId ? { ...detail, binding_id: env.bindingId } : detail;
  await store.appendEvent(worker, taskId, kind, d, nowIso(env));
}

function auditMarks(task: TaskRow): JsonObject {
  const progress = isObj(task.progress) ? task.progress : {};
  return {
    task_id: task.id,
    queue: task.queue,
    pool: task.queue,
    platform: task.platform,
    lane_id: task.lane_id,
    model_provider: task.claim_provider,
    model_id: task.claim_model,
    model_variant: task.claim_variant,
    session_id: typeof progress["session_id"] === "string" ? progress["session_id"] : null,
  };
}

async function emitMarked(
  store: QueueStore,
  env: QueueEnv,
  worker: string | null,
  task: TaskRow,
  kind: string,
  detail: JsonObject,
): Promise<void> {
  await emit(store, env, worker, task.id, kind, mergeObj(auditMarks(task), detail));
}

function progressOf(task: TaskRow): JsonObject {
  return isObj(task.progress) ? task.progress : {};
}

function progressStage(progress: JsonObject): string | null {
  if (typeof progress["stage"] === "string") return progress["stage"];
  const lc = progress["last_checkpoint"];
  if (isObj(lc) && typeof lc["stage"] === "string") return lc["stage"];
  return null;
}

function sessionIdOf(progress: JsonObject): string | null {
  const sid = progress["session_id"];
  return typeof sid === "string" ? sid : null;
}

/** A session mark is present when session_id is neither absent nor
 * null (the native is_none_or(is_null) test — a non-string value
 * still counts as a mark). */
function sessionMarkPresent(progress: JsonObject): boolean {
  return progress["session_id"] !== undefined && progress["session_id"] !== null;
}

function handoffShape(progress: JsonObject): boolean {
  const stage = progressStage(progress);
  return progress["lane"] === "opencode" && (stage === "handed_off" || stage === "launch_failed");
}

function isHandedOff(task: TaskRow): boolean {
  if (task.status !== "handed_off") return false;
  const progress = progressOf(task);
  return progress["lane"] === "opencode" && !sessionMarkPresent(progress);
}

/** clear_binding: strip the session binding from progress,
 * recording where it went. Returns [progress, clearedSessionId]. */
function clearBinding(progress: Json, via: string, env: QueueEnv): [JsonObject, string | null] {
  const p = obj(progress);
  if (typeof p["session_id"] !== "string") return [p, null];
  const old = p["session_id"];
  delete p["session_id"];
  delete p["launched_by"];
  p["session_cleared"] = { session_id: old, cleared_at: nowIso(env), via };
  return [p, old];
}

function clearedSessionId(task: TaskRow): string | null {
  const cleared = progressOf(task)["session_cleared"];
  if (isObj(cleared) && typeof cleared["session_id"] === "string") return cleared["session_id"];
  return null;
}

async function onBindingCleared(
  store: QueueStore,
  env: QueueEnv,
  worker: string | null,
  task: TaskRow,
  sessionId: string,
  via: string,
): Promise<void> {
  const ledger = await store.getLedger(task.id);
  if (ledger && ledger.session_id !== null) {
    await store.updateLedger(task.id, { session_id: null, updated_at: nowIso(env) });
  }
  await emit(store, env, worker, task.id, "session_binding_cleared", { session_id: sessionId, via });
  await emit(store, env, worker, task.id, "session_unbound", { session_id: sessionId, via });
}

async function recordSessionBound(
  store: QueueStore,
  env: QueueEnv,
  worker: string,
  task: TaskRow,
  sessionId: string,
  trigger: string,
): Promise<void> {
  await emitMarked(store, env, worker, task, "session_bound", { session_id: sessionId, trigger });
}

async function recordSessionUnbound(
  store: QueueStore,
  env: QueueEnv,
  worker: string,
  task: TaskRow,
  sessionId: string,
  trigger: string,
): Promise<void> {
  await emitMarked(store, env, worker, task, "session_unbound", { session_id: sessionId, trigger });
}

export interface ClaimedModel {
  provider: string;
  model: string;
  variant: string | null;
  sessionId: string | null;
}

export function parseClaimModel(req: Req): ClaimedModel | null {
  const field = (name: string): string | null => {
    const v = req[name];
    if (typeof v !== "string") return null;
    const t = v.trim();
    return t === "" ? null : t;
  };
  const provider = field("model_provider");
  const model = field("model_id");
  const variant = field("model_variant");
  const sessionId = typeof req["session_id"] === "string" ? req["session_id"] : null;
  if (provider === null && model === null) {
    if (variant !== null) {
      throw new Error("model_variant requires model_provider and model_id");
    }
    return null;
  }
  if (provider === null) {
    throw new Error(
      "model_id requires model_provider (the claim-model stamp names the serving leaf, provider and model together)",
    );
  }
  if (model === null) {
    throw new Error(
      "model_provider requires model_id (the claim-model stamp names the serving leaf, provider and model together)",
    );
  }
  return { provider, model, variant, sessionId };
}

async function stampClaimModel(
  store: QueueStore,
  env: QueueEnv,
  worker: string,
  taskId: number,
  model: ClaimedModel,
  trigger: string,
): Promise<void> {
  await store.updateTask(taskId, {
    claim_provider: model.provider,
    claim_model: model.model,
    claim_variant: model.variant,
    claim_session_id: model.sessionId,
    updated_at: nowIso(env),
  });
  const row = await store.getTask(taskId);
  if (!row) return;
  await emitMarked(store, env, worker, row, "model_stamp", {
    session_id: model.sessionId,
    provider: model.provider,
    model: model.model,
    variant: model.variant,
    trigger,
  });
}

// ---------------------------------------------------------------------------
// The claim guard (#5444) and quarantine
// ---------------------------------------------------------------------------

function payloadMissing(parsed: Json): boolean {
  if (parsed === null || parsed === undefined) return true;
  if (isObj(parsed)) return Object.keys(parsed).length === 0;
  return false;
}

function claimGuardReason(env: QueueEnv, row: TaskRow): string | null {
  if (payloadMissing(row.payload)) {
    return "quarantined by claim path: payload missing/empty (#5444)";
  }
  const [errors] = validatePacket(row as unknown as Json, env.nowEpoch());
  if (errors.length > 0) {
    return `quarantined by claim path: packet failed validation (#5444): ${errors.join("; ")}`;
  }
  return null;
}

async function quarantineTask(store: QueueStore, env: QueueEnv, taskId: number, reason: string): Promise<void> {
  await store.updateTask(taskId, {
    status: "blocked",
    worker_id: null,
    lease_until: null,
    last_error: reason,
    updated_at: nowIso(env),
  });
  await store.deleteLease(taskId);
  await emit(store, env, null, taskId, "blocked", { reason, via: "claim_payload_quarantine" });
}

// ---------------------------------------------------------------------------
// Repo identity, requirements, filters
// ---------------------------------------------------------------------------

function taskPayload(row: { payload: Json }): JsonObject {
  return isObj(row.payload) ? row.payload : {};
}

export function taskRepoIdentity(row: { queue: string; payload: Json }): string | null {
  const payload = taskPayload(row as { payload: Json });
  const repo = payload["repo"];
  if (typeof repo === "string" && repo !== "") return repo;
  let q = row.queue;
  if (q.startsWith("repo-health-")) q = q.slice("repo-health-".length);
  q = q.split("-pilot").join("").split("-shadow").join("");
  return q.includes("/") ? q : null;
}

function taskImplementationRepo(row: TaskRow): string | null {
  const target = taskPayload(row)["implementation_repo"];
  if (typeof target === "string" && target !== "") return target;
  return taskRepoIdentity(row);
}

export interface ClaimerCtx {
  family: string | null;
  lane: string | null;
  worker: string;
  pool: string | null;
  model: ClaimedModel | null;
  remaining: number | null;
}

function taskRequirementsUnmet(row: TaskRow, claimer: ClaimerCtx): string | null {
  const requires = taskPayload(row)["requires"];
  if (!isObj(requires)) return null;
  const platform = requires["platform"];
  if (typeof platform === "string" && claimer.family !== platform) {
    return `task requires platform ${platform}`;
  }
  const lane = requires["lane"];
  if (typeof lane === "string" && claimer.lane !== lane) {
    return `task requires lane ${lane}`;
  }
  const pool = requires["pool"];
  if (typeof pool === "string" && claimer.pool !== pool) {
    return `task requires pool ${pool}`;
  }
  const model = requires["model"];
  if (typeof model === "string") {
    const met =
      claimer.model !== null &&
      (claimer.model.model === model || `${claimer.model.provider}/${claimer.model.model}` === model);
    if (!met) return `task requires model ${model}`;
  }
  return null;
}

function requiredBudget(row: TaskRow): number | null {
  if (row.required_budget_minutes !== null) return row.required_budget_minutes;
  return intOrNull(taskPayload(row)["required_budget_minutes"]);
}

// --- The claim filter language (support.rs parse_filter, ported).

type Tok =
  | { t: "lparen" }
  | { t: "rparen" }
  | { t: "comma" }
  | { t: "word"; v: string }
  | { t: "str"; v: string }
  | { t: "op"; v: "=" | "!=" | "<" | "<=" | ">" | ">=" };

function tokDebug(tok: Tok | undefined): string {
  if (!tok) return "end of input";
  switch (tok.t) {
    case "lparen":
      return "LParen";
    case "rparen":
      return "RParen";
    case "comma":
      return "Comma";
    case "word":
      return `Word(${JSON.stringify(tok.v)})`;
    case "str":
      return `Str(${JSON.stringify(tok.v)})`;
    case "op":
      return tok.v === "="
        ? "Eq"
        : tok.v === "!="
          ? "Ne"
          : tok.v === "<"
            ? "Lt"
            : tok.v === "<="
              ? "Le"
              : tok.v === ">"
                ? "Gt"
                : "Ge";
  }
}

function tokenizeFilter(input: string): Tok[] {
  const toks: Tok[] = [];
  const chars = [...input];
  let i = 0;
  while (i < chars.length) {
    const c = chars[i];
    if (c === " " || c === "\t" || c === "\n" || c === "\r") {
      i++;
      continue;
    }
    if (c === "(") {
      toks.push({ t: "lparen" });
      i++;
      continue;
    }
    if (c === ")") {
      toks.push({ t: "rparen" });
      i++;
      continue;
    }
    if (c === ",") {
      toks.push({ t: "comma" });
      i++;
      continue;
    }
    if (c === "=") {
      toks.push({ t: "op", v: "=" });
      i++;
      continue;
    }
    if (c === "!") {
      if (chars[i + 1] === "=") {
        toks.push({ t: "op", v: "!=" });
        i += 2;
        continue;
      }
      throw new Error("filter: '!' is only valid as part of '!='");
    }
    if (c === "<") {
      if (chars[i + 1] === "=") {
        toks.push({ t: "op", v: "<=" });
        i += 2;
      } else {
        toks.push({ t: "op", v: "<" });
        i++;
      }
      continue;
    }
    if (c === ">") {
      if (chars[i + 1] === "=") {
        toks.push({ t: "op", v: ">=" });
        i += 2;
      } else {
        toks.push({ t: "op", v: ">" });
        i++;
      }
      continue;
    }
    if (c === '"' || c === "'") {
      const quote = c;
      let j = i + 1;
      let value = "";
      let closed = false;
      while (j < chars.length) {
        if (chars[j] === quote) {
          closed = true;
          break;
        }
        value += chars[j];
        j++;
      }
      if (!closed) throw new Error("filter: unterminated quoted value");
      toks.push({ t: "str", v: value });
      i = j + 1;
      continue;
    }
    if (/[A-Za-z0-9_\-./:#@*]/.test(c)) {
      let j = i;
      let value = "";
      while (j < chars.length && /[A-Za-z0-9_\-./:#@*]/.test(chars[j])) {
        value += chars[j];
        j++;
      }
      toks.push({ t: "word", v: value });
      i = j;
      continue;
    }
    throw new Error(`filter: unexpected character ${JSON.stringify(c)}`);
  }
  return toks;
}

type FilterExpr =
  | { type: "or"; l: FilterExpr; r: FilterExpr }
  | { type: "and"; l: FilterExpr; r: FilterExpr }
  | { type: "not"; e: FilterExpr }
  | { type: "cmp"; field: string; op: string; values: string[] };

const FILTER_FIELDS = ["repo", "queue", "pool", "platform", "label", "kind", "priority", "lane", "model"];

class FilterParser {
  private pos = 0;
  constructor(private toks: Tok[]) {}

  private peek(): Tok | undefined {
    return this.toks[this.pos];
  }

  private next(): Tok | undefined {
    return this.toks[this.pos++];
  }

  private peekWord(word: string): boolean {
    const t = this.peek();
    return t?.t === "word" && t.v.toUpperCase() === word;
  }

  parse(): FilterExpr {
    if (this.toks.length === 0) throw new Error("filter: empty expression");
    const expr = this.parseOr();
    if (this.pos < this.toks.length) throw new Error("filter: unexpected trailing input");
    validateFilterExpr(expr);
    return expr;
  }

  private parseOr(): FilterExpr {
    let l = this.parseAnd();
    while (this.peekWord("OR")) {
      this.next();
      const r = this.parseAnd();
      l = { type: "or", l, r };
    }
    return l;
  }

  private parseAnd(): FilterExpr {
    let l = this.parseUnary();
    while (this.peekWord("AND")) {
      this.next();
      const r = this.parseUnary();
      l = { type: "and", l, r };
    }
    return l;
  }

  private parseUnary(): FilterExpr {
    if (this.peekWord("NOT")) {
      this.next();
      return { type: "not", e: this.parseUnary() };
    }
    return this.parsePrimary();
  }

  private parsePrimary(): FilterExpr {
    const t = this.peek();
    if (t?.t === "lparen") {
      this.next();
      const e = this.parseOr();
      if (this.next()?.t !== "rparen") throw new Error("filter: expected ')'");
      return e;
    }
    return this.parseComparison();
  }

  private parseValue(): string {
    const t = this.next();
    if (t?.t === "word" || t?.t === "str") return t.v;
    throw new Error(`filter: expected a value, found ${tokDebug(t)}`);
  }

  private parseComparison(): FilterExpr {
    const fieldTok = this.next();
    if (fieldTok?.t !== "word") {
      throw new Error(`filter: expected a field name, found ${tokDebug(fieldTok)}`);
    }
    const field = fieldTok.v.toLowerCase();
    if (!FILTER_FIELDS.includes(field)) {
      throw new Error(
        `filter: unknown field ${JSON.stringify(fieldTok.v)} (fields: repo, queue, pool, platform, label, kind, priority, lane, model)`,
      );
    }
    let negated = false;
    if (this.peekWord("NOT")) {
      this.next();
      negated = true;
    }
    if (this.peekWord("IN")) {
      this.next();
      if (this.next()?.t !== "lparen") throw new Error("filter: expected '(' after IN");
      const values = [this.parseValue()];
      while (this.peek()?.t === "comma") {
        this.next();
        values.push(this.parseValue());
      }
      if (this.next()?.t !== "rparen") {
        throw new Error("filter: expected ')' after the IN list");
      }
      return { type: "cmp", field, op: negated ? "notin" : "in", values };
    }
    if (negated) {
      throw new Error(`filter: expected an operator after ${field}, found ${tokDebug(this.peek())}`);
    }
    const opTok = this.next();
    if (opTok?.t !== "op") {
      throw new Error(`filter: expected an operator after ${field}, found ${tokDebug(opTok)}`);
    }
    const op =
      opTok.v === "="
        ? "eq"
        : opTok.v === "!="
          ? "ne"
          : opTok.v === "<"
            ? "lt"
            : opTok.v === "<="
              ? "le"
              : opTok.v === ">"
                ? "gt"
                : "ge";
    return { type: "cmp", field, op, values: [this.parseValue()] };
  }
}

function validateFilterExpr(e: FilterExpr): void {
  if (e.type === "or" || e.type === "and") {
    validateFilterExpr(e.l);
    validateFilterExpr(e.r);
    return;
  }
  if (e.type === "not") {
    validateFilterExpr(e.e);
    return;
  }
  if (e.values.length === 0) throw new Error("filter: a comparison needs at least one value");
  if (e.op !== "in" && e.op !== "notin" && e.values.length > 1) {
    throw new Error("filter: only IN takes multiple values");
  }
  if (e.field === "priority") {
    for (const v of e.values) {
      if (!/^[+-]?[0-9]+$/.test(v)) {
        throw new Error(`filter: priority value ${JSON.stringify(v)} is not an integer`);
      }
    }
  } else if (e.op === "lt" || e.op === "le" || e.op === "gt" || e.op === "ge") {
    throw new Error("filter: ordering comparisons are only valid on priority");
  }
}

export function parseFilter(input: string): FilterExpr {
  return new FilterParser(tokenizeFilter(input)).parse();
}

function filterMatches(e: FilterExpr, row: TaskRow): boolean {
  switch (e.type) {
    case "or":
      return filterMatches(e.l, row) || filterMatches(e.r, row);
    case "and":
      return filterMatches(e.l, row) && filterMatches(e.r, row);
    case "not":
      return !filterMatches(e.e, row);
    case "cmp":
      return cmpMatches(e, row);
  }
}

function cmpMatches(e: { field: string; op: string; values: string[] }, row: TaskRow): boolean {
  const payload = taskPayload(row);
  if (e.field === "label") {
    const labels = payload["labels"];
    const list = Array.isArray(labels) ? labels.filter((l): l is string => typeof l === "string") : [];
    const any = e.values.some((v) => list.includes(v));
    return e.op === "eq" || e.op === "in" ? any : e.op === "ne" || e.op === "notin" ? !any : false;
  }
  if (e.field === "priority") {
    const subject = row.priority;
    const nums = e.values.map((v) => Number(v));
    switch (e.op) {
      case "eq":
        return subject !== null && nums.some((n) => n === subject);
      case "ne":
        return subject === null || !nums.some((n) => n === subject);
      case "in":
        return subject !== null && nums.some((n) => n === subject);
      case "notin":
        return subject === null || !nums.some((n) => n === subject);
      case "lt":
        return subject !== null && subject < nums[0];
      case "le":
        return subject !== null && subject <= nums[0];
      case "gt":
        return subject !== null && subject > nums[0];
      case "ge":
        return subject !== null && subject >= nums[0];
      default:
        return false;
    }
  }
  let subject: string | null = null;
  switch (e.field) {
    case "repo":
      subject = taskImplementationRepo(row);
      break;
    case "queue":
    case "pool":
      subject = row.queue;
      break;
    case "platform":
      subject = row.platform;
      break;
    case "kind":
      subject = typeof payload["kind"] === "string" ? payload["kind"] : null;
      break;
    case "lane": {
      const r = payload["requires"];
      subject = isObj(r) && typeof r["lane"] === "string" ? r["lane"] : null;
      break;
    }
    case "model": {
      const r = payload["requires"];
      subject = isObj(r) && typeof r["model"] === "string" ? r["model"] : null;
      break;
    }
  }
  const matches = (v: string): boolean => {
    if (subject === null) return false;
    if (e.field === "repo") return subject === v || subject.endsWith(`/${v}`);
    return subject === v;
  };
  switch (e.op) {
    case "eq":
      return e.values.some(matches);
    case "in":
      return e.values.some(matches);
    case "ne":
      return subject === null || !e.values.some(matches);
    case "notin":
      return subject === null || !e.values.some(matches);
    default:
      return false;
  }
}

// ---------------------------------------------------------------------------
// Claim machinery
// ---------------------------------------------------------------------------

interface ClaimScope {
  queue: string | null;
  filter: FilterExpr | null;
  claimer: ClaimerCtx;
}

function platformLimitInvalid(limit: string | null, reason: string | null): boolean {
  return limit !== null && limit.trim() !== "" && (reason === null || reason.trim() === "");
}

function platformLimitError(limit: string | null, reason: string | null): string | null {
  const limitBlank = limit === null || limit.trim() === "";
  const reasonBlank = reason === null || reason.trim() === "";
  if (limitBlank && !reasonBlank) {
    return "platform_limit_reason requires a platform_limit to limit";
  }
  if (!limitBlank) {
    parsePlatform(limit as unknown as Json); // propagates the parse error
    if (reasonBlank) {
      return `a platform limitation requires a recorded reason (--limit-reason): a task is limited to '${limit}' only for a good reason, recorded on the task`;
    }
  }
  return null;
}

function platformLimitRefusal(limit: string | null, reason: string | null, family: string | null): string | null {
  if (limit === null || limit.trim() === "" || platformLimitInvalid(limit, reason)) {
    return null;
  }
  if (family === limit) return null;
  if (family !== null) {
    return `task is limited to platform '${limit}' (reason: ${reason}); a '${family}' transfer-claim cannot take it`;
  }
  return `task is limited to platform '${limit}' (reason: ${reason}); the transfer-claim must declare its platform family to take it`;
}

async function scopeMatch(
  store: QueueStore,
  row: TaskRow,
  scope: ClaimScope,
  withPlatformLimit: boolean,
): Promise<boolean> {
  if (scope.queue !== null && row.queue !== scope.queue) return false;
  if (scope.filter && !filterMatches(scope.filter, row)) return false;
  if (taskRequirementsUnmet(row, scope.claimer) !== null) return false;
  if (withPlatformLimit) {
    const ledger = await store.getLedger(row.id);
    if (
      ledger &&
      ledger.platform_limit !== null &&
      ledger.platform_limit !== "" &&
      ledger.platform_limit_reason !== null &&
      ledger.platform_limit_reason !== "" &&
      (scope.claimer.family === null || ledger.platform_limit !== scope.claimer.family)
    ) {
      return false;
    }
  }
  return true;
}

/** #13091's parked-term exclusion, ported (#16424): a parked row
 * whose ready_condition names a broker-owned condition
 * (task_terminal / task_status / event_seen) or a person's answer
 * (person_answer) is not the default pick's to release on its
 * timer — the park-revalidation sweeper (not ported) and verbWake
 * own those releases. Serving them on the clock hands work to a
 * lane that can only re-park it (the 2026-11-23 double-serve
 * incidents). Mirrors the broker's PARKED_TERM_EXCLUSION SQL
 * (turso_queue/claim.rs): a missing ready_condition, or one
 * without a string kind, reads as 'time' and stays timer-eligible. */
const PARKED_TERM_EXCLUDED_KINDS: ReadonlySet<string> = new Set([
  "task_terminal",
  "task_status",
  "event_seen",
  "person_answer",
]);

function parkedTermExcluded(row: TaskRow): boolean {
  const kind = isObj(row.ready_condition) ? row.ready_condition["kind"] : undefined;
  return PARKED_TERM_EXCLUDED_KINDS.has(typeof kind === "string" ? kind : "time");
}

function eligibleDefault(row: TaskRow, now: string, claimer: ClaimerCtx): boolean {
  if (row.manual_only) return false;
  const required = requiredBudget(row);
  const remaining = claimer.remaining ?? -1;
  const gate = required === null || remaining >= required;
  const bypass = required !== null && remaining >= required;
  const due = row.not_before === null || row.not_before <= now;
  let live = false;
  if (row.status === "queued" && row.attempts < row.max_attempts && due) {
    live = gate;
  } else if (
    row.status === "parked" &&
    !parkedTermExcluded(row) &&
    ((row.not_before !== null && row.not_before <= now) || (row.wait_kind === "capacity" && bypass))
  ) {
    live = gate;
  }
  return live || isHandedOff(row);
}

function payloadNonEmpty(row: TaskRow): boolean {
  return !payloadMissing(row.payload);
}

/** expire_leases: claimed rows whose lease lapsed return to the
 * queue (or the hand-off sink), or fail at the attempt cap. */
async function expireLeases(store: QueueStore, env: QueueEnv): Promise<number> {
  const now = nowIso(env);
  let expired = 0;
  // Bounded CF-2b scan (#14987): claimed-expired rows only, via the
  // (status, lease_until) index — never a full task load.
  const rows = await store.claimedExpired(now);
  for (const row of rows) {
    const toSink = handoffShape(progressOf(row));
    const [progress, cleared] = clearBinding(row.progress, "expire_leases", env);
    const atCap = !toSink && row.attempts >= row.max_attempts;
    const set: Partial<TaskRow> = atCap
      ? {
          status: "failed",
          worker_id: null,
          lease_until: null,
          last_error: `lease expired at attempt cap (${row.attempts}/${row.max_attempts})`,
          progress,
          updated_at: now,
        }
      : toSink
        ? {
            status: "handed_off",
            worker_id: null,
            lease_until: null,
            not_before: null,
            park_kind: null,
            wait_kind: null,
            ready_condition: null,
            progress,
            updated_at: now,
          }
        : {
            status: "queued",
            worker_id: null,
            lease_until: null,
            progress,
            updated_at: now,
          };
    const updated = await store.conditionalUpdateTask(row.id, { status: "claimed", lease_until: row.lease_until }, set);
    if (!updated) continue;
    if (atCap) {
      await emit(store, env, row.worker_id, row.id, "lease_expired_at_cap", {
        via: "expire_leases",
        attempts: row.attempts,
        max_attempts: row.max_attempts,
        cleared_session_id: cleared,
      });
    } else {
      expired += 1;
      await emit(store, env, row.worker_id, row.id, "lease_expired", {
        via: "expire_leases",
        cleared_session_id: cleared,
        return: toSink ? "handed_off" : "queued",
      });
    }
    if (cleared) {
      const fresh = await store.getTask(row.id);
      if (fresh) await onBindingCleared(store, env, row.worker_id, fresh, cleared, "expire_leases");
    }
  }
  await store.deleteExpiredLeases(now);
  return expired;
}

async function quarantineSweep(store: QueueStore, env: QueueEnv, queue: string | null): Promise<void> {
  // Bounded scan (#17074): the sweep set is computed by the store
  // (SQL-side on D1/libsql) — loading every task row here exceeded
  // D1's 50 MB response cap on production-shaped data and made
  // every claim on the hosted door fail before it could pick.
  for (const id of await store.missingPayloadTaskIds(queue)) {
    await quarantineTask(store, env, id, "quarantined by claim path: payload missing/empty (#5444)");
  }
}

interface FinishClaimOpts {
  worker: string;
  lane: string | null;
  claimSession: string | null;
  model: ClaimedModel | null;
  stampTrigger: string;
  detail: JsonObject;
}

/** The shared post-claim flow: unbind the previous session, bind
 * the new one, write the lease, stamp the model, touch the worker,
 * and record the claim on the shared event timeline. */
async function finishClaim(store: QueueStore, env: QueueEnv, row: TaskRow, opts: FinishClaimOpts): Promise<TaskRow> {
  const now = nowIso(env);
  let current = row;
  const [progress, cleared] = clearBinding(current.progress, "claim_repo_task", env);
  let nextProgress = progress;
  if (opts.claimSession) {
    nextProgress = { ...nextProgress, session_id: opts.claimSession, launched_by: opts.worker };
  }
  if (cleared || opts.claimSession) {
    await store.updateTask(current.id, { progress: nextProgress, updated_at: now });
    current = (await store.getTask(current.id)) ?? current;
  }
  await store.upsertLease(
    {
      task_id: current.id,
      worker_id: opts.worker,
      lease_until: current.lease_until ?? "",
      heartbeat_at: now,
    },
    { keepWorker: false },
  );
  if (opts.claimSession) {
    await recordSessionBound(store, env, opts.worker, current, opts.claimSession, opts.stampTrigger);
  }
  if (opts.model) {
    await stampClaimModel(store, env, opts.worker, current.id, opts.model, opts.stampTrigger);
    current = (await store.getTask(current.id)) ?? current;
  }
  await store.touchWorker(opts.worker, true, now);
  if (cleared) {
    await onBindingCleared(store, env, opts.worker, current, cleared, "claim_repo_task");
  }
  await emitMarked(store, env, opts.worker, current, "claimed", {
    ...opts.detail,
    cleared_session_id: cleared,
  });
  return (await store.getTask(current.id)) ?? current;
}

/** #20770: claim-path rows without an allTasks() load. Pages the
 *  bounded listTasksPage reader (queue+status in SQL, 100 rows per
 *  D1 response) so no single D1 result can exceed the 50 MB cap,
 *  however large the terminal history grows. Offset paging is safe
 *  here: the pick re-scans after a race and the conditional update
 *  decides the claim. */
async function claimScanTasks(store: QueueStore, queue: string | null, statuses: string[]): Promise<TaskRow[]> {
  const out: TaskRow[] = [];
  for (const status of statuses) {
    for (let offset = 0; ; offset += 100) {
      const page = await store.listTasksPage({
        ...(queue !== null ? { queue } : {}),
        status,
        order: "list",
        limit: 100,
        offset,
      });
      out.push(...page.rows);
      if (page.rows.length < 100) break;
    }
  }
  return out;
}

const MAX_CLAIM_RACE_LOSSES = 32;
const MAX_CLAIM_QUARANTINES_PER_CALL = 512;

async function claimPickOnce(
  store: QueueStore,
  env: QueueEnv,
  scope: ClaimScope,
  pickMode: "default" | "handoff",
  leaseSeconds: number,
  claimSession: string | null,
  model: ClaimedModel | null,
): Promise<TaskRow | null> {
  const now = nowIso(env);
  let skipped = 0;
  let quarantined = 0;
  for (;;) {
    if (skipped > MAX_CLAIM_RACE_LOSSES || quarantined > MAX_CLAIM_QUARANTINES_PER_CALL) {
      return null;
    }
    const candidates: TaskRow[] = [];
    for (const t of await claimScanTasks(
      store,
      scope.queue,
      pickMode === "handoff" ? ["handed_off"] : ["queued", "parked", "handed_off"],
    )) {
      if (
        !t.manual_only &&
        payloadNonEmpty(t) &&
        (pickMode === "handoff" ? isHandedOff(t) : eligibleDefault(t, now, scope.claimer)) &&
        (await scopeMatch(store, t, scope, true))
      ) {
        candidates.push(t);
      }
    }
    candidates.sort(
      (a, b) =>
        (a.priority === null ? 1 : 0) - (b.priority === null ? 1 : 0) ||
        (a.priority ?? 0) - (b.priority ?? 0) ||
        (a.created_at < b.created_at ? -1 : a.created_at > b.created_at ? 1 : 0) ||
        a.id - b.id,
    );
    const cand = candidates[0];
    if (!cand) return null;
    const leaseUntil = iso(env.nowEpoch() + leaseSeconds);
    const updated = await store.conditionalUpdateTask(
      cand.id,
      {
        status: cand.status,
        worker_id: cand.worker_id,
        attempts: cand.attempts,
        lease_until: cand.lease_until,
      },
      {
        status: "claimed",
        worker_id: scope.claimer.worker,
        claimed_at: now,
        lease_until: leaseUntil,
        attempts: cand.status === "parked" || cand.status === "handed_off" ? cand.attempts : cand.attempts + 1,
        lane_id: scope.claimer.lane,
        platform: scope.claimer.family ?? cand.platform,
        park_kind: null,
        wait_kind: null,
        not_before: null,
        required_budget_minutes: null,
        updated_at: now,
      },
    );
    if (!updated) {
      skipped++;
      continue;
    }
    const row = await store.getTask(cand.id);
    if (!row) return null;
    const guard = claimGuardReason(env, row);
    if (guard) {
      await quarantineTask(store, env, row.id, guard);
      quarantined++;
      continue;
    }
    return await finishClaim(store, env, row, {
      worker: scope.claimer.worker,
      lane: scope.claimer.lane,
      claimSession,
      model,
      stampTrigger: "claim",
      detail: {
        lease_seconds: leaseSeconds,
        via: "claim_repo_task_turso",
        lane_id: scope.claimer.lane,
        platform: scope.claimer.family,
        session_id: claimSession,
        model_provider: model?.provider ?? null,
        model_id: model?.model ?? null,
        model_variant: model?.variant ?? null,
        pick: pickMode === "handoff" ? "handed_off" : "default",
      },
    });
  }
}

function byIdClaimable(row: TaskRow, now: string): boolean {
  if (row.status === "queued") {
    return row.attempts < row.max_attempts && (row.not_before === null || row.not_before <= now);
  }
  if (row.status === "handed_off") return isHandedOff(row);
  // Parked rows are never by-id claimable (as natively), so the
  // #13091 parked-term exclusion (#16424) holds here a fortiori:
  // a broker-owned-condition or person_answer park leaves only
  // via wake, never via a by-id claim on its timer.
  return false;
}

function liveClaimHolder(row: TaskRow, now: string): boolean {
  return row.status === "claimed" && row.lease_until !== null && row.lease_until >= now;
}

async function claimById(
  store: QueueStore,
  env: QueueEnv,
  scope: ClaimScope,
  taskId: number,
  leaseSeconds: number,
  claimSession: string | null,
  model: ClaimedModel | null,
): Promise<TaskRow | null> {
  const now = nowIso(env);
  const row = await store.getTask(taskId);
  if (!row) return null;
  if (scope.queue !== null && row.queue !== scope.queue) return null;
  const guard = claimGuardReason(env, row);
  if (guard) {
    await quarantineTask(store, env, row.id, guard);
    return null;
  }
  let ledger = await store.getLedger(taskId);
  if (ledger && platformLimitInvalid(ledger.platform_limit, ledger.platform_limit_reason)) {
    await store.updateLedger(taskId, {
      platform_limit: null,
      platform_limit_reason: null,
      updated_at: now,
    });
    ledger = await store.getLedger(taskId);
  }
  if (
    ledger &&
    platformLimitRefusal(ledger.platform_limit, ledger.platform_limit_reason, scope.claimer.family) !== null
  ) {
    return null;
  }
  if (!byIdClaimable(row, now)) {
    if (liveClaimHolder(row, now)) {
      try {
        await emit(store, env, scope.claimer.worker, row.id, "claim_refused", {
          via: "claim_by_id",
          reason: "already_claimed",
          holder_worker_id: row.worker_id,
          holder_lane_id: row.lane_id,
          holder_lease_until: row.lease_until,
          claimer_lane_id: scope.claimer.lane,
        });
      } catch {
        // The refusal event is best-effort (native: let _ =).
      }
    }
    return null;
  }
  if (taskRequirementsUnmet(row, scope.claimer) !== null) return null;
  const updated = await store.conditionalUpdateTask(
    row.id,
    { status: row.status, worker_id: row.worker_id, attempts: row.attempts, queue: row.queue },
    {
      status: "claimed",
      worker_id: scope.claimer.worker,
      claimed_at: now,
      lease_until: iso(env.nowEpoch() + leaseSeconds),
      attempts: row.status === "parked" || row.status === "handed_off" ? row.attempts : row.attempts + 1,
      lane_id: scope.claimer.lane,
      platform: scope.claimer.family ?? row.platform,
      park_kind: null,
      wait_kind: null,
      not_before: null,
      updated_at: now,
    },
  );
  if (!updated) return null;
  const claimed = await store.getTask(taskId);
  if (!claimed) return null;
  return await finishClaim(store, env, claimed, {
    worker: scope.claimer.worker,
    lane: scope.claimer.lane,
    claimSession,
    model,
    stampTrigger: "claim",
    detail: {
      lease_seconds: leaseSeconds,
      via: "claim_repo_task_turso",
      lane_id: scope.claimer.lane,
      by_id: true,
      task_id: taskId,
      platform: scope.claimer.family,
      model_provider: model?.provider ?? null,
      model_id: model?.model ?? null,
      model_variant: model?.variant ?? null,
    },
  });
}

function transferRefusal(
  row: TaskRow,
  fromSession: string,
  claimedEventSession: string | null,
  ledgerSession: string | null,
  newSession: string | null,
  now: string,
): string | null {
  if (row.status !== "claimed") {
    return `task is ${row.status}, not claimed: only a live claim can be transferred`;
  }
  if (row.lease_until === null || row.lease_until <= now) {
    return "the holder's lease is not live: no live claim to transfer";
  }
  if (fromSession.trim() === "") return "from_session is empty";
  const progress = progressOf(row);
  const marks = [
    typeof progress["session_id"] === "string" ? progress["session_id"] : "",
    typeof progress["from_session"] === "string" ? progress["from_session"] : "",
    claimedEventSession ?? "",
  ];
  if (!marks.some((m) => m !== "" && m === fromSession)) {
    return "from_session does not match the current holder's session mark: only the current holder can give this task away";
  }
  for (const existing of [
    typeof progress["session_id"] === "string" ? progress["session_id"] : "",
    ledgerSession ?? "",
  ]) {
    if (existing !== "" && existing !== fromSession && existing !== (newSession ?? "")) {
      return `task is already bound to session ${existing}: a bound launch is not a transfer`;
    }
  }
  return null;
}

async function claimTransfer(
  store: QueueStore,
  env: QueueEnv,
  scope: ClaimScope,
  taskId: number,
  fromSession: string,
  leaseSeconds: number,
  claimSession: string | null,
  model: ClaimedModel | null,
): Promise<TaskRow | null> {
  const now = nowIso(env);
  const row = await store.getTask(taskId);
  if (!row) return null;
  if (scope.queue !== null && row.queue !== scope.queue) return null;
  const guard = claimGuardReason(env, row);
  if (guard) {
    await quarantineTask(store, env, row.id, guard);
    return null;
  }
  const claimedEvents = (await store.eventsForTask(taskId)).filter((e) => e.kind === "claimed");
  const lastClaimed = claimedEvents[claimedEvents.length - 1];
  const claimedEventSession =
    lastClaimed && isObj(lastClaimed.detail) && typeof lastClaimed.detail["session_id"] === "string"
      ? (lastClaimed.detail["session_id"] as string)
      : null;
  let ledger = await store.getLedger(taskId);
  let limitClearedInvalid = false;
  if (ledger && platformLimitInvalid(ledger.platform_limit, ledger.platform_limit_reason)) {
    await store.updateLedger(taskId, {
      platform_limit: null,
      platform_limit_reason: null,
      updated_at: now,
    });
    limitClearedInvalid = true;
    ledger = await store.getLedger(taskId);
  }
  if (ledger) {
    const refusal = platformLimitRefusal(ledger.platform_limit, ledger.platform_limit_reason, scope.claimer.family);
    if (refusal) fail(4, `claim_repo_task: transfer refused: ${refusal}`);
  }
  const unmet = taskRequirementsUnmet(row, scope.claimer);
  if (unmet) fail(4, `claim_repo_task: transfer refused: ${unmet}`);
  const refusal = transferRefusal(row, fromSession, claimedEventSession, ledger?.session_id ?? null, claimSession, now);
  if (refusal) fail(4, `claim_repo_task: transfer refused: ${refusal}`);
  const oldWorker = row.worker_id;
  const oldLane = row.lane_id;
  const oldProgress = progressOf(row);
  const newLane = scope.claimer.lane ?? oldLane;
  const updated = await store.conditionalUpdateTask(
    row.id,
    { status: "claimed", worker_id: oldWorker },
    {
      worker_id: scope.claimer.worker,
      claimed_at: now,
      lease_until: iso(env.nowEpoch() + leaseSeconds),
      lane_id: newLane,
      platform: scope.claimer.family ?? row.platform,
      park_kind: null,
      wait_kind: null,
      not_before: null,
      updated_at: now,
    },
  );
  if (!updated) {
    fail(4, "claim_repo_task: transfer refused: the claim changed under the transfer");
  }
  let current = (await store.getTask(taskId)) as TaskRow;
  await store.upsertLease(
    {
      task_id: taskId,
      worker_id: scope.claimer.worker,
      lease_until: current.lease_until ?? "",
      heartbeat_at: now,
    },
    { keepWorker: false },
  );
  if (claimSession) {
    await store.updateTask(taskId, {
      progress: { ...progressOf(current), session_id: claimSession, launched_by: scope.claimer.worker },
      updated_at: now,
    });
    if (ledger) {
      await store.updateLedger(taskId, { session_id: claimSession, updated_at: now });
    }
    current = (await store.getTask(taskId)) as TaskRow;
    await recordSessionBound(store, env, scope.claimer.worker, current, claimSession, "transfer");
  }
  if (model) {
    await stampClaimModel(store, env, scope.claimer.worker, taskId, model, "transfer");
    current = (await store.getTask(taskId)) as TaskRow;
  }
  await store.touchWorker(scope.claimer.worker, true, now);
  await emitMarked(store, env, scope.claimer.worker, current, "claimed", {
    lease_seconds: leaseSeconds,
    via: "claim_repo_task_transfer",
    transfer: true,
    by_id: true,
    task_id: taskId,
    from_session: fromSession,
    session_id: claimSession,
    previous_worker: oldWorker,
    previous_lane_id: oldLane,
    previous_session_id: sessionIdOf(oldProgress),
    platform_limit: limitClearedInvalid ? null : (ledger?.platform_limit ?? null),
    platform_limit_reason: limitClearedInvalid ? null : (ledger?.platform_limit_reason ?? null),
    platform_limit_cleared_invalid: limitClearedInvalid,
    lane_id: newLane,
    platform: scope.claimer.family,
    model_provider: model?.provider ?? null,
    model_id: model?.model ?? null,
    model_variant: model?.variant ?? null,
  });
  return await store.getTask(taskId);
}

async function budgetSkipSummary(store: QueueStore, scope: ClaimScope, now: string): Promise<Resp> {
  const remaining = scope.claimer.remaining ?? -1;
  const rows: TaskRow[] = [];
  for (const t of await claimScanTasks(store, scope.queue, ["queued", "parked"])) {
    if (!payloadNonEmpty(t)) continue;
    // The native budget query applies queue/filter/requirements
    // scope but not the platform-limit clause.
    if (!(await scopeMatch(store, t, scope, false))) continue;
    const due = t.not_before === null || t.not_before <= now;
    const liveMinusGate =
      (t.status === "queued" && t.attempts < t.max_attempts && due) ||
      (t.status === "parked" && ((t.not_before !== null && t.not_before <= now) || t.wait_kind === "capacity"));
    if (!liveMinusGate) continue;
    const required = requiredBudget(t);
    if (required !== null && required > remaining) rows.push(t);
  }
  let max: number | null = null;
  for (const t of rows) {
    const r = requiredBudget(t);
    if (r !== null && (max === null || r > max)) max = r;
  }
  return { budget_skipped: rows.length, max_required_budget_minutes: max };
}

async function noClaimCounts(store: QueueStore, scope: ClaimScope, now: string): Promise<Resp> {
  const rows: TaskRow[] = [];
  for (const t of await claimScanTasks(store, scope.queue, ["queued", "parked"])) {
    if (payloadNonEmpty(t) && (await scopeMatch(store, t, scope, true))) rows.push(t);
  }
  return {
    queued: rows.filter((t) => t.status === "queued").length,
    at_cap_queued: rows.filter((t) => t.status === "queued" && t.attempts >= t.max_attempts).length,
    queued_not_yet_due: rows.filter(
      (t) => t.status === "queued" && t.attempts < t.max_attempts && t.not_before !== null && t.not_before > now,
    ).length,
    parked_due: rows.filter(
      (t) => t.status === "parked" && ((t.not_before !== null && t.not_before <= now) || t.wait_kind === "capacity"),
    ).length,
  };
}

// ---------------------------------------------------------------------------
// Work identity and label enrichment (enqueue-time dedupe)
// ---------------------------------------------------------------------------

interface WorkIdentity {
  kind: string;
  repo: string;
  issue: number;
  family: string;
  promptId: string | null;
  key: string;
}

function prNumberIn(text: string): number | null {
  const t = text.trim();
  const pullIdx = t.indexOf("/pull/");
  if (pullIdx >= 0) {
    const rest = t.slice(pullIdx + "/pull/".length);
    const digits = /^[0-9]+/.exec(rest);
    if (!digits) return null;
    const n = Number(digits[0]);
    return Number.isSafeInteger(n) ? n : null;
  }
  const hashIdx = t.lastIndexOf("#");
  if (hashIdx < 0) return null;
  const head = t.slice(0, hashIdx);
  const tail = t.slice(hashIdx + 1);
  if (!head.includes("/") || /\s/.test(head)) return null;
  if (tail === "" || !/^[0-9]+$/.test(tail)) return null;
  const n = Number(tail);
  return Number.isSafeInteger(n) ? n : null;
}

function prNumberFromValue(v: Json): number | null {
  if (typeof v === "number") return asI64(v);
  if (typeof v === "string") return prNumberIn(v);
  if (isObj(v)) {
    const n = intOrNull(v["number"]);
    if (n !== null) return n;
    if (typeof v["url"] === "string") return prNumberIn(v["url"]);
  }
  return null;
}

function workIdentity(row: { queue: string; payload: Json }): WorkIdentity | null {
  const payload = taskPayload(row);
  if (payload["dedupe_exempt"] === true) return null;
  const kind = typeof payload["kind"] === "string" ? payload["kind"] : "";
  const family =
    kind === "small_fix"
      ? "fix"
      : kind === "triage"
        ? "triage"
        : kind === "pr_shepherd"
          ? "pr_shepherd"
          : kind === "prompt"
            ? "prompt"
            : null;
  if (family === null) return null;
  const promptObj = payload["prompt"];
  const promptId =
    kind === "prompt" && isObj(promptObj) && typeof promptObj["id"] === "string" ? promptObj["id"] : null;
  if (kind === "prompt" && promptId === null) return null;
  const issueObj = payload["issue"];
  const issue = kind === "prompt" ? 0 : isObj(issueObj) ? intOrNull(issueObj["number"]) : null;
  if (issue === null || (kind !== "prompt" && issue <= 0)) return null;
  const repo = taskRepoIdentity(row);
  if (repo === null) return null;
  let prs: number[] = [];
  if (kind === "pr_shepherd") {
    const collect = (v: Json | undefined) => {
      if (v === undefined) return;
      const n = prNumberFromValue(v);
      if (n !== null && n > 0 && !prs.includes(n)) prs.push(n);
    };
    collect(payload["pr"]);
    const prsRaw = payload["prs"];
    if (Array.isArray(prsRaw)) for (const el of prsRaw) collect(el);
    prs = [...prs].sort((a, b) => a - b);
  }
  const key =
    promptId !== null
      ? `${repo}#${promptId}`
      : `${repo}#${issue}:${family}` + (prs.length > 0 ? `:pr${prs.join(",")}` : "");
  return { kind, repo, issue, family, promptId, key };
}

function dedupeOverride(packet: JsonObject): string | null {
  const payload = packet["payload"];
  const src = isObj(payload) ? payload : packet;
  const v = src["dedupe_override"];
  if (typeof v === "string" && v.trim() !== "") return v.trim();
  return null;
}

function holdsIdentity(store: QueueStore, env: QueueEnv, row: TaskRow, identity: WorkIdentity): boolean {
  if (!LIVE_STATUSES.includes(row.status)) return false;
  const wid = workIdentity(row);
  if (wid === null || wid.key !== identity.key) return false;
  return claimGuardReason(env, row) === null;
}

async function liveIdentityHolder(store: QueueStore, env: QueueEnv, identity: WorkIdentity): Promise<TaskRow | null> {
  // Bounded CF-2b scan (#14987): live-status rows of this payload
  // kind only — never the full 378 MB / 23k-row table that trips
  // the 50 MB D1 response cap. The store filters by status + the
  // top-level payload kind; the key + guard checks below stay in JS
  // (they need the parsed payload and the claim-guard rule).
  const candidates = await store.liveIdentityCandidates(identity.kind, [...LIVE_STATUSES]);
  for (const row of candidates) {
    const payload = taskPayload(row);
    if (payload["kind"] !== identity.kind) continue;
    if (identity.promptId === null) {
      const issueObj = payload["issue"];
      const n = isObj(issueObj) ? intOrNull(issueObj["number"]) : null;
      if (n !== identity.issue) continue;
    }
    if (holdsIdentity(store, env, row, identity)) return row;
  }
  return null;
}

function collisionDetail(holder: TaskRow, identity: WorkIdentity): JsonObject {
  return {
    rule: "open_work_identity",
    identity: identity.key,
    task_id: holder.id,
    status: holder.status,
    queue: holder.queue,
    dedupe_key: holder.dedupe_key,
    hint: 'this work already has a live task; attach follow-ups to it, or file with payload.dedupe_override="<reason>" for a deliberate parallel',
  };
}

function repoFromDedupeKey(key: string | null): string | null {
  if (key === null) return null;
  let rest = key;
  if (rest.startsWith("repo-health:v1:")) rest = rest.slice("repo-health:v1:".length);
  const idx = rest.indexOf(":");
  if (idx < 0) return null;
  const tail = rest.slice(idx + 1);
  const j = tail.indexOf(":issue:");
  if (j < 0) return null;
  const repo = tail.slice(0, j);
  if (repo === "" || repo === tail) return null;
  return repo;
}

function payloadIssueRef(payload: JsonObject, dedupeKey: string | null): { repo: string; number: number } | null {
  const issue = payload["issue"];
  const num = isObj(issue) ? intOrNull(issue["number"]) : null;
  if (num === null || num <= 0) return null;
  let repo: string | null =
    typeof payload["repo"] === "string" && payload["repo"] !== "" ? (payload["repo"] as string) : null;
  if (repo === null && isObj(issue)) {
    repo = typeof issue["repo"] === "string" && issue["repo"] !== "" ? (issue["repo"] as string) : null;
  }
  if (repo === null) repo = repoFromDedupeKey(dedupeKey);
  if (repo === null || !repo.includes("/")) return null;
  return { repo, number: num };
}

/** #12744: mirror the issue's GitHub labels into payload.labels
 * when the packet carries none — the mirror never gates work: a
 * lookup failure is a warning, an absent row is silence. */
async function enrichPayloadLabels(
  store: QueueStore,
  payload: Json,
  dedupeKey: string | null,
  warnings: string[] | null,
): Promise<void> {
  if (!isObj(payload)) return;
  if (Array.isArray(payload["labels"])) return;
  const ref = payloadIssueRef(payload, dedupeKey);
  if (ref === null) return;
  let labels: string[] | null;
  try {
    labels = await store.mirrorLabels(ref.repo, ref.number);
  } catch (e) {
    warnings?.push(`payload.labels: GitHub mirror enrichment skipped (${e instanceof Error ? e.message : String(e)})`);
    return;
  }
  if (labels === null) return;
  const strings = labels.filter((l) => typeof l === "string");
  if (strings.length === 0) return;
  payload["labels"] = strings;
}

function dedupePartition(rows: TaskRow[]): { live: TaskRow | null; terminal: TaskRow | null } {
  let live: TaskRow | null = null;
  let terminal: TaskRow | null = null;
  for (const row of rows) {
    if (LIVE_STATUSES.includes(row.status)) {
      if (live === null) live = row;
    } else if (TERMINAL_STATUSES.includes(row.status)) {
      terminal = row;
    }
  }
  return { live, terminal };
}

function emptyTaskRow(fields: Partial<TaskRow> & { queue: string }): Omit<TaskRow, "id"> {
  return {
    manual_only: false,
    metadata: {},
    title: null,
    body: null,
    payload: {},
    dedupe_key: null,
    priority: null,
    status: "queued",
    not_before: null,
    worker_id: null,
    claimed_at: null,
    lease_until: null,
    lane_id: null,
    platform: null,
    attempts: 0,
    max_attempts: 1000,
    claim_provider: null,
    claim_model: null,
    claim_variant: null,
    claim_session_id: null,
    resume_session_id: null,
    progress: {},
    result: {},
    last_error: null,
    park_kind: null,
    wait_kind: null,
    ready_condition: null,
    required_budget_minutes: null,
    last_checked_at: null,
    check_outcome: null,
    created_at: "",
    updated_at: "",
    completed_at: null,
    blocked_deps: null,
    dep_next_recheck_at: null,
    dep_blocked_until: null,
    dep_recheck_seconds: null,
    resolution: null,
    resolution_category: null,
    resolution_substatus: null,
    resolution_reason: null,
    resolution_ref: null,
    resolved_by: null,
    resolved_at: null,
    ...fields,
  };
}

// ---------------------------------------------------------------------------
// Verbs: validate / enqueue / claim
// ---------------------------------------------------------------------------

function verbValidate(env: QueueEnv, req: Req): Resp {
  const packet = (req["packet"] ?? null) as Json;
  const [errors, warnings] = validatePacket(packet, env.nowEpoch());
  return ok({ errors, warnings });
}

async function verbEnqueue(store: QueueStore, env: QueueEnv, req: Req): Promise<Resp> {
  const now = nowIso(env);
  const packetRaw = (req["packet"] ?? null) as Json;
  const [errors, warnings0] = validatePacket(packetRaw, env.nowEpoch());
  if (errors.length > 0) {
    return {
      ok: false,
      exit: 2,
      error: `packet validation failed (${errors.length} error(s))`,
      errors,
      warnings: warnings0,
    };
  }
  const queue = str(req["queue"]) ?? "";
  if (queue === "") fail(2, "enqueue: queue is required");
  if (queue.endsWith("-shadow") && req["shadow_intent"] !== true) {
    fail(
      2,
      `enqueue: queue ${queue} is a shadow queue; pass shadow_intent (CLI: --shadow-intent) to enqueue there deliberately`,
    );
  }
  const packet = clone(packetRaw) as JsonObject;
  const metadata: JsonObject =
    req["metadata"] === undefined
      ? {}
      : isObj(req["metadata"])
        ? req["metadata"]
        : fail(2, "enqueue: metadata must be a JSON object");
  const warnings = [...warnings0];
  await enrichPayloadLabels(
    store,
    (packet["payload"] ?? null) as Json,
    typeof packet["dedupe_key"] === "string" ? packet["dedupe_key"] : null,
    warnings,
  );
  const task = taskFromPacket(packet, queue);
  let platform: string | null;
  try {
    platform = parsePlatform((req["platform"] ?? packet["platform"]) as Json);
  } catch (e) {
    fail(2, `enqueue: ${e instanceof Error ? e.message : String(e)}`);
  }
  if (req["dry_run"] === true) {
    return ok({ dry_run: true, task: { ...task, platform }, warnings });
  }
  const dedupeKey = typeof task["dedupe_key"] === "string" ? task["dedupe_key"] : null;
  let existing: TaskRow | null = null;
  let predecessor: TaskRow | null = null;
  let collision: JsonObject | null = null;
  if (dedupeKey !== null) {
    const part = dedupePartition(await store.tasksByDedupe(queue, dedupeKey));
    existing = part.live;
    predecessor = part.terminal;
  }
  const identity = workIdentity({ queue, payload: (task["payload"] ?? {}) as Json });
  const override = dedupeOverride(packet);
  if (existing === null && identity !== null && override === null) {
    const holder = await liveIdentityHolder(store, env, identity);
    if (holder) {
      existing = holder;
      collision = collisionDetail(holder, identity);
    }
  }
  if (existing !== null) {
    const resp = ok({ row: existing, rpc: "enqueue_repo_task_turso", warnings });
    if (collision) resp["work_identity_collision"] = collision;
    return resp;
  }
  const progress: JsonObject = predecessor
    ? {
        revived_from: {
          task_id: predecessor.id,
          status: predecessor.status,
          completed_at: predecessor.completed_at,
          revived_at: now,
          via: "enqueue_repo_task_turso",
        },
      }
    : {};
  const row = await store.insertTask(
    emptyTaskRow({
      queue,
      manual_only: task["manual_only"] === true,
      metadata,
      title: typeof task["title"] === "string" ? task["title"] : null,
      body: typeof task["body"] === "string" ? task["body"] : null,
      payload: (task["payload"] ?? {}) as Json,
      dedupe_key: dedupeKey,
      priority: intOrNull(task["priority"]),
      status: "queued",
      not_before: typeof task["not_before"] === "string" ? task["not_before"] : null,
      platform: platform ?? null,
      attempts: 0,
      max_attempts: intOr(task["max_attempts"], 1000),
      progress,
      result: {},
      required_budget_minutes: intOrNull(task["required_budget_minutes"]),
      created_at: now,
      updated_at: now,
    }),
  );
  if (predecessor) {
    const link = (progress["revived_from"] ?? null) as Json;
    await emit(store, env, "enqueue_repo_task", row.id, "task_revived", {
      predecessor: link,
      dedupe_key: dedupeKey,
    });
    await emit(store, env, "enqueue_repo_task", predecessor.id, "revived_by", {
      successor_task_id: row.id,
      dedupe_key: dedupeKey,
    });
  }
  if (override !== null) {
    await emit(store, env, "enqueue_repo_task", row.id, "dedupe_override", {
      reason: override,
      identity: identity?.key ?? null,
    });
  }
  await emit(store, env, "enqueue_repo_task", row.id, "enqueued", {
    queue,
    dedupe_key: dedupeKey,
    manual_only: row.manual_only,
  });
  const resp = ok({ row, rpc: "enqueue_repo_task_turso", warnings });
  if (predecessor) {
    resp["revived_from"] = { task_id: predecessor.id, status: predecessor.status };
  }
  return resp;
}

function scopedQueue(req: Req): string | null {
  const q = str(req["queue"]);
  if (q === undefined || q === "" || q === "*" || q === "all") return null;
  return q;
}

async function verbClaim(store: QueueStore, env: QueueEnv, req: Req): Promise<Resp> {
  const now = nowIso(env);
  const worker = str(req["worker"]) ?? "";
  const queue = scopedQueue(req);
  const lane = rawStr(req["lane"]);
  // Lane preamble: an unknown lane auto-registers unbound; a lane
  // owned by another worker, disabled, or bound to another queue
  // refuses the claim.
  if (lane !== null) {
    let laneRow = await store.getLane(lane);
    if (laneRow === null) {
      await store.insertLane({ lane_id: lane, worker_id: worker, queue: "*", enabled: 1 });
      laneRow = await store.getLane(lane);
    }
    if (laneRow !== null) {
      if (laneRow.worker_id !== worker) {
        fail(4, `claim_repo_task: lane ${lane} belongs to worker ${laneRow.worker_id}, not ${worker}`);
      }
      if (laneRow.enabled === 0) {
        fail(4, `claim_repo_task: lane ${lane} is disabled`);
      }
      const registered = laneRow.queue ?? "";
      if (queue !== null && registered !== "*" && registered !== "all" && registered !== "" && registered !== queue) {
        fail(4, `claim_repo_task: lane ${lane} is for queue ${registered}, not ${queue}`);
      }
    }
  }
  await expireLeases(store, env);
  await quarantineSweep(store, env, queue);

  let filter: FilterExpr | null = null;
  const filterStr = str(req["filter"]);
  if (filterStr !== undefined && filterStr !== "") {
    try {
      filter = parseFilter(filterStr);
    } catch (e) {
      fail(2, `claim_repo_task: bad filter: ${e instanceof Error ? e.message : String(e)}`);
    }
  }
  const pool = rawStr(req["pool"]);
  const leaseSeconds = intOr(req["lease_seconds"], 2700);
  const remaining = intOrNull(req["remaining_budget_minutes"]);
  let family: string | null;
  try {
    family = parsePlatform(req["platform"]);
  } catch (e) {
    fail(2, `claim_repo_task: ${e instanceof Error ? e.message : String(e)}`);
  }
  const claimSession = rawStr(req["session_id"]);
  let model: ClaimedModel | null;
  try {
    model = parseClaimModel(req);
  } catch (e) {
    fail(2, `claim_repo_task: ${e instanceof Error ? e.message : String(e)}`);
  }
  const pickRaw = rawStr(req["pick"]);
  let pickMode: "default" | "handoff" = "default";
  if (pickRaw === "handed_off" || pickRaw === "parked_handoff") {
    pickMode = "handoff";
  } else if (pickRaw !== null) {
    fail(2, `claim_repo_task: unknown pick mode ${JSON.stringify(pickRaw)}`);
  }
  let count = 1;
  if (req["count"] !== undefined && req["count"] !== null) {
    const n = intOrNull(req["count"]);
    if (n === null || n < 1 || n > 5) {
      fail(
        2,
        `claim_repo_task: count ${n ?? JSON.stringify(req["count"])} is out of range: a batch claim takes 1..=5 items (#8217)`,
      );
    }
    count = n;
  }
  const taskId = intOrNull(req["task_id"]);
  const claimer: ClaimerCtx = { family, lane, worker, pool, model, remaining };
  const scope: ClaimScope = { queue, filter, claimer };

  if (count > 1) {
    if (taskId !== null) {
      fail(2, "claim_repo_task: --count cannot be combined with --task: a by-id claim takes exactly one task (#8217)");
    }
    const rows: TaskRow[] = [];
    for (let i = 0; i < count; i++) {
      const row = await claimPickOnce(store, env, scope, pickMode, leaseSeconds, claimSession, model);
      if (row === null) break;
      rows.push(row);
    }
    const resp = ok({ rows, claimed: rows.length, requested: count });
    if (rows.length === 0) Object.assign(resp, await noClaimCounts(store, scope, now));
    return resp;
  }
  if (taskId !== null) {
    const fromSession = rawStr(req["from_session"]);
    const row =
      fromSession !== null
        ? await claimTransfer(store, env, scope, taskId, fromSession, leaseSeconds, claimSession, model)
        : await claimById(store, env, scope, taskId, leaseSeconds, claimSession, model);
    return ok({ row });
  }
  const row = await claimPickOnce(store, env, scope, pickMode, leaseSeconds, claimSession, model);
  if (row !== null) return ok({ row });
  const resp: Resp = { ok: true, row: null };
  if (pickMode === "default") {
    Object.assign(resp, await budgetSkipSummary(store, scope, now));
    Object.assign(resp, await noClaimCounts(store, scope, now));
  }
  return resp;
}

// ---------------------------------------------------------------------------
// The claimed-by guard and the lifecycle verbs
// ---------------------------------------------------------------------------

async function notClaimedReason(store: QueueStore, row: TaskRow | null, worker: string): Promise<string> {
  if (row === null) return "no such task";
  let base: string;
  if (row.status === "claimed" && row.worker_id) {
    base = `it is claimed by ${row.worker_id}`;
  } else {
    base = `it is ${row.status}`;
  }
  if (row.status !== "claimed") {
    const events = (await store.eventsForTask(row.id)).filter(
      (e) => e.kind === "claimed" || e.kind === "lease_expired",
    );
    const last = events[events.length - 1];
    if (last && last.kind === "lease_expired" && last.worker_id === worker) {
      base += `; ${worker}'s lease expired at ${last.created_at} and the task went back to the queue, so claim it again before completing it (heartbeat to keep a lease; checkpoint saves progress but does not renew it)`;
    }
  }
  return base;
}

/** claimed_by: the row, when `worker` holds its live claim —
 * including the foreign-lane rule (two named lanes, neither of
 * them direct/opencode, never share a claim). */
async function claimedBy(store: QueueStore, env: QueueEnv, req: Req, verb: string): Promise<TaskRow> {
  const taskId = intOrNull(req["task_id"]) ?? 0;
  const worker = str(req["worker"]) ?? "";
  const row = await store.getTask(taskId);
  if (row !== null && row.status === "claimed" && row.worker_id === worker) {
    const callerLane = (rawStr(req["lane"]) ?? "").trim();
    const holderLane = (row.lane_id ?? "").trim();
    const generic = (s: string) => s === "" || s === "direct" || s === "opencode";
    if (!generic(callerLane) && !generic(holderLane) && callerLane !== holderLane) {
      try {
        await emit(store, env, worker, row.id, "claim_refused", {
          via: verb,
          reason: "claimed_by_another_lane",
          holder_lane_id: row.lane_id,
          caller_lane_id: callerLane,
        });
      } catch {
        // Best-effort audit (native: let _ =).
      }
      fail(5, `${verb}: task ${taskId} is not claimed by ${worker} on lane ${callerLane}: lane ${holderLane} holds it`);
    }
    return row;
  }
  fail(5, `${verb}: task ${taskId} is not claimed by ${worker}: ${await notClaimedReason(store, row, worker)}`);
}

const LANE_FAMILIES = ["code", "any", "not-code", "opencode", "openchamber", "nix", "darwin-nix"];

function laneFamilyOf(id: string): string | null {
  const idx = id.lastIndexOf("-");
  if (idx < 0) return null;
  const family = id.slice(0, idx);
  const suffix = id.slice(idx + 1);
  if (!LANE_FAMILIES.includes(family)) return null;
  if (suffix === "" || ![...suffix].every((c) => c >= "a" && c <= "z")) return null;
  return family;
}

function executionLaneFields(ex: JsonObject): { mode: string | null; laneId: string | null } {
  const lane = typeof ex["lane"] === "string" ? ex["lane"] : null;
  const laneId = typeof ex["lane_id"] === "string" ? ex["lane_id"] : null;
  if (lane !== null) {
    const family = laneFamilyOf(lane);
    if (family !== null) {
      return { mode: family === "opencode" ? "opencode" : "direct", laneId: laneId ?? lane };
    }
  }
  return { mode: lane, laneId };
}

/** verb_with_execution: after a park/fail/complete, record the
 * execution on the lane ledger when the caller reports one. */
async function verbWithExecution(store: QueueStore, env: QueueEnv, req: Req, row: TaskRow | null): Promise<Resp> {
  if (row === null) return ok({ row: null });
  const ex = req["execution"];
  if (!isObj(ex)) return ok({ row });
  const now = nowIso(env);
  const { mode, laneId } = executionLaneFields(ex);
  const fallbackReason = typeof ex["fallback_reason"] === "string" ? ex["fallback_reason"] : null;
  const sessionId = typeof ex["session_id"] === "string" ? ex["session_id"] : null;
  const existing = await store.getLedger(row.id);
  if (existing) {
    await store.updateLedger(row.id, {
      executed_lane: mode ?? existing.executed_lane,
      executed_lane_id: laneId ?? existing.executed_lane_id,
      fallback_reason: fallbackReason ?? existing.fallback_reason,
      session_id: sessionId ?? existing.session_id,
      executed_at: existing.executed_at ?? now,
      updated_at: now,
    });
  } else {
    await store.insertLedger({
      queue: row.queue,
      task_id: intOrNull(req["task_id"]) ?? 0,
      assigned_lane: mode,
      executed_lane: mode,
      executed_lane_id: laneId,
      exclusion_reason: null,
      opencode_reason: null,
      platform_limit: null,
      platform_limit_reason: null,
      assigned_by: null,
      session_id: sessionId,
      fallback_reason: fallbackReason,
      assigned_at: now,
      executed_at: now,
      updated_at: now,
    });
  }
  const ledger = await store.getLedger(row.id);
  return ledger ? ok({ row, lane_ledger: ledger }) : ok({ row });
}

async function verbHeartbeat(store: QueueStore, env: QueueEnv, req: Req): Promise<Resp> {
  const row = await claimedBy(store, env, req, "heartbeat_task");
  const worker = str(req["worker"]) ?? "";
  const now = nowIso(env);
  const progress = mergeObj(obj(row.progress), obj(req["progress"]));
  const proposed = iso(env.nowEpoch() + intOr(req["extend_seconds"], 900));
  const current = row.lease_until;
  const leaseUntil = current && Date.parse(current) >= Date.parse(proposed) ? current : proposed;
  await store.updateTask(row.id, { lease_until: leaseUntil, progress, updated_at: now });
  await store.upsertLease(
    { task_id: row.id, worker_id: worker, lease_until: leaseUntil, heartbeat_at: now },
    { keepWorker: true },
  );
  await store.touchWorker(worker, true, now);
  return ok({ row: await store.getTask(row.id) });
}

async function verbCheckpoint(store: QueueStore, env: QueueEnv, req: Req): Promise<Resp> {
  const row = await claimedBy(store, env, req, "checkpoint_task");
  const worker = str(req["worker"]) ?? "";
  const now = nowIso(env);
  const stage = str(req["stage"]) ?? "";
  const given = obj(req["progress"]);
  const progress = mergeObj(obj(row.progress), {
    ...given,
    last_checkpoint: { stage, at: now },
  });
  await store.upsertCheckpoint(worker, `task:${row.id}`, { stage, progress: given, at: now });
  await store.updateTask(row.id, { progress, updated_at: now });
  await store.touchWorker(worker, true, now);
  await emit(store, env, worker, row.id, "checkpoint", { stage, via: "checkpoint_task_turso" });
  return ok({ row: await store.getTask(row.id) });
}

function waitKindOf(condition: Json): string {
  const kind = isObj(condition) ? condition["kind"] : undefined;
  switch (kind) {
    case "time":
      return "timer";
    case "triage":
      return "triage";
    case "ci":
    case "ci_green":
    case "pr_merged":
    case "issue_closed":
    case "upstream_pr":
      return "ci";
    case "review":
    case "codex_review":
    case "pr_review":
    case "person_answer":
      return "review";
    case "capacity":
    case "quota_reset":
      return "capacity";
    default:
      return "external";
  }
}

function parkRequiredBudget(req: Req, condition: Json, payload: Json): number | null {
  const explicit = intOrNull(req["required_budget_minutes"]);
  if (explicit !== null) return explicit > 0 ? explicit : null;
  if (isObj(condition) && condition["kind"] === "capacity") {
    const tb = isObj(payload) ? intOrNull(payload["timebox_minutes"]) : null;
    return tb !== null && tb > 0 ? tb : null;
  }
  return null;
}

async function verbPark(store: QueueStore, env: QueueEnv, req: Req): Promise<Resp> {
  const row = await claimedBy(store, env, req, "park_task");
  const worker = str(req["worker"]) ?? "";
  const now = nowIso(env);
  const nowEpoch = env.nowEpoch();
  if (req["not_before"] !== undefined && req["not_before"] !== null) {
    const err = validateNotBeforeAt(req["not_before"], "not_before", nowEpoch);
    if (err) fail(2, `park_task: ${err}`);
  }
  let notBefore: string;
  let parkKind: string;
  if (typeof req["not_before"] === "string") {
    notBefore = req["not_before"];
    parkKind = "absolute";
  } else {
    notBefore = iso(nowEpoch + intOr(req["delay_seconds"], 1200));
    parkKind = "relative";
  }
  const givenProgress = obj(req["progress"]);
  let condition: Json;
  let conditionDefaulted = false;
  if (req["ready_condition"] !== undefined && req["ready_condition"] !== null) {
    condition = req["ready_condition"];
  } else if (givenProgress["ready_condition"] !== undefined && givenProgress["ready_condition"] !== null) {
    condition = givenProgress["ready_condition"];
  } else {
    condition = { kind: "time", until: notBefore };
    conditionDefaulted = true;
  }
  const wk = progressStage(givenProgress) === "awaiting_triage" ? "triage" : waitKindOf(condition);
  const floor = wk === "triage" ? 21600 : wk === "ci" || wk === "capacity" ? 3600 : null;
  if (floor !== null && notBefore < iso(nowEpoch + floor)) {
    notBefore = iso(nowEpoch + floor);
    parkKind = "relative";
  }
  if (conditionDefaulted) {
    condition = { kind: "time", until: notBefore };
  }
  const requiredBudget = parkRequiredBudget(req, condition, row.payload);
  const reason = str(req["reason"]) ?? "";
  const [progress0, cleared] = clearBinding(row.progress, "park_task", env);
  const progress = mergeObj(progress0, givenProgress);
  const result = mergeObj(obj(row.result), { park_reason: reason });
  const explicitDelay = req["not_before"] != null || req["delay_seconds"] != null;
  const toSink =
    wk !== "triage" &&
    handoffShape(progress) &&
    !sessionMarkPresent(progress) &&
    (conditionDefaulted || (isObj(condition) && condition["kind"] === "time"));
  if (toSink) {
    await store.updateTask(row.id, {
      status: "handed_off",
      worker_id: null,
      lease_until: null,
      not_before: explicitDelay ? notBefore : null,
      park_kind: null,
      wait_kind: null,
      ready_condition: null,
      required_budget_minutes: null,
      last_checked_at: now,
      check_outcome: null,
      progress,
      result,
      updated_at: now,
    });
  } else {
    await store.updateTask(row.id, {
      status: "parked",
      worker_id: null,
      lease_until: null,
      not_before: notBefore,
      park_kind: parkKind,
      wait_kind: wk,
      ready_condition: condition,
      required_budget_minutes: requiredBudget,
      last_checked_at: now,
      check_outcome: null,
      progress,
      result,
      updated_at: now,
    });
  }
  await store.deleteLease(row.id);
  const fresh = (await store.getTask(row.id)) as TaskRow;
  if (cleared) await onBindingCleared(store, env, worker, fresh, cleared, "park_task");
  if (toSink) {
    await emitMarked(store, env, worker, fresh, "parked", {
      reason,
      status: "handed_off",
      park_kind: null,
      wait_kind: null,
      not_before: explicitDelay ? notBefore : null,
      ready_condition: null,
      cleared_session_id: cleared,
    });
  } else {
    await emitMarked(store, env, worker, fresh, "parked", {
      reason,
      status: "parked",
      park_kind: parkKind,
      wait_kind: wk,
      not_before: notBefore,
      ready_condition: condition,
      required_budget_minutes: requiredBudget,
      cleared_session_id: cleared,
    });
  }
  return await verbWithExecution(store, env, req, fresh);
}

async function verbRelease(store: QueueStore, env: QueueEnv, req: Req): Promise<Resp> {
  const reason = str(req["reason"]) ?? "";
  if (reason.trim() === "") {
    fail(
      2,
      "release_repo_task: a release requires a reason (--reason): the audit event is the only record of why the item went back",
    );
  }
  const row = await claimedBy(store, env, req, "release_repo_task");
  const worker = str(req["worker"]) ?? "";
  const now = nowIso(env);
  const [progress, cleared] = clearBinding(row.progress, "release_repo_task", env);
  await store.updateTask(row.id, {
    status: "queued",
    worker_id: null,
    lease_until: null,
    not_before: null,
    park_kind: null,
    wait_kind: null,
    progress,
    updated_at: now,
  });
  await store.deleteLease(row.id);
  await store.touchWorker(worker, true, now);
  const fresh = (await store.getTask(row.id)) as TaskRow;
  if (cleared) await onBindingCleared(store, env, worker, fresh, cleared, "release_repo_task");
  await emitMarked(store, env, worker, fresh, "released", {
    reason,
    via: "release_repo_task_turso",
    cleared_session_id: cleared,
  });
  return ok({ row: fresh });
}

async function verbWake(store: QueueStore, env: QueueEnv, req: Req): Promise<Resp> {
  const taskId = intOrNull(req["task_id"]) ?? 0;
  const worker = str(req["worker"]) ?? "fleet-queue-cli";
  const reason = str(req["reason"]) ?? "";
  const row = await store.getTask(taskId);
  if (row === null) fail(5, `wake_task: task ${taskId} does not exist`);
  if (row.status === "blocked" && depBlockActive(row)) {
    await depRecheckOne(store, env, row, new Map());
    return ok({ row: await store.getTask(taskId) });
  }
  if (row.status === "handed_off") {
    fail(
      5,
      `wake_task: task ${taskId}: task status handed_off cannot be woken: a handed_off row is not a wait — it is already claimable, claim it instead`,
    );
  }
  if (row.status !== "parked") {
    fail(5, `wake_task: task ${taskId}: task status ${row.status} cannot be woken (only parked waits)`);
  }
  const updated = await store.conditionalUpdateTask(
    row.id,
    { status: "parked" },
    {
      status: "queued",
      not_before: null,
      park_kind: null,
      wait_kind: null,
      worker_id: null,
      lease_until: null,
      updated_at: nowIso(env),
    },
  );
  const fresh = (await store.getTask(taskId)) as TaskRow;
  if (updated) {
    await emitMarked(store, env, worker, fresh, "woken", {
      reason,
      previous_status: row.status,
      previous_wait_kind: row.wait_kind,
      via: "wake_task_turso",
    });
  }
  return ok({ row: fresh });
}

// --- Block deps and the dep-recheck machinery.

function depsOf(row: TaskRow): JsonObject[] {
  const raw = row.blocked_deps;
  if (Array.isArray(raw)) return raw.filter((d): d is JsonObject => isObj(d)).map((d) => ({ ...d }));
  if (typeof raw === "string") {
    try {
      const parsed = JSON.parse(raw) as Json;
      if (Array.isArray(parsed)) return parsed.filter((d): d is JsonObject => isObj(d));
    } catch {
      return [];
    }
  }
  return [];
}

function depBlockActive(row: TaskRow): boolean {
  return depsOf(row).length > 0;
}

function depKey(dep: JsonObject): string {
  const kind = typeof dep["kind"] === "string" ? dep["kind"] : "";
  const repo = typeof dep["repo"] === "string" ? dep["repo"] : "?";
  if (kind === "pr" || kind === "issue") return `${kind}:${repo}#${intOrNull(dep["number"]) ?? 0}`;
  if (kind === "ci") return `ci:${repo}#${intOrNull(dep["run_id"]) ?? 0}`;
  if (kind === "task") return `task:${intOrNull(dep["task_id"]) ?? 0}`;
  return `${kind}:?`;
}

function validDepRepo(repo: string): boolean {
  if (/\s/.test(repo)) return false;
  const parts = repo.split("/");
  return parts.length === 2 && parts.every((p) => p !== "");
}

function parseBlockDeps(req: Req, worker: string, now: string): JsonObject[] | null {
  const raw = req["deps"];
  if (raw === undefined || raw === null) return null;
  if (!Array.isArray(raw)) fail(2, "block: deps must be an array");
  if (raw.length === 0) return null;
  const deps: JsonObject[] = [];
  for (const d of raw) {
    const dep = isObj(d) ? d : {};
    const kind = typeof dep["kind"] === "string" ? dep["kind"] : "";
    const record: JsonObject = {
      kind,
      state: "open",
      reason: typeof dep["reason"] === "string" ? dep["reason"] : "",
      recorded_by: worker,
      recorded_at: now,
      last_checked_at: null,
      last_observed: null,
    };
    if (kind === "pr" || kind === "issue" || kind === "ci") {
      const repo = typeof dep["repo"] === "string" ? dep["repo"] : "";
      if (!validDepRepo(repo)) fail(2, `block: dep repo must be owner/name, got '${repo}'`);
      record["repo"] = repo;
      if (kind === "ci") {
        const runId = intOrNull(dep["run_id"]);
        if (runId === null || runId <= 0) fail(2, "block: ci dep needs a positive run_id");
        record["run_id"] = runId;
      } else {
        const number = intOrNull(dep["number"]);
        if (number === null || number <= 0) fail(2, `block: ${kind} dep needs a positive number`);
        record["number"] = number;
      }
    } else if (kind === "task") {
      const depTaskId = intOrNull(dep["task_id"]);
      if (depTaskId === null || depTaskId <= 0) fail(2, "block: task dep needs a positive task_id");
      record["task_id"] = depTaskId;
    } else {
      fail(2, `block: unknown dep kind '${kind}' (pr|issue|task|ci)`);
    }
    deps.push(record);
  }
  return deps;
}

function clampRange(v: number, lo: number, hi: number): number {
  return Math.min(hi, Math.max(lo, v));
}

async function verbBlock(store: QueueStore, env: QueueEnv, req: Req): Promise<Resp> {
  const row = await claimedBy(store, env, req, "block_task");
  const worker = str(req["worker"]) ?? "";
  const now = nowIso(env);
  const nowEpoch = env.nowEpoch();
  const blocker = str(req["blocker"]) ?? "";
  const reasonClass = str(req["reason_class"]) ?? "";
  let deps = parseBlockDeps(req, worker, now);
  let depEvent: JsonObject = {};
  let depNextRecheckAt: string | null = null;
  let depBlockedUntil: string | null = null;
  let depRecheckSeconds: number | null = null;
  if (deps !== null) {
    depRecheckSeconds = clampRange(intOr(req["dep_recheck_seconds"], 900), 300, 3600);
    const ttl = clampRange(intOr(req["dep_max_ttl_seconds"], 259200), 60, 604800);
    depBlockedUntil = iso(nowEpoch + ttl);
    depNextRecheckAt = now;
    depEvent = { deps, dep_blocked_until: depBlockedUntil, dep_recheck_seconds: depRecheckSeconds };
  }
  const progress = mergeObj(mergeObj(obj(row.progress), obj(req["progress"])), {
    blocker,
    reason_class: reasonClass,
    blocked_via: "lane",
  });
  const result = mergeObj(obj(row.result), {
    blocker,
    reason_class: reasonClass,
    blocked_via: "lane",
  });
  await store.updateTask(row.id, {
    status: "blocked",
    worker_id: null,
    lease_until: null,
    progress,
    result,
    blocked_deps: deps,
    dep_next_recheck_at: depNextRecheckAt,
    dep_blocked_until: depBlockedUntil,
    dep_recheck_seconds: depRecheckSeconds,
    last_error: null,
    updated_at: now,
  });
  await store.deleteLease(row.id);
  const fresh = (await store.getTask(row.id)) as TaskRow;
  await emit(store, env, worker, row.id, "blocked", mergeObj({ blocker, reason_class: reasonClass }, depEvent));
  return ok({ row: fresh });
}

async function taskDepObs(store: QueueStore, depTaskId: number | null): Promise<DepObs> {
  const task = depTaskId !== null ? await store.getTask(depTaskId) : null;
  if (task === null) return { tag: "broken", evidence: `task ${depTaskId ?? 0} not found` };
  switch (task.status) {
    case "done":
      return { tag: "cleared", evidence: "dep task done" };
    case "cancelled":
      return { tag: "cleared", evidence: "dep task cancelled; dependent released for re-evaluation" };
    case "failed":
      return { tag: "cleared", evidence: "dep task failed; dependent released for re-evaluation" };
    default:
      return { tag: "open", evidence: `dep task status ${task.status}` };
  }
}

function probeDep(probe: QueueDepProbe, dep: JsonObject): DepObs {
  const repo = typeof dep["repo"] === "string" ? dep["repo"] : "";
  if (dep["kind"] === "issue") return probe.probeIssue(repo, intOrNull(dep["number"]) ?? 0);
  if (dep["kind"] === "pr") return probe.probePr(repo, intOrNull(dep["number"]) ?? 0);
  return probe.probeCi(repo, intOrNull(dep["run_id"]) ?? 0);
}

function applyDepObs(dep: JsonObject, obs: DepObs, now: string): "cleared" | "broken" | null {
  const state = typeof dep["state"] === "string" ? dep["state"] : "open";
  if (state !== "open") return null;
  dep["last_checked_at"] = now;
  if (obs.tag === "open" || obs.tag === "failed") {
    dep["last_observed"] = obs.evidence;
    return null;
  }
  dep["state"] = obs.tag;
  dep["cleared_at"] = now;
  dep["last_observed"] = obs.evidence;
  return obs.tag;
}

function depsAllResolved(deps: JsonObject[]): boolean {
  return (
    deps.length > 0 &&
    deps.every((d) => {
      const s = typeof d["state"] === "string" ? d["state"] : "open";
      return s === "cleared" || s === "broken";
    })
  );
}

interface DepTransition {
  dep: string;
  transition: string;
  evidence: Json;
}

async function emitDepTransitions(
  store: QueueStore,
  env: QueueEnv,
  task: TaskRow,
  transitions: DepTransition[],
): Promise<void> {
  for (const t of transitions) {
    await emitMarked(store, env, "dep-rechecker", task, t.transition === "cleared" ? "dep_cleared" : "dep_broken", {
      dep: t.dep,
      evidence: t.evidence,
      via: "dep_recheck",
    });
  }
}

async function depRecheckOne(
  store: QueueStore,
  env: QueueEnv,
  row: TaskRow,
  cache: Map<string, DepObs>,
): Promise<[string, number]> {
  const deps = depsOf(row);
  if (deps.length === 0) return ["not_dep_blocked", 0];
  const now = nowIso(env);
  const nowEpoch = env.nowEpoch();
  if (row.dep_blocked_until !== null && row.dep_blocked_until <= now) {
    const updated = await store.conditionalUpdateTask(
      row.id,
      { status: "blocked" },
      {
        status: "queued",
        blocked_deps: null,
        dep_next_recheck_at: null,
        dep_blocked_until: null,
        dep_recheck_seconds: null,
        updated_at: now,
      },
    );
    if (updated) {
      const fresh = (await store.getTask(row.id)) as TaskRow;
      await emitMarked(store, env, "dep-rechecker", fresh, "dep_ttl_expired", {
        deps,
        dep_blocked_until: row.dep_blocked_until,
        via: "dep_recheck",
      });
      return ["ttl_expired", 0];
    }
    return ["still_blocked", 0];
  }
  let failures = 0;
  const transitions: DepTransition[] = [];
  for (const dep of deps) {
    const state = typeof dep["state"] === "string" ? dep["state"] : "open";
    if (state !== "open") continue;
    const kind = typeof dep["kind"] === "string" ? dep["kind"] : "";
    let obs: DepObs;
    if (kind === "task") {
      obs = await taskDepObs(store, intOrNull(dep["task_id"]));
    } else if (kind === "issue" || kind === "pr" || kind === "ci") {
      const key = depKey(dep);
      const cached = cache.get(key);
      if (cached) {
        obs = cached;
      } else {
        obs = probeDep(env.depProbe, dep);
        cache.set(key, obs);
      }
    } else {
      obs = { tag: "broken", evidence: `unknown dep kind '${kind}'` };
    }
    if (obs.tag === "failed") failures++;
    const transition = applyDepObs(dep, obs, now);
    if (transition) {
      transitions.push({ dep: depKey(dep), transition, evidence: (dep["last_observed"] ?? null) as Json });
    }
  }
  if (depsAllResolved(deps)) {
    const updated = await store.conditionalUpdateTask(
      row.id,
      { status: "blocked" },
      {
        status: "queued",
        blocked_deps: null,
        dep_next_recheck_at: null,
        dep_blocked_until: null,
        dep_recheck_seconds: null,
        updated_at: now,
      },
    );
    if (!updated) return ["still_blocked", failures];
    const fresh = (await store.getTask(row.id)) as TaskRow;
    await emitDepTransitions(store, env, fresh, transitions);
    await emitMarked(store, env, "dep-rechecker", fresh, "dep_unblocked", {
      deps,
      transitions: transitions as unknown as Json,
      via: "dep_recheck",
    });
    return ["unblocked", failures];
  }
  const recheckSeconds = row.dep_recheck_seconds ?? 900;
  let next = iso(nowEpoch + recheckSeconds);
  if (row.dep_blocked_until !== null && row.dep_blocked_until < next) {
    next = row.dep_blocked_until;
  }
  await store.updateTask(row.id, {
    blocked_deps: deps,
    dep_next_recheck_at: next,
    updated_at: now,
  });
  const fresh = (await store.getTask(row.id)) as TaskRow;
  await emitDepTransitions(store, env, fresh, transitions);
  return ["still_blocked", failures];
}

async function verbDepRecheck(store: QueueStore, env: QueueEnv, req: Req): Promise<Resp> {
  const taskId = intOrNull(req["task_id"]);
  if (taskId !== null) {
    const row = await store.getTask(taskId);
    if (row === null) return ok({ row: { task_id: taskId, outcome: "no_such_task" } });
    if (row.status !== "blocked" || !depBlockActive(row)) {
      return ok({ row: { task_id: taskId, outcome: "not_dep_blocked" } });
    }
    const [outcome, failures] = await depRecheckOne(store, env, row, new Map());
    return ok({
      row: { task_id: taskId, outcome, check_failures: failures, row: await store.getTask(taskId) },
    });
  }
  const limit = intOr(req["limit"], 200);
  if (limit < 0) fail(2, `dep-recheck: limit must be non-negative, got ${JSON.stringify(req["limit"])}`);
  const now = nowIso(env);
  // Bounded due scan in the store (#17168), never an allTasks load.
  const { rows: due } = await store.listTasksPage({
    depDueBefore: now,
    order: "dep_recheck",
    limit,
    offset: 0,
  });
  const cache = new Map<string, DepObs>();
  let checked = 0;
  let unblocked = 0;
  let ttlExpired = 0;
  let stillBlocked = 0;
  let checkFailures = 0;
  for (const row of due) {
    checked++;
    const [outcome, failures] = await depRecheckOne(store, env, row, cache);
    checkFailures += failures;
    if (outcome === "unblocked") unblocked++;
    else if (outcome === "ttl_expired") ttlExpired++;
    else if (outcome === "still_blocked") stillBlocked++;
  }
  return ok({
    row: {
      checked,
      unblocked,
      ttl_expired: ttlExpired,
      still_blocked: stillBlocked,
      check_failures: checkFailures,
    },
  });
}

async function verbUnblock(store: QueueStore, env: QueueEnv, req: Req): Promise<Resp> {
  const taskId = intOrNull(req["task_id"]) ?? 0;
  const worker = str(req["worker"]) ?? "";
  const reason = str(req["reason"]) ?? "";
  const row = await store.getTask(taskId);
  if (row === null) fail(5, `unblock_task: task ${taskId} does not exist`);
  if (row.status !== "blocked") {
    fail(5, `unblock_task: task ${taskId} is ${row.status}, not blocked`);
  }
  const prevDeps = depsOf(row);
  await store.conditionalUpdateTask(
    row.id,
    { status: "blocked" },
    {
      status: "queued",
      blocked_deps: null,
      dep_next_recheck_at: null,
      dep_blocked_until: null,
      dep_recheck_seconds: null,
      updated_at: nowIso(env),
    },
  );
  const fresh = (await store.getTask(taskId)) as TaskRow;
  if (prevDeps.length === 0) {
    await emitMarked(store, env, worker, fresh, "unblocked", { reason, via: "unblock_task_turso" });
  } else {
    await emitMarked(store, env, worker, fresh, "dep_unblock_override", {
      reason,
      discarded_deps: prevDeps,
      via: "unblock_task_turso",
    });
  }
  return ok({ row: fresh });
}

async function verbCancel(store: QueueStore, env: QueueEnv, req: Req): Promise<Resp> {
  const taskId = intOrNull(req["task_id"]) ?? 0;
  const worker = str(req["worker"]) ?? "fleet-monitor";
  const reason = str(req["reason"]) ?? "";
  const row = await store.getTask(taskId);
  if (row === null) fail(5, `cancel_repo_task: task ${taskId} does not exist`);
  if (TERMINAL_STATUSES.includes(row.status)) return ok({ row });
  const result = mergeObj(obj(row.result), { cancel_reason: reason });
  await store.updateTask(row.id, {
    status: "cancelled",
    worker_id: null,
    lease_until: null,
    result,
    updated_at: nowIso(env),
  });
  await store.deleteLease(row.id);
  const fresh = (await store.getTask(taskId)) as TaskRow;
  await emit(store, env, worker, taskId, "cancelled", { reason, via: "cancel_repo_task_turso" });
  const sid = sessionIdOf(progressOf(row));
  if (sid !== null) await recordSessionUnbound(store, env, worker, fresh, sid, "cancel");
  return ok({ row: fresh });
}

async function verbFail(store: QueueStore, env: QueueEnv, req: Req): Promise<Resp> {
  const row = await claimedBy(store, env, req, "fail_repo_task");
  const worker = str(req["worker"]) ?? "";
  const now = nowIso(env);
  const error = str(req["error"]) ?? "";
  const reasonClass = str(req["reason_class"]) ?? "transient";
  const maxAttempts = row.max_attempts;
  const requeue = reasonClass === "transient" && row.attempts < maxAttempts;
  const newStatus = requeue ? "queued" : reasonClass === "blocked" ? "blocked" : "failed";
  const notBefore = requeue ? iso(env.nowEpoch() + (row.attempts <= 1 ? 900 : 2700)) : (row.not_before ?? "");
  let progress: Json = row.progress;
  let cleared: string | null = null;
  if (requeue) {
    const [p, c] = clearBinding(row.progress, "fail_repo_task", env);
    progress = p;
    cleared = c;
  }
  const result = mergeObj(obj(row.result), { reason_class: reasonClass });
  await store.updateTask(row.id, {
    status: newStatus,
    worker_id: null,
    lease_until: null,
    not_before: notBefore,
    last_error: error,
    progress,
    result,
    updated_at: now,
  });
  await store.deleteLease(row.id);
  const fresh = (await store.getTask(row.id)) as TaskRow;
  if (requeue && cleared) await onBindingCleared(store, env, worker, fresh, cleared, "fail_repo_task");
  await emitMarked(store, env, worker, fresh, "failed", {
    error,
    reason_class: reasonClass,
    requeued: requeue,
    via: "fail_repo_task_turso",
  });
  return await verbWithExecution(store, env, req, fresh);
}

// ---------------------------------------------------------------------------
// The completion gate (disposition.rs, ported) and verbComplete
// ---------------------------------------------------------------------------

const VERDICTS = [
  "closed_verified",
  "merged_verified",
  "open_draft_with_followup",
  "open_draft_superseded",
  "invalid_no_work",
];
const DISPOSITION_STALENESS_SECONDS = 1800;
const DISPOSITION_FUTURE_SKEW_SECONDS = 300;

interface DispositionPull {
  number: number;
  state: string;
  mergedAt: string | null;
}

interface FollowUp {
  reason: string;
  taskId: number | null;
  successorPr: number | null;
  issueUrl: string | null;
  issueNumber: number | null;
  issueState: string | null;
  issueLinks: number[];
}

interface DispositionRecord {
  checkedAt: string;
  checkedAtEpoch: number;
  issueNumber: number;
  issueState: string;
  stateReason: string | null;
  closedBy: string | null;
  pulls: DispositionPull[];
  verdict: string;
  followUp: FollowUp | null;
}

function trimmedStr(v: Json | undefined): string | null {
  if (typeof v !== "string") return null;
  const t = v.trim();
  return t === "" ? null : t;
}

function parseFollowUp(v: Json): FollowUp {
  if (!isObj(v)) throw new Error("disposition.follow_up is not an object");
  const reason = trimmedStr(v["reason"]);
  if (reason === null) throw new Error("disposition.follow_up.reason missing");
  const taskId = intOrNull(v["task_id"]);
  const successorPr = intOrNull(v["successor_pr"]);
  const issueUrl = trimmedStr(v["issue_url"]);
  let issueNumber: number | null = null;
  let issueState: string | null = null;
  let issueLinks: number[] = [];
  if (issueUrl !== null) {
    const readback = "an issue follow-up needs its readback; re-run `repo-queue verify-disposition --follow-up-issue`";
    issueNumber = intOrNull(v["issue_number"]);
    if (issueNumber === null) {
      throw new Error(`disposition.follow_up.issue_number missing: ${readback}`);
    }
    issueState = trimmedStr(v["issue_state"]);
    if (issueState === null) {
      throw new Error(`disposition.follow_up.issue_state missing: ${readback}`);
    }
    if (issueState !== "open" && issueState !== "closed") {
      throw new Error(`disposition.follow_up.issue_state ${JSON.stringify(issueState)} is not open|closed`);
    }
    const links = v["issue_links"];
    if (!Array.isArray(links)) {
      throw new Error(`disposition.follow_up.issue_links missing: ${readback}`);
    }
    issueLinks = links.map((l) => intOrNull(l)).filter((n): n is number => n !== null);
  }
  if (taskId === null && successorPr === null && issueUrl === null) {
    throw new Error("disposition.follow_up needs task_id, issue_url or successor_pr");
  }
  return { reason, taskId, successorPr, issueUrl, issueNumber, issueState, issueLinks };
}

function parseDispositionRecord(v: Json): DispositionRecord {
  if (!isObj(v)) throw new Error("disposition is not an object");
  const checkedAt = trimmedStr(v["checked_at"]);
  if (checkedAt === null) throw new Error("disposition.checked_at missing");
  const checkedAtEpoch = parseRfc3339Epoch(checkedAt);
  if (checkedAtEpoch === null) {
    throw new Error(`disposition.checked_at ${JSON.stringify(checkedAt)} is not RFC 3339`);
  }
  if (trimmedStr(v["source"]) === null) throw new Error("disposition.source missing");
  const issue = v["issue"];
  if (!isObj(issue)) throw new Error("disposition.issue missing");
  const issueNumber = intOrNull(issue["number"]);
  if (issueNumber === null) throw new Error("disposition.issue.number missing");
  const issueState = trimmedStr(issue["state"]);
  if (issueState === null) throw new Error("disposition.issue.state missing");
  if (issueState !== "open" && issueState !== "closed") {
    throw new Error(`disposition.issue.state ${JSON.stringify(issueState)} is not open|closed`);
  }
  const pulls: DispositionPull[] = [];
  const pullsRaw = v["pulls"];
  if (pullsRaw !== undefined && pullsRaw !== null) {
    if (!Array.isArray(pullsRaw)) throw new Error("disposition.pulls is not an array");
    for (const p of pullsRaw) {
      const po = isObj(p) ? p : {};
      const number = intOrNull(po["number"]);
      if (number === null) throw new Error("disposition.pulls[].number missing");
      const state = trimmedStr(po["state"]);
      if (state === null) throw new Error(`disposition.pulls[${number}].state missing`);
      if (state !== "open" && state !== "closed" && state !== "merged") {
        throw new Error(`disposition.pulls[${number}].state ${JSON.stringify(state)} is not open|closed|merged`);
      }
      let mergedAt: string | null = null;
      const mergedRaw = po["merged_at"];
      if (mergedRaw !== undefined && mergedRaw !== null) {
        if (typeof mergedRaw !== "string" || parseRfc3339Epoch(mergedRaw) === null) {
          throw new Error(`disposition.pulls[${number}].merged_at ${JSON.stringify(mergedRaw)} is not RFC 3339`);
        }
        mergedAt = mergedRaw;
      }
      pulls.push({ number, state, mergedAt });
    }
  }
  const verdict = trimmedStr(v["verdict"]);
  if (verdict === null) throw new Error("disposition.verdict missing");
  if (!VERDICTS.includes(verdict)) {
    throw new Error(
      `disposition.verdict ${JSON.stringify(verdict)} is not one of closed_verified|merged_verified|open_draft_with_followup|open_draft_superseded|invalid_no_work`,
    );
  }
  const fuRaw = v["follow_up"];
  const followUp = fuRaw === undefined || fuRaw === null ? null : parseFollowUp(fuRaw);
  return {
    checkedAt,
    checkedAtEpoch,
    issueNumber,
    issueState,
    stateReason: trimmedStr(issue["state_reason"]),
    closedBy: trimmedStr(issue["closed_by"]),
    pulls,
    verdict,
    followUp,
  };
}

function checkFollowUp(rec: DispositionRecord, fu: FollowUp, unfinished: DispositionPull[]): void {
  if (fu.issueUrl !== null && fu.issueNumber !== null) {
    const n = fu.issueNumber;
    if (n === rec.issueNumber) {
      throw new Error(`follow_up issue #${n} is the issue being completed; a follow-up must be a different item`);
    }
    if (fu.issueState !== "open") {
      throw new Error(`follow_up issue #${n} is ${fu.issueState}; a closed issue cannot own the remaining work`);
    }
    if (unfinished.length === 0) {
      if (!fu.issueLinks.includes(rec.issueNumber)) {
        throw new Error(
          `follow_up issue #${n} does not link #${rec.issueNumber} with an explicit marker (Refs/Fixes/Related program); an unrelated issue owns nothing`,
        );
      }
    } else {
      for (const p of unfinished) {
        if (!fu.issueLinks.includes(p.number)) {
          throw new Error(
            `follow_up issue #${n} does not link unfinished PR #${p.number} with an explicit marker (Refs #${p.number}); it does not own that remainder`,
          );
        }
      }
    }
  }
  if (fu.successorPr !== null) {
    const pr = rec.pulls.find((p) => p.number === fu.successorPr);
    if (!pr) {
      throw new Error(
        `follow_up successor PR #${fu.successorPr} is not in the readback for issue #${rec.issueNumber}; a successor must link the issue`,
      );
    }
    if (pr.mergedAt === null) {
      throw new Error(
        `follow_up successor PR #${fu.successorPr} is not merged; only a merged successor resolves the remainder`,
      );
    }
  }
}

function checkDisposition(
  rec: DispositionRecord,
  expectedIssue: number | null,
  linkedPrs: number[],
  nowEpoch: number,
): void {
  if (rec.checkedAtEpoch > nowEpoch + DISPOSITION_FUTURE_SKEW_SECONDS) {
    throw new Error(`disposition.checked_at ${JSON.stringify(rec.checkedAt)} is in the future; unreadable readback`);
  }
  const age = nowEpoch - rec.checkedAtEpoch;
  if (age > DISPOSITION_STALENESS_SECONDS) {
    throw new Error(
      `disposition.checked_at ${JSON.stringify(rec.checkedAt)} is ${age}s old (bound ${DISPOSITION_STALENESS_SECONDS}s); re-run \`repo-queue verify-disposition\``,
    );
  }
  if (expectedIssue !== null && rec.issueNumber !== expectedIssue) {
    throw new Error(`disposition describes issue #${rec.issueNumber} but the task is for #${expectedIssue}`);
  }
  if (rec.verdict === "closed_verified" && rec.issueState !== "closed") {
    throw new Error(
      `verdict closed_verified but issue #${rec.issueNumber} is ${rec.issueState}; a close older than the latest reopen is not closure evidence`,
    );
  }
  if (rec.verdict === "merged_verified" && !rec.pulls.some((p) => p.mergedAt !== null)) {
    throw new Error(`verdict merged_verified but no pull in the readback is merged (issue #${rec.issueNumber})`);
  }
  if (
    (rec.verdict === "open_draft_with_followup" || rec.verdict === "open_draft_superseded") &&
    rec.followUp === null
  ) {
    throw new Error(
      `verdict ${rec.verdict} needs a recorded follow_up (task_id, issue_url or successor_pr, plus reason)`,
    );
  }
  for (const n of linkedPrs) {
    if (!rec.pulls.some((p) => p.number === n)) {
      throw new Error(
        `linked PR #${n} is not in the readback; the disposition must cover every PR the completion claims (issue #${rec.issueNumber})`,
      );
    }
  }
  const unfinished = rec.pulls.filter((p) => p.mergedAt === null && p.state !== "closed");
  if (rec.followUp !== null) checkFollowUp(rec, rec.followUp, unfinished);
  if (unfinished.length > 0) {
    const list = unfinished.map((p) => `#${p.number}`).join(", ");
    if (rec.verdict === "invalid_no_work") {
      throw new Error(`verdict invalid_no_work but linked PR ${list} still carries work (issue #${rec.issueNumber})`);
    }
    if (
      rec.issueState === "open" &&
      rec.verdict !== "open_draft_with_followup" &&
      rec.verdict !== "open_draft_superseded"
    ) {
      throw new Error(
        `issue #${rec.issueNumber} is OPEN with open/unmerged linked PR ${list}; a terminal exit needs verdict open_draft_with_followup or open_draft_superseded plus a recorded follow_up`,
      );
    }
    if (rec.followUp === null) {
      throw new Error(
        `issue #${rec.issueNumber} is ${rec.issueState} with open/unmerged linked PR ${list}; record a follow_up that owns the remainder (a live task_id, an open issue_url that links ${list}, or a merged successor_pr)`,
      );
    }
    if (rec.issueState === "closed") {
      if (rec.closedBy === null) {
        throw new Error(
          `issue #${rec.issueNumber} is closed with open/unmerged linked PR ${list} but the readback does not say who closed it (issue.closed_by); re-run \`repo-queue verify-disposition\``,
        );
      }
      if (rec.closedBy.endsWith("[bot]")) {
        throw new Error(
          `issue #${rec.issueNumber} was closed by ${rec.closedBy}, an automation account, with open/unmerged linked PR ${list}; an automated close is not an authorized disposition`,
        );
      }
      if (rec.stateReason === null) {
        throw new Error(
          `issue #${rec.issueNumber} is closed with open/unmerged linked PR ${list} but the readback has no state_reason; an intentional close records why`,
        );
      }
    }
  }
}

async function checkSuccessorTask(store: QueueStore, rec: DispositionRecord, completingTaskId: number): Promise<void> {
  const fu = rec.followUp;
  if (fu === null || fu.taskId === null) return;
  const want = fu.taskId;
  const found = await store.getTask(want);
  if (found === null) throw new Error(`follow_up task ${want} does not exist in the queue`);
  if (found.id === completingTaskId) {
    throw new Error(`follow_up task ${want} is the task being completed; it cannot be its own successor`);
  }
  if (!LIVE_STATUSES.includes(found.status)) {
    throw new Error(`follow_up task ${want} is ${found.status}; a terminal task owns nothing`);
  }
  const foundIssue = taskIssue(taskPayload(found), found.dedupe_key);
  if (foundIssue === rec.issueNumber) return;
  if (foundIssue !== null) {
    throw new Error(
      `follow_up task ${want} is for issue #${foundIssue}, not #${rec.issueNumber}; an unrelated task does not own this remainder`,
    );
  }
  throw new Error(
    `follow_up task ${want} names no issue, so it cannot be shown to own #${rec.issueNumber}'s remainder`,
  );
}

function issueNumberFromDedupe(key: string, repo: string): number | null {
  const marker = `:${repo}:issue:`;
  const idx = key.indexOf(marker);
  if (idx < 0) return null;
  const rest = key.slice(idx + marker.length);
  const digits = /^[0-9]+/.exec(rest);
  if (!digits) return null;
  const tail = rest.slice(digits[0].length);
  if (tail !== "" && !tail.startsWith(":")) return null;
  const n = Number(digits[0]);
  return Number.isSafeInteger(n) ? n : null;
}

const LEGACY_REPO_ALIAS: Record<string, string> = {
  "developing-today-forks/opencode": "developing-today/opencode",
  "developing-today/opencode": "developing-today-forks/opencode",
  "developing-today-forks/openchamber": "developing-today/openchamber",
  "developing-today/openchamber": "developing-today-forks/openchamber",
  "dezren39/darwin-nix": "dezren39/nix",
  "dezren39/nix": "dezren39/darwin-nix",
};

function taskIssue(payload: JsonObject, dedupeKey: string | null): number | null {
  const issue = payload["issue"];
  if (isObj(issue)) {
    const n = intOrNull(issue["number"]);
    if (n !== null) return n;
  }
  const repo = payload["repo"];
  if (typeof repo !== "string" || dedupeKey === null) return null;
  const direct = issueNumberFromDedupe(dedupeKey, repo);
  if (direct !== null) return direct;
  const alias = LEGACY_REPO_ALIAS[repo];
  if (alias) return issueNumberFromDedupe(dedupeKey, alias);
  return null;
}

function followOnKey(dedupeKey: string | null): string | null {
  if (dedupeKey === null) return null;
  if (!dedupeKey.includes(":triage:") || !dedupeKey.includes(":issue:")) return null;
  return dedupeKey.replace(":triage:", ":fix:");
}

function collectPrNumbers(v: Json, out: number[]): void {
  if (typeof v === "string") {
    const n = prNumberIn(v);
    if (n !== null && !out.includes(n)) out.push(n);
  } else if (typeof v === "number") {
    const n = asI64(v);
    if (n !== null && !out.includes(n)) out.push(n);
  } else if (Array.isArray(v)) {
    for (const el of v) collectPrNumbers(el, out);
  } else if (isObj(v)) {
    const n = intOrNull(v["number"]);
    if (n !== null && !out.includes(n)) out.push(n);
    for (const val of Object.values(v)) collectPrNumbers(val, out);
  }
}

function linkedPrs(result: JsonObject): number[] {
  const out: number[] = [];
  for (const key of ["pr", "pr_url", "merged_pr", "pull_request", "evidence", "commit", "commit_sha"]) {
    const v = result[key];
    if (v !== undefined) collectPrNumbers(v, out);
  }
  return out;
}

function evidenceRef(result: JsonObject): boolean {
  for (const key of ["evidence", "pr_url", "pr", "merged_pr", "commit", "commit_sha", "verified_closure"]) {
    const v = result[key];
    if (typeof v === "string" && v.trim() !== "") return true;
    if (Array.isArray(v) && v.length > 0) return true;
    if (isObj(v)) return true;
  }
  return false;
}

/** require_verified: returns the parsed record, or the refusal
 * message (the caller fails exit 2 with it — the task remains
 * claimed). */
async function requireVerified(
  store: QueueStore,
  resultIn: JsonObject,
  expectedIssue: number | null,
  nowEpoch: number,
  completingTaskId: number,
): Promise<{ record: DispositionRecord } | { error: string }> {
  const raw = resultIn["disposition"];
  if (raw === undefined || raw === null) {
    return {
      error:
        "complete_task: this completion requires a verified disposition (result.disposition: checked_at, source, issue, pulls, verdict); run `repo-queue verify-disposition <issue> --json`, add follow_up when work remains, and complete again — the task remains claimed",
    };
  }
  let record: DispositionRecord;
  try {
    record = parseDispositionRecord(raw);
  } catch (e) {
    return {
      error: `complete_task: result.disposition is not well-formed (${e instanceof Error ? e.message : String(e)}); the task remains claimed`,
    };
  }
  try {
    checkDisposition(record, expectedIssue, linkedPrs(resultIn), nowEpoch);
  } catch (e) {
    return { error: `complete_task: ${e instanceof Error ? e.message : String(e)}; the task remains claimed` };
  }
  if (record.followUp !== null && record.followUp.taskId !== null) {
    try {
      await checkSuccessorTask(store, record, completingTaskId);
    } catch (e) {
      return { error: `complete_task: ${e instanceof Error ? e.message : String(e)}; the task remains claimed` };
    }
  }
  return { record };
}

type CompletionClass = "fix" | "slice" | "triage" | "ungated";

function completionClass(payload: JsonObject): CompletionClass {
  switch (payload["kind"]) {
    case "small_fix":
    case "ci_investigation":
    case "pr_shepherd":
      return "fix";
    case "feature_slice":
      return "slice";
    case "triage":
      return "triage";
    default:
      return "ungated";
  }
}

async function verbComplete(store: QueueStore, env: QueueEnv, req: Req): Promise<Resp> {
  const row = await claimedBy(store, env, req, "complete_task");
  const worker = str(req["worker"]) ?? "";
  const now = nowIso(env);
  const nowEpoch = env.nowEpoch();
  const payload = taskPayload(row);
  const cls = completionClass(payload);
  const resultIn = obj(req["result"]);
  const expectedIssue = taskIssue(payload, row.dedupe_key);
  const fixKey = followOnKey(row.dedupe_key);
  let outcome: "follow_on" | "invalid" | "already_solved" | null = null;
  // A triage completion that records a verified follow_up already
  // names the live successor for the issue, so the broker must not
  // clone a fix-family packet from the triage key: that clone (seen
  // as fleet failures 28147/28159/28470/28479) carries the triage
  // packet's scope and can only fail "fix-class completion requires
  // merged PR evidence".
  let followUpRecorded = false;
  if (cls === "fix") {
    if (!evidenceRef(resultIn)) {
      fail(
        2,
        "complete_task: fix-class completion requires an evidence reference on the result (merged PR, commit, or verified-closure note); the task remains claimed",
      );
    }
    const v = await requireVerified(store, resultIn, expectedIssue, nowEpoch, row.id);
    if ("error" in v) fail(2, v.error);
  } else if (cls === "slice") {
    if (!evidenceRef(resultIn)) {
      fail(
        2,
        "complete_task: feature_slice completion requires an evidence reference on the result (merged PR, commit, or verified-closure note); the task remains claimed",
      );
    }
  } else if (cls === "triage") {
    const oc = typeof resultIn["triage_outcome"] === "string" ? resultIn["triage_outcome"] : "follow_on";
    if (oc === "follow_on") {
      if (fixKey !== null || expectedIssue === null) {
        const disposition = resultIn["disposition"];
        if (fixKey !== null && isObj(disposition) && isObj(disposition["follow_up"])) {
          const v = await requireVerified(store, resultIn, expectedIssue, nowEpoch, row.id);
          if ("error" in v) fail(2, v.error);
          followUpRecorded = v.record.followUp !== null;
        }
        outcome = "follow_on";
      } else {
        const v = await requireVerified(store, resultIn, expectedIssue, nowEpoch, row.id);
        if ("error" in v) {
          fail(2, `${v.error} (this triage key has no fix follow-on, so the handoff must be on the record)`);
        }
        if (v.record.issueState === "open" && v.record.followUp === null) {
          fail(
            2,
            `complete_task: triage of open issue #${expectedIssue} enqueues no fix follow-on for its key and records no follow_up; name the live task or open issue that owns the work (\`repo-queue verify-disposition --follow-up-task|--follow-up-issue\`); the task remains claimed`,
          );
        }
        outcome = "follow_on";
      }
    } else if (oc === "invalid") {
      const note = resultIn["triage_note"];
      if (!evidenceRef(resultIn) && !(typeof note === "string" && note !== "")) {
        fail(
          2,
          "complete_task: triage exit 'invalid' requires the validation evidence on the result (evidence or triage_note); the task remains claimed",
        );
      }
      outcome = "invalid";
    } else if (oc === "already_solved") {
      if (!evidenceRef(resultIn)) {
        fail(
          2,
          "complete_task: triage exit 'already_solved' requires an evidence reference on the result (merged PR, commit, or verified-closure note); the task remains claimed",
        );
      }
      const v = await requireVerified(store, resultIn, expectedIssue, nowEpoch, row.id);
      if ("error" in v) fail(2, v.error);
      outcome = "already_solved";
    } else {
      fail(2, `complete_task: unknown triage_outcome ${JSON.stringify(oc)} (follow_on | invalid | already_solved)`);
    }
  }
  const result = mergeObj(obj(row.result), resultIn);
  await store.updateTask(row.id, {
    status: "done",
    lease_until: null,
    result,
    completed_at: now,
    updated_at: now,
  });
  await store.deleteLease(row.id);
  await store.touchWorker(worker, false, now);
  const fresh = (await store.getTask(row.id)) as TaskRow;
  await emitMarked(store, env, worker, fresh, "completed", { via: "complete_task_turso" });
  const sid = sessionIdOf(progressOf(row));
  if (sid !== null) await recordSessionUnbound(store, env, worker, fresh, sid, "complete");

  let followOnId: number | null = null;
  if (outcome === "follow_on" && cls === "triage") {
    if (followUpRecorded) {
      await emit(store, env, worker, row.id, "triage_follow_on_skipped", {
        reason: "disposition records a follow_up successor",
        dedupe_key: row.dedupe_key,
      });
    } else if (fixKey === null) {
      await emit(store, env, worker, row.id, "triage_follow_on_skipped", {
        reason: "dedupe key has no fix-family counterpart",
        dedupe_key: row.dedupe_key,
      });
    } else {
      const part = dedupePartition(await store.tasksByDedupe(row.queue, fixKey));
      if (part.live !== null) {
        followOnId = part.live.id;
      } else {
        const fpayload = clone(payload);
        fpayload["kind"] = "small_fix";
        fpayload["triage_follow_on"] = { from_task: row.id, at: now };
        await enrichPayloadLabels(store, fpayload, fixKey, null);
        const fprogress: JsonObject = { triage_source_task: row.id };
        if (part.terminal !== null) {
          fprogress["revived_from"] = {
            task_id: part.terminal.id,
            status: part.terminal.status,
            via: "triage_completion_follow_on",
          };
        }
        const created = await store.insertTask(
          emptyTaskRow({
            queue: row.queue,
            title: row.title,
            body: row.body,
            payload: fpayload,
            dedupe_key: fixKey,
            priority: labelBandPriority(fpayload) ?? row.priority,
            status: "queued",
            max_attempts: intOrNull(fpayload["max_attempts"]) ?? 1000,
            progress: fprogress,
            result: {},
            required_budget_minutes: intOrNull(fpayload["required_budget_minutes"]),
            created_at: now,
            updated_at: now,
          }),
        );
        followOnId = created.id;
        await emit(store, env, worker, created.id, "enqueued", {
          via: "triage_completion_follow_on",
          source_task: row.id,
          dedupe_key: fixKey,
        });
      }
      await emit(store, env, worker, row.id, "triage_follow_on_enqueued", {
        follow_on_task_id: followOnId,
        dedupe_key: fixKey,
      });
    }
  }
  const resp = await verbWithExecution(store, env, req, await store.getTask(row.id));
  if (followOnId !== null) resp["follow_on_task_id"] = followOnId;
  return resp;
}

// ---------------------------------------------------------------------------
// Lane assignment and session binding
// ---------------------------------------------------------------------------

function boundSession(sessionId: string | null, cleared: string | null): string | null {
  if (sessionId === null || sessionId.trim() === "") return null;
  if (sessionId === cleared) return null;
  return sessionId;
}

async function verbLane(store: QueueStore, env: QueueEnv, req: Req): Promise<Resp> {
  const taskId = intOrNull(req["task_id"]) ?? 0;
  const worker = str(req["worker"]) ?? "";
  const exclusion = rawStr(req["exclusion_reason"]);
  const opencodeReason = rawStr(req["opencode_reason"]);
  const limitPlatform = rawStr(req["platform_limit"]);
  const limitReason = rawStr(req["platform_limit_reason"]);
  const clearLimit = req["clear_platform_limit"] === true;
  const task = await store.getTask(taskId);
  if (task === null) fail(4, `assign_repo_task_lane: task ${taskId} does not exist`);
  if (!clearLimit) {
    try {
      const err = platformLimitError(limitPlatform, limitReason);
      if (err) throw new Error(err);
    } catch (e) {
      fail(4, `assign_repo_task_lane: ${e instanceof Error ? e.message : String(e)}`);
    }
  }
  const now = nowIso(env);
  const applyLimit = async (): Promise<void> => {
    if (clearLimit) {
      await store.updateLedger(taskId, { platform_limit: null, platform_limit_reason: null, updated_at: now });
      const t = (await store.getTask(taskId)) as TaskRow;
      await emitMarked(store, env, worker, t, "lane_assigned", {
        platform_limit: null,
        platform_limit_reason: null,
        platform_limit_cleared: true,
        via: "assign_repo_task_lane_turso",
      });
    } else if (limitPlatform !== null) {
      let fam: string | null = null;
      try {
        fam = parsePlatform(limitPlatform as unknown as Json);
      } catch {
        fam = null;
      }
      await store.updateLedger(taskId, { platform_limit: fam, platform_limit_reason: limitReason, updated_at: now });
      const t = (await store.getTask(taskId)) as TaskRow;
      await emitMarked(store, env, worker, t, "lane_assigned", {
        platform_limit: fam,
        platform_limit_reason: limitReason,
        via: "assign_repo_task_lane_turso",
      });
    }
  };
  const existing = await store.getLedger(taskId);
  if (existing !== null) {
    let lane = existing.assigned_lane ?? "";
    const bound = boundSession(existing.session_id, clearedSessionId(task));
    const opencodeBlank = opencodeReason === null || opencodeReason.trim() === "";
    if (lane === "opencode" && exclusion !== null && bound === null) {
      await store.updateLedger(taskId, {
        assigned_lane: "direct",
        session_id: null,
        exclusion_reason: exclusion,
        updated_at: now,
      });
      const t = (await store.getTask(taskId)) as TaskRow;
      await emitMarked(store, env, worker, t, "lane_assigned", {
        assigned_lane: "direct",
        previous_lane: "opencode",
        exclusion_reason: exclusion,
        opencode_reason: null,
        reason: "exclusion",
        reassignment: true,
        via: "assign_repo_task_lane_turso",
      });
      lane = "direct";
    } else if (lane === "direct" && !opencodeBlank && bound === null) {
      await store.updateLedger(taskId, {
        assigned_lane: "opencode",
        session_id: null,
        opencode_reason: opencodeReason,
        exclusion_reason: null,
        updated_at: now,
      });
      const t = (await store.getTask(taskId)) as TaskRow;
      await emitMarked(store, env, worker, t, "lane_assigned", {
        assigned_lane: "opencode",
        previous_lane: "direct",
        exclusion_reason: null,
        opencode_reason: opencodeReason,
        reason: "opencode_reason",
        reassignment: true,
        via: "assign_repo_task_lane_turso",
      });
      lane = "opencode";
    }
    if (exclusion !== null && lane === "opencode" && bound !== null) {
      fail(
        4,
        `assign_repo_task_lane: task ${taskId} is bound to session ${bound} (live, not cleared) — the #8187 exclusion flip is refused for a live bound session; its owner must release or transfer it`,
      );
    }
    if (!opencodeBlank && lane === "direct" && bound !== null) {
      fail(
        4,
        `assign_repo_task_lane: task ${taskId} is bound to session ${bound} (live, not cleared) — the #8210 opencode flip is refused for a live bound session; its owner must release or transfer it`,
      );
    }
    const curProgress = progressOf(task);
    const curLane = typeof curProgress["lane"] === "string" ? curProgress["lane"] : "";
    if (curLane !== lane) {
      await store.updateTask(taskId, {
        progress: mergeObj(obj(task.progress), { lane }),
        updated_at: now,
      });
    }
    await applyLimit();
    return ok({ row: await store.getLedger(taskId) });
  }
  const lane = exclusion !== null ? "direct" : opencodeReason !== null ? "opencode" : "direct";
  const reason = exclusion !== null ? "exclusion" : opencodeReason !== null ? "opencode_reason" : "default_direct";
  await store.insertLedger({
    queue: task.queue,
    task_id: taskId,
    assigned_lane: lane,
    executed_lane: null,
    executed_lane_id: null,
    exclusion_reason: exclusion,
    opencode_reason: opencodeReason,
    platform_limit: null,
    platform_limit_reason: null,
    assigned_by: worker,
    session_id: null,
    fallback_reason: null,
    assigned_at: now,
    executed_at: null,
    updated_at: now,
  });
  await store.updateTask(taskId, {
    progress: mergeObj(obj(task.progress), { lane }),
    updated_at: now,
  });
  const t = (await store.getTask(taskId)) as TaskRow;
  await emitMarked(store, env, worker, t, "lane_assigned", {
    assigned_lane: lane,
    exclusion_reason: exclusion,
    opencode_reason: opencodeReason,
    reason,
    via: "assign_repo_task_lane_turso",
  });
  await applyLimit();
  return ok({ row: await store.getLedger(taskId) });
}

function validSessionId(s: string): boolean {
  return s.length > 4 && s.startsWith("ses_") && [...s].every((c) => /[A-Za-z0-9_]/.test(c));
}

async function verbBind(store: QueueStore, env: QueueEnv, req: Req): Promise<Resp> {
  const taskId = intOrNull(req["task_id"]) ?? 0;
  const worker = str(req["worker"]) ?? "";
  const sid = str(req["session_id"]) ?? "";
  const launchedBy = str(req["launched_by"]) ?? "opencode-claimant";
  if (!validSessionId(sid)) {
    fail(
      2,
      `bind_repo_task_lane_session: invalid session_id ${JSON.stringify(sid)} (expected ses_ + alphanumeric/underscore)`,
    );
  }
  let model: ClaimedModel | null;
  try {
    model = parseClaimModel(req);
  } catch (e) {
    fail(2, `bind_repo_task_lane_session: ${e instanceof Error ? e.message : String(e)}`);
  }
  const task = await store.getTask(taskId);
  if (task === null) fail(4, `bind_repo_task_lane_session: task ${taskId} does not exist`);
  const now = nowIso(env);
  // Recovery branch (migration-0026/0027 contract): the claimant
  // uses these reserved launched_by values only after the old
  // session is verified deleted-while-zero-message, verified
  // absent, or verified error-stopped, and only after the task
  // lease has expired. Matching the prior session id in BOTH
  // stores before changing either makes recovery an atomic
  // compare-and-clear: it clears the binding, consumes one
  // attempt, and records stage 'launch_failed' so the task is
  // retryable through the handoff shape. The error-stopped mode
  // (#16066) was previously unrecognized here and in
  // migration-0026, so error-stopped recovery deleted the session
  // but never cleared the binding.
  const recoveryReasons: Record<string, string> = {
    "opencode-claimant-recovery:zero-message-deleted": "verified zero-message session deleted before recovery",
    "opencode-claimant-recovery:gone-session": "bound session verified absent before recovery",
    "opencode-claimant-recovery:error-stopped": "verified error-stopped session deleted before recovery",
  };
  const recoveryReason = recoveryReasons[launchedBy];
  if (recoveryReason !== undefined) {
    if (worker !== "opencode-claimant") {
      fail(4, `bind_repo_task_lane_session: recovery must be performed by opencode-claimant`);
    }
    const ledger = await store.getLedger(taskId);
    if (ledger === null) {
      fail(4, `bind_repo_task_lane_session: no lane ledger row for task ${taskId}`);
    }
    if (task.lease_until !== null && task.lease_until > now) {
      fail(
        4,
        `bind_repo_task_lane_session: recovery for task ${taskId} requires an expired lease (lease_until ${task.lease_until})`,
      );
    }
    const progress = progressOf(task);
    if (
      task.status !== "claimed" ||
      progress["lane"] !== "opencode" ||
      progress["session_id"] !== sid ||
      ledger.assigned_lane !== "opencode" ||
      ledger.session_id !== sid
    ) {
      fail(4, `bind_repo_task_lane_session: recovery binding mismatch for task ${taskId}`);
    }
    if (task.attempts >= task.max_attempts) {
      fail(4, `bind_repo_task_lane_session: recovery attempts exhausted for task ${taskId}`);
    }
    await store.updateLedger(taskId, { session_id: null, updated_at: now });
    await store.updateTask(taskId, {
      attempts: task.attempts + 1,
      progress: mergeObj(progress, {
        session_id: null,
        launched_by: null,
        stage: "launch_failed",
        launch_failed_session_id: sid,
        launch_failed_at: now,
        launch_failed_reason: recoveryReason,
      }),
      updated_at: now,
    });
    await emit(store, env, worker, taskId, "lane_session_recovered", {
      session_id: sid,
      reason: recoveryReason,
      stage: "launch_failed",
      via: "bind_repo_task_lane_session",
    });
    return ok({ row: await store.getLedger(taskId) });
  }
  if (!(task.status === "claimed" && task.lease_until !== null && task.lease_until > now)) {
    fail(
      4,
      `bind_repo_task_lane_session: task ${taskId} is not claimed with a live lease (status ${task.status}, lease_until ${task.lease_until ?? ""})`,
    );
  }
  const ledger = await store.getLedger(taskId);
  if (ledger === null) {
    fail(4, `bind_repo_task_lane_session: no lane ledger row for task ${taskId}`);
  }
  if (ledger.session_id !== null && ledger.session_id !== sid) {
    fail(4, `bind_repo_task_lane_session: task ${taskId} already bound to session ${ledger.session_id}`);
  }
  await store.updateLedger(taskId, { session_id: sid, updated_at: now });
  await store.updateTask(taskId, {
    progress: mergeObj(obj(task.progress), { session_id: sid, launched_by: launchedBy }),
    updated_at: now,
  });
  const fresh = (await store.getTask(taskId)) as TaskRow;
  await recordSessionBound(store, env, worker, fresh, sid, "bind");
  if (model) await stampClaimModel(store, env, worker, taskId, model, "bind");
  const fresh2 = (await store.getTask(taskId)) as TaskRow;
  await emitMarked(store, env, worker, fresh2, "lane_session_bound", {
    session_id: sid,
    launched_by: launchedBy,
    via: "bind_repo_task_lane_session_turso",
  });
  return ok({ row: await store.getLedger(taskId) });
}

// ---------------------------------------------------------------------------
// Admin verbs: revive / list / show / health / events
// ---------------------------------------------------------------------------

async function verbRevive(store: QueueStore, env: QueueEnv, req: Req): Promise<Resp> {
  const taskId = intOrNull(req["task_id"]) ?? 0;
  const worker = str(req["worker"]) ?? "fleet-queue-cli";
  const reason = str(req["reason"]) ?? "";
  if (req["not_before"] !== undefined && req["not_before"] !== null) {
    const err = validateNotBeforeAt(req["not_before"], "not_before", env.nowEpoch());
    if (err) fail(2, `revive_task: ${err}`);
  }
  const notBefore = str(req["not_before"]) ?? nowIso(env);
  const row = await store.getTask(taskId);
  if (row === null) fail(5, `revive_task: task ${taskId} does not exist`);
  if (row.status === "failed") {
    // eligible
  } else if (row.status === "queued" && row.attempts >= row.max_attempts) {
    // eligible
  } else if (row.status === "queued") {
    fail(
      5,
      `revive_task: task ${taskId}: task is queued with attempts ${row.attempts} < max_attempts ${row.max_attempts}: not dead at cap, nothing to revive`,
    );
  } else {
    fail(
      5,
      `revive_task: task ${taskId}: task status ${row.status} cannot be revived (only failed, or queued dead-at-cap)`,
    );
  }
  await store.updateTask(taskId, {
    status: "queued",
    attempts: 0,
    last_error: null,
    not_before: notBefore,
    worker_id: null,
    lease_until: null,
    updated_at: nowIso(env),
  });
  const fresh = (await store.getTask(taskId)) as TaskRow;
  await emit(store, env, worker, taskId, "revived", {
    reason,
    previous_status: row.status,
    previous_attempts: row.attempts,
    not_before: notBefore,
    via: "revive_task_turso",
  });
  return ok({ row: fresh });
}

const LIST_BASE_KEYS: (keyof TaskRow)[] = [
  "id",
  "queue",
  "title",
  "priority",
  "status",
  "dedupe_key",
  "created_at",
  "not_before",
  "platform",
];
const LIST_RICH_KEYS: (keyof TaskRow)[] = [
  "worker_id",
  "claimed_at",
  "lease_until",
  "lane_id",
  "attempts",
  "max_attempts",
  "claim_provider",
  "claim_model",
  "claim_variant",
  "claim_session_id",
  "progress",
  "payload",
  "blocked_deps",
  "dep_next_recheck_at",
  "dep_blocked_until",
  // #16667: the rich projection is the read model behind `queue
  // show --json` and the scoped exact-status list, whose field
  // list reads the manual-only flag and the park wait fields from
  // the row (the native rich projection carries them since
  // #14317). Omitting them here dropped a parked task's stored
  // ready_condition from every hosted rich read-back and made
  // manual-only tasks indistinguishable, so the projection must
  // carry every field the show field list reads from the row.
  "manual_only",
  "park_kind",
  "wait_kind",
  "ready_condition",
];

async function verbList(store: QueueStore, env: QueueEnv, req: Req): Promise<Resp> {
  void env;
  const queue = str(req["queue"]) ?? "";
  let limit = 20;
  if (req["limit"] !== undefined && req["limit"] !== null) {
    const n = intOrNull(req["limit"]);
    if (n === null || n < 1 || n > 500) {
      fail(2, `argument --limit: value ${JSON.stringify(req["limit"])} out of range 1..=500`);
    }
    limit = n;
  }
  const rich = req["rich"] === true;
  // Bounded store page (#17168): the filters, sort and slice run
  // in the store query — an allTasks() load here exceeded the D1
  // 50 MB response cap before any filter could apply.
  const offset = Math.max(intOr(req["offset"], 0), 0);
  const taskF = intOrNull(req["task"]);
  const { rows: pageRows, total } = await store.listTasksPage({
    queue: queue !== "" ? queue : undefined,
    status: str(req["status"]),
    laneId: str(req["lane"]),
    workerId: str(req["worker"]),
    notBeforeLte: str(req["not_before"]),
    taskId: taskF !== null ? taskF : undefined,
    dedupeKey: str(req["dedupe_key"]),
    order: "list",
    limit,
    offset,
  });
  const page = pageRows.map((t) => {
    const out: JsonObject = {};
    for (const k of LIST_BASE_KEYS) out[k] = (t[k] ?? null) as Json;
    if (rich) for (const k of LIST_RICH_KEYS) out[k] = (t[k] ?? null) as Json;
    return out;
  });
  return ok({ rows: page, total, truncated: offset + page.length < total });
}

async function verbShow(store: QueueStore, env: QueueEnv, req: Req): Promise<Resp> {
  void env;
  const taskId = intOrNull(req["task_id"]) ?? 0;
  const row = await store.getTask(taskId);
  if (row === null) fail(5, `show_task: task ${taskId} does not exist`);
  return ok({ row });
}

interface HealthEntry extends JsonObject {
  queue: string;
  queued: number;
  at_cap_queued: number;
  claimed: number;
  parked: number;
  malformed_parked: number;
  handed_off: number;
  blocked: number;
  dep_blocked: number;
  done: number;
  cancelled: number;
  failed: number;
  total: number;
  oldest_queued_at: string | null;
  terminal_events_24h: number;
  terminal_events_7d: number;
}

async function verbHealth(store: QueueStore, env: QueueEnv, req: Req): Promise<Resp> {
  const queueFilter = str(req["queue"]);
  const nowEpoch = env.nowEpoch();
  const entries = new Map<string, HealthEntry>();
  const ensure = (q: string): HealthEntry => {
    let e = entries.get(q);
    if (!e) {
      e = {
        queue: q,
        queued: 0,
        at_cap_queued: 0,
        claimed: 0,
        parked: 0,
        malformed_parked: 0,
        handed_off: 0,
        blocked: 0,
        dep_blocked: 0,
        done: 0,
        cancelled: 0,
        failed: 0,
        total: 0,
        oldest_queued_at: null,
        terminal_events_24h: 0,
        terminal_events_7d: 0,
      };
      entries.set(q, e);
    }
    return e;
  };
  // Bounded CF-2b aggregates (#14987): GROUP BY counts and indexed
  // joins only — never a full task/event load, never per-task
  // getTask — so a production-shaped D1 table stays far under the
  // 50 MB response cap.
  const since7 = iso(nowEpoch - 7 * 86400);
  const since24 = iso(nowEpoch - 24 * 3600);
  const snap = await store.healthSnapshot(queueFilter ?? null, since24, since7);
  const countKeys = ["queued", "claimed", "parked", "handed_off", "blocked", "done", "cancelled", "failed"] as const;
  for (const r of snap.statusCounts) {
    const e = ensure(r.queue);
    e.total += r.count;
    if ((countKeys as readonly string[]).includes(r.status)) {
      e[r.status as (typeof countKeys)[number]] += r.count;
    }
  }
  for (const r of snap.atCapQueued) ensure(r.queue).at_cap_queued += r.count;
  for (const r of snap.oldestQueuedAt) {
    if (r.oldest !== null) ensure(r.queue).oldest_queued_at = r.oldest;
  }
  for (const r of snap.depBlocked) ensure(r.queue).dep_blocked += r.count;
  for (const p of snap.parkedNotBefore) {
    if (validateNotBeforeAt(p.not_before, "not_before", nowEpoch) !== null) {
      ensure(p.queue).malformed_parked += 1;
    }
  }
  for (const r of snap.terminal7) ensure(r.queue).terminal_events_7d += r.count;
  for (const r of snap.terminal24) ensure(r.queue).terminal_events_24h += r.count;
  const d = await store.describe();
  return ok({
    project_netloc: d.netloc,
    project_source: d.projectSource,
    backend: d.backend,
    rows: [...entries.values()],
  });
}

function eventRowJson(e: EventRow): JsonObject {
  return {
    id: e.id,
    task_id: e.task_id,
    worker_id: e.worker_id,
    kind: e.kind,
    detail: e.detail,
    created_at: e.created_at,
  };
}

async function verbEventsAppend(store: QueueStore, env: QueueEnv, req: Req): Promise<Resp> {
  const kind = str(req["kind"]);
  if (kind === undefined || kind.trim() === "") fail(2, "kind is required");
  const row = await store.appendEvent(
    rawStr(req["worker_id"]),
    intOrNull(req["task_id"]),
    kind,
    (req["detail"] ?? {}) as Json,
    nowIso(env),
  );
  return ok({ row: { id: row.id, kind: row.kind } });
}

async function verbEventsSeen(store: QueueStore, env: QueueEnv, req: Req): Promise<Resp> {
  void env;
  const taskId = intOrNull(req["task_id"]);
  const kind = str(req["kind"]);
  if (taskId === null || kind === undefined) fail(2, "task_id and kind are required");
  const matches = (await store.eventsForTask(taskId)).filter((e) => e.kind === kind);
  let latest: string | null = null;
  for (const e of matches) if (latest === null || e.created_at > latest) latest = e.created_at;
  return ok({
    row: { task_id: taskId, kind, seen: matches.length > 0, count: matches.length, latest_created_at: latest },
  });
}

async function verbEventsCount(store: QueueStore, env: QueueEnv, req: Req): Promise<Resp> {
  void env;
  const kind = str(req["kind"]);
  const since = str(req["since"]);
  // Bounded COUNT(*) in the store (#17168), never an allEvents load.
  const count = await store.countEvents({ kind, since });
  return ok({ row: { count } });
}

async function verbEventsList(store: QueueStore, env: QueueEnv, req: Req): Promise<Resp> {
  void env;
  const taskId = intOrNull(req["task_id"]);
  const maxLimit = taskId !== null ? 1000 : 50000;
  const limit = clampRange(intOr(req["limit"], 200), 1, maxLimit);
  const kind = str(req["kind"]);
  const since = str(req["since"]);
  // Bounded event page in the store (#17168), never an allEvents load.
  const rows = (await store.listEvents({ taskId: taskId !== null ? taskId : undefined, kind, since }, limit)).map(
    eventRowJson,
  );
  return ok({ row: { rows, task_id: taskId } });
}

function outboxRowJson(r: OutboxRow): JsonObject {
  return {
    id: r.id,
    repo: r.repo,
    kind: r.kind,
    payload: r.payload,
    dedup_key: r.dedup_key,
    payload_hash: r.payload_hash,
    producer: r.producer,
    state: r.state,
    created_at: r.created_at,
    available_at: r.available_at,
    attempt_count: r.attempt_count,
    max_attempts: r.max_attempts,
    last_error_class: r.last_error_class,
    lease_owner: r.lease_owner,
    lease_until: r.lease_until,
    github_number: r.github_number,
    github_url: r.github_url,
    completed_at: r.completed_at,
  };
}

// The outbox read-only pair (#18257): the door serves the native
// broker's list/metrics shapes over the creation_outbox rows its
// store now models. Read-only by design — no outbox write verb
// (enqueue/claim/resolve) is door-served; the sync writer stays
// the native drainer.
async function verbOutboxList(store: QueueStore, env: QueueEnv, req: Req): Promise<Resp> {
  void env;
  const repo = str(req["repo"]);
  const state = str(req["state"]);
  const rows = (await store.listOutbox({ repo, state }, 200)).map(outboxRowJson);
  return ok({ rows });
}

async function verbOutboxMetrics(store: QueueStore, env: QueueEnv, req: Req): Promise<Resp> {
  void req;
  const snap = await store.outboxSnapshot();
  const count = (state: string): number => snap.stateCounts.find((c) => c.state === state)?.count ?? 0;
  const now = env.nowEpoch();
  const oldestEpoch = snap.oldestPendingAt !== null ? parseRfc3339Epoch(snap.oldestPendingAt) : null;
  const oldestAge = oldestEpoch !== null ? Math.max(0, now - oldestEpoch) : null;
  const circuitEpoch = snap.circuitOpenUntil !== null ? parseRfc3339Epoch(snap.circuitOpenUntil) : null;
  const circuitOpen = circuitEpoch !== null && circuitEpoch > now;
  return ok({
    row: {
      pending: count("pending"),
      leased: count("leased"),
      uncertain: count("uncertain"),
      done: count("done"),
      blocked: count("blocked"),
      oldest_pending_age_seconds: oldestAge,
      total_attempts: snap.totalAttempts,
      last_error_class: snap.lastErrorClass ?? snap.circuitLastErrorClass,
      circuit_open_until: circuitOpen ? snap.circuitOpenUntil : null,
    },
  });
}

// ---------------------------------------------------------------------------
// Read-only query bundle (#18255, slice of #18230): the stewardship /
// measurement reads the native broker serves and the door refused
// by name. Read-only by construction — the one verb with a write
// family, meta, serves only its read ops here (get, keys) and
// refuses set/unset by name; no write path is added.
// ---------------------------------------------------------------------------

/** Mirror of METADATA_REGISTRY in the native validate.rs: the
 *  `meta keys` read. Keep the two lists in step. */
const METADATA_REGISTRY_ROWS: Array<{ name: string; type: string; meaning: string }> = [
  { name: "programme", type: "string", meaning: "Owning programme" },
  { name: "tracking_issue", type: "owner/repo#n string", meaning: "Programme tracking issue" },
  { name: "source_issue", type: "owner/repo#n string", meaning: "Issue that spawned this task" },
  { name: "held", type: "{by,reason,since} object", meaning: "Advisory hold mark" },
  { name: "verification_class", type: "string", meaning: "Verification risk/class" },
  { name: "external_ids", type: "object", meaning: "Foreign identifiers" },
  { name: "coverage_exception", type: "string", meaning: "Estate-coverage exception" },
  { name: "question", type: "{ledger_id,state} object", meaning: "Needs-user question" },
  { name: "lane_hint", type: "{host?,lane?,session?} object", meaning: "Non-binding routing hint" },
  { name: "estimate", type: "{minutes?,points?} object", meaning: "Producer estimate" },
];

async function verbMeta(store: QueueStore, env: QueueEnv, req: Req): Promise<Resp> {
  void env;
  const op = str(req["op"]) ?? "";
  if (op === "keys") {
    return ok({ row: METADATA_REGISTRY_ROWS });
  }
  if (op === "set" || op === "unset") {
    fail(
      2,
      `meta: op ${op} is a write; the hosted door serves only the read ops (get, keys) — use the native broker for meta writes (#18255)`,
    );
  }
  if (op !== "get") {
    fail(2, `meta: unknown operation ${JSON.stringify(op)}`);
  }
  const taskId = intOrNull(req["task_id"]);
  if (taskId === null) fail(2, "meta: task_id is required");
  const row = await store.getTask(taskId);
  if (row === null) fail(2, `meta: task ${taskId} not found`);
  const metadata = isObj(row.metadata) ? row.metadata : {};
  const key = str(req["key"]);
  return ok({ row: key !== undefined ? (metadata[key] ?? null) : metadata });
}

async function verbStaleness(store: QueueStore, env: QueueEnv, req: Req): Promise<Resp> {
  const olderThan = Math.max(0, intOr(req["older_than_seconds"], 86400));
  const leaseCap = Math.max(0, intOr(req["lease_cap_seconds"], 900));
  const limit = clampRange(intOr(req["limit"], 200), 1, 50000);
  const queue = str(req["queue"]) ?? null;
  const now = env.nowEpoch();
  const page = await store.stalenessPage({
    queue,
    staleCutoffIso: iso(now - olderThan),
    leaseCutoffIso: iso(now + leaseCap),
    limit,
  });
  return ok({
    rows: page.rows,
    claims_near_lease_cap: page.claims,
    older_than_seconds: olderThan,
    lease_cap_seconds: leaseCap,
    queue,
    now: iso(now),
  });
}

async function verbNeedsUser(store: QueueStore, env: QueueEnv, req: Req): Promise<Resp> {
  void env;
  const limit = clampRange(intOr(req["limit"], 200), 1, 50000);
  const queue = str(req["queue"]) ?? null;
  const rows = await store.needsUserPage({ queue, state: str(req["state"]) ?? null, limit });
  return ok({ rows, queue });
}

async function verbSignalCount(store: QueueStore, env: QueueEnv, req: Req): Promise<Resp> {
  void env;
  const queue = str(req["queue"]) ?? "";
  const count = await store.signalCount(queue);
  return ok({ queued_count: count.queued_count, oldest_queued_at: count.oldest_queued_at });
}

/** Gregorian date validity, ported from the native lane_share
 *  valid_day (the /lane-share-rows oracle). */
function validDay(value: string): boolean {
  if (!/^\d{4}-\d{2}-\d{2}$/.test(value)) return false;
  const year = Number(value.slice(0, 4));
  const month = Number(value.slice(5, 7));
  const day = Number(value.slice(8, 10));
  const leap = year % 4 === 0 && (year % 100 !== 0 || year % 400 === 0);
  const daysInMonth = [31, leap ? 29 : 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31][month - 1];
  return daysInMonth !== undefined && day >= 1 && day <= daysInMonth;
}

async function verbLaneShareRows(store: QueueStore, env: QueueEnv, req: Req): Promise<Resp> {
  void env;
  const from = str(req["from"]) ?? "";
  const through = str(req["through"]) ?? "";
  if (!validDay(from) || !validDay(through) || from > through) {
    fail(2, "lane-share-rows: from and through must be ordered YYYY-MM-DD dates");
  }
  const rows = await store.laneShareRows(from, through);
  return ok({ rows, from, through });
}

async function verbEventsPrune(store: QueueStore, env: QueueEnv, req: Req): Promise<Resp> {
  const keepDays = clampRange(intOr(req["keep_days"], 30), 1, 3650);
  const cutoff = iso(env.nowEpoch() - keepDays * 86400);
  const deleted = await store.deleteEventsBefore(cutoff);
  await store.appendEvent("prune_events", null, "events_pruned", { deleted, cutoff, keep_days: keepDays }, nowIso(env));
  return ok({ row: { deleted, cutoff } });
}

// ---------------------------------------------------------------------------
// Notes + links (#18256): the native turso_queue::notes / ::links
// verbs ported to the door over the store's task_notes / queue_links
// tables. Same request fields, same envelopes, same refusal texts as
// the native broker; the door's events carry binding_id provenance
// via emit/emitMarked like every other door verb. task_history has
// no door counterpart (the door's audit stream is events), so the
// note/link events are the history here, exactly as the timeline
// verb already reads them.
// ---------------------------------------------------------------------------

const NOTE_BODY_MAX_CHARS = 4096;
const NOTE_AUTHOR_KINDS = ["agent", "human", "system"];
const LINK_KINDS = ["implements", "pr_for", "parent", "child", "split_from", "supersedes", "duplicate_of", "related"];

function noteAuthor(req: Req): string {
  const w = str(req["worker"]);
  if (w === undefined || w.trim() === "") fail(2, "note: worker is required (the note's author)");
  return (w as string).trim();
}

function validateNoteBody(req: Req): string {
  const body = str(req["body"]) ?? "";
  if (body.trim() === "") fail(2, "note: body is required and must not be empty");
  const n = [...body].length;
  if (n > NOTE_BODY_MAX_CHARS) {
    fail(2, `note: body is ${n} characters, over the ${NOTE_BODY_MAX_CHARS}-character limit`);
  }
  return body;
}

function optText(req: Req, key: string): string | null {
  const v = str(req[key]);
  if (v === undefined || v.trim() === "") return null;
  return v.trim();
}

function noteRowJson(n: NoteRow): JsonObject {
  return {
    id: n.id,
    task_id: n.task_id,
    author: n.author,
    author_kind: n.author_kind,
    session_id: n.session_id,
    model_provider: n.model_provider,
    model_id: n.model_id,
    model_variant: n.model_variant,
    body: n.body,
    created_at: n.created_at,
    edited_at: n.edited_at,
    deleted_at: n.deleted_at,
  };
}

function linkRowJson(l: LinkRow): JsonObject {
  return {
    id: l.id,
    task_id: l.task_id,
    other_kind: l.other_kind,
    other_repo: l.other_repo,
    other_number: l.other_number,
    other_task_id: l.other_task_id,
    link_kind: l.link_kind,
    link_key: l.link_key,
    created_by: l.created_by,
    created_at: l.created_at,
    removed_at: l.removed_at,
    removed_by: l.removed_by,
  };
}

async function verbNoteAdd(store: QueueStore, env: QueueEnv, req: Req): Promise<Resp> {
  const taskId = intOrNull(req["task_id"]);
  if (taskId === null) fail(2, "note-add: task_id is required");
  const author = noteAuthor(req);
  const body = validateNoteBody(req);
  const authorKind = optText(req, "author_kind") ?? "agent";
  if (!NOTE_AUTHOR_KINDS.includes(authorKind)) {
    fail(2, `note-add: author_kind ${JSON.stringify(authorKind)} is not one of ${NOTE_AUTHOR_KINDS.join(", ")}`);
  }
  const task = await store.getTask(taskId as number);
  if (!task) fail(1, `note-add: task ${taskId} does not exist`);
  // Marks: the request's own, else the claim's when the author is
  // the claim holder, copied now (never re-read later).
  const holdsClaim = task.worker_id === author;
  const progress = isObj(task.progress) ? task.progress : {};
  const claimMark = (key: string): string | null => {
    if (!holdsClaim) return null;
    const v =
      key === "session_id"
        ? (task.claim_session_id ?? (typeof progress["session_id"] === "string" ? progress["session_id"] : null))
        : key === "model_provider"
          ? task.claim_provider
          : key === "model_id"
            ? task.claim_model
            : task.claim_variant;
    return v !== null && v !== undefined && v !== "" ? (v as string) : null;
  };
  const sessionId = optText(req, "session_id") ?? claimMark("session_id");
  const provider = optText(req, "model_provider") ?? claimMark("model_provider");
  const model = optText(req, "model_id") ?? claimMark("model_id");
  const variant = optText(req, "model_variant") ?? claimMark("model_variant");
  const note = await store.insertNote({
    task_id: taskId as number,
    author,
    author_kind: authorKind,
    session_id: sessionId,
    model_provider: provider,
    model_id: model,
    model_variant: variant,
    body,
    created_at: nowIso(env),
    edited_at: null,
    deleted_at: null,
  });
  await emit(store, env, author, taskId as number, "note_added", {
    actor: author,
    author_kind: authorKind,
    session_id: sessionId,
    model_provider: provider,
    model_id: model,
    model_variant: variant,
    chars: [...body].length,
    note_id: note.id,
  });
  return ok({ row: noteRowJson(note) });
}

async function verbNoteList(store: QueueStore, env: QueueEnv, req: Req): Promise<Resp> {
  void env;
  const taskId = intOrNull(req["task_id"]);
  if (taskId === null) fail(2, "note-list: task_id is required");
  const includeRemoved = req["include_removed"] === true;
  const latest = intOrNull(req["latest"]) ?? intOrNull(req["limit"]) ?? 1000;
  const limit = Math.min(1000, Math.max(1, latest));
  const all = await store.listNotes(taskId as number, includeRemoved);
  const rows = all.slice(-limit).map(noteRowJson);
  const live = includeRemoved ? await store.listNotes(taskId as number, false) : all;
  return ok({ row: { task_id: taskId, rows, count: live.length } });
}

async function verbNoteEdit(store: QueueStore, env: QueueEnv, req: Req): Promise<Resp> {
  const noteId = intOrNull(req["note_id"]);
  if (noteId === null) fail(2, "note-edit: note_id is required");
  const author = noteAuthor(req);
  const body = validateNoteBody(req);
  return noteWrite(store, env, "note-edit", noteId as number, author, body);
}

async function verbNoteRemove(store: QueueStore, env: QueueEnv, req: Req): Promise<Resp> {
  const noteId = intOrNull(req["note_id"]);
  if (noteId === null) fail(2, "note-remove: note_id is required");
  const author = noteAuthor(req);
  return noteWrite(store, env, "note-remove", noteId as number, author, null);
}

async function noteWrite(
  store: QueueStore,
  env: QueueEnv,
  verb: string,
  noteId: number,
  author: string,
  newBody: string | null,
): Promise<Resp> {
  const before = await store.getNote(noteId);
  const changed =
    newBody !== null
      ? await store.editNote(noteId, author, newBody, nowIso(env))
      : await store.removeNote(noteId, author, nowIso(env));
  if (!changed) {
    if (!before) fail(1, `${verb}: note ${noteId} does not exist`);
    if (before.deleted_at !== null) fail(1, `${verb}: note ${noteId} was removed`);
    if (before.author !== author) {
      fail(1, `${verb}: note ${noteId} belongs to ${before.author}; only its author may change it`);
    }
    fail(1, `${verb}: note ${noteId} changed concurrently; retry`);
  }
  const note = await store.getNote(noteId);
  if (!note) fail(1, `${verb}: note ${noteId} is not readable after its write`);
  await emit(store, env, author, note.task_id, newBody !== null ? "note_edited" : "note_removed", {
    actor: author,
    note_id: noteId,
    previous_body: before?.body ?? null,
    session_id: note.session_id,
    model_provider: note.model_provider,
    model_id: note.model_id,
    model_variant: note.model_variant,
  });
  return ok({ row: noteRowJson(note) });
}

interface LinkRefParsed {
  other_kind: string;
  repo: string | null;
  number: number | null;
  other_task_id: number | null;
  link_kind: string;
  link_key: string;
}

function validRepo(repo: string): boolean {
  const parts = repo.split("/");
  return parts.length === 2 && parts[0] !== "" && parts[1] !== "";
}

function requestLink(req: Req): LinkRefParsed {
  const kind = str(req["link_kind"]) ?? "";
  if (!LINK_KINDS.includes(kind)) {
    fail(2, `link: kind ${JSON.stringify(kind)} is not one of ${LINK_KINDS.join(", ")}`);
  }
  const targets = ["other_issue", "other_pr", "other_task_id"].filter((k) => req[k] !== undefined && req[k] !== null);
  if (targets.length !== 1) {
    fail(2, "link: exactly one of other_issue, other_pr, or other_task_id is required");
  }
  if (req["other_issue"] !== undefined && req["other_issue"] !== null) {
    const t = isObj(req["other_issue"]) ? (req["other_issue"] as JsonObject) : {};
    const repo = (str(t["repo"]) ?? "").trim();
    const number = intOrNull(t["number"]) ?? 0;
    if (!validRepo(repo) || number <= 0) fail(2, "link: issue target requires owner/repo and a positive number");
    if (kind === "pr_for") fail(2, "link: pr_for requires a pull-request target");
    return {
      other_kind: "issue",
      repo,
      number,
      other_task_id: null,
      link_kind: kind,
      link_key: `issue:${repo}#${number}`,
    };
  }
  if (req["other_pr"] !== undefined && req["other_pr"] !== null) {
    const t = isObj(req["other_pr"]) ? (req["other_pr"] as JsonObject) : {};
    const repo = (str(t["repo"]) ?? "").trim();
    const number = intOrNull(t["number"]) ?? 0;
    if (!validRepo(repo) || number <= 0) {
      fail(2, "link: pull-request target requires owner/repo and a positive number");
    }
    if (kind === "implements") fail(2, "link: implements requires an issue target");
    return {
      other_kind: "pr",
      repo,
      number,
      other_task_id: null,
      link_kind: kind,
      link_key: `pr:${repo}#${number}`,
    };
  }
  const taskId = intOrNull(req["other_task_id"]) ?? 0;
  if (taskId <= 0) fail(2, "link: task target requires a positive task id");
  return {
    other_kind: "task",
    repo: null,
    number: null,
    other_task_id: taskId,
    link_kind: kind,
    link_key: `task:${taskId}`,
  };
}

async function verbLinkAdd(store: QueueStore, env: QueueEnv, req: Req): Promise<Resp> {
  return verbLinkChange(store, env, req, true);
}

async function verbLinkRemove(store: QueueStore, env: QueueEnv, req: Req): Promise<Resp> {
  return verbLinkChange(store, env, req, false);
}

async function verbLinkChange(store: QueueStore, env: QueueEnv, req: Req, add: boolean): Promise<Resp> {
  const taskId = intOrNull(req["task_id"]) ?? 0;
  if (taskId <= 0) fail(2, "link: task_id must be positive");
  const link = requestLink(req);
  const worker = optText(req, "worker") ?? "fleet queue link";
  const task = await store.getTask(taskId);
  if (!task) fail(5, `link: task ${taskId} does not exist`);
  const existing = await store.getLink(taskId, link.link_kind, link.link_key, false);
  if (add && existing) {
    return ok({ row: linkRowJson(existing), changed: false });
  }
  if (!add && !existing) {
    fail(5, `link: task ${taskId} has no active ${link.link_kind} link ${link.link_key}`);
  }
  let row: LinkRow;
  let changed: boolean;
  if (add) {
    row = await store.insertLink({
      task_id: taskId,
      other_kind: link.other_kind,
      other_repo: link.repo,
      other_number: link.number,
      other_task_id: link.other_task_id,
      link_kind: link.link_kind,
      link_key: link.link_key,
      created_by: worker,
      created_at: nowIso(env),
      removed_at: null,
      removed_by: null,
    });
    changed = row.removed_at === null && row.created_by === worker;
    // A re-add after a remove inserts a fresh row; an idempotent
    // duplicate was already returned above, so a stored row here is
    // the write this call made unless it is the removed predecessor.
    if (row.removed_at !== null) fail(5, "link: linked was not recorded");
  } else {
    changed = await store.removeLink((existing as LinkRow).id, nowIso(env), worker);
    const after = await store.getLink(taskId, link.link_kind, link.link_key, true);
    if (!after) fail(5, "link: unlinked was not recorded");
    row = after;
  }
  await emitMarked(store, env, worker, task, add ? "linked" : "unlinked", {
    link_kind: link.link_kind,
    other_kind: link.other_kind,
    other_repo: link.repo,
    other_number: link.number,
    other_task_id: link.other_task_id,
    link_key: link.link_key,
    actor: worker,
  });
  return ok({ row: linkRowJson(row), changed });
}

async function verbLinkList(store: QueueStore, env: QueueEnv, req: Req): Promise<Resp> {
  void env;
  const taskId = intOrNull(req["task_id"]);
  if (taskId === null || taskId <= 0) fail(2, "link list: task_id must be positive");
  const task = await store.getTask(taskId as number);
  if (!task) fail(5, `link list: task ${taskId} does not exist`);
  const includeRemoved = req["include_removed"] === true;
  const rows = (await store.listLinks(taskId as number, includeRemoved)).map(linkRowJson);
  return ok({ task_id: taskId, links: rows });
}

// ---------------------------------------------------------------------------
// Repair (#18272, slice of #18230): the door port of the native
// repair verb (turso_queue/repair.rs, #13191) — in-place repair
// of quarantined / malformed task packets. The update/recheck
// family's first slice: repair is self-contained (one task, no
// sweep machinery, no GitHub-sync side effect).
//
// The contract is the native one, unchanged: run the packet
// validators (the same validatePacket oracle the claim guard
// runs) and fix only defect classes whose correct value can be
// re-derived by performing the check the field attests to —
// today the dedupe stamp (payload.dedupe checked_at/basis),
// repaired by re-performing the dedupe check live. Anything else
// is unrepairable: the verb fails, lists the defects, and mutates
// nothing. Repairs are computed and re-validated in memory first;
// the write lands only when the repaired packet passes validation
// clean, as one status-guarded conditional update plus the
// `repaired` timeline event.
//
// State rules (native parity): repair loads a task in a
// non-terminal state (blocked, queued, parked, handed_off); a
// claimed task is never mutated under its worker; cancelled and
// failed tasks stay revive's job. On success a blocked task
// returns to queued, or stays blocked with its recorded deps and
// holds intact when it carries them; the quarantine error is
// discarded.
//
// One transport divergence, by construction: the native verb
// wraps the repair in one libsql transaction and reconciles a
// lost COMMIT response by operation id (#13579). The door's
// store seam has no multi-statement transaction; the
// status-guarded conditionalUpdateTask is the atomic unit here
// (the same seam every other door verb writes through), so a
// state change mid-repair refuses the write instead of landing
// it, and there is no commit outcome to reconcile.
// ---------------------------------------------------------------------------

/** The basis a repair stamp records: the repair verb performed
 * the dedupe check itself, at repair time (#13191). Mirror of
 * REPAIR_DEDUPE_BASIS in turso_queue/repair.rs. */
const REPAIR_DEDUPE_BASIS =
  "fleet queue repair: dedupe re-checked live at repair time; no other live task holds this work identity or dedupe key";

/** Mirror of DEDUPE_STAMP_ERROR in the native validate.rs: the
 * one defect class repair can fix. The string is the validator's
 * own (queue-validate.ts pushes it literally). */
const DEDUPE_STAMP_ERROR = "payload.dedupe: must have checked_at and basis as non-empty strings";

const QUARANTINE_PREFIX = "quarantined by claim path";

/** #13579: an independent hold on a blocked row. A lane or manual
 * block records its blocker and reason in progress, and a
 * dependency block keeps a live dep record; any of these must
 * survive a payload repair. */
function repairHoldActive(row: TaskRow): boolean {
  const progress = progressOf(row);
  return (
    depBlockActive(row) ||
    progress["blocked_via"] !== undefined ||
    progress["blocker"] !== undefined ||
    progress["reason_class"] !== undefined
  );
}

/** Another live, valid task holding this row's dedupe key in the
 * same queue, if any. The key half of the dedupe re-check: a
 * quarantined (invalid) row never counts as a holder — it
 * carries no servable work, the same rule the enqueue identity
 * check applies (#10627) — and the candidate never counts
 * itself. */
async function liveDedupeKeyHolder(store: QueueStore, env: QueueEnv, row: TaskRow): Promise<TaskRow | null> {
  const key = row.dedupe_key ?? "";
  if (key === "") return null;
  const rows = await store.tasksByDedupe(row.queue, key);
  for (const r of rows) {
    if (r.id === row.id) continue;
    if (!LIVE_STATUSES.includes(r.status)) continue;
    if (claimGuardReason(env, r) === null) return r;
  }
  return null;
}

async function verbRepair(store: QueueStore, env: QueueEnv, req: Req): Promise<Resp> {
  const taskId = intOrNull(req["task_id"]) ?? 0;
  const worker = str(req["worker"]) ?? "";
  const reason = str(req["reason"]) ?? "";
  const dryRun = req["dry_run"] === true;
  const opId = `repair:${taskId}:${nowIso(env)}:${worker}`;
  const row = await store.getTask(taskId);
  if (row === null) fail(5, `repair_task: task ${taskId} does not exist`);
  const status = row.status;
  if (status === "claimed") {
    const holder = row.worker_id !== null && row.worker_id !== "" ? row.worker_id : "a worker";
    fail(5, `repair_task: task ${taskId} is claimed by ${holder}; repair never mutates a task a worker holds`);
  }
  if (status === "cancelled" || status === "failed") {
    fail(
      5,
      `repair_task: task ${taskId} is ${status}; repair does not restore a ${status} task — revive it first (\`fleet queue revive ${taskId}\`), then repair`,
    );
  }
  if (status === "done") {
    fail(5, `repair_task: task ${taskId} is done (terminal); there is nothing to repair`);
  }
  if (!["blocked", "queued", "parked", "handed_off"].includes(status)) {
    fail(5, `repair_task: task ${taskId} is ${status}; repair does not handle that state`);
  }
  // The defect list is the claim guard's own oracle, itemized:
  // claim and repair can never disagree about what is broken.
  const [defects] = validatePacket(row as unknown as Json, env.nowEpoch());
  if (defects.length === 0) {
    return ok({
      row: { task_id: taskId, outcome: "no_defects", defects, repairs: [], dry_run: dryRun, status, row },
    });
  }
  const unrepairable = defects.filter((d) => d !== DEDUPE_STAMP_ERROR);
  if (unrepairable.length > 0) {
    fail(
      5,
      `repair_task: task ${taskId} has defects repair cannot fix: ${unrepairable.join("; ")}; repairs never invent content, and nothing was changed`,
    );
  }
  // The one repairable class today: the dedupe stamp.
  // Re-perform the dedupe check live before stamping.
  const checks: string[] = [];
  const identity = workIdentity(row);
  if (identity !== null) {
    const holder = await liveIdentityHolder(store, env, identity);
    if (holder !== null) {
      fail(
        5,
        `repair_task: task ${taskId}: dedupe re-check found a live duplicate — task ${holder.id} already holds work identity ${identity.key} (status ${holder.status}, queue ${holder.queue}); stamping checked_at/basis would be a false attestation, and nothing was changed`,
      );
    }
    checks.push(`work identity ${identity.key}`);
  }
  const keyHolder = await liveDedupeKeyHolder(store, env, row);
  if (keyHolder !== null) {
    fail(
      5,
      `repair_task: task ${taskId}: dedupe re-check found a live duplicate — task ${keyHolder.id} already holds dedupe key ${row.dedupe_key ?? ""} in this queue (status ${keyHolder.status}); stamping checked_at/basis would be a false attestation, and nothing was changed`,
    );
  }
  if ((row.dedupe_key ?? "") !== "") {
    checks.push(`dedupe key ${row.dedupe_key ?? ""}`);
  }
  if (checks.length === 0) {
    fail(
      5,
      `repair_task: task ${taskId} carries neither a work identity nor a dedupe key; the dedupe stamp cannot be honestly re-derived, and nothing was changed`,
    );
  }
  // Stamp in memory, then re-validate the whole packet: the
  // write below happens only for a packet that passes clean, so
  // a repair can never leave a half-fixed row.
  const stamp = nowIso(env);
  const payload = taskPayload(row);
  if (!isObj(row.payload)) {
    fail(5, `repair_task: task ${taskId}: payload is not an object; nothing was changed`);
  }
  const repairedPayload = clone(payload);
  const dedupeRaw = repairedPayload["dedupe"];
  const dedupe: JsonObject = isObj(dedupeRaw) ? dedupeRaw : {};
  dedupe["checked_at"] = stamp;
  dedupe["basis"] = REPAIR_DEDUPE_BASIS;
  repairedPayload["dedupe"] = dedupe;
  const repairedRow: TaskRow = { ...row, payload: repairedPayload };
  const [errors] = validatePacket(repairedRow as unknown as Json, env.nowEpoch());
  if (errors.length > 0) {
    fail(
      5,
      `repair_task: task ${taskId}: repaired packet still fails validation: ${errors.join("; ")}; nothing was changed`,
    );
  }
  const guard = claimGuardReason(env, repairedRow);
  if (guard !== null) {
    fail(5, `repair_task: task ${taskId}: repaired packet still fails the claim guard: ${guard}; nothing was changed`);
  }
  const repairs = [
    {
      field: "payload.dedupe",
      defect: DEDUPE_STAMP_ERROR,
      action: "stamped checked_at/basis by re-performing the dedupe check live",
      checked_at: stamp,
      basis: REPAIR_DEDUPE_BASIS,
      checks,
    },
  ];
  // Restore: a blocked task with a dep record stays blocked on
  // its deps (the dep rechecker owns its release); any other
  // blocked task returns to queued. The quarantine error is
  // discarded — the packet it named is fixed. A non-blocked task
  // keeps its state and any unrelated recorded error.
  // #13579: a blocked row is released only on positive
  // claim-quarantine provenance with no independent hold
  // (lane/manual block metadata, or a live dep block). Any other
  // blocked row keeps its status, error and metadata.
  const recordedError = row.last_error ?? "";
  const quarantined = recordedError.startsWith(QUARANTINE_PREFIX);
  const restoreStatus = status === "blocked" ? (quarantined && !repairHoldActive(row) ? "queued" : "blocked") : status;
  const newError: string | null =
    restoreStatus === "blocked"
      ? recordedError !== ""
        ? recordedError
        : null
      : quarantined || recordedError === ""
        ? null
        : recordedError;
  if (dryRun) {
    return ok({
      row: {
        task_id: taskId,
        outcome: "dry_run",
        defects,
        repairs,
        dry_run: true,
        status,
        status_after: restoreStatus,
        row,
      },
    });
  }
  const updated = await store.conditionalUpdateTask(
    taskId,
    { status },
    {
      payload: repairedPayload,
      status: restoreStatus,
      last_error: newError,
      updated_at: nowIso(env),
    },
  );
  if (!updated) {
    fail(5, `repair_task: task ${taskId} changed state while repair ran; nothing was changed`);
  }
  await emitMarked(store, env, worker, row, "repaired", {
    via: "repair_task_turso",
    operator: worker,
    reason,
    defects,
    repairs,
    status_before: status,
    status_after: restoreStatus,
    discarded_error: recordedError,
    operation_id: opId,
  });
  const after = (await store.getTask(taskId)) as TaskRow;
  return ok({
    row: {
      task_id: taskId,
      outcome: "repaired",
      defects,
      repairs,
      dry_run: false,
      status_before: status,
      status_after: restoreStatus,
      row: after,
    },
  });
}

// ---------------------------------------------------------------------------
// Manual-only update (#18282, slice of #18230): the door port of
// the native manual_only_update verb (turso_queue/lifecycle.rs,
// #9178 §4 criterion 1 update half, #16666) — set or clear a live
// task's manual_only flag after enqueue. The update/recheck
// family's second slice, after repair (#18272).
//
// Authorization mirrors the native §1 path, checked in the
// native order so the audit record names the path that
// authorized: the task creator (the actor recorded on the task's
// `enqueued` event, when that actor is a real caller rather than
// the broker's `enqueue_repo_task` system stamp), the currently
// bound worker (the claim holder on the row), the live-bound
// session (the lane ledger's session, presented as `session_id`
// in the request), or an explicit operator action
// (`operator: true`) carrying a reason. Every change is
// audit-logged as a `manual_only_updated` event carrying actor,
// prior value, new value, and reason; a refusal is logged as
// `manual_only_update_refused`. Terminal tasks are refused (the
// native status list is queued / claimed / parked / blocked —
// anything else, handed_off included, is refused with the
// native "terminal" wording). The requested value:
// `manual_only` must be a JSON boolean; `clear: true` is sugar
// for `manual_only: false`. Oracle: the task row's manual_only
// plus the `manual_only_updated` event detail.
//
// The write is the door's seam equivalent of the native
// updated_at + prior-value guarded UPDATE: one
// conditionalUpdateTask guarded on both, the event emitted only
// when the update landed.
// ---------------------------------------------------------------------------

/** The §1 authorization shared by the native update verbs
 * (resume_update, manual_only_update), checked in the native
 * order. Returns the authorizing path's name, or null. */
async function updateAuthorizedVia(
  store: QueueStore,
  row: TaskRow,
  actor: string,
  req: Req,
  operator: boolean,
  hasReason: boolean,
): Promise<string | null> {
  const events = await store.eventsForTask(row.id);
  const enqueued = events.find((e) => e.kind === "enqueued");
  const creator =
    enqueued !== undefined &&
    typeof enqueued.worker_id === "string" &&
    enqueued.worker_id !== "" &&
    enqueued.worker_id !== "enqueue_repo_task"
      ? enqueued.worker_id
      : null;
  if (creator !== null && creator === actor) return "creator";
  if (row.status === "claimed" && row.worker_id === actor) return "bound_worker";
  const ledger = await store.getLedger(row.id);
  if (ledger !== null) {
    const bound = boundSession(ledger.session_id, clearedSessionId(row));
    const presented = str(req["session_id"]);
    if (bound !== null && presented !== undefined && presented === bound) return "bound_session";
  }
  if (operator && hasReason) return "operator";
  return null;
}

async function verbManualOnlyUpdate(store: QueueStore, env: QueueEnv, req: Req): Promise<Resp> {
  const taskId = intOrNull(req["task_id"]) ?? intOrNull(req["id"]) ?? 0;
  // Authenticated caller identity (#14100), exactly like the
  // native lifecycle verbs: the worker id presented over the
  // authenticated channel; a legacy `actor` string is honored
  // only when no worker is present.
  const workerRaw = str(req["worker"]);
  const actor =
    (workerRaw !== undefined && workerRaw.trim() !== "" ? workerRaw : str(req["actor"])) ?? "fleet-queue-cli";
  const reasonRaw = str(req["reason"]);
  const reason = reasonRaw !== undefined && reasonRaw.trim() !== "" ? reasonRaw.trim() : null;
  const operator = req["operator"] === true;
  // The requested value: a present `manual_only` key must be a
  // boolean; `clear: true` clears; neither is a usage error —
  // there is nothing to update.
  let requested: boolean;
  if (req["manual_only"] !== undefined) {
    if (typeof req["manual_only"] !== "boolean") {
      fail(2, "manual_only_update: manual_only must be a boolean");
    }
    requested = req["manual_only"] as boolean;
  } else if (req["clear"] === true) {
    requested = false;
  } else {
    fail(2, "manual_only_update: nothing to do — pass manual_only (true to set, false to clear) or clear");
  }
  const row = await store.getTask(taskId);
  if (row === null) fail(2, `manual_only_update: task ${taskId} does not exist`);
  const status = row.status;
  if (!["queued", "claimed", "parked", "blocked"].includes(status)) {
    fail(2, `manual_only_update: task ${taskId} is terminal (${status})`);
  }
  const prior = row.manual_only === true;
  const authorizedVia = await updateAuthorizedVia(store, row, actor, req, operator, reason !== null);
  if (authorizedVia === null) {
    await emitMarked(store, env, actor, row, "manual_only_update_refused", {
      actor,
      prior,
      requested,
      reason,
      operator,
      via: "manual_only_update",
    });
    fail(
      2,
      `manual_only_update: task ${taskId} manual_only may only be changed by its creator, its bound worker/session, or an operator action with a reason (actor ${actor})`,
    );
  }
  if (prior === requested) {
    return ok({ row, changed: false });
  }
  const updated = await store.conditionalUpdateTask(
    taskId,
    { updated_at: row.updated_at, manual_only: prior },
    { manual_only: requested, updated_at: nowIso(env) },
  );
  if (!updated) {
    fail(2, `manual_only_update: task ${taskId} changed concurrently; retry the update`);
  }
  await emitMarked(store, env, actor, row, "manual_only_updated", {
    actor,
    prior,
    new: requested,
    reason,
    operator,
    authorized_via: authorizedVia,
    via: "manual_only_update",
  });
  const fresh = (await store.getTask(taskId)) as TaskRow;
  return ok({ row: fresh, changed: true });
}

// ---------------------------------------------------------------------------
// Resume update + resolution backfill (#18274, slice of #18230):
// the update/recheck family's last two door slices, after repair
// (#18272), manual-only-update (#18282) and reprioritize + the
// recheck pair below. These two needed the store column extension
// first (the #18257 pattern): the door's task row now models
// resume_session_id and the resolution columns (queue-store.ts
// TaskRow; TASK_EXTENSION_TEXT_COLS in libsql-queue-store.ts).
//
// Resume update is the door port of the native verb_resume_update
// (turso_queue/lifecycle.rs, #9178 §1 criterion 2 update half):
// set, replace, or clear a live task's resume_session_id after
// enqueue. Authorization is the shared §1 path
// (updateAuthorizedVia): creator, bound worker/session, or an
// operator action with a reason. Every change is audit-logged as
// a `resume_updated` event carrying actor, prior value, new
// value, and reason; a refusal is logged as
// `resume_update_refused`. Terminal tasks are refused. Validation
// mirrors enqueue: a set value is trimmed and must be non-empty;
// an explicit null (or `clear: true`) clears. The write is the
// door's seam equivalent of the native updated_at +
// resume_session_id guarded UPDATE: one conditionalUpdateTask
// guarded on both, the event emitted only when the update landed.
// ---------------------------------------------------------------------------

async function verbResumeUpdate(store: QueueStore, env: QueueEnv, req: Req): Promise<Resp> {
  const taskId = intOrNull(req["task_id"]) ?? intOrNull(req["id"]) ?? 0;
  // Authenticated caller identity (#14100), exactly like the
  // native lifecycle verbs.
  const workerRaw = str(req["worker"]);
  const actor =
    (workerRaw !== undefined && workerRaw.trim() !== "" ? workerRaw : str(req["actor"])) ?? "fleet-queue-cli";
  const reasonRaw = str(req["reason"]);
  const reason = reasonRaw !== undefined && reasonRaw.trim() !== "" ? reasonRaw.trim() : null;
  const operator = req["operator"] === true;
  // The requested value: a present `resume_session_id` key sets
  // (string) or clears (null); `clear: true` clears; neither is
  // a usage error — there is nothing to update.
  let requested: string | null;
  if (req["resume_session_id"] !== undefined) {
    const raw = req["resume_session_id"];
    if (raw === null) {
      requested = null;
    } else if (typeof raw === "string") {
      const trimmed = raw.trim();
      if (trimmed === "") {
        fail(2, "resume_update: resume_session_id must be a non-empty string");
      }
      requested = trimmed;
    } else {
      fail(2, "resume_update: resume_session_id must be a string or null");
    }
  } else if (req["clear"] === true) {
    requested = null;
  } else {
    fail(2, "resume_update: nothing to do — pass resume_session_id (a session id, or null to clear) or clear");
  }
  const row = await store.getTask(taskId);
  if (row === null) fail(2, `resume_update: task ${taskId} does not exist`);
  const status = row.status;
  if (!["queued", "claimed", "parked", "blocked"].includes(status)) {
    fail(2, `resume_update: task ${taskId} is terminal (${status})`);
  }
  const prior = row.resume_session_id ?? null;
  const authorizedVia = await updateAuthorizedVia(store, row, actor, req, operator, reason !== null);
  if (authorizedVia === null) {
    await emitMarked(store, env, actor, row, "resume_update_refused", {
      actor,
      prior,
      requested,
      reason,
      operator,
      via: "resume_update",
    });
    fail(
      2,
      `resume_update: task ${taskId} resume hint may only be changed by its creator, its bound worker/session, or an operator action with a reason (actor ${actor})`,
    );
  }
  if (prior === requested) {
    return ok({ row, changed: false });
  }
  const updated = await store.conditionalUpdateTask(
    taskId,
    { updated_at: row.updated_at, resume_session_id: prior },
    { resume_session_id: requested, updated_at: nowIso(env) },
  );
  if (!updated) {
    fail(2, `resume_update: task ${taskId} changed concurrently; retry the update`);
  }
  await emitMarked(store, env, actor, row, "resume_updated", {
    actor,
    prior,
    new: requested,
    reason,
    operator,
    authorized_via: authorizedVia,
    via: "resume_update",
  });
  const fresh = (await store.getTask(taskId)) as TaskRow;
  return ok({ row: fresh, changed: true });
}

// ---------------------------------------------------------------------------
// Resolution backfill (#18274, slice of #18230): the door port of
// the native verb_resolution_backfill (turso_queue/admin.rs,
// #14170 Q2) — infer only terminal resolutions that the stored
// record proves (verified dispositions, already-solved triage
// outcomes, uniquely identified duplicates), idempotently, and
// return the census. The updates run in the store (the native
// UPDATEs verbatim in the SQL stores; the same predicates in the
// fixture store); ambiguous legacy rows stay NULL.
// ---------------------------------------------------------------------------

async function verbResolutionBackfill(store: QueueStore, _env: QueueEnv, _req: Req): Promise<Resp> {
  const census = await store.resolutionBackfill();
  return ok({ row: census });
}

// ---------------------------------------------------------------------------
// Reprioritize + the recheck pair (#18274, slice of #18230): the
// update/recheck family's remaining door slices, after repair
// (#18272) and manual-only-update (#18282).
//
// Reprioritize is the door port of the native verb_reprioritize
// (turso_queue/lifecycle.rs, #14100/#16857): resolve the target
// against the fleet.queue v1 profile, refuse terminal tasks,
// CAS on the stored priority, mirror the target into
// payload.priority when the packet states one, stamp
// progress.reprioritize_sync_pending and record the
// reprioritize_sync_outbox intent when the task is issue-linked
// (the broker's sync worker fulfills it — the door never writes
// GitHub), and audit `reprioritized` with marks. One transport
// divergence, by construction: the native verb couples the task
// mutation, the event and the outbox insert in one libsql
// transaction; the door's seam is the conditional update, so the
// event and the outbox row follow the landed update (the same
// seam every other door verb writes through).
// ---------------------------------------------------------------------------

/** Mirror of validate.rs resolve_priority: any integer in the free
 *  priority range (numeric strings accepted and parsed) is returned
 *  unchanged; values outside the range fail at the boundary. */
function resolvePriorityOrFail(raw: Json | undefined): number {
  let n: number | null = null;
  if (typeof raw === "number" && Number.isInteger(raw)) {
    n = raw;
  } else if (typeof raw === "string" && /^[+-]?[0-9]+$/.test(raw.trim())) {
    n = Number.parseInt(raw.trim(), 10);
  }
  if (n !== null) {
    if (n >= PRIORITY_MIN && n <= PRIORITY_MAX) return n;
    fail(2, `priority: ${n} is out of range (priority must be an integer between ${PRIORITY_MIN} and ${PRIORITY_MAX})`);
  }
  fail(2, `priority: must be an integer between ${PRIORITY_MIN} and ${PRIORITY_MAX}`);
}

/** Mirror of validate.rs category_for_priority: ≤10 critical ·
 *  11–30 high · 31–50 normal · ≥51 low. */
function categoryForPriority(n: number): string {
  if (n <= 10) return "critical";
  if (n <= 30) return "high";
  if (n <= 50) return "normal";
  return "low";
}

/** Mirror of validate.rs band_label_for_priority: the ratified
 *  bands project to their own labels (15 → expedite, 25 →
 *  next-up); every other step projects by category. */
function bandLabelForPriority(n: number): string {
  if (n === 15) return "expedite";
  if (n === 25) return "next-up";
  return `priority/${categoryForPriority(n)}`;
}

async function verbReprioritize(store: QueueStore, env: QueueEnv, req: Req): Promise<Resp> {
  const taskId = intOrNull(req["task_id"]) ?? intOrNull(req["id"]) ?? 0;
  // Authenticated caller identity (#14100), exactly like the
  // native lifecycle verbs.
  const workerRaw = str(req["worker"]);
  const actor =
    (workerRaw !== undefined && workerRaw.trim() !== "" ? workerRaw : str(req["actor"])) ?? "fleet-queue-cli";
  const reasonRaw = str(req["reason"]);
  const reason = reasonRaw !== undefined && reasonRaw.trim() !== "" ? reasonRaw.trim() : null;
  const to = resolvePriorityOrFail(req["priority"]);
  const row = await store.getTask(taskId);
  if (row === null) fail(2, `reprioritize_task: task ${taskId} does not exist`);
  const status = row.status;
  if (!["queued", "claimed", "parked", "blocked"].includes(status)) {
    fail(2, `reprioritize_task: task ${taskId} is terminal (${status})`);
  }
  const from = row.priority ?? 90;
  if (from === to) {
    return ok({ row });
  }
  const payload = taskPayload(row);
  const issue: Json = payload["issue"] ?? null;
  const repoRaw = payload["repo"];
  const repo = typeof repoRaw === "string" && repoRaw !== "" ? repoRaw : null;
  const issueNumber = isObj(issue) ? intOrNull((issue as JsonObject)["number"]) : null;
  const linked = repo !== null && issueNumber !== null && issueNumber > 0;
  const category = categoryForPriority(to);
  const set: Partial<TaskRow> = { priority: to, updated_at: nowIso(env) };
  if (isObj(row.payload) && "priority" in (row.payload as JsonObject)) {
    set.payload = { ...payload, priority: to };
  }
  if (linked) {
    set.progress = { ...progressOf(row), reprioritize_sync_pending: true };
  }
  const updated = await store.conditionalUpdateTask(taskId, { priority: from, status }, set);
  if (!updated) {
    fail(2, `reprioritize_task: task ${taskId} priority changed concurrently; retry`);
  }
  if (linked) {
    const now = nowIso(env);
    await store.insertReprioritizeSync({
      task_id: taskId,
      repo: repo as string,
      issue: issueNumber as number,
      category,
      label: bandLabelForPriority(to),
      state: "pending",
      attempts: 0,
      available_at: now,
      last_error_class: null,
      created_at: now,
      updated_at: now,
    });
  }
  await emitMarked(store, env, actor, row, "reprioritized", {
    from,
    to,
    category,
    issue,
    actor,
    reason,
    sync: linked ? "github-pending" : "no issue linked",
  });
  const fresh = (await store.getTask(taskId)) as TaskRow;
  return ok({ row: fresh });
}

// ---------------------------------------------------------------------------
// Quarantine recheck (#18274, slice of #18230): the door port of
// the native verb_quarantine_recheck (turso_queue/admin.rs,
// #10648) — every blocked, dep-free row whose recorded error is
// a claim-path quarantine is re-run through the claim guard (the
// same claimGuardReason oracle the door's claim path runs); a
// row whose error no longer reproduces is requeued. Lane-blocked
// rows are excluded (#10714): a lane block owns the row.
//
// The native transition is one snapshot-guarded SQL statement
// (quarantine_transition.sql: the exact selected row + latest
// event, lease-free, the latest event a quarantine `blocked`
// event). The door's seam equivalent is one
// conditionalUpdateTask guarded on the row's status, recorded
// error, updated_at and lease-free fields, preceded by the same
// latest-event check over eventsForTask; a guard failure rotates
// the row like the native no-write outcomes (a bare updated_at
// touch, #9609) and reports release_raced.
// ---------------------------------------------------------------------------

/** Mirror of admin.rs lane_blocked: a lane block recorded in
 *  progress or result (blocked_via "lane", or a non-empty
 *  blocker / reason_class). */
function laneBlocked(row: TaskRow): boolean {
  const marksLane = (v: Json): boolean => {
    if (!isObj(v)) return false;
    const o = v as JsonObject;
    return (
      o["blocked_via"] === "lane" ||
      (typeof o["blocker"] === "string" && o["blocker"] !== "") ||
      (typeof o["reason_class"] === "string" && o["reason_class"] !== "")
    );
  };
  return marksLane(row.progress) || marksLane(row.result);
}

type QuarantineVerdict = { kind: "not_applicable" } | { kind: "release" } | { kind: "still"; reason: string };

/** Mirror of admin.rs quarantine_recheck_verdict. */
function quarantineRecheckVerdict(env: QueueEnv, row: TaskRow): QuarantineVerdict {
  if (row.status !== "blocked") return { kind: "not_applicable" };
  if (depBlockActive(row)) return { kind: "not_applicable" };
  if (laneBlocked(row)) return { kind: "not_applicable" };
  // Revalidation cannot certify an external event (e.g. the #22556 drain report).
  if (isObj(row.ready_condition) && row.ready_condition["kind"] === "external") {
    return { kind: "not_applicable" };
  }
  const recorded = row.last_error ?? "";
  if (!recorded.startsWith("quarantined by claim path")) return { kind: "not_applicable" };
  const reason = claimGuardReason(env, row);
  return reason === null ? { kind: "release" } : { kind: "still", reason };
}

/** The native transition's latest-event guard: the task's
 *  newest event is a `blocked` event stamped by the claim-path
 *  quarantine or by an earlier recheck. */
async function quarantineProvenanceCurrent(store: QueueStore, taskId: number): Promise<boolean> {
  const events = await store.eventsForTask(taskId);
  const last = events[events.length - 1];
  if (!last || last.kind !== "blocked" || !isObj(last.detail)) return false;
  const via = (last.detail as JsonObject)["via"];
  return via === "claim_payload_quarantine" || via === "quarantine_recheck";
}

/** Rotation touch (#9609): a row the rechecker evaluated and
 *  left blocked without any other write gets updated_at bumped
 *  — deliberately no event — so the pass's updated_at window
 *  advances past it. */
async function touchRecheckCursor(store: QueueStore, env: QueueEnv, id: number): Promise<void> {
  const row = await store.getTask(id);
  if (row !== null && row.status === "blocked") {
    await store.updateTask(id, { updated_at: nowIso(env) });
  }
}

/** Mirror of admin.rs quarantine_recheck_one. Returns the
 *  outcome name ("released" / "still_quarantined" /
 *  "not_applicable" / "release_raced"). */
async function quarantineRecheckOne(store: QueueStore, env: QueueEnv, row: TaskRow): Promise<string> {
  const recorded = row.last_error ?? "";
  const verdict = quarantineRecheckVerdict(env, row);
  if (verdict.kind === "not_applicable") {
    await touchRecheckCursor(store, env, row.id);
    return "not_applicable";
  }
  if (verdict.kind === "release") {
    const provenance = await quarantineProvenanceCurrent(store, row.id);
    const updated =
      provenance &&
      (await store.conditionalUpdateTask(
        row.id,
        {
          status: "blocked",
          last_error: row.last_error,
          ready_condition: row.ready_condition,
          updated_at: row.updated_at,
          worker_id: null,
          lease_until: null,
        },
        { status: "queued", last_error: null, updated_at: nowIso(env) },
      ));
    if (!updated) {
      await touchRecheckCursor(store, env, row.id);
      return "release_raced";
    }
    await emit(store, env, "quarantine-rechecker", row.id, "unblocked", {
      reason: "recorded claim-path quarantine no longer reproduces; packet passes the claim guard (#10648 recheck)",
      via: "quarantine_recheck",
      discarded_error: recorded,
    });
    return "released";
  }
  if (verdict.reason !== recorded) {
    const provenance = await quarantineProvenanceCurrent(store, row.id);
    const updated =
      provenance &&
      (await store.conditionalUpdateTask(
        row.id,
        {
          status: "blocked",
          last_error: row.last_error,
          ready_condition: row.ready_condition,
          updated_at: row.updated_at,
          worker_id: null,
          lease_until: null,
        },
        { last_error: verdict.reason, updated_at: nowIso(env) },
      ));
    if (!updated) {
      await touchRecheckCursor(store, env, row.id);
      return "release_raced";
    }
    await emit(store, env, "quarantine-rechecker", row.id, "blocked", {
      reason: verdict.reason,
      via: "quarantine_recheck",
    });
  } else {
    await touchRecheckCursor(store, env, row.id);
  }
  return "still_quarantined";
}

/** Mirror of admin.rs run_quarantine_rechecks: the blocked,
 *  claim-path-quarantined rows, oldest-updated first. */
async function runQuarantineRechecks(store: QueueStore, env: QueueEnv, limit: number): Promise<JsonObject> {
  const all = await store.allTasks();
  const rows = all
    .filter((r) => r.status === "blocked" && (r.last_error ?? "").startsWith("quarantined by claim path"))
    .sort((a, b) => (a.updated_at < b.updated_at ? -1 : a.updated_at > b.updated_at ? 1 : 0))
    .slice(0, Math.max(0, limit));
  let checked = 0;
  let released = 0;
  let stillQuarantined = 0;
  let raced = 0;
  for (const row of rows) {
    const outcome = await quarantineRecheckOne(store, env, row);
    if (outcome === "released") {
      checked += 1;
      released += 1;
    } else if (outcome === "still_quarantined") {
      checked += 1;
      stillQuarantined += 1;
    } else if (outcome === "release_raced") {
      raced += 1;
    }
  }
  return { checked, released, still_quarantined: stillQuarantined, raced };
}

async function verbQuarantineRecheck(store: QueueStore, env: QueueEnv, req: Req): Promise<Resp> {
  const taskId = intOrNull(req["task_id"]);
  if (taskId !== null) {
    const row = await store.getTask(taskId);
    if (row === null) return ok({ row: { task_id: taskId, outcome: "no_such_task" } });
    if (row.status !== "blocked") return ok({ row: { task_id: taskId, outcome: "not_blocked" } });
    const outcome = await quarantineRecheckOne(store, env, row);
    const after = await store.getTask(taskId);
    return ok({ row: { task_id: taskId, outcome, row: after } });
  }
  return ok({ row: await runQuarantineRechecks(store, env, intOrNull(req["limit"]) ?? 200) });
}

// ---------------------------------------------------------------------------
// Time recheck (#18274, slice of #18230): the door port of the
// native verb_time_recheck (turso_queue/admin_time.rs, #14212)
// — a blocked row whose ready_condition is {"kind": "time",
// "until": …} and whose time has passed is requeued, clearing
// every wait field the condition owned. Two owners outrank the
// timer, exactly as they outrank the quarantine rechecker: a
// dep record (the dep rechecker owns the row) and a lane block.
// An unparseable `until` is never due, so a malformed condition
// surfaces instead of releasing early.
// ---------------------------------------------------------------------------

/** Mirror of admin_time.rs time_until_unix: parse a stored
 *  ready_condition `until` to unix seconds. Stored values
 *  arrive as `2026-11-16T00:14:04Z` or with a numeric ±HH:MM
 *  offset and an optional fractional-seconds part; the head
 *  must be a full YYYY-MM-DDTHH:MM:SS. Returns null for
 *  anything else. */
function timeUntilUnix(raw: string): number | null {
  let head = raw;
  let offsetSecs = 0;
  if (raw.endsWith("Z")) {
    head = raw.slice(0, -1);
  } else if (raw.length > 6) {
    const h = raw.slice(0, raw.length - 6);
    const off = raw.slice(raw.length - 6);
    if ((off[0] === "+" || off[0] === "-") && off[3] === ":") {
      const oh = Number.parseInt(off.slice(1, 3), 10);
      const om = Number.parseInt(off.slice(4, 6), 10);
      if (Number.isNaN(oh) || Number.isNaN(om)) return null;
      offsetSecs = (off[0] === "-" ? -1 : 1) * (oh * 3600 + om * 60);
      head = h;
    }
  }
  const dot = head.indexOf(".");
  if (dot >= 0) {
    const frac = head.slice(dot + 1);
    if (frac === "" || !/^[0-9]+$/.test(frac)) return null;
    head = head.slice(0, dot);
  }
  if (!/^[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-9]{2}$/.test(head)) return null;
  const u = parseRfc3339Epoch(`${head}Z`);
  return u === null ? null : u - offsetSecs;
}

type TimeVerdict = "not_applicable" | "release" | "not_due";

/** Mirror of admin_time.rs time_recheck_verdict. */
function timeRecheckVerdict(row: TaskRow, nowUnix: number): TimeVerdict {
  if (row.status !== "blocked") return "not_applicable";
  if (depBlockActive(row) || laneBlocked(row)) return "not_applicable";
  const condition = isObj(row.ready_condition) ? (row.ready_condition as JsonObject) : null;
  if (condition === null || condition["kind"] !== "time") return "not_applicable";
  const untilRaw = condition["until"];
  const until = typeof untilRaw === "string" ? timeUntilUnix(untilRaw) : null;
  return until !== null && until <= nowUnix ? "release" : "not_due";
}

/** Mirror of admin_time.rs time_recheck_one. Returns the
 *  outcome name ("released" / "not_due" / "not_applicable" /
 *  "release_raced"). */
async function timeRecheckOne(store: QueueStore, env: QueueEnv, row: TaskRow): Promise<string> {
  const verdict = timeRecheckVerdict(row, env.nowEpoch());
  if (verdict === "not_applicable") return "not_applicable";
  if (verdict === "not_due") return "not_due";
  const condition: Json = isObj(row.ready_condition) ? (row.ready_condition as Json) : null;
  const updated = await store.conditionalUpdateTask(
    row.id,
    { status: "blocked" },
    {
      status: "queued",
      not_before: null,
      park_kind: null,
      wait_kind: null,
      ready_condition: null,
      updated_at: nowIso(env),
    },
  );
  if (!updated) return "release_raced";
  await emit(store, env, "time-rechecker", row.id, "unblocked", {
    reason: "blocked until a time that has passed; the wait lapsed (#14212)",
    via: "time_recheck",
    discarded_condition: condition,
  });
  return "released";
}

/** Mirror of admin_time.rs run_time_rechecks: every blocked
 *  row carrying a time ready_condition, oldest-updated first. */
async function runTimeRechecks(store: QueueStore, env: QueueEnv, limit: number): Promise<JsonObject> {
  const all = await store.allTasks();
  const rows = all
    .filter(
      (r) => r.status === "blocked" && isObj(r.ready_condition) && (r.ready_condition as JsonObject)["kind"] === "time",
    )
    .sort((a, b) => (a.updated_at < b.updated_at ? -1 : a.updated_at > b.updated_at ? 1 : 0))
    .slice(0, Math.max(0, limit));
  let checked = 0;
  let released = 0;
  let notDue = 0;
  let raced = 0;
  for (const row of rows) {
    const outcome = await timeRecheckOne(store, env, row);
    if (outcome === "released") {
      checked += 1;
      released += 1;
    } else if (outcome === "not_due") {
      checked += 1;
      notDue += 1;
    } else if (outcome === "release_raced") {
      raced += 1;
    }
  }
  return { checked, released, not_due: notDue, raced };
}

async function verbTimeRecheck(store: QueueStore, env: QueueEnv, req: Req): Promise<Resp> {
  const taskId = intOrNull(req["task_id"]);
  if (taskId !== null) {
    const row = await store.getTask(taskId);
    if (row === null) return ok({ row: { task_id: taskId, outcome: "no_such_task" } });
    if (row.status !== "blocked") return ok({ row: { task_id: taskId, outcome: "not_blocked" } });
    const outcome = await timeRecheckOne(store, env, row);
    const after = await store.getTask(taskId);
    return ok({ row: { task_id: taskId, outcome, row: after } });
  }
  return ok({ row: await runTimeRechecks(store, env, intOrNull(req["limit"]) ?? 200) });
}

// ---------------------------------------------------------------------------
// Merge-intent stack family (#18276, slice of #18230): the door
// port of the native stack verbs (turso_queue::stacks_outbox over
// merge_intent.rs). The door's store now models the merge_intents
// rows, so stack-record / stack-list / stack-transition /
// stack-restack serve the same shapes the native verbs serve.
// Every rule — append validation and planning, the transition
// table, restack planning and taint — is the pure core's
// (merge-intent.ts); these verbs only read rows, ask the core,
// and write the planned row back, with the native CAS discipline
// on both write verbs. No GitHub work happens here: the client
// executor drives git/gh and reports each state change, so the
// stack state stays fully visible from the database alone.
// ---------------------------------------------------------------------------

function stackRowJson(r: StackRow): JsonObject {
  return {
    id: r.id,
    stack_id: r.stack_id,
    position: r.position,
    repo: r.repo,
    branch: r.branch,
    base_branch: r.base_branch,
    head_sha: r.head_sha,
    base_head_sha: r.base_head_sha,
    issue_number: r.issue_number,
    pr_number: r.pr_number,
    owner_lane: r.owner_lane,
    owner_worker: r.owner_worker,
    owner_session: r.owner_session,
    state: r.state,
    conflict_detail: r.conflict_detail,
    created_at: r.created_at,
    updated_at: r.updated_at,
  };
}

/** The core shape of one stored row, or null when the row does
 *  not parse (the native merge_intent_core filter_map). */
function mergeIntentCore(r: StackRow): MergeIntent | null {
  const state = parseIntentState(r.state);
  if (state === null) return null;
  return {
    stack_id: r.stack_id,
    position: r.position,
    repo: r.repo,
    branch: r.branch,
    base_branch: r.base_branch,
    head_sha: r.head_sha,
    base_head_sha: r.base_head_sha,
    issue_number: r.issue_number,
    pr_number: r.pr_number,
    owner_lane: r.owner_lane,
    owner_worker: r.owner_worker,
    owner_session: r.owner_session,
    state,
  };
}

function stackCores(rows: StackRow[]): MergeIntent[] {
  const out: MergeIntent[] = [];
  for (const r of rows) {
    const c = mergeIntentCore(r);
    if (c !== null) out.push(c);
  }
  return out;
}

/** The stack state the list endpoint answers: every recorded
 *  intent in merge order, plus the core's derived view (the
 *  replay walk, and where the next append lands) — all from the
 *  database alone. */
function stackStateJson(stackId: string, rows: StackRow[]): JsonObject {
  const core = stackCores(rows);
  const walk = replayPrefix(core, stackId).map((i) => ({
    position: i.position,
    branch: i.branch,
    base_branch: i.base_branch,
  }));
  return {
    stack_id: stackId,
    intents: rows.map(stackRowJson),
    replay_prefix: walk,
    next_position: nextPosition(core, stackId),
    next_base_branch: nextBaseBranch(core, stackId),
  };
}

async function verbStackRecord(store: QueueStore, env: QueueEnv, req: Req): Promise<Resp> {
  const append: AppendRequest = {
    stack_id: str(req["stack_id"]) ?? "",
    repo: str(req["repo"]) ?? "",
    branch: str(req["branch"]) ?? "",
    base_branch: str(req["base_branch"]) ?? null,
    head_sha: str(req["head_sha"]) ?? null,
    issue_number: intOrNull(req["issue_number"]),
    pr_number: intOrNull(req["pr_number"]),
    owner_lane: str(req["owner_lane"]) ?? "",
    owner_worker: str(req["owner_worker"]) ?? "",
    owner_session: str(req["owner_session"]) ?? null,
  };
  const invalid = validateAppend(append);
  if (invalid !== null) fail(2, invalid);
  // Owner lane/worker pair validation against the lane registry:
  // a recorded intent's conflict is routed to its owner pair, so
  // the pair must be one the registry actually holds — an unknown
  // lane, a lane owned by a different worker, or a disabled lane
  // would strand that routing. Mirrors the native stack_record
  // registry check (and the claim preamble's, minus the queue
  // binding: stack recording is not a claim).
  const lane = await store.getLane(append.owner_lane);
  if (lane === null) {
    fail(2, `stack_record: unknown owner lane_id ${append.owner_lane}`);
  }
  if ((lane as LaneRow).worker_id !== append.owner_worker) {
    fail(
      2,
      `stack_record: lane ${append.owner_lane} belongs to worker ${(lane as LaneRow).worker_id ?? ""}, not ${append.owner_worker}`,
    );
  }
  if ((lane as LaneRow).enabled === 0) {
    fail(2, `stack_record: lane ${append.owner_lane} is disabled`);
  }
  // One stack, one repository: refuse a cross-repo append before
  // planning — planAppend would otherwise base the new branch on
  // a tip from the other repository.
  const preExisting = stackCores(await store.stackIntents(append.stack_id));
  const crossRepo = validateAppendAgainstStack(preExisting, append);
  if (crossRepo !== null) fail(2, crossRepo);
  // Concurrent lanes recording into the same stack can read the
  // same rows and plan the same next position; the loser's INSERT
  // then hits UNIQUE(stack_id, position). Retry the whole
  // read/plan/insert cycle on that conflict so position AND base
  // branch are recalculated from the winner's row. Other errors —
  // including the UNIQUE(repo, branch) duplicate-branch refusal —
  // return immediately.
  for (let attempt = 1; ; attempt++) {
    const existing = stackCores(await store.stackIntents(append.stack_id));
    // Safety net for a cross-repo row landing between the
    // pre-check above and this read: never plan on its tip.
    const crossRepo2 = validateAppendAgainstStack(existing, append);
    if (crossRepo2 !== null) fail(2, crossRepo2);
    const planned = planAppend(existing, append);
    const now = nowIso(env);
    let inserted: StackRow;
    try {
      inserted = await store.insertStackIntent({
        stack_id: planned.stack_id,
        position: planned.position,
        repo: planned.repo,
        branch: planned.branch,
        base_branch: planned.base_branch,
        head_sha: planned.head_sha,
        base_head_sha: planned.base_head_sha,
        issue_number: planned.issue_number,
        pr_number: planned.pr_number,
        owner_lane: planned.owner_lane,
        owner_worker: planned.owner_worker,
        owner_session: planned.owner_session,
        state: planned.state,
        conflict_detail: null,
        created_at: now,
        updated_at: now,
      });
    } catch (e) {
      const msg = e instanceof Error ? e.message : String(e);
      if (attempt < 5 && msg.includes("UNIQUE constraint failed") && msg.includes("stack_id")) {
        continue;
      }
      throw e;
    }
    const rows = await store.stackIntents(append.stack_id);
    return ok({ row: { intent: stackRowJson(inserted), stack: stackStateJson(append.stack_id, rows) } });
  }
}

async function verbStackList(store: QueueStore, env: QueueEnv, req: Req): Promise<Resp> {
  void env;
  const stackId = str(req["stack_id"]);
  if (stackId === undefined) fail(2, "stack_id is required");
  const rows = await store.stackIntents(stackId as string);
  return ok({ row: stackStateJson(stackId as string, rows) });
}

async function verbStackTransition(store: QueueStore, env: QueueEnv, req: Req): Promise<Resp> {
  const stackId = str(req["stack_id"]);
  if (stackId === undefined) fail(2, "stack_id is required");
  const position = intOrNull(req["position"]);
  if (position === null) fail(2, "position is required");
  const rawTo = str(req["to_state"]);
  const to = rawTo !== undefined ? parseIntentState(rawTo) : null;
  if (to === null) {
    fail(2, `stack_transition: unknown to_state ${rawTo === undefined ? "None" : `Some(${JSON.stringify(rawTo)})`}`);
  }
  const rows = await store.stackIntents(stackId as string);
  const row = rows.find((r) => r.position === position);
  if (row === undefined) {
    fail(2, `stack_transition: no intent at stack ${stackId} position ${position}`);
  }
  const current = mergeIntentCore(row as StackRow);
  if (current === null) {
    fail(2, "stack_transition: stored intent row is unparseable");
  }
  if (!canTransition((current as MergeIntent).state, to as IntentState)) {
    fail(
      2,
      `stack_transition: illegal move ${(current as MergeIntent).state} -> ${to} for stack ${stackId} position ${position}`,
    );
  }
  // A landing records the PR that landed it; an explicit number
  // wins, otherwise the recorded one (if any) is kept.
  const prNumber = intOrNull(req["pr_number"]) ?? (current as MergeIntent).pr_number;
  // The conflict detail lives only while the intent is
  // conflicted: a fresh detail replaces it, a move out of
  // conflicted clears it.
  const conflictDetail =
    to === "conflicted" ? (str(req["conflict_detail"]) ?? (row as StackRow).conflict_detail) : null;
  // Condition the write on the state that was validated above:
  // the broker serves connections concurrently, so a second
  // transition can land between this verb's read and its UPDATE
  // — an unconditional write would let it overwrite a terminal
  // state the core has already sealed. With the validated state
  // in the predicate, a lost race affects 0 rows and is refused
  // as a concurrent change.
  const landed = await store.transitionStackIntent(
    stackId as string,
    position as number,
    (current as MergeIntent).state,
    {
      state: to as string,
      pr_number: prNumber,
      conflict_detail: conflictDetail,
      updated_at: nowIso(env),
    },
  );
  if (!landed) {
    fail(
      2,
      `stack_transition: intent at stack ${stackId} position ${position} changed concurrently (validated state ${(current as MergeIntent).state} is no longer current); re-read the stack and retry`,
    );
  }
  const fresh = await store.stackIntents(stackId as string);
  const updated = fresh.find((r) => r.position === position);
  return ok({
    row: {
      intent: updated !== undefined ? stackRowJson(updated) : null,
      stack: stackStateJson(stackId as string, fresh),
    },
  });
}

async function verbStackRestack(store: QueueStore, env: QueueEnv, req: Req): Promise<Resp> {
  const stackId = str(req["stack_id"]);
  if (stackId === undefined) fail(2, "stack_id is required");
  const position = intOrNull(req["position"]);
  if (position === null) fail(2, "position is required");
  const newBase = str(req["new_base_branch"]);
  if (newBase === undefined) fail(2, "new_base_branch is required");
  const rows = await store.stackIntents(stackId as string);
  const core = stackCores(rows);
  const restack: RestackRequest = {
    stack_id: stackId as string,
    position: position as number,
    new_base_branch: newBase as string,
    new_head_sha: str(req["head_sha"]) ?? null,
  };
  let planned: MergeIntent;
  try {
    planned = planRestack(core, restack);
  } catch (e) {
    fail(2, e instanceof Error ? e.message : String(e));
  }
  // planRestack found the intent; its validated base AND its
  // validated lifecycle state are the CAS predicates for the
  // write below. The state predicate matters: transitions do not
  // change base_branch, so a base-only predicate would let a
  // restack acknowledgement rewrite the recorded base/head of an
  // intent that a concurrent transition just landed or abandoned
  // — terminal records are sealed.
  const currentIntent = core.find((i) => i.position === position);
  const currentBase = (currentIntent as MergeIntent).base_branch;
  const currentState = (currentIntent as MergeIntent).state;
  const landed = await store.restackStackIntent(stackId as string, position as number, currentBase, currentState, {
    base_branch: (planned as MergeIntent).base_branch,
    head_sha: (planned as MergeIntent).head_sha,
    base_head_sha: (planned as MergeIntent).base_head_sha,
    updated_at: nowIso(env),
  });
  if (!landed) {
    fail(
      2,
      `stack_restack: intent at stack ${stackId} position ${position} changed concurrently (validated base or lifecycle state is no longer current); re-read the stack and retry`,
    );
  }
  const fresh = await store.stackIntents(stackId as string);
  const updated = fresh.find((r) => r.position === position);
  return ok({
    row: {
      intent: updated !== undefined ? stackRowJson(updated) : null,
      stack: stackStateJson(stackId as string, fresh),
    },
  });
}

// ---------------------------------------------------------------------------
// Dispatch (the broker's pre-dispatch gates, then the verb)
// ---------------------------------------------------------------------------

const DURATION_GATES: Record<string, { field: string; flag: string; max: number }> = {
  claim: { field: "lease_seconds", flag: "lease-seconds", max: 86400 },
  heartbeat: { field: "extend_seconds", flag: "extend-seconds", max: 86400 },
  park: { field: "delay_seconds", flag: "delay-seconds", max: 604800 },
};

function validateDurationsGate(verb: string, req: Req): void {
  const gate = DURATION_GATES[verb];
  if (!gate) return;
  const raw = req[gate.field];
  if (raw === undefined || raw === null) return;
  const n = asI64(raw);
  if (n === null || n < 1 || n > gate.max) {
    fail(2, `argument --${gate.flag}: value ${JSON.stringify(raw)} out of range 1..=${gate.max}`);
  }
}

function validateNotBeforeGate(env: QueueEnv, verb: string, req: Req): void {
  if (verb !== "park" && verb !== "revive" && verb !== "list") return;
  const nb = req["not_before"];
  if (nb === undefined || nb === null) return;
  const err = validateNotBeforeAt(nb, "not_before", env.nowEpoch());
  if (err) fail(2, err);
}

export const QUEUE_VERBS = [
  "validate",
  "enqueue",
  "claim",
  "lane",
  "bind",
  "heartbeat",
  "checkpoint",
  "park",
  "release",
  "wake",
  "block",
  "unblock",
  "dep-recheck",
  "cancel",
  "fail",
  "complete",
  "list",
  "show",
  "timeline",
  "health",
  "revive",
  "events-append",
  "events-seen",
  "events-count",
  "events-prune",
  // The broker's own name for the events read (#18245): the native
  // client calls /events-list for show/timeline/history, while the
  // door's original verb for the same handler is "timeline". Serving
  // both names keeps the client's broker path working at the door.
  "events-list",
  // The outbox read-only pair (#18257): list + metrics over the
  // creation_outbox rows the door's store models. The write verbs
  // (outbox-enqueue/claim/resolve) stay native-only — the door
  // never becomes a second sync writer.
  "outbox-list",
  "outbox-metrics",
  // The read-only query bundle (#18255): the stewardship and
  // measurement reads. meta serves only its read ops at the door.
  "meta",
  "staleness",
  "needs-user",
  "signal-count",
  "lane-share-rows",
  // #18256: the annotation family — notes + links over the door's
  // task_notes / queue_links store extension.
  "note-add",
  "note-edit",
  "note-remove",
  "note-list",
  "link-add",
  "link-remove",
  "link-list",
  // #18272: repair — the update/recheck family's first slice
  // (slice of #18230); the rest of the family stays native-only.
  "repair",
  // #18282: manual-only-update — the update/recheck family's
  // second slice (slice of #18230).
  "manual-only-update",
  // #18274: reprioritize + the recheck pair — the update/recheck
  // family's remaining door slices (slice of #18230).
  "reprioritize",
  "quarantine-recheck",
  "time-recheck",
  // #18274: resume-update + resolution-backfill — the family's
  // last two slices, on the store column extension above
  // (resume_session_id + the resolution columns).
  "resume-update",
  "resolution-backfill",
  // #18230: the actions-exec seat family — the session verbs of
  // the fleet Actions exec engine (#13774), ported in
  // src/actions-exec.ts over the D1 session store. The agent verbs
  // (register/poll/io/result) are NOT queue verbs: the runner
  // calls them on the public door at the Worker root
  // (src/routes/actions-exec.ts), where the seat pointed its
  // broker_url at dispatch. Close is dual-sided and lives in both
  // surfaces.
  "actions-exec-open",
  "actions-exec-bind",
  "actions-exec-command",
  "actions-exec-stream",
  "actions-exec-renew",
  "actions-exec-extend-request",
  "actions-exec-extend-decide",
  "actions-exec-close",
  // #18276: the merge-intent stack family — stack-record,
  // stack-list, stack-transition, stack-restack over the door's
  // merge_intents store extension (slice of #18230).
  "stack-record",
  "stack-list",
  "stack-transition",
  "stack-restack",
] as const;

export type QueueVerb = (typeof QUEUE_VERBS)[number];

/**
 * Run one broker verb against the store. The response IS the
 * broker envelope: {ok:true, ...} on success, {ok:false, exit,
 * error} on refusal — the native broker answers HTTP 200 with this
 * envelope for every verb outcome, and so does the hosted door.
 */
export async function executeQueueVerb(store: QueueStore, verb: string, req: Req, env: QueueEnv): Promise<Resp> {
  try {
    validateDurationsGate(verb, req);
    validateNotBeforeGate(env, verb, req);
    switch (verb) {
      case "validate":
        return verbValidate(env, req);
      case "enqueue":
        return await verbEnqueue(store, env, req);
      case "claim":
        return await verbClaim(store, env, req);
      case "lane":
        return await verbLane(store, env, req);
      case "bind":
        return await verbBind(store, env, req);
      case "heartbeat":
        return await verbHeartbeat(store, env, req);
      case "checkpoint":
        return await verbCheckpoint(store, env, req);
      case "park":
        return await verbPark(store, env, req);
      case "release":
        return await verbRelease(store, env, req);
      case "wake":
        return await verbWake(store, env, req);
      case "block":
        return await verbBlock(store, env, req);
      case "unblock":
        return await verbUnblock(store, env, req);
      case "dep-recheck":
        return await verbDepRecheck(store, env, req);
      case "cancel":
        return await verbCancel(store, env, req);
      case "fail":
        return await verbFail(store, env, req);
      case "complete":
        return await verbComplete(store, env, req);
      case "list":
        return await verbList(store, env, req);
      case "show":
        return await verbShow(store, env, req);
      case "timeline":
        return await verbEventsList(store, env, req);
      case "health":
        return await verbHealth(store, env, req);
      case "revive":
        return await verbRevive(store, env, req);
      case "events-append":
        return await verbEventsAppend(store, env, req);
      case "events-seen":
        return await verbEventsSeen(store, env, req);
      case "events-count":
        return await verbEventsCount(store, env, req);
      case "events-prune":
        return await verbEventsPrune(store, env, req);
      case "events-list":
        return await verbEventsList(store, env, req);
      case "outbox-list":
        return await verbOutboxList(store, env, req);
      case "outbox-metrics":
        return await verbOutboxMetrics(store, env, req);
      case "meta":
        return await verbMeta(store, env, req);
      case "staleness":
        return await verbStaleness(store, env, req);
      case "needs-user":
        return await verbNeedsUser(store, env, req);
      case "signal-count":
        return await verbSignalCount(store, env, req);
      case "lane-share-rows":
        return await verbLaneShareRows(store, env, req);
      case "note-add":
        return await verbNoteAdd(store, env, req);
      case "note-edit":
        return await verbNoteEdit(store, env, req);
      case "note-remove":
        return await verbNoteRemove(store, env, req);
      case "note-list":
        return await verbNoteList(store, env, req);
      case "link-add":
        return await verbLinkAdd(store, env, req);
      case "link-remove":
        return await verbLinkRemove(store, env, req);
      case "link-list":
        return await verbLinkList(store, env, req);
      case "repair":
        return await verbRepair(store, env, req);
      case "manual-only-update":
        return await verbManualOnlyUpdate(store, env, req);
      case "resume-update":
        return await verbResumeUpdate(store, env, req);
      case "resolution-backfill":
        return await verbResolutionBackfill(store, env, req);
      case "reprioritize":
        return await verbReprioritize(store, env, req);
      case "quarantine-recheck":
        return await verbQuarantineRecheck(store, env, req);
      case "time-recheck":
        return await verbTimeRecheck(store, env, req);
      case "actions-exec-open":
      case "actions-exec-bind":
      case "actions-exec-command":
      case "actions-exec-stream":
      case "actions-exec-renew":
      case "actions-exec-extend-request":
      case "actions-exec-extend-decide":
      case "actions-exec-close": {
        if (!env.actionsExec) {
          return { ok: false, exit: 4, error: "actions-exec is not configured on this door" };
        }
        // Broker parity: `_oidc_jwt` is injected by the door from
        // the agent's header on the public surface only; a seat
        // body never carries one (the native broker strips it the
        // same way), so a smuggled value cannot turn a seat close
        // into an agent close or vice versa.
        const clean: Req = { ...req };
        delete clean["_oidc_jwt"];
        return await executeActionsExecVerb(env.actionsExec.store, env.actionsExec.env, verb, clean);
      }
      case "stack-record":
        return await verbStackRecord(store, env, req);
      case "stack-list":
        return await verbStackList(store, env, req);
      case "stack-transition":
        return await verbStackTransition(store, env, req);
      case "stack-restack":
        return await verbStackRestack(store, env, req);
      default:
        return { ok: false, exit: 2, error: `unknown command /${verb}` };
    }
  } catch (e) {
    if (e instanceof QueueFail) {
      return { ok: false, exit: e.exit, error: e.message };
    }
    return { ok: false, exit: 4, error: e instanceof Error ? e.message : String(e) };
  }
}
