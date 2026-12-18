// pm-dispatch — authenticated intake for OpenCode sessions + queue work.
//
//   POST /v1/sessions  launch an OpenCode session on the laptop NOW,
//                      tracked by a queue task (assigned immediately) and
//                      usually a GitHub issue.
//   POST /v1/tasks     enqueue-only: a repo-task/v1 packet into the
//                      fleet queue via the queue broker, optionally
//                      with a GitHub issue.
//   GET  /v1/tasks/:id    authenticated read: that task's status,
//                      worker and progress (issue #5555) — callers no
//                      longer cross domains into the queue store.
//   GET  /v1/sessions/:id authenticated read: that OpenCode session's
//                      existence/state, proxied from the OpenCode
//                      server (issue #5555).
//   GET  /health       unauthenticated {ok, version}, aggregator-style.
//
// Everything else requires auth (GitHub Actions OIDC or the static bearer
// secret — see auth.ts). Binds loopback + the laptop tailnet address only
// (DISPATCH_HOSTS); public reachability arrives later via the pm-stack
// Cloudflare tunnel, not from here.
import { readFileSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";
import { APP_INSTALLED_REPOS, REPO_DIRS, REPO_QUEUES, loadConfig, type Config } from "./config.ts";
import { AuthError, assertCallerRepo, authenticate, timingSafeStringEqual, type CallerIdentity } from "./auth.ts";
import {
  ValidationError,
  parseAgentWakeRequest,
  parseSessionRequest,
  parseTaskRequest,
  resolveSessionDirectory,
  titleFromPrompt,
  type SessionRequest,
  type TaskRequest,
} from "./validate.ts";
import {
  buildPacket,
  canonicalDedupeKey,
  describeCaller,
  dispatchDedupeKey,
  issueDispatchDedupeKey,
  randomDispatchSuffix,
  validatePayload,
} from "./packet.ts";
import { ClaimLostError, DISPATCH_WORKER, QueueClient, QueueError, type TaskRow } from "./queue.ts";
import {
  compensateOrphanedIssue,
  handleLaunchFailure,
  withCreatedSession,
  type LaunchFailureContext,
} from "./launch_failure.ts";
import { annotateLaunch } from "./launch_annotations.ts";
import { GitHubClient } from "./github.ts";
import { OpenCodeClient, OpenCodeError } from "./opencode.ts";
import { createDispatchWorktree, worktreeNotice } from "./worktree.ts";
import { WorktreeRegistry, cleanupDispatchWorktree, sweepDispatchWorktrees } from "./worktree_cleanup.ts";
import { enforcePlacementGuard } from "./placement-guard.ts";
import { DEFAULT_PM_DISPATCH_HOSTED_URL, runLaptopDriverProbe } from "./hosted_driver_cycle.ts";
import {
  defaultSessionIdempotencyDirectory,
  IdempotencyError,
  requestDigest,
  SessionIdempotencyStore,
} from "./session_idempotency.ts";

const cfg: Config = loadConfig();
// #9028: the queue client talks to the fleet queue broker. Its token
// comes from QUEUE_BROKER_TOKEN or the broker token file — never from
// a database credential: this process holds no service-role key.
function loadBrokerToken(): string | null {
  if (cfg.queueBrokerToken) return cfg.queueBrokerToken;
  try {
    const t = readFileSync(cfg.queueBrokerTokenFile, "utf8").trim();
    return t ? t : null;
  } catch {
    return null;
  }
}
const brokerToken = loadBrokerToken();
const queue = brokerToken ? new QueueClient(cfg.queueBrokerUrl, brokerToken) : null;
const github = new GitHubClient(cfg.githubAppId, cfg.githubAppPrivateKeyPem);
const opencode = new OpenCodeClient(cfg.opencodeUrl, cfg.opencodeAuthFile);
const worktreeRegistry = new WorktreeRegistry(cfg.worktreeRegistryFile);
const sessionIdempotency = new SessionIdempotencyStore(defaultSessionIdempotencyDirectory());

/** Best-effort periodic cleanup. A failed upstream read or unsafe tree is
 * retained by the cleanup module; cleanup outcomes never affect dispatch. */
async function sweepWorktrees(): Promise<void> {
  if (!cfg.worktreeRoot) return;
  const outcomes = await sweepDispatchWorktrees({
    registry: worktreeRegistry,
    getSession: (id) => opencode.getSession(id),
    listSessions: () => opencode.listSessions(),
  });
  for (const outcome of outcomes) {
    console.info(
      `[dispatch-worktree] ${outcome.removed ? "removed" : "retained"} ${outcome.worktree}: ${outcome.reason}`,
    );
  }
}

function startWorktreeSweep(): void {
  if (!cfg.worktreeRoot || cfg.worktreeSweepSeconds == null) return;
  const interval = setInterval(() => void sweepWorktrees(), cfg.worktreeSweepSeconds * 1000);
  interval.unref();
  // One startup pass catches trees from before this process restarted.
  void sweepWorktrees();
}

const MAX_BODY_BYTES = 256 * 1024;
const LEASE_SECONDS = 6 * 60 * 60;

function json(status: number, body: unknown): Response {
  return new Response(JSON.stringify(body, null, 2) + "\n", {
    status,
    headers: { "content-type": "application/json" },
  });
}

// ---------------------------------------------------------------------------
// Launch-path request logging (#6992)
// ---------------------------------------------------------------------------

/**
 * Per-leg timing for the two write endpoints. pm-dispatch logged nothing
 * per request, so when a launch stalled inside one leg — the #6992 shape
 * was a gh subprocess parked on API rate-limit retries while the bounded
 * fetch legs stacked — the journal could not say which leg ate the
 * client's patience, and the failure read as a tunnel outage. Each leg
 * records its elapsed ms as it completes; `done` emits the completion
 * line (method, path, status, total ms, leg split, task/session ids).
 * Observation only: logging never throws into the request path.
 *
 * The legs must bound every distinct upstream call in the launch path:
 * a window covered by no leg boundary is time the journal cannot
 * attribute. That gap is what hid the #6992 failure for weeks — the
 * 2026-11-27 attribution could only say the request died somewhere
 * between the `session` leg and the (never logged) `claim` leg, an
 * 18–33s window holding two different upstreams (the OpenCode prompt
 * POST and the queue broker's claim-flow). `fail` closes the other
 * half of the gap: the completion line itself names the error, so the
 * journal alone says which hop refused, not just that a 502 came back.
 */
export class LaunchLog {
  private readonly startedAt = performance.now();
  private legStartedAt = this.startedAt;
  private readonly legs: string[] = [];
  private failure: string | null = null;
  private upstreamStatus: number | null = null;

  leg(name: string): void {
    const now = performance.now();
    this.legs.push(`${name}=${Math.round(now - this.legStartedAt)}ms`);
    this.legStartedAt = now;
  }

  /** Record the error a failed request is answering with, so `done`
   * can carry it on the completion line. One line, length-capped:
   * the journal line is a summary, not a stack trace. */
  fail(e: unknown): void {
    const msg = e instanceof Error ? e.message : String(e);
    this.failure = msg.replace(/\s+/g, " ").trim().slice(0, 200);
    this.upstreamStatus = e instanceof QueueError ? (e.upstreamStatus ?? null) : null;
  }

  done(method: string, path: string, status: number, taskId?: number | null, sessionId?: string | null): void {
    const total = Math.round(performance.now() - this.startedAt);
    const ids = [...(taskId != null ? [`task=${taskId}`] : []), ...(sessionId ? [`session=${sessionId}`] : [])];
    console.info(
      `[dispatch-request] ${method} ${path} status=${status} total=${total}ms` +
        (this.legs.length ? ` legs: ${this.legs.join(" ")}` : "") +
        (this.upstreamStatus !== null ? ` upstream_status=${this.upstreamStatus}` : "") +
        (ids.length ? ` ${ids.join(" ")}` : "") +
        (this.failure ? ` error="${this.failure}"` : ""),
    );
  }
}

async function readJsonBody(req: Request): Promise<unknown> {
  // Never buffer an unbounded stream: check the announced length first,
  // then read with an early `cancel()` once the cap is passed (#10646).
  // The cap is in bytes (MAX_BODY_BYTES): count UTF-8 bytes as they
  // arrive, not String.length (UTF-16 code units) — a multibyte body can
  // be far larger in bytes than in code units (#3010).
  const declaredLength = req.headers.get("content-length");
  if (declaredLength !== null) {
    const parsed = Number(declaredLength);
    if (Number.isFinite(parsed) && parsed > MAX_BODY_BYTES) {
      // Announced too large: never pull a chunk, but still release the
      // connection where the runtime supports it.
      await req.body?.cancel().catch(() => {});
      throw new ValidationError("body: too large");
    }
  }
  const reader = req.body?.getReader();
  const chunks: Uint8Array[] = [];
  let byteLength = 0;
  if (reader) {
    try {
      for (;;) {
        const { done, value } = await reader.read();
        if (done) break;
        byteLength += value.byteLength;
        if (byteLength > MAX_BODY_BYTES) {
          await reader.cancel().catch(() => {});
          throw new ValidationError("body: too large");
        }
        chunks.push(value);
      }
    } finally {
      reader.releaseLock();
    }
  }
  const bytes = new Uint8Array(byteLength);
  let offset = 0;
  for (const chunk of chunks) {
    bytes.set(chunk, offset);
    offset += chunk.byteLength;
  }
  const text = new TextDecoder().decode(bytes);
  if (!text.trim()) throw new ValidationError("body: required JSON object");
  try {
    return JSON.parse(text);
  } catch {
    throw new ValidationError("body: not valid JSON");
  }
}

function requireQueue(): QueueClient {
  if (!queue) {
    throw new QueueError(
      "dispatch is not configured with a queue broker token (QUEUE_BROKER_TOKEN or the broker token file) — queue unavailable",
    );
  }
  return queue;
}

// ---------------------------------------------------------------------------
// Issue helpers
// ---------------------------------------------------------------------------

interface IssueRef {
  number: number;
  url: string;
}

/** Create the tracking issue unless the repo has no app installation.
 * Returns the issue or null, plus any warning for the response. */
async function maybeCreateIssue(
  repo: string,
  title: string,
  body: string,
  labels: string[],
  warnings: string[],
): Promise<IssueRef | null> {
  if (!APP_INSTALLED_REPOS.has(repo)) {
    warnings.push(`github app is not installed on ${repo}; issue creation skipped (task is the tracking record)`);
    return null;
  }
  try {
    return await github.createIssue(repo, title, body, labels);
  } catch (e) {
    warnings.push(`issue creation failed: ${e instanceof Error ? e.message : String(e)}`);
    return null;
  }
}

// ---------------------------------------------------------------------------
// POST /v1/sessions
// ---------------------------------------------------------------------------

/** Failure-path retirement looks up only the exact recorded worktree.
 * Missing/bad registry state is an explicit retained outcome rather
 * than a guessed path or an exception that could replace the launch
 * error. */
async function retireFailedWorktree(worktree: string | null, sessionId: string | null = null) {
  if (!worktree) return null;
  try {
    // A previous registry bind may have failed even though createSession
    // returned. Retry the durable binding after the failure handler has
    // deleted that known session, so cleanup can use confirmed evidence.
    if (sessionId != null) await worktreeRegistry.setSessionId(worktree, sessionId);
    const record = (await worktreeRegistry.load()).find((r) => r.worktree === worktree && r.state === "active");
    if (!record) return { worktree, removed: false, reason: "no active registry record; retained" };
    return await cleanupDispatchWorktree({
      record,
      registry: worktreeRegistry,
      getSession: (id) => opencode.getSession(id),
      listSessions: () => opencode.listSessions(),
    });
  } catch (e) {
    return { worktree, removed: false, reason: `cleanup unavailable: ${e instanceof Error ? e.message : String(e)}` };
  }
}

async function launchSession(
  caller: CallerIdentity,
  req: SessionRequest,
  task: TaskRow,
  issue: IssueRef | null,
  directory: string,
  warnings: string[],
  failureContext: LaunchFailureContext,
  log: LaunchLog,
): Promise<string> {
  // Enforce the monthly guard before creating a worktree or seating a
  // session. A refusal is a pre-commit launch failure: the caller's
  // existing compensation path cancels the enqueued task and records the
  // reason on its tracking issue.
  // The guard resolves a no-model launch against the dispatcher's
  // configured default route (#16612), so the active-account lookup
  // keys off the same effective model the guard will see.
  const effectiveModel = req.model ?? cfg.placementDefaultModel;
  const needsActiveGoAccount =
    cfg.placementGuardEnabled &&
    (effectiveModel?.providerID === "opencode-go" || effectiveModel?.providerID === "opencode");
  const activeGoAccountLabel = needsActiveGoAccount
    ? await opencode.activeIntegrationCredentialLabel("opencode", directory)
    : undefined;
  const placement = enforcePlacementGuard(
    {
      enabled: cfg.placementGuardEnabled,
      executable: cfg.placementRecordExecutable,
      policyFile: cfg.placementPolicyFile,
      hardStopsFile: cfg.placementHardStopsFile,
      quotaCurrentFile: cfg.quotaCurrentFile,
      defaultModel: cfg.placementDefaultModel,
    },
    { taskId: task.id, repo: req.repo, model: req.model, activeGoAccountLabel },
  );
  if (placement) log.leg("placement");

  // code#12213: never run a dispatched session in the primary clone.
  // A worktree failure throws here, before any session exists, so the
  // launch fails and the task is cancelled like any pre-session error.
  let sessionDirectory = directory;
  let notice = "";
  let createdWorktree: { directory: string; worktree: string; base: string } | null = null;
  if (cfg.worktreeRoot) {
    const primary = resolveSessionDirectory("bearer", req.repo, undefined, REPO_DIRS);
    const wt = await createDispatchWorktree({
      primary,
      requestedDirectory: directory,
      root: cfg.worktreeRoot,
      repo: req.repo,
      taskId: task.id,
    });
    createdWorktree = wt;
    failureContext.worktree = wt.worktree;
    sessionDirectory = wt.directory;
    notice = `\n${worktreeNotice(wt.worktree, primary)}`;
    try {
      await worktreeRegistry.add({
        taskId: task.id,
        sessionId: null,
        repo: req.repo,
        primary,
        worktree: wt.worktree,
        base: wt.base,
        createdAt: new Date().toISOString(),
      });
    } catch (e) {
      warnings.push(
        `dispatch worktree registry write failed; cleanup will retain this tree: ${e instanceof Error ? e.message : String(e)}`,
      );
    }
  }
  if (createdWorktree) log.leg("worktree");
  const session = await opencode.createSession({
    directory: sessionDirectory,
    title: req.title ?? titleFromPrompt(req.prompt),
    model: placement?.sessionModel ?? req.model,
  });
  if (createdWorktree) {
    try {
      await worktreeRegistry.setSessionId(createdWorktree.worktree, session.id);
    } catch (e) {
      warnings.push(
        `dispatch worktree session binding failed; cleanup will retain this tree: ${e instanceof Error ? e.message : String(e)}`,
      );
    }
  }
  log.leg("session");
  const prefix = `[dispatch] Queue task #${task.id} · Issue ${issue ? issue.url : "none"} · Repo ${req.repo}${notice}`;
  await withCreatedSession(session.id, failureContext, async () => {
    await opencode.sendPrompt(session.id, `${prefix}\n\n${req.prompt}`);
    // The prompt POST and the claim-flow below are two different
    // upstreams (OpenCode server, queue broker); without this leg
    // boundary their time merges into one unattributable window —
    // the exact gap the #6992 attribution stopped at.
    log.leg("prompt");

    // Assign immediately: a broker claim-flow naming the exact row
    // the enqueue created (claim-by-id + lane ledger + session bind
    // in one trip, #9028). The claim applies only while the row is
    // still queued (#10737): a fleet worker that claimed it in the
    // meantime keeps it, and this launch backs out (ClaimLostError).
    await requireQueue().claimTask(task, session.id, describeCaller(caller), LEASE_SECONDS);
  });

  log.leg("claim");

  // Origination mapping (#16909 R2b): when the caller supplied an
  // origin context id, record which context started this session
  // through the broker seam R2a landed (PR #17001). Post-claim and
  // best-effort like the annotations below — a broker failure here
  // surfaces as a warning and never rejects the launch.
  if (req.originContextId !== undefined) {
    try {
      await requireQueue().recordOrigination({
        openclawContextId: req.originContextId,
        opencodeSessionId: session.id,
        worker: describeCaller(caller),
        startedAt: new Date().toISOString(),
      });
    } catch (e) {
      warnings.push(`origination record failed (launch unaffected): ${e instanceof Error ? e.message : String(e)}`);
    }
    log.leg("origination");
  }

  // The lane ledger is recorded inside claimTask's claim-flow (a
  // lane-step failure there is noted on the task by the client and
  // never fails the launch), so there is no separate ledger call here.

  if (issue) {
    // Post-claim annotations are best-effort and individually guarded
    // (#2660, design #2668 phase 2): the claim PATCH above is the
    // commit point, so a GitHub failure here must not reject the
    // launch — callers cancel the task on a rejected launch (#2901),
    // which would orphan a live session. annotateLaunch records each
    // failure on the task, still runs the remaining steps, and
    // returns warnings the wait:true response surfaces.
    warnings.push(
      ...(await annotateLaunch(
        github,
        requireQueue(),
        req.repo,
        issue.number,
        task.id,
        `Dispatch launch confirmed.\n\n- Queue task: #${task.id} (${REPO_QUEUES[req.repo]}, status: claimed, worker: dispatch-opencode)\n- OpenCode session: ${session.id}\n- Launched by: ${describeCaller(caller)}`,
        ["queue/claimed", "work/assigned"],
      )),
    );
  }
  if (issue) log.leg("annotate");
  return session.id;
}

async function dispatchSessionBody(
  caller: CallerIdentity,
  body: SessionRequest,
  directory: string,
  title: string,
): Promise<Response> {
  const log = new LaunchLog();
  const warnings: string[] = [];

  // 1. Tracking issue (default on).
  let issue: IssueRef | null = null;
  if (body.issue) {
    const footer = `\n\n---\nLaunched by pm-dispatch for ${body.repo}. Queue task and OpenCode session ids follow in a comment below.`;
    issue = await maybeCreateIssue(body.repo, title, body.prompt + footer, ["source/dispatch"], warnings);
    log.leg("issue");
  }

  // 2. Enqueue the queue task.
  const kind = issue ? "small_fix" : "triage";
  const dedupeKey = issue ? canonicalDedupeKey(kind, body.repo, issue.number)! : dispatchDedupeKey(body.repo);
  const packet = buildPacket(
    {
      repo: body.repo,
      kind,
      title,
      prompt: body.prompt,
      priority: body.priority,
      caller,
      model: body.model,
      directory,
      issue,
    },
    dedupeKey,
  );
  const payloadErrors = validatePayload(packet.payload);
  if (payloadErrors.length) {
    // #4917: the tracking issue already exists but no task ever will —
    // compensate it (note + close as not planned) instead of orphaning it.
    const err = new Error(`internal packet validation failed: ${payloadErrors.join("; ")}`);
    await compensateOrphanedIssue(github, body.repo, issue?.number ?? null, "packet validation", err);
    log.done("POST", "/v1/sessions", 500);
    return json(500, { error: err.message });
  }
  let task: TaskRow;
  try {
    task = await requireQueue().enqueue(packet, body.repo);
  } catch (e) {
    log.leg("enqueue");
    log.fail(e);
    // #4917: same compensation on the enqueue failure path — this is
    // the exact shape that produced the 66 orphan tracking issues.
    const msg = await compensateOrphanedIssue(github, body.repo, issue?.number ?? null, "enqueue", e);
    log.done("POST", "/v1/sessions", 502);
    return json(502, {
      error: msg,
      issue_number: issue?.number ?? null,
      ...(warnings.length ? { warnings } : {}),
    });
  }

  log.leg("enqueue");

  // 3-5. Launch + assign. wait=false: answer after the enqueue and finish
  // the launch asynchronously, recording the outcome on the task row.
  if (!body.wait) {
    const failureContext: LaunchFailureContext = { sessionId: null, worktree: null };
    void (async () => {
      try {
        const launchedId = await launchSession(caller, body, task, issue, directory, warnings, failureContext, log);
        log.done("POST", "/v1/sessions", 201, task.id, launchedId);
      } catch (e) {
        log.fail(e);
        log.done("POST", "/v1/sessions", 502, task.id);
        // Mirror the wait:true failure path exactly (#2901): cancel the
        // task and note the failure on the issue — never leave a queued
        // task behind for a session that did not launch.
        await handleLaunchFailure(
          requireQueue(),
          github,
          body.repo,
          task.id,
          issue?.number ?? null,
          e,
          failureContext.sessionId,
          (sessionId) => opencode.deleteSession(sessionId),
          (sessionId) => retireFailedWorktree(failureContext.worktree, sessionId),
        );
      }
    })();
    log.done("POST", "/v1/sessions", 202, task.id);
    return json(202, {
      task_id: task.id,
      issue_number: issue?.number ?? null,
      queue: REPO_QUEUES[body.repo],
      status: "launching",
      ...(warnings.length ? { warnings } : {}),
    });
  }

  let sessionId: string;
  const failureContext: LaunchFailureContext = { sessionId: null, worktree: null };
  try {
    sessionId = await launchSession(caller, body, task, issue, directory, warnings, failureContext, log);
  } catch (e) {
    // Never leave a queued/claimed task behind for a session that did
    // not launch: cancel it and note the failure on the issue (the
    // shared handler the wait:false path also uses, #2901).
    const msg = await handleLaunchFailure(
      requireQueue(),
      github,
      body.repo,
      task.id,
      issue?.number ?? null,
      e,
      failureContext.sessionId,
      (sessionId) => opencode.deleteSession(sessionId),
      (failedSessionId) => retireFailedWorktree(failureContext.worktree, failedSessionId),
    );
    // A lost claim race is a conflict, not an upstream failure: the
    // task is running under the worker that claimed it (#10737).
    const status = e instanceof ClaimLostError ? 409 : 502;
    log.fail(e);
    log.done("POST", "/v1/sessions", status, task.id);
    return json(status, { task_id: task.id, error: msg, ...(warnings.length ? { warnings } : {}) });
  }

  log.done("POST", "/v1/sessions", 201, task.id, sessionId);
  return json(201, {
    task_id: task.id,
    session_id: sessionId,
    issue_number: issue?.number ?? null,
    queue: REPO_QUEUES[body.repo],
    status: "claimed",
    ...(warnings.length ? { warnings } : {}),
  });
}

async function handleSessions(req: Request, caller: CallerIdentity): Promise<Response> {
  const body = parseSessionRequest(await readJsonBody(req));
  assertCallerRepo(caller, body.repo, cfg.repoAllowlist);
  // Directory scoping (issue #2903) runs before ANY side effect: the
  // tracking issue, queue task and session below are all created after
  // this line, so a rejected directory leaves nothing behind.
  const directory = resolveSessionDirectory(caller.type, body.repo, body.directory, REPO_DIRS);
  const title = body.title ?? titleFromPrompt(body.prompt);
  const key = req.headers.get("idempotency-key");
  if (key === null) return dispatchSessionBody(caller, body, directory, title);
  try {
    const receipt = await sessionIdempotency.run(key, body.repo, requestDigest(body.repo, body), async () => {
      const response = await dispatchSessionBody(caller, body, directory, title);
      return { status: response.status, body: (await response.json()) as unknown };
    });
    return json(receipt.status, receipt.body);
  } catch (error) {
    if (error instanceof IdempotencyError) return json(error.status, { error: error.message });
    throw error;
  }
}

// ---------------------------------------------------------------------------
// Pre-existing enqueue rows (issue #2677)
// ---------------------------------------------------------------------------

/** Queue statuses after which a task will never run again. */
export const TERMINAL_TASK_STATUSES = new Set(["done", "cancelled", "failed"]);

/**
 * The enqueue RPC dedupes on dedupe_key against ALL rows incl. terminal
 * ones and returns the pre-existing row as-is. A returned row is
 * pre-existing when it is the row a pre-enqueue lookup already saw under
 * the same dedupe key (compared by row id), or when its status is already
 * terminal — it is never the task this request just queued.
 *
 * Deliberately clock-independent (issue #4661): the row's created_at is
 * assigned by the queue store while any request-side
 * timestamp comes from the dispatch host, so comparing the two
 * misclassifies in both directions under ordinary skew (a DB-behind
 * fresh row reads pre-existing; a DB-ahead live row reads fresh).
 */
export function isPreExistingTaskRow(row: TaskRow, existing: TaskRow | null): boolean {
  if (TERMINAL_TASK_STATUSES.has(row.status)) return true;
  if (existing !== null && row.id === existing.id) return true;
  return false;
}

export interface EnqueueDispatchOutcome {
  task: TaskRow;
  /** The final reported task is a pre-existing row, not newly queued. */
  preExisting: boolean;
  /** A dispatch-scoped retry was attempted (attach flow only). */
  retried: boolean;
  warnings: string[];
}

/**
 * Enqueue with pre-existing-row handling (issue #2677):
 * - attach flow (issue_number) with the CANONICAL key: a pre-existing
 *   canonical row means the caller's distinct dispatch gets its own task
 *   via a dispatch-scoped suffix key; if the retry also returns a
 *   pre-existing row, warn explicitly instead of a silent 201-as-new.
 * - any other flow (incl. a caller-supplied dedupe_key repeat — also
 *   when combined with issue_number: the caller explicitly chose that
 *   key, so a repeat is an intentional dedupe, never a retry): return
 *   the existing task WITH a warning naming its actual status.
 */
export async function enqueueDispatchTask(args: {
  enqueue: (dedupeKey: string) => Promise<TaskRow>;
  /** Pre-enqueue lookup: the row already stored under a dedupe key, if
   * any. Compared by row id after each enqueue — the clock-independent
   * replacement for the old created_at-vs-requestStartedAt check (#4661).
   * Lookup failures must resolve to null (unknown), never throw. */
  findExisting: (dedupeKey: string) => Promise<TaskRow | null>;
  dedupeKey: string;
  attach: boolean;
  callerSuppliedKey: boolean;
}): Promise<EnqueueDispatchOutcome> {
  const knownFirst = await args.findExisting(args.dedupeKey);
  const first = await args.enqueue(args.dedupeKey);
  if (!isPreExistingTaskRow(first, knownFirst)) {
    return { task: first, preExisting: false, retried: false, warnings: [] };
  }
  if (!args.attach || args.callerSuppliedKey) {
    return {
      task: first,
      preExisting: true,
      retried: false,
      warnings: [
        `dedupe key already in use: task #${first.id} already exists with status "${first.status}"; returning the existing task — no new task was queued`,
      ],
    };
  }
  const retryKey = `${args.dedupeKey}:dispatch:${randomDispatchSuffix()}`;
  const knownSecond = await args.findExisting(retryKey);
  const second = await args.enqueue(retryKey);
  // A retry key is freshly random, so a second row carrying the first
  // row's id means the retry returned no new task even where the
  // lookup-based check cannot see it (defensive; same-row return).
  const secondPreExisting = isPreExistingTaskRow(second, knownSecond) || second.id === first.id;
  if (!secondPreExisting) {
    return {
      task: second,
      preExisting: false,
      retried: true,
      warnings: [
        `task #${first.id} already exists for this issue with status "${first.status}"; this dispatch was queued as a distinct task #${second.id} with a dispatch-scoped dedupe key`,
      ],
    };
  }
  return {
    task: second,
    preExisting: true,
    retried: true,
    warnings: [
      `task #${first.id} already exists for this issue with status "${first.status}", and the dispatch-scoped retry also returned a pre-existing task #${second.id} with status "${second.status}"; no new task was queued`,
    ],
  };
}

// ---------------------------------------------------------------------------
// POST /v1/tasks
// ---------------------------------------------------------------------------

async function handleTasks(req: Request, caller: CallerIdentity): Promise<Response> {
  const log = new LaunchLog();
  const body: TaskRequest = parseTaskRequest(await readJsonBody(req));
  assertCallerRepo(caller, body.repo, cfg.repoAllowlist);
  const warnings: string[] = [];
  const directory = REPO_DIRS[body.repo]!;

  // `issue_number` takes precedence over `issue`: when it is present, do
  // NOT create an issue — the task attaches to that existing issue in
  // body.repo (canonical dedupe key + agent-note comment + labels below).
  let issue: IssueRef | null = null;
  if (body.issueNumber !== undefined) {
    issue = {
      number: body.issueNumber,
      url: `https://github.com/${body.repo}/issues/${body.issueNumber}`,
    };
    if (!APP_INSTALLED_REPOS.has(body.repo)) {
      warnings.push(`github app is not installed on ${body.repo}; issue attach skipped (task is the tracking record)`);
    }
  } else if (body.issue) {
    issue = await maybeCreateIssue(body.repo, body.title, body.prompt, ["queue/queued", "source/dispatch"], warnings);
    log.leg("issue");
  }

  // Verify the attach target before enqueueing (#3007): a nonexistent
  // number, a PR number, or a closed issue must not silently attach.
  let attachVerified: boolean | null = null;
  if (body.issueNumber !== undefined && issue) {
    const verification = await verifyAttachTarget({
      appInstalled: APP_INSTALLED_REPOS.has(body.repo),
      repo: body.repo,
      issueNumber: body.issueNumber,
      lookup: async () => {
        const info = await github.getIssue(body.repo, body.issueNumber!);
        return info ? { state: info.state, isPullRequest: info.isPullRequest } : null;
      },
    });
    if (verification.outcome === "reject" || verification.outcome === "lookup_failed") {
      log.leg("verify");
      log.done("POST", "/v1/tasks", verification.status);
      return json(verification.status, {
        error: verification.error,
        issue_number: issue.number,
        issue_url: issue.url,
        ...(warnings.length ? { warnings } : {}),
      });
    }
    if (verification.outcome === "unverified") warnings.push(verification.warning);
    attachVerified = verification.outcome === "verified";
    log.leg("verify");
  }

  // #12527: request idempotency keys are not broker packet identities.
  const dedupeKey =
    (issue
      ? issueDispatchDedupeKey(body.kind, body.repo, issue.number, body.dedupeKey, body.issueNumber !== undefined)
      : null) ??
    body.dedupeKey ??
    dispatchDedupeKey(body.repo);
  const packetInput = {
    repo: body.repo,
    kind: body.kind,
    title: body.title,
    prompt: body.prompt,
    priority: body.priority,
    caller,
    model: body.model,
    directory,
    issue,
    requiredBudgetMinutes: body.requiredBudgetMinutes,
  };
  const packet = buildPacket(packetInput, dedupeKey);
  const payloadErrors = validatePayload(packet.payload);
  if (payloadErrors.length) {
    // #4917: compensate an issue THIS request created; an attach target
    // (body.issueNumber) is the caller's issue and is never closed here.
    const err = new Error(`internal packet validation failed: ${payloadErrors.join("; ")}`);
    await compensateOrphanedIssue(
      github,
      body.repo,
      body.issueNumber === undefined ? (issue?.number ?? null) : null,
      "packet validation",
      err,
    );
    log.done("POST", "/v1/tasks", 500);
    return json(500, { error: err.message });
  }
  let outcome: EnqueueDispatchOutcome;
  try {
    outcome = await enqueueDispatchTask({
      enqueue: async (key) => {
        const p = key === dedupeKey ? packet : buildPacket(packetInput, key);
        const errs = validatePayload(p.payload);
        if (errs.length) throw new QueueError(`internal packet validation failed: ${errs.join("; ")}`);
        return requireQueue().enqueue(p, body.repo);
      },
      findExisting: (key) => requireQueue().findByDedupeKey(key),
      dedupeKey,
      attach: body.issueNumber !== undefined,
      callerSuppliedKey: body.dedupeKey !== undefined,
    });
  } catch (e) {
    log.leg("enqueue");
    log.fail(e);
    // #4917: compensate an issue THIS request created (never an attach
    // target) on either enqueue failure shape.
    const createdIssueNumber = body.issueNumber === undefined ? (issue?.number ?? null) : null;
    if (e instanceof QueueError && e.message.startsWith("internal packet validation failed")) {
      await compensateOrphanedIssue(github, body.repo, createdIssueNumber, "packet validation", e);
      log.done("POST", "/v1/tasks", 500);
      return json(500, { error: e.message });
    }
    const msg = await compensateOrphanedIssue(github, body.repo, createdIssueNumber, "enqueue", e);
    log.done("POST", "/v1/tasks", 502);
    return json(502, {
      error: msg,
      issue_number: issue?.number ?? null,
      ...(body.issueNumber !== undefined && issue ? { issue_url: issue.url } : {}),
      ...(warnings.length ? { warnings } : {}),
    });
  }
  log.leg("enqueue");
  const task: TaskRow = outcome.task;
  warnings.push(...outcome.warnings);

  if (issue) {
    // Attach is skipped where the GitHub App is not installed (warning
    // already recorded above); the create path needs no skip — its issue
    // exists precisely because the app route worked there.
    const attachSkipped = body.issueNumber !== undefined && !APP_INSTALLED_REPOS.has(body.repo);
    if (!attachSkipped) {
      const statusLine = outcome.preExisting
        ? `- Status: already existing (status: ${task.status}) — this dispatch did not create a new task`
        : `- Status: queued`;
      try {
        await github.comment(
          body.repo,
          issue.number,
          `Filed by pm-dispatch (${describeCaller(caller)}).\n\n- Queue task: #${task.id} (${REPO_QUEUES[body.repo]}, kind: ${body.kind}, priority: ${body.priority})\n${statusLine}`,
        );
      } catch (e) {
        warnings.push(`issue agent-note comment failed: ${e instanceof Error ? e.message : String(e)}`);
      }
      if (body.issueNumber !== undefined && !outcome.preExisting) {
        try {
          await github.addLabels(body.repo, issue.number, ["queue/queued", "source/dispatch"]);
        } catch (e) {
          warnings.push(`issue attach labels failed: ${e instanceof Error ? e.message : String(e)}`);
        }
      }
    }
    if (!attachSkipped) log.leg("annotate");
  }

  log.done("POST", "/v1/tasks", 201, task.id);
  return json(201, {
    task_id: task.id,
    issue_number: issue?.number ?? null,
    ...(body.issueNumber !== undefined && issue ? { issue_url: issue.url, attach_verified: attachVerified } : {}),
    queue: REPO_QUEUES[body.repo],
    ...(outcome.preExisting ? { pre_existing: true, task_status: task.status } : {}),
    ...(outcome.retried ? { retried: true } : {}),
    ...(warnings.length ? { warnings } : {}),
  });
}

// ---------------------------------------------------------------------------
// Attach-target verification (issue #3007)
// ---------------------------------------------------------------------------

export interface AttachTargetInfo {
  state: string;
  isPullRequest: boolean;
}

export type AttachVerification =
  | { outcome: "verified" }
  | { outcome: "unverified"; warning: string }
  | { outcome: "reject"; status: number; error: string }
  | { outcome: "lookup_failed"; status: 502; error: string };

/**
 * Verify an issue_number attach target BEFORE anything is enqueued:
 * the number must exist in the repo, be an issue (not a PR), and be
 * open. Invalid targets reject with a 4xx and enqueue nothing; GitHub
 * lookup failures are a retryable 502, never conflated with invalid
 * targets. Where the GitHub App is not installed the target cannot be
 * verified — the caller proceeds (the task is the tracking record) but
 * the unverified state is explicit in the response, never silent.
 */
export async function verifyAttachTarget(args: {
  appInstalled: boolean;
  repo: string;
  issueNumber: number;
  lookup: () => Promise<AttachTargetInfo | null>;
}): Promise<AttachVerification> {
  if (!args.appInstalled) {
    return {
      outcome: "unverified",
      warning: `github app is not installed on ${args.repo}; attach target #${args.issueNumber} was NOT verified (it may not exist, may be a pull request, or may be closed)`,
    };
  }
  let info: AttachTargetInfo | null;
  try {
    info = await args.lookup();
  } catch (e) {
    return {
      outcome: "lookup_failed",
      status: 502,
      error: `attach target verification failed for ${args.repo}#${args.issueNumber}: ${e instanceof Error ? e.message : String(e)}; nothing was enqueued — retry later`,
    };
  }
  if (!info) {
    return {
      outcome: "reject",
      status: 404,
      error: `issue #${args.issueNumber} not found in ${args.repo}; nothing was enqueued`,
    };
  }
  if (info.isPullRequest) {
    return {
      outcome: "reject",
      status: 422,
      error: `#${args.issueNumber} in ${args.repo} is a pull request, not an issue; nothing was enqueued`,
    };
  }
  if (info.state !== "open") {
    return {
      outcome: "reject",
      status: 422,
      error: `issue #${args.issueNumber} in ${args.repo} is ${info.state}, not open; nothing was enqueued`,
    };
  }
  return { outcome: "verified" };
}

// ---------------------------------------------------------------------------
// GET /v1/tasks/:id and GET /v1/sessions/:id — read/status (issue #5555)
// ---------------------------------------------------------------------------

/** The caller-facing view of a queue task row: identity, lifecycle and
 * the fields a dispatch caller needs to answer "what happened to task
 * N?" — status, worker, progress, result — without the packet body or
 * payload internals (the payload can carry caller prompts verbatim;
 * the read route is a status surface, not a packet dump). */
export function taskStatusView(row: TaskRow): Record<string, unknown> {
  const payload = (row.payload ?? null) as Record<string, unknown> | null;
  return {
    task_id: row.id,
    queue: row.queue,
    title: row.title ?? null,
    status: row.status,
    worker_id: row.worker_id ?? null,
    lane_id: row.lane_id ?? null,
    repo: payload && typeof payload.repo === "string" ? payload.repo : null,
    kind: payload && typeof payload.kind === "string" ? payload.kind : null,
    attempts: row.attempts ?? null,
    max_attempts: row.max_attempts ?? null,
    claimed_at: row.claimed_at ?? null,
    lease_until: row.lease_until ?? null,
    created_at: row.created_at ?? null,
    updated_at: row.updated_at ?? null,
    completed_at: row.completed_at ?? null,
    progress: row.progress ?? null,
    result: row.result ?? null,
    last_error: row.last_error ?? null,
    dedupe_key: row.dedupe_key,
  };
}

/** The caller-facing view of an OpenCode session: existence plus the
 * identifying/state fields the server reports. Unknown extra fields
 * are not forwarded — the session object is another service's schema
 * and this route promises a stable minimal shape. */
export function sessionStatusView(raw: unknown): Record<string, unknown> {
  const obj = (typeof raw === "object" && raw !== null ? raw : {}) as Record<string, unknown>;
  return {
    session_id: typeof obj.id === "string" ? obj.id : null,
    title: typeof obj.title === "string" ? obj.title : null,
    directory:
      typeof obj.directory === "string"
        ? obj.directory
        : typeof (obj.location as Record<string, unknown> | undefined)?.directory === "string"
          ? ((obj.location as Record<string, unknown>).directory as string)
          : null,
    time: typeof obj.time === "object" && obj.time !== null ? obj.time : null,
  };
}

async function handleGetTask(caller: CallerIdentity, idSegment: string): Promise<Response> {
  if (!/^\d+$/.test(idSegment)) throw new ValidationError("task id: must be a positive integer");
  const id = Number(idSegment);
  if (!Number.isSafeInteger(id) || id <= 0) throw new ValidationError("task id: must be a positive integer");
  const row = await requireQueue().getTask(id);
  if (!row) return json(404, { error: `task ${id} not found` });
  const view = taskStatusView(row);
  // Same repo gate as the write routes: a task whose packet names a
  // repo is only readable by callers allowed for that repo. A denied
  // task answers exactly like a missing one — surfacing the auth
  // error would confirm the id exists and leak the repo it names to
  // an ID probe.
  if (typeof view.repo === "string") {
    try {
      assertCallerRepo(caller, view.repo, cfg.repoAllowlist);
    } catch (e) {
      if (e instanceof AuthError) return json(404, { error: `task ${id} not found` });
      throw e;
    }
  }
  return json(200, view);
}

async function handleGetSession(caller: CallerIdentity, idSegment: string): Promise<Response> {
  let sessionId: string;
  try {
    sessionId = decodeURIComponent(idSegment);
  } catch {
    // A malformed percent-encoding is a bad request, not a 500.
    throw new ValidationError("session id: malformed percent-encoding");
  }
  if (!sessionId.trim()) throw new ValidationError("session id: required");
  let raw: unknown;
  try {
    raw = await opencode.getSession(sessionId);
  } catch (e) {
    if (e instanceof OpenCodeError) return json(e.status, { error: e.message });
    throw e;
  }
  if (raw === null || raw === undefined) return json(404, { error: `session ${sessionId} not found` });
  // Repo gate, the task read's rule applied to sessions: a
  // dispatch-launched session is bound to the queue task that
  // launched it - by the live progress.session_id binding, or by
  // the durable progress.session_cleared record the queue keeps
  // after a park/lease-expiry unbinds it - and that task's repo must be
  // in the current allowlist for the session's status to be
  // readable — removing a repo from the allowlist closes its
  // sessions too. A denied session answers like a missing one: no
  // title, no directory, no repo name. Sessions with no dispatch
  // task carry no repo association in any record; a queue-less
  // deployment (queue === null) can have no dispatch sessions at
  // all, so the gate applies exactly when the record is reachable,
  // and a failed lookup fails closed via QueueError (502).
  if (queue) {
    const task = await queue.findTaskBySessionId(sessionId);
    const repo = task ? taskStatusView(task).repo : null;
    if (typeof repo === "string") {
      try {
        assertCallerRepo(caller, repo, cfg.repoAllowlist);
      } catch (e) {
        if (e instanceof AuthError) return json(404, { error: `session ${sessionId} not found` });
        throw e;
      }
    }
  }
  return json(200, sessionStatusView(raw));
}

/** A Message Bridge wake starts an OpenCode session that enters the same
 * fleet intake ladder as a scheduled lane. The prompt is fixed and does not
 * treat the webhook's text as a work packet; `fleet agent next` reads the
 * authenticated inbox and claims work itself. The prompt carries Drew's
 * keep-scanning rule (#16811): an empty draw starts the shortlist/scan
 * ladder — it is never a stopping condition. Keep this text in step with
 * the lane procedure in the work-loop core skill. */
async function handleAgentWake(req: Request): Promise<Response> {
  const wake = parseAgentWakeRequest(await readJsonBody(req));
  let session: { id: string };
  try {
    session = await opencode.createSession({
      directory: REPO_DIRS["developing-today/code"],
      title: `Fleet wake: ${wake.agent}`,
      model: null,
    });
  } catch (error) {
    return json(502, { error: error instanceof Error ? error.message : String(error) });
  }
  // Origination mapping (#16909 R2b): a wake starts a session with
  // no task, so the caller-supplied context id is the only origin
  // identity available; record it best-effort under the dispatch
  // worker identity when present. A failure is logged, never a 502 —
  // the wake session already exists.
  if (wake.originContextId !== undefined) {
    try {
      await requireQueue().recordOrigination({
        openclawContextId: wake.originContextId,
        opencodeSessionId: session.id,
        worker: DISPATCH_WORKER,
        startedAt: new Date().toISOString(),
      });
    } catch (error) {
      console.error(
        `[dispatch-wake] origination record failed for session ${session.id}: ${error instanceof Error ? error.message : String(error)}`,
      );
    }
  }
  const prompt =
    `A Message Bridge wake arrived for Fleet agent ${wake.agent} (message ids ${wake.messageIds.join(", ")}).\n\n` +
    `Run \`fleet agent next --agent ${wake.agent}\` once now. If it returns a task, follow its packet and every command in its \`then\` list. If it returns no work, keep going — an empty draw is a signal to scan, never a reason to stop: check the shortlist (\`fleet agent shortlist fill\` when it runs low, and ~/workspace/work-loop/next-issues.json), then scan open issues in developing-today/code, then the other fleet repos, 200 at a time in priority order, adding every workable issue found to the shortlist. Work through the shortlist until at least 3 real-work PRs are completed; report only when work has landed or the run window is nearly out.`;
  void opencode.sendPrompt(session.id, prompt).catch((error) => {
    console.error(
      `[dispatch-wake] prompt failed for session ${session.id}: ${error instanceof Error ? error.message : String(error)}`,
    );
  });
  return json(202, { agent: wake.agent, session_id: session.id, status: "started" });
}

// ---------------------------------------------------------------------------
// Routing
// ---------------------------------------------------------------------------

// Exported for the HTTP-level tests (test/server.test.ts) — the only
// import side effect below is Bun.serve, guarded by import.meta.main.
export async function handler(req: Request): Promise<Response> {
  const url = new URL(req.url);
  const path = url.pathname;
  try {
    if (req.method === "GET" && (path === "/health" || path === "/api/health")) {
      return json(200, { ok: true, status: "ok", version: cfg.buildVersion });
    }
    if (req.method === "POST" && path === "/v1/driver/cycle") {
      const body = await readJsonBody(req);
      if (!body || typeof body !== "object" || Array.isArray(body) || Object.keys(body).length !== 0) {
        return json(400, { error: "driver cycle probe accepts an empty JSON object only" });
      }
      const tokenFile =
        process.env.PM_DISPATCH_HOSTED_DRIVER_TOKEN_FILE?.trim() ||
        join(homedir(), ".config", "fleet", "pm-dispatch-laptop-driver-token");
      let token: string;
      try {
        token = readFileSync(tokenFile, "utf8").trim();
      } catch {
        token = "";
      }
      if (!token) return json(503, { error: "laptop driver token is not installed" });
      const authorization = req.headers.get("authorization") ?? "";
      const supplied = authorization.startsWith("Bearer ") ? authorization.slice("Bearer ".length).trim() : "";
      if (!supplied || !timingSafeStringEqual(supplied, token)) return json(401, { error: "unauthorized" });
      const result = await runLaptopDriverProbe({
        baseUrl: process.env.PM_DISPATCH_HOSTED_URL?.trim() || DEFAULT_PM_DISPATCH_HOSTED_URL,
        token,
      });
      return json(result.status, result.body);
    }
    if (req.method === "POST" && (path === "/v1/sessions" || path === "/v1/tasks")) {
      const caller = await authenticate(req, {
        apiToken: cfg.apiToken,
        oidcAudience: cfg.oidcAudience,
        allowlist: cfg.repoAllowlist,
      });
      return path === "/v1/sessions" ? await handleSessions(req, caller) : await handleTasks(req, caller);
    }
    if (req.method === "POST" && path === "/v1/agent-wake") {
      await authenticate(req, {
        apiToken: cfg.apiToken,
        oidcAudience: cfg.oidcAudience,
        allowlist: cfg.repoAllowlist,
      });
      return await handleAgentWake(req);
    }
    const taskMatch = path.match(/^\/v1\/tasks\/([^/]+)$/);
    const sessionMatch = path.match(/^\/v1\/sessions\/([^/]+)$/);
    if (req.method === "GET" && (taskMatch || sessionMatch)) {
      const caller = await authenticate(req, {
        apiToken: cfg.apiToken,
        oidcAudience: cfg.oidcAudience,
        allowlist: cfg.repoAllowlist,
      });
      return taskMatch ? await handleGetTask(caller, taskMatch[1]) : await handleGetSession(caller, sessionMatch![1]);
    }
    return json(404, { error: "not found" });
  } catch (e) {
    if (e instanceof AuthError) return json(e.status, { error: e.message });
    if (e instanceof ValidationError) return json(400, { error: e.message });
    if (e instanceof QueueError) return json(502, { error: e.message });
    return json(500, { error: e instanceof Error ? e.message : String(e) });
  }
}

if (import.meta.main) {
  const servers = cfg.hosts.map((hostname) => Bun.serve({ hostname, port: cfg.port, fetch: handler }));
  for (const server of servers) {
    console.log(`dispatch listening on http://${server.hostname}:${server.port} (version: ${cfg.buildVersion})`);
  }
  startWorktreeSweep();
}
