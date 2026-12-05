// The actions-exec door (#18230; the engine of #13774): live,
// short-lived exec sessions inside GitHub Actions runners, ported
// from the native broker's engine
// (pkgs/fleet/crates/fleet-queue/src/turso_queue/actions_exec.rs)
// onto the hosted Worker's D1 session store
// (src/actions-exec-store.ts). The hosted door and the native door
// are peers over the same contract: same session/lease semantics,
// same tiered extension policy, same envelopes ({ok:true, ...} /
// {ok:false, exit, error}), same OIDC binding of the runner agent
// to the session row the seat created.
//
// Shape of the port, and its deliberate divergences (all named):
//  - Seat verbs (open/bind/command/stream/renew/extend-request/
//    extend-decide/close) ride the queue door: POST
//    /v1/queue/actions-exec-<verb> behind the worker's tenancy
//    pipeline, dispatched from src/queue.ts like every queue verb.
//  - Agent verbs (register/poll/io/result/close) are the public
//    door the runner calls at {broker_url}/actions-exec-<verb>
//    (src/routes/actions-exec.ts, public routes): the seat names
//    this Worker as broker_url at dispatch, exactly as it names
//    exec.security.cab for the native door today. The handler
//    injects the X-Agent-Token header as the body's `_oidc_jwt`
//    (never accepted from the body itself — the native broker's
//    rule), and each verb verifies the JWT against GitHub's JWKS
//    and binds its claims to the session row before acting.
//  - The extension alert (the PM push queue_broker raises on a
//    successful extend-request) is built here
//    (buildExtensionAlertBody, a faithful port of needs_user.rs)
//    and raised by the route layer through an injected hook, the
//    native broker's fire-and-forget posture: a failed raise never
//    fails the verb. The hook is wired only when the deployment
//    configures the alerts intake (see src/worker.ts).
//  - The signed decide envelope (S1 of #14043) verifies with the
//    apply key the deployment configures; unconfigured, the signed
//    form refuses as "signed decide unavailable", the native
//    resolver-failure shape. Seat decides are unaffected.
//  - Handles/command ids use crypto randomness (the native uses a
//    SHA-256 over clock/pid/counter): handles are public
//    identifiers — uniqueness, not secrecy, is the requirement,
//    and the shapes (fx-<20 hex>, cmd-<16 hex>) are identical.

import { iso, type JsonObject } from "./queue-validate.ts";
import { parseJwt, fetchJwksDefault, type Jwk, type JwksFetcher } from "./jwt.ts";
import { FailClosed } from "./errors.ts";
import type { ActionsExecStore, AeSessionRow } from "./actions-exec-store.ts";

/** Per-request environment for the actions-exec verbs. */
export interface ActionsExecEnv {
  /** Service clock, epoch seconds (the queue door's clock). */
  nowEpoch: () => number;
  /** GitHub OIDC JWKS endpoint (FLEET_ACTIONS_EXEC_JWKS_URL's
   * counterpart; the production default is GitHub's). */
  jwksUri: string;
  /** JWKS fetch seam (tests inject a locally minted key set). */
  jwksFetcher: JwksFetcher;
  /** The signed-decide apply key (secret name
   * pm-aggregator.actions-exec-apply-key, resolved outside this
   * repo and installed as a Worker secret). Null = the signed
   * form is unavailable on this door. */
  applyKey: string | null;
}

export const AE_DEFAULT_JWKS_URI = "https://token.actions.githubusercontent.com/.well-known/jwks";
const AE_ISSUER = "https://token.actions.githubusercontent.com";

/** The seat verbs, served through the queue door (QUEUE_VERBS). */
export const AE_SEAT_VERBS = [
  "actions-exec-open",
  "actions-exec-bind",
  "actions-exec-command",
  "actions-exec-stream",
  "actions-exec-renew",
  "actions-exec-extend-request",
  "actions-exec-extend-decide",
  "actions-exec-close",
] as const;

/** The agent verbs, served on the public door at the Worker root. */
export const AE_AGENT_VERBS = [
  "actions-exec-register",
  "actions-exec-poll",
  "actions-exec-io",
  "actions-exec-result",
  "actions-exec-close",
] as const;

type Req = JsonObject;
type Resp = JsonObject;

function ok(fields: Record<string, unknown>): Resp {
  return { ok: true, ...fields } as Resp;
}

function fail(exit: number, message: string): Resp {
  return { ok: false, exit, error: message } as Resp;
}

/** The native terr(): a store failure is an exit-4 envelope. */
function terr(e: unknown): Resp {
  return fail(4, `store: ${e instanceof Error ? e.message : String(e)}`);
}

function reqStr(req: Req, key: string): string | undefined {
  const v = req[key];
  return typeof v === "string" ? v : undefined;
}

function reqI64(req: Req, key: string): number | null {
  const v = req[key];
  return typeof v === "number" && Number.isFinite(v) ? Math.trunc(v) : null;
}

const clamp = (v: number, lo: number, hi: number): number => Math.min(hi, Math.max(lo, v));

// ---------------------------------------------------------------------------
// Constants (actions_exec.rs)
// ---------------------------------------------------------------------------

const DEFAULT_WORKFLOW = "fleet-exec.yml";
const MIN_LEASE_S = 30;
const MAX_LIFESPAN_S = 7_200;
const DEFAULT_MAX_S = 1_800;
const MAX_EXTENSION_S = 1_800;
const EXTENSION_GRACE_S = 300;
const EXT_AUTO_SIZE_CAP_S = 1_800;
const EXT_TIER1_MAX_COUNT = 1;
const EXT_TIER2_MAX_COUNT = 2;
const EXT_AUTO_TOTAL_CAP_S = 3_600;
const EXT_DENY_WINDOW_S = 600;
const MAX_POLL_WAIT_S = 25;
const MAX_IO_CHUNK = 64 * 1024;
const SIGNED_DECIDE_WINDOW_S = 600;
const SIGNED_DECIDE_FUTURE_SKEW_S = 60;

/** Random identifier material: handles are public identifiers, not
 * credentials — uniqueness, not secrecy, is the requirement. */
function randHex(bytes: number): string {
  const buf = new Uint8Array(bytes);
  crypto.getRandomValues(buf);
  return [...buf].map((b) => b.toString(16).padStart(2, "0")).join("");
}

/** Parse the house ISO stamp (YYYY-MM-DDTHH:MM:SSZ, as iso()
 * produces) back to unix seconds. Null on any other shape — the
 * native parse_iso's contract. */
export function parseHouseIso(s: string): number | null {
  if (!/^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}Z$/.test(s)) return null;
  const y = Number(s.slice(0, 4));
  const mo = Number(s.slice(5, 7));
  const d = Number(s.slice(8, 10));
  const hh = Number(s.slice(11, 13));
  const mi = Number(s.slice(14, 16));
  const ss = Number(s.slice(17, 19));
  return Math.floor(Date.UTC(y, mo - 1, d, hh, mi, ss) / 1000);
}

// ---------------------------------------------------------------------------
// Session rows
// ---------------------------------------------------------------------------

function sessionJson(row: AeSessionRow): Record<string, unknown> {
  return {
    handle: row.handle,
    host_repo: row.host_repo,
    workflow: row.workflow,
    seat: row.seat,
    state: row.state,
    hide_logs: row.hide_logs !== 0,
    run_id: row.run_id,
    run_attempt: row.run_attempt,
    lease_until: row.lease_until,
    lease_unix: parseHouseIso(row.lease_until) ?? 0,
    max_until: row.max_until,
    max_unix: parseHouseIso(row.max_until) ?? 0,
    ext_state: row.ext_state,
    ext_seconds: row.ext_seconds,
    ext_tier: row.ext_tier,
    ext_count: row.ext_count,
    ext_total_s: row.ext_total_s,
    ext_decide_after: row.ext_decide_after,
    ext_reason: row.ext_reason,
    context: row.context,
  };
}

/** The last moment the agent may live, in unix seconds: the lease,
 * or — while an extension decision is pending — the lease plus the
 * decision grace. A pending tier-2 request instead runs to the end
 * of its deny window plus the grace. */
function hardDeadlineUnix(row: AeSessionRow): number {
  const lease = parseHouseIso(row.lease_until) ?? 0;
  if (row.ext_state !== "pending") return lease;
  if (row.ext_tier === 2) {
    const decideAfter = row.ext_decide_after ? (parseHouseIso(row.ext_decide_after) ?? lease) : lease;
    return Math.max(decideAfter, lease) + EXTENSION_GRACE_S;
  }
  return lease + EXTENSION_GRACE_S;
}

/** The state the rest of the world should treat the session as
 * being in: a live-shaped row past its hard deadline reads as
 * expired (the transition is also written back lazily by poll). */
function effectiveState(row: AeSessionRow, now: number): string {
  if (["open", "bound", "live", "extension-pending"].includes(row.state) && now > hardDeadlineUnix(row)) {
    return "expired";
  }
  return row.state;
}

type Res<T> = { ok: true; v: T } | { ok: false; resp: Resp };

async function requireSession(store: ActionsExecStore, req: Req): Promise<Res<AeSessionRow>> {
  const handle = reqStr(req, "handle");
  if (!handle) return { ok: false, resp: fail(2, "handle is required") };
  try {
    const row = await store.getSession(handle);
    if (!row) return { ok: false, resp: fail(5, `unknown session handle ${handle}`) };
    return { ok: true, v: row };
  } catch (e) {
    return { ok: false, resp: terr(e) };
  }
}

/** requireSession + the tier-2 settle: a pending tier-2 request
 * whose deny window has lapsed is granted (silence approves)
 * before the caller reads any state off the row. */
async function requireSessionSettled(
  store: ActionsExecStore,
  env: ActionsExecEnv,
  req: Req,
): Promise<Res<AeSessionRow>> {
  const first = await requireSession(store, req);
  if (!first.ok) return first;
  const row = first.v;
  try {
    if (await settleExtension(store, env, row, env.nowEpoch())) {
      const fresh = await store.getSession(row.handle);
      if (fresh) return { ok: true, v: fresh };
    }
  } catch (e) {
    return { ok: false, resp: terr(e) };
  }
  return { ok: true, v: row };
}

// ---------------------------------------------------------------------------
// Extension tiers (#13774 design amendment)
// ---------------------------------------------------------------------------

/** The tier ladder, evaluated at request time from the session's
 * counters and the ask. `rawExtendS` is the ask as requested,
 * `extendS` the same ask clamped to the per-approval bound: an
 * oversized ask is manual (tier 3) even though its grant would be
 * clamped. Pure — the tier tests name this as oracle. */
export function evaluateExtensionTier(
  extCount: number,
  extTotalS: number,
  rawExtendS: number,
  extendS: number,
): number {
  if (rawExtendS > EXT_AUTO_SIZE_CAP_S || extendS > EXT_AUTO_SIZE_CAP_S) return 3;
  if (extCount >= EXT_TIER2_MAX_COUNT) return 3;
  if (extTotalS + extendS > EXT_AUTO_TOTAL_CAP_S) return 3;
  if (extCount < EXT_TIER1_MAX_COUNT) return 1;
  return 2;
}

interface ExtensionGrant {
  extendS: number;
  tier: number;
  reason: string;
  outcome: string;
}

/** One extension grant, applied identically by every approval path
 * (tier-1 auto, tier-2 silence, manual decide): the max and the
 * lease move by the granted seconds, the counters increment, and
 * the outcome is recorded in ext_state. One conditional UPDATE;
 * returns the new (max_until, lease_until) when it landed. */
async function applyExtension(
  store: ActionsExecStore,
  env: ActionsExecEnv,
  row: AeSessionRow,
  grant: ExtensionGrant,
  fromPending: boolean,
): Promise<{ maxUntil: string; leaseUntil: string } | null> {
  const maxUnix = parseHouseIso(row.max_until) ?? 0;
  const leaseUnix = parseHouseIso(row.lease_until) ?? 0;
  const now = env.nowEpoch();
  const newMax = iso(maxUnix + grant.extendS);
  const newLease = iso(Math.min(Math.max(leaseUnix, now + grant.extendS), maxUnix + grant.extendS));
  const affected = await store.updateSessionWhere(
    row.handle,
    fromPending
      ? { extState: "pending" }
      : { statesIn: ["open", "bound", "live", "extension-pending"], extStateNotPending: true },
    {
      fields: {
        state: "live",
        ext_state: grant.outcome,
        ext_seconds: grant.extendS,
        ext_tier: grant.tier,
        ext_reason: grant.reason,
        ext_decide_after: null,
        max_until: newMax,
        lease_until: newLease,
        updated_at: iso(now),
      },
      inc: { ext_count: 1, ext_total_s: grant.extendS },
    },
  );
  return affected > 0 ? { maxUntil: newMax, leaseUntil: newLease } : null;
}

/** Settle a lapsed tier-2 deny window: silence approves. Fires at
 * most once — the grant's conditional UPDATE consumes the pending
 * state — and never for tier 3. */
async function settleExtension(
  store: ActionsExecStore,
  env: ActionsExecEnv,
  row: AeSessionRow,
  now: number,
): Promise<boolean> {
  if (row.ext_state !== "pending") return false;
  if (row.ext_tier !== 2) return false;
  if (!row.ext_decide_after) return false;
  const decideAfter = parseHouseIso(row.ext_decide_after);
  if (decideAfter === null || now < decideAfter) return false;
  const grant: ExtensionGrant = {
    extendS: clamp(row.ext_seconds ?? MAX_EXTENSION_S, 60, MAX_EXTENSION_S),
    tier: 2,
    reason: row.ext_reason ?? "",
    outcome: "silence-approved",
  };
  return (await applyExtension(store, env, row, grant, true)) !== null;
}

// ---------------------------------------------------------------------------
// Signed decide envelope — S1 of #14043 (broker half, ported).
// ---------------------------------------------------------------------------

/** Canonical signed message (design §2 envelope): the exact bytes
 * the aggregator signs and the door verifies. */
export function signedDecideMessage(handle: string, approve: boolean, answerId: string, answeredAt: string): string {
  return `${handle}|${approve ? "true" : "false"}|${answerId}|${answeredAt}`;
}

function hexDecode(s: string): Uint8Array | null {
  if (s.length === 0 || s.length % 2 !== 0 || !/^[0-9a-fA-F]+$/.test(s)) return null;
  const out = new Uint8Array(s.length / 2);
  for (let i = 0; i < out.length; i++) {
    out[i] = parseInt(s.slice(i * 2, i * 2 + 2), 16);
  }
  return out;
}

/** Verify the signed envelope on a decide request carrying `sig`.
 * Returns the fail envelope on any refusal, null when it verifies. */
async function checkSignedEnvelope(req: Req, key: Uint8Array, now: number): Promise<Resp | null> {
  const sigHex = reqStr(req, "sig");
  if (sigHex === undefined) return fail(2, "sig is required for a signed decide");
  const answerId = reqStr(req, "answer_id");
  if (!answerId) return fail(2, "answer_id is required with sig");
  const answeredAt = reqStr(req, "answered_at");
  if (!answeredAt) return fail(2, "answered_at is required with sig");
  const stampUnix = parseHouseIso(answeredAt);
  if (stampUnix === null) {
    return fail(2, "answered_at must be an ISO stamp (YYYY-MM-DDTHH:MM:SSZ)");
  }
  if (stampUnix < now - SIGNED_DECIDE_WINDOW_S || stampUnix > now + SIGNED_DECIDE_FUTURE_SKEW_S) {
    return fail(4, "signed decide envelope is outside the acceptance window (replay limit)");
  }
  const handle = reqStr(req, "handle");
  if (!handle) return fail(2, "handle is required");
  const approve = req["approve"] === true;
  const msg = signedDecideMessage(handle, approve, answerId, answeredAt);
  const sig = hexDecode(sigHex);
  if (!sig) return fail(4, "sig is not hex HMAC-SHA256");
  const hmacKey = await crypto.subtle.importKey("raw", key as BufferSource, { name: "HMAC", hash: "SHA-256" }, false, [
    "verify",
  ]);
  const verified = await crypto.subtle.verify("HMAC", hmacKey, sig as BufferSource, new TextEncoder().encode(msg));
  if (!verified) return fail(4, "signed decide envelope signature does not verify");
  return null;
}

// ---------------------------------------------------------------------------
// GitHub OIDC verification (agent auth)
// ---------------------------------------------------------------------------

/** Verified OIDC claims, reduced to what the session binding needs. */
export interface AeOidcClaims {
  repository: string;
  job_workflow_ref: string;
  run_id: number;
  run_attempt: number;
}

const jwksCache = new Map<string, { keys: Jwk[]; fetchedAt: number }>();
const JWKS_TTL_S = 600;

async function jwksKeys(env: ActionsExecEnv, force: boolean): Promise<Jwk[]> {
  const now = env.nowEpoch();
  if (!force) {
    const hit = jwksCache.get(env.jwksUri);
    if (hit && now - hit.fetchedAt < JWKS_TTL_S) return hit.keys;
  }
  const doc = await env.jwksFetcher(env.jwksUri);
  if (!doc || !Array.isArray(doc.keys)) {
    throw new Error(`jwks at ${env.jwksUri} carried no keys array`);
  }
  const keys = doc.keys.filter(
    (k) => k.kty === "RSA" && typeof k.kid === "string" && typeof k.n === "string" && typeof k.e === "string",
  );
  if (keys.length === 0) {
    throw new Error(`jwks at ${env.jwksUri} carried no usable RSA keys`);
  }
  jwksCache.set(env.jwksUri, { keys, fetchedAt: now });
  return keys;
}

async function verifyOidc(jwt: string, env: ActionsExecEnv): Promise<AeOidcClaims> {
  let parsed;
  try {
    parsed = parseJwt(jwt);
  } catch (e) {
    throw new Error(e instanceof FailClosed ? e.message : "token is not a compact JWS");
  }
  if (parsed.header["alg"] !== "RS256") throw new Error("JWT alg is not RS256");
  const kid = parsed.header["kid"];
  if (typeof kid !== "string" || kid === "") throw new Error("JWT header carries no kid");
  const verifyWith = async (keys: Jwk[]): Promise<void> => {
    const jwk = keys.find((k) => k.kid === kid);
    if (!jwk) throw new Error(`no JWKS key for kid ${kid}`);
    const key = await crypto.subtle.importKey("jwk", jwk, { name: "RSASSA-PKCS1-v1_5", hash: "SHA-256" }, false, [
      "verify",
    ]);
    const verified = await crypto.subtle.verify(
      { name: "RSASSA-PKCS1-v1_5" },
      key,
      parsed.signature as BufferSource,
      new TextEncoder().encode(parsed.signingInput),
    );
    if (!verified) throw new Error("JWT signature does not verify");
  };
  try {
    await verifyWith(await jwksKeys(env, false));
  } catch (first) {
    // One refetch on failure: the kid may belong to a key GitHub
    // rotated in since the cache filled. The original error is
    // the one reported, exactly as at the native broker.
    try {
      await verifyWith(await jwksKeys(env, true));
    } catch {
      throw first;
    }
  }
  const claims = parsed.payload;
  if (claims["iss"] !== AE_ISSUER) throw new Error("JWT issuer is not GitHub Actions");
  const exp = claims["exp"];
  if (typeof exp !== "number" || exp <= env.nowEpoch()) throw new Error("JWT is expired");
  const repository = claims["repository"];
  if (typeof repository !== "string" || repository === "") throw new Error("JWT carries no repository claim");
  const jobWorkflowRef = claims["job_workflow_ref"];
  if (typeof jobWorkflowRef !== "string" || jobWorkflowRef === "") {
    throw new Error("JWT carries no job_workflow_ref claim");
  }
  const runIdRaw = claims["run_id"];
  const runAttemptRaw = claims["run_attempt"];
  if (typeof runIdRaw !== "string" || !/^-?\d+$/.test(runIdRaw)) {
    throw new Error("JWT run_id claim is not an integer string");
  }
  if (typeof runAttemptRaw !== "string" || !/^-?\d+$/.test(runAttemptRaw)) {
    throw new Error("JWT run_attempt claim is not an integer string");
  }
  return {
    repository,
    job_workflow_ref: jobWorkflowRef,
    run_id: Number(runIdRaw),
    run_attempt: Number(runAttemptRaw),
  };
}

/** The agent-side gate shared by register/poll/io/result/close:
 * verify the JWT, then bind its claims to the session row — the
 * repository and workflow must be the ones the seat opened the
 * session for, and once a run is bound the claims must name it. */
async function verifyAgent(req: Req, row: AeSessionRow, env: ActionsExecEnv): Promise<Res<AeOidcClaims>> {
  const jwt = reqStr(req, "_oidc_jwt");
  if (!jwt) return { ok: false, resp: fail(4, "agent auth required (OIDC JWT)") };
  let claims: AeOidcClaims;
  try {
    claims = await verifyOidc(jwt, env);
  } catch (e) {
    return { ok: false, resp: fail(4, `oidc: ${e instanceof Error ? e.message : String(e)}`) };
  }
  if (claims.repository !== row.host_repo) {
    return {
      ok: false,
      resp: fail(4, `oidc repository ${claims.repository} does not match session host ${row.host_repo}`),
    };
  }
  const expectPrefix = `${row.host_repo}/.github/workflows/${row.workflow}@`;
  if (!claims.job_workflow_ref.startsWith(expectPrefix)) {
    return {
      ok: false,
      resp: fail(4, `oidc workflow ${claims.job_workflow_ref} is not the session workflow`),
    };
  }
  if (row.run_id !== null) {
    if (row.run_id !== claims.run_id) {
      return { ok: false, resp: fail(4, "oidc run does not match the bound run") };
    }
    if (row.run_attempt !== null && row.run_attempt !== claims.run_attempt) {
      return { ok: false, resp: fail(4, "oidc run attempt does not match the bound attempt") };
    }
  }
  return { ok: true, v: claims };
}

// ---------------------------------------------------------------------------
// Seat verbs (queue-door surface)
// ---------------------------------------------------------------------------

const VALID_HANDLE = /^[A-Za-z0-9_-]{8,64}$/;

async function verbOpen(store: ActionsExecStore, env: ActionsExecEnv, req: Req): Promise<Resp> {
  const hostRepo = reqStr(req, "host_repo");
  if (!hostRepo) return fail(2, "host_repo is required");
  if (!hostRepo.includes("/")) return fail(2, "host_repo must look like owner/repo");
  const workflow = reqStr(req, "workflow") ?? DEFAULT_WORKFLOW;
  const seat = reqStr(req, "seat") ?? "unknown-seat";
  const contextRaw = reqStr(req, "context");
  const context = contextRaw === undefined ? null : [...contextRaw].slice(0, 300).join("");
  const leaseS = reqI64(req, "lease_s") ?? 0;
  if (leaseS < MIN_LEASE_S) return fail(2, `lease_s is required and must be at least ${MIN_LEASE_S}`);
  const maxS = reqI64(req, "max_s") ?? DEFAULT_MAX_S;
  if (maxS > MAX_LIFESPAN_S) return fail(2, `max_s must be at most ${MAX_LIFESPAN_S}`);
  if (leaseS > maxS) return fail(2, "lease_s must not exceed max_s");
  const callerHandle = reqStr(req, "handle");
  const handle = callerHandle !== undefined && VALID_HANDLE.test(callerHandle) ? callerHandle : `fx-${randHex(10)}`;
  const now = env.nowEpoch();
  const leaseUntil = iso(now + leaseS);
  const maxUntil = iso(now + maxS);
  const stamp = iso(now);
  try {
    await store.insertSession({
      handle,
      host_repo: hostRepo,
      workflow,
      seat,
      state: "open",
      hide_logs: req["hide_logs"] === true ? 1 : 0,
      run_id: null,
      run_attempt: null,
      lease_until: leaseUntil,
      max_until: maxUntil,
      ext_state: null,
      ext_seconds: null,
      ext_count: 0,
      ext_total_s: 0,
      ext_tier: null,
      ext_decide_after: null,
      ext_reason: null,
      context,
      created_at: stamp,
      updated_at: stamp,
      closed_at: null,
    });
  } catch (e) {
    return terr(e);
  }
  return ok({ handle, state: "open", lease_until: leaseUntil, max_until: maxUntil, context });
}

async function verbBind(store: ActionsExecStore, env: ActionsExecEnv, req: Req): Promise<Resp> {
  const got = await requireSession(store, req);
  if (!got.ok) return got.resp;
  const runId = reqI64(req, "run_id");
  const runAttempt = reqI64(req, "run_attempt");
  if (runId === null || runAttempt === null) return fail(2, "run_id and run_attempt are required");
  try {
    const affected = await store.updateSessionWhere(
      got.v.handle,
      { statesIn: ["open", "bound"] },
      { fields: { run_id: runId, run_attempt: runAttempt, state: "bound", updated_at: iso(env.nowEpoch()) } },
    );
    if (affected === 0) return ok({ bound: false });
    return ok({ bound: true, run_id: runId, run_attempt: runAttempt });
  } catch (e) {
    return terr(e);
  }
}

async function verbCommand(store: ActionsExecStore, env: ActionsExecEnv, req: Req): Promise<Resp> {
  const got = await requireSession(store, req);
  if (!got.ok) return got.resp;
  const row = got.v;
  const state = effectiveState(row, env.nowEpoch());
  if (!["bound", "live", "extension-pending"].includes(state)) {
    return fail(5, `session is ${state}; commands need a bound or live session`);
  }
  const text = reqStr(req, "text");
  if (!text) return fail(2, "text is required");
  const timeoutS = clamp(reqI64(req, "timeout_s") ?? 600, 1, 3_600);
  const cmdId = `cmd-${randHex(8)}`;
  const stamp = iso(env.nowEpoch());
  try {
    const seq = (await store.maxCommandSeq(row.handle)) + 1;
    await store.insertCommand({
      cmd_id: cmdId,
      handle: row.handle,
      seq,
      text,
      timeout_s: timeoutS,
      state: "queued",
      exit_code: null,
      created_at: stamp,
      updated_at: stamp,
    });
    return ok({ cmd_id: cmdId, seq, state: "queued" });
  } catch (e) {
    return terr(e);
  }
}

async function verbStream(store: ActionsExecStore, env: ActionsExecEnv, req: Req): Promise<Resp> {
  const got = await requireSessionSettled(store, env, req);
  if (!got.ok) return got.resp;
  const row = got.v;
  const now = env.nowEpoch();
  const afterId = reqI64(req, "after_id") ?? 0;
  const cmdFilter = reqStr(req, "cmd_id") ?? null;
  const limit = clamp(reqI64(req, "limit") ?? 500, 1, 2_000);
  try {
    const ioRows = await store.listIo(row.handle, afterId, cmdFilter, limit);
    const chunks = ioRows.map((r) => ({ id: r.id, cmd_id: r.cmd_id, seq: r.seq, stream: r.stream, data: r.data }));
    const cmdRows = await store.listCommands(row.handle);
    const commands = cmdRows.map((c) => ({
      cmd_id: c.cmd_id,
      seq: c.seq,
      text: c.text,
      timeout_s: c.timeout_s,
      state: c.state,
      exit_code: c.exit_code,
    }));
    const session = sessionJson(row);
    session["state"] = effectiveState(row, now);
    session["server_now"] = now;
    return ok({ session, chunks, commands });
  } catch (e) {
    return terr(e);
  }
}

async function verbRenew(store: ActionsExecStore, env: ActionsExecEnv, req: Req): Promise<Resp> {
  const got = await requireSessionSettled(store, env, req);
  if (!got.ok) return got.resp;
  const row = got.v;
  const now = env.nowEpoch();
  const state = effectiveState(row, now);
  if (!["open", "bound", "live", "extension-pending"].includes(state)) {
    return fail(5, `session is ${state}; it cannot be renewed`);
  }
  const leaseS = reqI64(req, "lease_s");
  if (leaseS === null) return fail(2, "lease_s is required");
  if (leaseS < 1) return fail(2, "lease_s must be positive");
  const target = now + leaseS;
  const maxUnix = parseHouseIso(row.max_until) ?? 0;
  const extensionRequired = target > maxUnix;
  const newLeaseUnix = Math.min(target, maxUnix);
  if (newLeaseUnix <= now) {
    return fail(
      5,
      "session is at its max lifespan; the agent exits at the lease — " +
        "request an extension (fleet actions exec extend) to keep it",
    );
  }
  const newLease = iso(newLeaseUnix);
  try {
    // The native renew ignores the affected count: the UPDATE is
    // state-guarded, and the response carries the computed lease
    // either way.
    await store.updateSessionWhere(
      row.handle,
      { statesIn: ["open", "bound", "live", "extension-pending"] },
      { fields: { lease_until: newLease, updated_at: iso(now) } },
    );
  } catch (e) {
    return terr(e);
  }
  return ok({ lease_until: newLease, max_until: row.max_until, extension_required: extensionRequired });
}

async function verbExtendRequest(store: ActionsExecStore, env: ActionsExecEnv, req: Req): Promise<Resp> {
  const got = await requireSessionSettled(store, env, req);
  if (!got.ok) return got.resp;
  const row = got.v;
  const now = env.nowEpoch();
  const state = effectiveState(row, now);
  if (!["open", "bound", "live", "extension-pending"].includes(state)) {
    return fail(5, `session is ${state}; extensions need a live session`);
  }
  if (row.ext_state === "pending") {
    return fail(5, "an extension request is already pending on this session");
  }
  const rawAsk = reqI64(req, "extend_s") ?? MAX_EXTENSION_S;
  const extendS = clamp(rawAsk, 60, MAX_EXTENSION_S);
  const reason = reqStr(req, "reason") ?? "";
  const tier = evaluateExtensionTier(row.ext_count, row.ext_total_s, rawAsk, extendS);
  const ordinal = row.ext_count + 1;
  const leaseUnix = parseHouseIso(row.lease_until) ?? 0;
  const maxUnix = parseHouseIso(row.max_until) ?? 0;
  const createdUnix = parseHouseIso(row.created_at) ?? 0;
  const out: Record<string, unknown> = {
    requested: true,
    handle: row.handle,
    host_repo: row.host_repo,
    workflow: row.workflow,
    seat: row.seat,
    context: row.context,
    run_id: row.run_id,
    run_attempt: row.run_attempt,
    created_at: row.created_at,
    granted_s: maxUnix - createdUnix,
    elapsed_s: now - createdUnix,
    extend_s: extendS,
    tier,
    ext_ordinal: ordinal,
    alert_key: `actions-exec-ext:${row.handle}:${ordinal}`,
    ext_count: row.ext_count,
    ext_total_s: row.ext_total_s,
    reason,
  };
  try {
    if (tier === 1) {
      const applied = await applyExtension(
        store,
        env,
        row,
        {
          extendS,
          tier,
          reason,
          outcome: "auto-approved",
        },
        false,
      );
      if (applied === null) return ok({ requested: false });
      out["outcome"] = "auto-approved";
      out["max_until"] = applied.maxUntil;
      out["lease_until"] = applied.leaseUntil;
      out["grace_until"] = applied.leaseUntil;
      return ok(out);
    }
    const decideAfter = tier === 2 ? iso(now + EXT_DENY_WINDOW_S) : null;
    const affected = await store.updateSessionWhere(
      row.handle,
      { statesIn: ["open", "bound", "live", "extension-pending"], extStateNotPending: true },
      {
        fields: {
          state: "extension-pending",
          ext_state: "pending",
          ext_seconds: extendS,
          ext_tier: tier,
          ext_reason: reason,
          ext_decide_after: decideAfter,
          updated_at: iso(now),
        },
      },
    );
    if (affected === 0) return ok({ requested: false });
    out["outcome"] = tier === 2 ? "pending-deny-window" : "pending-manual";
    out["max_until"] = row.max_until;
    out["lease_until"] = row.lease_until;
    out["decide_after"] = decideAfter;
    out["grace_until"] =
      tier === 2
        ? iso(Math.max(leaseUnix, now + EXT_DENY_WINDOW_S) + EXTENSION_GRACE_S)
        : iso(leaseUnix + EXTENSION_GRACE_S);
    return ok(out);
  } catch (e) {
    return terr(e);
  }
}

async function verbExtendDecide(store: ActionsExecStore, env: ActionsExecEnv, req: Req): Promise<Resp> {
  const got = await requireSessionSettled(store, env, req);
  if (!got.ok) return got.resp;
  const row = got.v;
  // The signed form (S1 of #14043): a decide request carrying
  // `sig` is verified against the apply key before any state is
  // read off the settled row — exactly the native order.
  const signed = req["sig"] !== undefined;
  let via = "seat";
  if (signed) {
    if (env.applyKey === null) {
      return fail(4, "signed decide unavailable: the apply key is not configured on this door");
    }
    const refusal = await checkSignedEnvelope(req, new TextEncoder().encode(env.applyKey), env.nowEpoch());
    if (refusal) return refusal;
    via = "signed-apply";
  }
  if (row.ext_state === "silence-approved") {
    return ok({
      decided: false,
      approved: true,
      tier: 2,
      outcome: "silence-approved",
      via,
      note: "the deny window lapsed before this decision arrived; silence approved the extension and it is already in force",
    });
  }
  if (row.ext_state !== "pending") {
    return fail(5, "no extension request is pending on this session");
  }
  const approve = req["approve"] === true;
  const tier = row.ext_tier ?? 3;
  try {
    if (approve) {
      const grant: ExtensionGrant = {
        extendS: clamp(row.ext_seconds ?? MAX_EXTENSION_S, 60, MAX_EXTENSION_S),
        tier,
        reason: row.ext_reason ?? "",
        outcome: "approved",
      };
      const applied = await applyExtension(store, env, row, grant, true);
      if (applied === null) return ok({ decided: false, approved: true, via });
      return ok({
        decided: true,
        approved: true,
        tier,
        outcome: "approved",
        via,
        max_until: applied.maxUntil,
        lease_until: applied.leaseUntil,
      });
    }
    const affected = await store.updateSessionWhere(
      row.handle,
      { extState: "pending" },
      {
        fields: { state: "live", ext_state: "denied", ext_decide_after: null, updated_at: iso(env.nowEpoch()) },
      },
    );
    return ok({ decided: affected > 0, approved: false, tier, outcome: "denied", via });
  } catch (e) {
    return terr(e);
  }
}

/** Close is dual-sided: the seat closes its own session; the agent
 * closes at the end of its run (its request carries the OIDC JWT
 * the handler injected, and the JWT is verified first). */
async function verbClose(store: ActionsExecStore, env: ActionsExecEnv, req: Req): Promise<Resp> {
  const got = await requireSession(store, req);
  if (!got.ok) return got.resp;
  const row = got.v;
  if (typeof req["_oidc_jwt"] === "string") {
    const auth = await verifyAgent(req, row, env);
    if (!auth.ok) return auth.resp;
  }
  const stamp = iso(env.nowEpoch());
  try {
    const affected = await store.updateSessionWhere(
      row.handle,
      { stateNot: "closed" },
      { fields: { state: "closed", closed_at: stamp, updated_at: stamp } },
    );
    await store.errorQueuedCommands(row.handle, stamp);
    return ok({ closed: affected > 0 });
  } catch (e) {
    return terr(e);
  }
}

// ---------------------------------------------------------------------------
// Agent verbs (public door surface)
// ---------------------------------------------------------------------------

async function verbRegister(store: ActionsExecStore, env: ActionsExecEnv, req: Req): Promise<Resp> {
  const got = await requireSession(store, req);
  if (!got.ok) return got.resp;
  const row = got.v;
  const auth = await verifyAgent(req, row, env);
  if (!auth.ok) return auth.resp;
  const claims = auth.v;
  try {
    const affected = await store.updateSessionWhere(
      row.handle,
      { statesIn: ["open", "bound", "live"] },
      {
        fields: { state: "live", updated_at: iso(env.nowEpoch()) },
        coalesce: { run_id: claims.run_id, run_attempt: claims.run_attempt },
      },
    );
    if (affected === 0) return ok({ registered: false });
    return ok({
      registered: true,
      state: "live",
      lease_until: row.lease_until,
      max_until: row.max_until,
      hide_logs: row.hide_logs !== 0,
    });
  } catch (e) {
    return terr(e);
  }
}

const sleep = (ms: number): Promise<void> => new Promise((r) => setTimeout(r, ms));

async function verbPoll(store: ActionsExecStore, env: ActionsExecEnv, req: Req): Promise<Resp> {
  const got = await requireSession(store, req);
  if (!got.ok) return got.resp;
  const auth = await verifyAgent(req, got.v, env);
  if (!auth.ok) return auth.resp;
  const waitS = clamp(reqI64(req, "wait_s") ?? 0, 0, MAX_POLL_WAIT_S);
  const deadlineMs = Date.now() + waitS * 1000;
  // Long-poll: re-read the row each tick; the tier-2 settle runs
  // on every pass, so a silence-approved extension is visible to
  // the agent the moment it lands. (The native polls on a 500 ms
  // interval against its store; the Worker polls D1 the same way.)
  for (;;) {
    let row: AeSessionRow | null;
    try {
      row = await store.getSession(got.v.handle);
      if (!row) return fail(5, `unknown session handle ${got.v.handle}`);
      if (await settleExtension(store, env, row, env.nowEpoch())) {
        row = (await store.getSession(row.handle)) ?? row;
      }
    } catch (e) {
      return terr(e);
    }
    const now = env.nowEpoch();
    const state = effectiveState(row, now);
    if (state === "expired" && row.state !== "expired") {
      try {
        await store.updateSessionWhere(
          row.handle,
          { statesIn: ["open", "bound", "live", "extension-pending"] },
          { fields: { state: "expired", updated_at: iso(now) } },
        );
      } catch (e) {
        return terr(e);
      }
    }
    let queued;
    try {
      queued = await store.queuedCommands(row.handle, 16);
    } catch (e) {
      return terr(e);
    }
    const commands = queued.map((c) => ({ cmd_id: c.cmd_id, seq: c.seq, text: c.text, timeout_s: c.timeout_s }));
    if (commands.length > 0 || (state !== "live" && state !== "extension-pending") || waitS === 0) {
      const session = sessionJson(row);
      session["state"] = state;
      session["server_now"] = now;
      session["deadline_unix"] = hardDeadlineUnix(row);
      return ok({ session, commands });
    }
    if (Date.now() >= deadlineMs) {
      const session = sessionJson(row);
      session["state"] = state;
      session["server_now"] = now;
      session["deadline_unix"] = hardDeadlineUnix(row);
      return ok({ session, commands });
    }
    await sleep(500);
  }
}

async function verbIo(store: ActionsExecStore, env: ActionsExecEnv, req: Req): Promise<Resp> {
  const got = await requireSession(store, req);
  if (!got.ok) return got.resp;
  const row = got.v;
  const auth = await verifyAgent(req, row, env);
  if (!auth.ok) return auth.resp;
  const cmdId = reqStr(req, "cmd_id");
  const seq = reqI64(req, "seq");
  const stream = reqStr(req, "stream");
  const data = reqStr(req, "data");
  if (cmdId === undefined || seq === null || stream === undefined || data === undefined) {
    return fail(2, "cmd_id, seq, stream and data are required");
  }
  if (new TextEncoder().encode(data).length > MAX_IO_CHUNK) {
    return fail(2, "io chunk exceeds the 64 KiB cap");
  }
  if (stream !== "stdout" && stream !== "stderr") {
    return fail(2, "stream must be stdout or stderr");
  }
  const stamp = iso(env.nowEpoch());
  try {
    await store.insertIo({ handle: row.handle, cmd_id: cmdId, seq, stream, data, created_at: stamp });
    // The first chunk of output marks the command running (the
    // native's guarded queued->running flip; later chunks miss).
    await store.updateCommandWhere(cmdId, ["queued"], { state: "running", updated_at: stamp });
    return ok({ appended: true });
  } catch (e) {
    return terr(e);
  }
}

async function verbResult(store: ActionsExecStore, env: ActionsExecEnv, req: Req): Promise<Resp> {
  const got = await requireSession(store, req);
  if (!got.ok) return got.resp;
  const auth = await verifyAgent(req, got.v, env);
  if (!auth.ok) return auth.resp;
  const cmdId = reqStr(req, "cmd_id");
  const exitCode = reqI64(req, "exit_code");
  if (cmdId === undefined || exitCode === null) {
    return fail(2, "cmd_id and exit_code are required");
  }
  try {
    const affected = await store.updateCommandWhere(cmdId, ["queued", "running"], {
      state: "done",
      exit_code: exitCode,
      updated_at: iso(env.nowEpoch()),
    });
    return ok({ recorded: affected > 0 });
  } catch (e) {
    return terr(e);
  }
}

// ---------------------------------------------------------------------------
// The extension alert body (needs_user.rs build_extension_alert_body,
// ported verbatim in wording)
// ---------------------------------------------------------------------------

const minutesCeil = (s: number): number => Math.floor((s + 59) / 60);

function respStr(resp: Resp, key: string): string {
  const v = resp[key];
  return typeof v === "string" ? v : "";
}

function respI64(resp: Resp, key: string): number {
  const v = resp[key];
  return typeof v === "number" ? Math.trunc(v) : 0;
}

function respOptI64(resp: Resp, key: string): number | null {
  const v = resp[key];
  return typeof v === "number" ? Math.trunc(v) : null;
}

function respOptStr(resp: Resp, key: string): string | null {
  const v = resp[key];
  return typeof v === "string" ? v : null;
}

/**
 * The alert body for a successful extend-request response, or null
 * when the response carries no alert (requested != true, or the
 * alert key is absent). The route layer POSTs this to the alerts
 * intake, fire-and-forget — the native broker's posture.
 */
export function buildExtensionAlertBody(resp: Resp): Record<string, unknown> | null {
  if (resp["requested"] !== true) return null;
  const key = respStr(resp, "alert_key");
  if (key === "") return null;
  const handle = respStr(resp, "handle");
  const repo = respStr(resp, "host_repo");
  const workflow = respStr(resp, "workflow");
  const seat = respStr(resp, "seat");
  const runId = respOptI64(resp, "run_id");
  const runAttempt = respOptI64(resp, "run_attempt");
  const extendS = respI64(resp, "extend_s");
  const tier = respI64(resp, "tier");
  const minutes = minutesCeil(extendS);
  const reasonRaw = respStr(resp, "reason");
  const reason = reasonRaw === "" ? "(none given)" : reasonRaw;
  const contextLink = respOptStr(resp, "context");
  const beforeCount = respI64(resp, "ext_count");
  const beforeTotal = respI64(resp, "ext_total_s");
  const afterCount = beforeCount + 1;
  const afterTotal = beforeTotal + extendS;
  const detail =
    `Session ${handle} (seat ${seat}) on ${repo}, workflow ${workflow} ` +
    `run ${runId ?? "?"} attempt ${runAttempt ?? "?"}. Opened ${respStr(resp, "created_at")}; ` +
    `granted lifespan ${minutesCeil(respI64(resp, "granted_s"))} min, elapsed ${minutesCeil(respI64(resp, "elapsed_s"))} min; ` +
    `lease_until ${respStr(resp, "lease_until")}, max_until ${respStr(resp, "max_until")}. Ask: +${minutes} min. ` +
    `Reason given: ${reason} Cumulative extensions: ${beforeCount} totalling ${minutesCeil(beforeTotal)} min before this one; ` +
    `${afterCount} totalling ${minutesCeil(afterTotal)} min counting it.`;
  const links: string[] = [];
  if (runId !== null) {
    links.push(
      runAttempt !== null
        ? `https://github.com/${repo}/actions/runs/${runId}/attempts/${runAttempt}`
        : `https://github.com/${repo}/actions/runs/${runId}`,
    );
  }
  if (contextLink !== null && (contextLink.startsWith("http://") || contextLink.startsWith("https://"))) {
    links.push(contextLink);
  }
  links.push("https://github.com/developing-today/code/issues/13774");
  if (tier === 1) {
    return {
      source: "fleet-actions-exec",
      key,
      severity: "info",
      title: `Actions exec extension auto-approved (+${minutes} min) — ${handle}`,
      body: `${detail} Tier 1 (first extension, within the automatic caps): granted with no decision needed.`,
    };
  }
  if (tier === 2) {
    const decideAfter = respOptStr(resp, "decide_after") ?? "?";
    const graceUntil = respOptStr(resp, "grace_until") ?? "?";
    const question =
      `Approve +${minutes} min for actions exec session ${handle}? ` +
      `Silence approves at ${decideAfter} — deny before then to refuse.`;
    const context =
      `${detail} Tier 2 (second extension, or cumulative over one hour is near): the deny window runs to ${decideAfter}; ` +
      `if nobody decides, the extension is granted automatically and the agent is hard-killed at ${graceUntil} unless it exits first. ` +
      `Approve now to grant immediately; deny to end the session at its current cap.`;
    return {
      source: "fleet-actions-exec",
      key,
      severity: "warning",
      title: question,
      body: context,
      needsDrew: {
        ledgerId: key,
        question,
        context,
        options: [
          { id: "deny", label: "Deny — end at current cap" },
          { id: "approve", label: `Approve now (+${minutes} min)` },
        ],
        links,
      },
    };
  }
  const graceUntil = respOptStr(resp, "grace_until") ?? "?";
  const question =
    `Approve +${minutes} min for actions exec session ${handle}? ` +
    `Tier 3 needs an explicit decision — silence does NOT approve.`;
  const context =
    `${detail} Tier 3 (oversized ask, third or later extension, or cumulative cap exceeded): nothing is granted unless ` +
    `someone approves. Without a decision the agent is hard-killed at ${graceUntil} (current lease plus grace) unless it exits first.`;
  return {
    source: "fleet-actions-exec",
    key,
    severity: "warning",
    title: question,
    body: context,
    needsDrew: {
      ledgerId: key,
      question,
      context,
      options: [
        { id: "approve", label: `Approve +${minutes} min` },
        { id: "deny", label: "Deny — let it expire" },
      ],
      links,
    },
  };
}

// ---------------------------------------------------------------------------
// Dispatcher
// ---------------------------------------------------------------------------

/** Execute one actions-exec verb against the store. Seat verbs are
 * reached from executeQueueVerb (src/queue.ts); agent verbs from
 * the public door routes (src/routes/actions-exec.ts). */
export async function executeActionsExecVerb(
  store: ActionsExecStore,
  env: ActionsExecEnv,
  verb: string,
  req: Req,
): Promise<Resp> {
  switch (verb) {
    case "actions-exec-open":
      return verbOpen(store, env, req);
    case "actions-exec-bind":
      return verbBind(store, env, req);
    case "actions-exec-command":
      return verbCommand(store, env, req);
    case "actions-exec-stream":
      return verbStream(store, env, req);
    case "actions-exec-renew":
      return verbRenew(store, env, req);
    case "actions-exec-extend-request":
      return verbExtendRequest(store, env, req);
    case "actions-exec-extend-decide":
      return verbExtendDecide(store, env, req);
    case "actions-exec-close":
      return verbClose(store, env, req);
    case "actions-exec-register":
      return verbRegister(store, env, req);
    case "actions-exec-poll":
      return verbPoll(store, env, req);
    case "actions-exec-io":
      return verbIo(store, env, req);
    case "actions-exec-result":
      return verbResult(store, env, req);
    default:
      return fail(2, `unknown actions-exec verb: ${verb}`);
  }
}
