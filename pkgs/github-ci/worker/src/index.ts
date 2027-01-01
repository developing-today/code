/**
 * github-ci Worker (#5693) — the GitHub webhook receiver; all writes
 * go to Turso.
 *
 * Gate: HMAC-SHA256 over the raw body, X-Hub-Signature-256 header,
 * verified with Web Crypto against GITHUB_WEBHOOK_SECRET (the HMAC is
 * the gate).
 *
 * Behavior:
 * - workflow_run (any repo): INSERT OR IGNORE into Turso
 *   fleet-platform ci_events ONLY, id unset (dedupe_key is the
 *   identity), v4 ingest policy: completed runs only, conclusion
 *   != skipped, raw payload kept only for failures. Fatal on
 *   failure (500 -> GitHub retries).
 * - Fleet repos only:
 *   - push: advance agent_repo_snapshots.head_sha in fleet-queue
 *     (default-branch pushes only), stamp fetch_source='webhook',
 *     append a 'push' agent event via the #5690 sink.
 *   - pull_request / issues: append an agent event via the sink,
 *     set the agent_watermarks key 'dirty:<repo>' in fleet-queue,
 *     and upsert the #8580 GitHub mirror row (src/mirror.ts).
 *   - issue_comment: append an agent event, stamp the watermark,
 *     and refresh the mirror row's comments count / latest
 *     agent-note pointer.
 *   - sub_issues: append an agent event, stamp the watermark, and
 *     move the child issue's parent projection in the mirror
 *     (#14170 Q7; the projector also records the change in
 *     github_issue_history, fail-open).
 *   - pull_request_review: append an agent event, stamp the watermark,
 *     and upsert the PR review mirror row (#32402).
 *   - pull_request_review_comment: append an agent event, stamp the
 *     watermark, and upsert/delete the inline review comment row (#32402).
 *   - check_run / status: append an agent event, stamp the watermark,
 *     and upsert head-SHA-bound check summaries (#32402; no logs/artifacts).
 * - C2 (#9570, slice C2-S1 #15834): beside each raw fleet event the
 *   Worker derives its per-kind queue rows (src/derive.ts) into the
 *   same log and raises the count-leg drain signal (src/drain.ts);
 *   the 5-minute cron below raises the age leg.
 * - ping: pong. Everything else: 202 ignored.
 */
import { readBodyUpTo } from "./body";
import { Turso, configureTursoGateway, iArg, tArg, type D1Gateway } from "./turso";
import { FLEET_REPOS, buildRunRow, skipReason } from "./policy";
import { advanceSnapshot, appendAgentEvent, queueNow, stampDirtyWatermark, type SinkEnv } from "./sink";
import {
  mirrorCheckRunEvent,
  mirrorCommentEvent,
  mirrorIssueEvent,
  mirrorPrEvent,
  mirrorPrReviewCommentEvent,
  mirrorPrReviewEvent,
  mirrorStatusEvent,
  mirrorSubIssueEvent,
} from "./mirror";
import { deriveQueueRows, type DerivedRow } from "./derive";
import { ageSweep, signalOnAppend } from "./drain";
import {
  EVENT_INGEST_DDL,
  claimDelivery,
  isZeroSha,
  markDeliveryStatus,
  normalizeEventTimestamp,
  normalizeRef,
  refUpsertStmt,
  sha256Hex,
  writeRefAndSyncBatch,
} from "./refs";
import { SYNC_QUEUE_DDL, enqueueRehostSyncStmt, enqueueRepairSweep, listSyncQueue } from "./sync_queue";
import { runSyncDispatch, type SyncDispatchEnv } from "./dispatch";
import {
  getEnrolledCheckRepos,
  orchestrateCheckDispatch,
  reconcileCheckOnWorkflowRun,
  reportManualCheckRun,
  runCheckReconcilerSweep,
  type CheckOrchestratorEnv,
} from "./checks_orchestrator";

export interface Env extends SyncDispatchEnv, CheckOrchestratorEnv {
  GITHUB_WEBHOOK_SECRET: string;
  TURSO_PLATFORM_URL: string;
  TURSO_PLATFORM_TOKEN: string;
  /** Optional bearer token for /admin/sync-queue, /admin/repair, and /admin/checks/* endpoints (fails closed when unset). */
  ADMIN_TOKEN?: string;
  /** Deployed commit, stamped per deploy (`--var VERSION:$SHA`); the
   * edge worker-checks probe (#15793) reads it from GET /version. */
  VERSION?: string;
  /** d1-gateway Gateway entrypoint; d1gw:// URLs go through it. */
  D1GW?: D1Gateway;
}

async function hmacHex(secret: string, body: string): Promise<string> {
  const key = await crypto.subtle.importKey(
    "raw",
    new TextEncoder().encode(secret),
    { name: "HMAC", hash: "SHA-256" },
    false,
    ["sign"],
  );
  const sig = await crypto.subtle.sign("HMAC", key, new TextEncoder().encode(body));
  return [...new Uint8Array(sig)].map((b) => b.toString(16).padStart(2, "0")).join("");
}

function timingSafeEqual(a: string, b: string): boolean {
  if (a.length !== b.length) return false;
  let out = 0;
  for (let i = 0; i < a.length; i++) out |= a.charCodeAt(i) ^ b.charCodeAt(i);
  return out === 0;
}

function json(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "content-type": "application/json" },
  });
}

function checkAdminAuth(req: Request, env: Env): Response | null {
  const token = (env.ADMIN_TOKEN ?? "").trim();
  if (!token) {
    return json({ ok: false, error: "admin_token_not_configured" }, 503);
  }
  const auth = req.headers.get("authorization") ?? "";
  const match = /^Bearer\s+(.+)$/i.exec(auth);
  if (!match || !timingSafeEqual(match[1].trim(), token)) {
    return json({ ok: false, error: "unauthorized" }, 401);
  }
  return null;
}

export const CI_EVENTS_RETENTION_DELETE =
  "DELETE FROM ci_events WHERE datetime(received_at) < datetime('now', '-90 days')";

export default {
  async fetch(req: Request, env: Env): Promise<Response> {
    configureTursoGateway(env.D1GW);
    const url = new URL(req.url);
    // #15793: unauthenticated deployed-commit answer for the edge
    // worker-checks probe (pm-stack/console/edge/src/worker-checks.ts
    // reads the `version` field). Only the commit SHA is exposed.
    if (req.method === "GET" && url.pathname === "/version") {
      return json({ ok: true, service: "github-ci", version: env.VERSION ?? "unknown" });
    }
    if (req.method === "GET" && url.pathname === "/admin/sync-queue") {
      const denied = checkAdminAuth(req, env);
      if (denied) return denied;
      try {
        const items = await listSyncQueue(env);
        return json({ ok: true, items });
      } catch (e) {
        return json({ ok: false, error: e instanceof Error ? e.message : String(e) }, 500);
      }
    }
    if (req.method === "POST" && url.pathname === "/admin/repair") {
      const denied = checkAdminAuth(req, env);
      if (denied) return denied;
      let body: Record<string, unknown> = {};
      try {
        const rawAdmin = await readBodyUpTo(req, 64 * 1024);
        if (rawAdmin === null) return json({ ok: false, error: "payload_too_large" }, 413);
        if (rawAdmin.trim()) {
          const parsed: unknown = JSON.parse(rawAdmin);
          if (typeof parsed !== "object" || parsed === null || Array.isArray(parsed)) {
            return json({ ok: false, error: "invalid_json_object" }, 400);
          }
          body = parsed as Record<string, unknown>;
        }
      } catch {
        return json({ ok: false, error: "bad_json" }, 400);
      }
      let targetRepos: string[] = [...FLEET_REPOS];
      if (Array.isArray(body.repos)) {
        const requested = body.repos.filter((r): r is string => typeof r === "string");
        if (requested.length !== body.repos.length) {
          return json({ ok: false, error: "invalid_repos_list" }, 400);
        }
        const unknown = requested.filter((r) => !FLEET_REPOS.has(r));
        if (unknown.length > 0) {
          return json({ ok: false, error: "unknown_repo", repos: unknown }, 400);
        }
        targetRepos = requested;
      }
      try {
        const enqueued = await enqueueRepairSweep(env, targetRepos, {
          resetDeadLetter: body.reset_dead_letter !== false,
          sourceProvenance: "repair:admin",
        });
        return json({ ok: true, enqueued });
      } catch (e) {
        return json({ ok: false, error: e instanceof Error ? e.message : String(e) }, 500);
      }
    }
    if (req.method === "POST" && url.pathname === "/admin/checks/dispatch") {
      const denied = checkAdminAuth(req, env);
      if (denied) return denied;
      let body: Record<string, unknown>;
      try {
        const raw = await readBodyUpTo(req, 64 * 1024);
        if (raw === null) return json({ ok: false, error: "payload_too_large" }, 413);
        const parsed: unknown = JSON.parse(raw);
        if (typeof parsed !== "object" || parsed === null || Array.isArray(parsed)) {
          return json({ ok: false, error: "invalid_json_object" }, 400);
        }
        body = parsed as Record<string, unknown>;
      } catch {
        return json({ ok: false, error: "bad_json" }, 400);
      }
      const repoName = typeof body.repo === "string" ? body.repo.trim() : "";
      const sha = typeof body.sha === "string" ? body.sha.trim() : "";
      if (!repoName || !sha) return json({ ok: false, error: "repo_and_sha_required" }, 400);
      if (!getEnrolledCheckRepos(env).has(repoName)) {
        return json({ ok: false, error: "repo_not_enrolled", repo: repoName }, 400);
      }
      const result = await orchestrateCheckDispatch(env, {
        repo: repoName,
        headSha: sha,
        headBranch: typeof body.ref === "string" ? body.ref.trim() : null,
        profile: typeof body.profile === "string" ? body.profile.trim() : "auto",
        requestedRunner: typeof body.runner === "string" ? body.runner.trim() : null,
        command: typeof body.command === "string" ? body.command : null,
        triggerSource: "admin:dispatch",
      });
      return json(result, result.ok ? 200 : 502);
    }
    if (req.method === "POST" && url.pathname === "/admin/checks/report") {
      const denied = checkAdminAuth(req, env);
      if (denied) return denied;
      let body: Record<string, unknown>;
      try {
        const raw = await readBodyUpTo(req, 64 * 1024);
        if (raw === null) return json({ ok: false, error: "payload_too_large" }, 413);
        const parsed: unknown = JSON.parse(raw);
        if (typeof parsed !== "object" || parsed === null || Array.isArray(parsed)) {
          return json({ ok: false, error: "invalid_json_object" }, 400);
        }
        body = parsed as Record<string, unknown>;
      } catch {
        return json({ ok: false, error: "bad_json" }, 400);
      }
      const repoName = typeof body.repo === "string" ? body.repo.trim() : "";
      const sha = typeof body.sha === "string" ? body.sha.trim() : "";
      const profile = typeof body.profile === "string" ? body.profile.trim() : "auto";
      const statusRaw = typeof body.status === "string" ? body.status : "completed";
      const status = statusRaw === "queued" || statusRaw === "in_progress" ? statusRaw : "completed";
      if (!repoName || !sha) return json({ ok: false, error: "repo_and_sha_required" }, 400);
      const result = await reportManualCheckRun(env, {
        repo: repoName,
        sha,
        profile,
        status,
        conclusion: typeof body.conclusion === "string" ? body.conclusion : null,
        runUrl: typeof body.run_url === "string" ? body.run_url : null,
        summary: typeof body.summary === "string" ? body.summary : null,
        failures: Array.isArray(body.failures)
          ? body.failures.filter((f): f is string => typeof f === "string")
          : undefined,
        checkRunId: typeof body.check_run_id === "number" ? body.check_run_id : null,
      });
      return json(result, result.ok ? 200 : 502);
    }
    if (req.method === "GET") return new Response("github-ci worker ok", { status: 200 });
    if (req.method !== "POST") return new Response("method not allowed", { status: 405 });

    const secret = env.GITHUB_WEBHOOK_SECRET ?? "";
    if (!secret.trim()) {
      console.error("github-ci worker rejected webhook: GITHUB_WEBHOOK_SECRET is not configured");
      return new Response("webhook secret not configured", { status: 503 });
    }

    // #11335: bounded read, so an unauthenticated oversized body is
    // refused before it is buffered; the HMAC below stays the gate.
    const raw = await readBodyUpTo(req);
    if (raw === null) return new Response("payload too large", { status: 413 });
    const given = (req.headers.get("x-hub-signature-256") ?? "").replace("sha256=", "");
    const expected = await hmacHex(secret, raw);
    if (!timingSafeEqual(given, expected)) {
      return new Response("bad signature", { status: 401 });
    }

    let payload: Record<string, unknown>;
    try {
      payload = JSON.parse(raw);
    } catch {
      return new Response("bad json", { status: 400 });
    }
    // #6946: JSON.parse also succeeds for null/array/scalar bodies, and
    // dereferencing payload.repository on those threw out of fetch
    // (outside the receiver-failed envelope below). A webhook payload
    // is an object by contract; anything else is a deliberate 400 for
    // every event type, before any dereference.
    if (typeof payload !== "object" || payload === null || Array.isArray(payload)) {
      return new Response("bad payload", { status: 400 });
    }

    const eventType = req.headers.get("x-github-event") ?? "workflow_run";
    if (eventType === "ping") return new Response("pong", { status: 200 });
    const rawDeliveryId = req.headers.get("x-github-delivery");
    const deliveryId = rawDeliveryId && rawDeliveryId.trim() ? rawDeliveryId.trim() : null;

    const repo = (payload.repository ?? {}) as Record<string, unknown>;
    const repoName = String(repo.full_name ?? "unknown");
    const isFleet = FLEET_REPOS.has(repoName);
    const nowIso = new Date().toISOString();
    const actionStr = typeof payload.action === "string" ? payload.action : null;

    // C2-S1 (#15834): append the derived per-kind queue rows for
    // this delivery beside the raw event, then raise the count-leg
    // drain signal (design D4.1). The signal step is fail-open —
    // the rows are already durable, and a signal error must not
    // turn a stored event into a 500 that GitHub retries.
    const appendDerived = async (rows: DerivedRow[]): Promise<void> => {
      for (const row of rows) {
        await appendAgentEvent(env, row.kind, row.detail);
        try {
          await signalOnAppend(env, row.kind, new Date());
        } catch (e) {
          console.error(
            `github-ci drain count signal failed (${row.kind} ${repoName}): ${e instanceof Error ? e.message : String(e)}`,
          );
        }
      }
    };

    const finishDelivery = async (status: "processed" | "ignored" | "failed"): Promise<void> => {
      if (!deliveryId) return;
      try {
        await markDeliveryStatus(env, deliveryId, status);
      } catch (e) {
        console.error(
          `github-ci delivery status update failed (${deliveryId} -> ${status}): ${e instanceof Error ? e.message : String(e)}`,
        );
      }
    };

    try {
      // F3 (Epic #32234): delivery-ID idempotency when X-GitHub-Delivery is sent.
      if (deliveryId) {
        const claim = await claimDelivery(env, {
          deliveryId,
          event: eventType,
          repo: repo.full_name ? repoName : null,
          action: actionStr,
          receivedAt: queueNow(new Date(nowIso)),
          payloadHash: await sha256Hex(raw),
        });
        if (claim.duplicate) {
          return json({ ok: true, duplicate: true, delivery_id: deliveryId });
        }
      }

      // ---------------------------------------------------------- push ---
      if (eventType === "push" && isFleet) {
        const after = String(payload.after ?? "");
        const before = typeof payload.before === "string" ? payload.before : null;
        const ref = String(payload.ref ?? "");
        const payloadDefaultBranch = typeof repo.default_branch === "string" ? repo.default_branch : null;
        const headCommit =
          typeof payload.head_commit === "object" && payload.head_commit !== null
            ? (payload.head_commit as Record<string, unknown>)
            : {};
        const pushEventAt = normalizeEventTimestamp(headCommit.timestamp ?? repo.pushed_at, nowIso);
        await advanceSnapshot(env, repoName, after, ref, pushEventAt, payloadDefaultBranch);

        const normalizedRef = normalizeRef(ref);
        const deleted = payload.deleted === true || isZeroSha(after);
        const refOid = deleted ? (before && !isZeroSha(before) ? before : null) : after || null;
        const refStmts = [
          ...EVENT_INGEST_DDL.map((sql) => ({ sql })),
          ...SYNC_QUEUE_DDL.map((sql) => ({ sql })),
          ...(normalizedRef && (normalizedRef.kind === "head" || normalizedRef.kind === "tag")
            ? [
                refUpsertStmt({
                  repo: repoName,
                  refName: normalizedRef.refName,
                  oid: refOid,
                  kind: normalizedRef.kind,
                  deleted,
                  lastEventAt: pushEventAt,
                  lastDeliveryId: deliveryId,
                  sourceProvenance: "webhook:push",
                }),
              ]
            : []),
          enqueueRehostSyncStmt({
            repo: repoName,
            dirtyRefs: normalizedRef ? [normalizedRef.refName] : [],
            sourceProvenance: "webhook:push",
            nowIso: pushEventAt,
          }),
        ];
        await writeRefAndSyncBatch(env, refStmts);
        await appendAgentEvent(env, "push", { repo: repoName, after, ref, deleted });
        if (
          env.CHECK_ORCHESTRATOR_ENABLED === "on" &&
          !deleted &&
          !isZeroSha(after) &&
          getEnrolledCheckRepos(env).has(repoName)
        ) {
          try {
            await orchestrateCheckDispatch(env, {
              repo: repoName,
              headSha: after,
              headBranch: normalizedRef?.refName ?? ref,
              automaticBranch:
                normalizedRef?.kind === "head" ? normalizedRef.refName.slice("refs/heads/".length) : undefined,
              profile: "auto",
              triggerSource: "webhook:push",
            });
          } catch (e) {
            console.error(`github-ci check dispatch (push ${repoName}): ${e instanceof Error ? e.message : String(e)}`);
          }
        }
        await finishDelivery("processed");
        return json({ ok: true, repo: repoName, after, ref, deleted });
      }

      // ------------------------------------------------ create / delete ---
      if ((eventType === "create" || eventType === "delete") && isFleet) {
        const rawRef = typeof payload.ref === "string" ? payload.ref : "";
        const refType = typeof payload.ref_type === "string" ? payload.ref_type : null;
        const normalizedRef = normalizeRef(rawRef, refType);
        const deleted = eventType === "delete";
        const eventAt = normalizeEventTimestamp(repo.pushed_at, nowIso);
        const stmts = [
          ...EVENT_INGEST_DDL.map((sql) => ({ sql })),
          ...SYNC_QUEUE_DDL.map((sql) => ({ sql })),
          ...(normalizedRef && (normalizedRef.kind === "head" || normalizedRef.kind === "tag")
            ? [
                refUpsertStmt({
                  repo: repoName,
                  refName: normalizedRef.refName,
                  oid: null,
                  kind: normalizedRef.kind,
                  deleted,
                  lastEventAt: eventAt,
                  lastDeliveryId: deliveryId,
                  sourceProvenance: `webhook:${eventType}`,
                }),
              ]
            : []),
          enqueueRehostSyncStmt({
            repo: repoName,
            dirtyRefs: normalizedRef ? [normalizedRef.refName] : [],
            sourceProvenance: `webhook:${eventType}`,
            nowIso: eventAt,
          }),
        ];
        await writeRefAndSyncBatch(env, stmts);
        await stampDirtyWatermark(env, repoName, eventType, nowIso);
        await appendAgentEvent(env, eventType, {
          repo: repoName,
          ref: normalizedRef?.refName ?? rawRef,
          ref_type: refType,
          deleted,
        });
        await finishDelivery("processed");
        return json({
          ok: true,
          repo: repoName,
          event: eventType,
          ref: normalizedRef?.refName ?? rawRef,
          ref_type: refType,
        });
      }

      // -------------------------------------------------- installation ---
      if (eventType === "installation") {
        const installation =
          typeof payload.installation === "object" && payload.installation !== null
            ? (payload.installation as Record<string, unknown>)
            : {};
        const installationId = Number(installation.id ?? 0) || null;
        const action = String(payload.action ?? "");
        const account =
          typeof installation.account === "object" && installation.account !== null
            ? (((installation.account as Record<string, unknown>).login as string | undefined) ?? null)
            : null;
        const repoSelection =
          typeof installation.repository_selection === "string" ? installation.repository_selection : null;
        const reposList = Array.isArray(payload.repositories)
          ? payload.repositories
              .map((r) => (typeof r === "object" && r !== null ? (r as Record<string, unknown>).full_name : null))
              .filter((n): n is string => typeof n === "string" && n.length > 0)
          : [];
        const fleetAdded =
          action === "created" || action === "unsuspend" ? reposList.filter((r) => FLEET_REPOS.has(r)) : [];
        if (fleetAdded.length > 0) {
          const eventAt = queueNow(new Date(nowIso));
          await writeRefAndSyncBatch(env, [
            ...SYNC_QUEUE_DDL.map((sql) => ({ sql })),
            ...fleetAdded.map((r) =>
              enqueueRehostSyncStmt({
                repo: r,
                dirtyRefs: ["*"],
                sourceProvenance: `webhook:installation:${action}`,
                nowIso: eventAt,
              }),
            ),
          ]);
          for (const r of fleetAdded) {
            await stampDirtyWatermark(env, r, `installation:${action}`, nowIso);
          }
        }
        await appendAgentEvent(env, "installation", {
          installation_id: installationId,
          action,
          account,
          repository_selection: repoSelection,
          repositories: reposList,
        });
        await finishDelivery("processed");
        return json({ ok: true, event: "installation", action, installation_id: installationId, enqueued: fleetAdded });
      }

      // ------------------------------------- installation_repositories ---
      if (eventType === "installation_repositories") {
        const installation =
          typeof payload.installation === "object" && payload.installation !== null
            ? (payload.installation as Record<string, unknown>)
            : {};
        const installationId = Number(installation.id ?? 0) || null;
        const action = String(payload.action ?? "");
        const extractNames = (arr: unknown): string[] =>
          Array.isArray(arr)
            ? arr
                .map((r) => (typeof r === "object" && r !== null ? (r as Record<string, unknown>).full_name : null))
                .filter((n): n is string => typeof n === "string" && n.length > 0)
            : [];
        const added = extractNames(payload.repositories_added);
        const removed = extractNames(payload.repositories_removed);
        const fleetAdded = added.filter((r) => FLEET_REPOS.has(r));
        if (fleetAdded.length > 0) {
          const eventAt = queueNow(new Date(nowIso));
          await writeRefAndSyncBatch(env, [
            ...SYNC_QUEUE_DDL.map((sql) => ({ sql })),
            ...fleetAdded.map((r) =>
              enqueueRehostSyncStmt({
                repo: r,
                dirtyRefs: ["*"],
                sourceProvenance: `webhook:installation_repositories:${action}`,
                nowIso: eventAt,
              }),
            ),
          ]);
          for (const r of fleetAdded) {
            await stampDirtyWatermark(env, r, `installation_repositories:${action}`, nowIso);
          }
        }
        await appendAgentEvent(env, "installation_repositories", {
          installation_id: installationId,
          action,
          added,
          removed,
        });
        await finishDelivery("processed");
        return json({
          ok: true,
          event: "installation_repositories",
          action,
          installation_id: installationId,
          added,
          removed,
        });
      }

      // ---------------------------------------- pull_request / issues ---
      if ((eventType === "pull_request" || eventType === "issues") && isFleet) {
        const obj = (payload.pull_request ?? payload.issue ?? {}) as Record<string, unknown>;
        const action = String(payload.action ?? "");
        const detail = {
          repo: repoName,
          action,
          number: Number(obj.number ?? 0) || null,
          title: (obj.title as string) ?? null,
          label: ((payload.label as Record<string, unknown> | undefined)?.name as string) ?? null,
        };
        await appendAgentEvent(env, eventType, detail);
        await stampDirtyWatermark(env, repoName, eventType, nowIso);
        // #8580: the mirror row is the read model; a failed write is
        // fatal like the ci_events insert (500 -> GitHub retries).
        if (eventType === "issues") await mirrorIssueEvent(env, payload, repoName);
        else await mirrorPrEvent(env, payload, repoName);
        await appendDerived(deriveQueueRows(eventType, payload, repoName, deliveryId));
        if (
          eventType === "pull_request" &&
          env.CHECK_ORCHESTRATOR_ENABLED === "on" &&
          (action === "opened" || action === "synchronize" || action === "reopened") &&
          getEnrolledCheckRepos(env).has(repoName)
        ) {
          const head = (obj.head ?? {}) as Record<string, unknown>;
          const headSha = typeof head.sha === "string" ? head.sha : "";
          const headRef = typeof head.ref === "string" ? head.ref : null;
          if (headSha) {
            try {
              await orchestrateCheckDispatch(env, {
                repo: repoName,
                headSha,
                headBranch: headRef,
                automaticBranch:
                  action !== "reopened" && (head.repo as { full_name?: string } | undefined)?.full_name === repoName
                    ? headRef
                    : undefined,
                prNumber: Number(obj.number ?? 0) || null,
                profile: "auto",
                triggerSource: `webhook:pull_request:${action}`,
              });
            } catch (e) {
              console.error(`github-ci check dispatch (PR ${repoName}): ${e instanceof Error ? e.message : String(e)}`);
            }
          }
        }
        await finishDelivery("processed");
        return json({ ok: true, repo: repoName, event: eventType });
      }

      // ----------------------------------- check_run / check_suite rereq ---
      if (
        (eventType === "check_run" || eventType === "check_suite") &&
        String(payload.action ?? "") === "rerequested" &&
        getEnrolledCheckRepos(env).has(repoName)
      ) {
        const obj = (eventType === "check_run" ? payload.check_run : payload.check_suite) as
          | Record<string, unknown>
          | undefined;
        const headSha = typeof obj?.head_sha === "string" ? obj.head_sha : "";
        const headBranch = typeof obj?.head_branch === "string" ? obj.head_branch : null;
        if (headSha) {
          const result = await orchestrateCheckDispatch(env, {
            repo: repoName,
            headSha,
            headBranch,
            profile: "auto",
            triggerSource: `webhook:${eventType}:rerequested`,
          });
          await finishDelivery("processed");
          return json({
            ok: true,
            repo: repoName,
            event: eventType,
            dispatched: result.dispatched,
            dispatch_id: result.dispatchId,
          });
        }
        await finishDelivery("ignored");
        return json({ ok: true, skipped: "missing_head_sha", repo: repoName, event: eventType });
      }

      // ------------------------------------------------ issue_comment ---
      if (eventType === "issue_comment" && isFleet) {
        const issue = (payload.issue ?? {}) as Record<string, unknown>;
        const comment = (payload.comment ?? {}) as Record<string, unknown>;
        const detail = {
          repo: repoName,
          action: String(payload.action ?? ""),
          number: Number(issue.number ?? 0) || null,
          comment_id: Number(comment.id ?? 0) || null,
        };
        await appendAgentEvent(env, "issue_comment", detail);
        await stampDirtyWatermark(env, repoName, "issue_comment", nowIso);
        await mirrorCommentEvent(env, payload, repoName);
        await appendDerived(deriveQueueRows(eventType, payload, repoName, deliveryId));
        await finishDelivery("processed");
        return json({ ok: true, repo: repoName, event: eventType });
      }

      // ------------------------------------------ pull_request_review ---
      // C2-S1 (#15834) + M2a (#32402): append the raw event, stamp the
      // watermark, mirror the review row, and derive queue rows.
      if (eventType === "pull_request_review" && isFleet) {
        const pr = (payload.pull_request ?? {}) as Record<string, unknown>;
        const review = (payload.review ?? {}) as Record<string, unknown>;
        const detail = {
          repo: repoName,
          action: String(payload.action ?? ""),
          number: Number(pr.number ?? 0) || null,
          review_id: Number(review.id ?? 0) || null,
          state: (review.state as string) ?? null,
        };
        await appendAgentEvent(env, "pull_request_review", detail);
        await stampDirtyWatermark(env, repoName, "pull_request_review", nowIso);
        await mirrorPrReviewEvent(env, payload, repoName);
        await appendDerived(deriveQueueRows(eventType, payload, repoName, deliveryId));
        await finishDelivery("processed");
        return json({ ok: true, repo: repoName, event: eventType });
      }

      // ---------------------------------- pull_request_review_comment ---
      if (eventType === "pull_request_review_comment" && isFleet) {
        const pr = (payload.pull_request ?? {}) as Record<string, unknown>;
        const comment = (payload.comment ?? {}) as Record<string, unknown>;
        const detail = {
          repo: repoName,
          action: String(payload.action ?? ""),
          number: Number(pr.number ?? 0) || null,
          comment_id: Number(comment.id ?? 0) || null,
        };
        await appendAgentEvent(env, "pull_request_review_comment", detail);
        await stampDirtyWatermark(env, repoName, "pull_request_review_comment", nowIso);
        await mirrorPrReviewCommentEvent(env, payload, repoName);
        await finishDelivery("processed");
        return json({ ok: true, repo: repoName, event: eventType });
      }

      // ---------------------------------------------------- check_run ---
      // Metadata summaries only; Actions logs and artifacts are skipped.
      if (eventType === "check_run" && isFleet) {
        const run = (payload.check_run ?? {}) as Record<string, unknown>;
        const detail = {
          repo: repoName,
          action: String(payload.action ?? ""),
          check_run_id: Number(run.id ?? 0) || null,
          head_sha: (run.head_sha as string) ?? null,
          status: (run.status as string) ?? null,
          conclusion: (run.conclusion as string) ?? null,
        };
        await appendAgentEvent(env, "check_run", detail);
        await stampDirtyWatermark(env, repoName, "check_run", nowIso);
        await mirrorCheckRunEvent(env, payload, repoName);
        await finishDelivery("processed");
        return json({ ok: true, repo: repoName, event: eventType });
      }

      // ------------------------------------------------------- status ---
      // Commit status summaries bound to head SHA; no logs/artifacts.
      if (eventType === "status" && isFleet) {
        const detail = {
          repo: repoName,
          sha: (payload.sha as string) ?? null,
          context: (payload.context as string) ?? null,
          state: (payload.state as string) ?? null,
        };
        await appendAgentEvent(env, "status", detail);
        await stampDirtyWatermark(env, repoName, "status", nowIso);
        await mirrorStatusEvent(env, payload, repoName);
        await finishDelivery("processed");
        return json({ ok: true, repo: repoName, event: eventType });
      }

      // --------------------------------------------------- sub_issues ---
      if (eventType === "sub_issues" && isFleet) {
        const child = (payload.sub_issue ?? {}) as Record<string, unknown>;
        const parent = (payload.parent_issue ?? {}) as Record<string, unknown>;
        const detail = {
          repo: repoName,
          action: String(payload.action ?? ""),
          number: Number(child.number ?? 0) || null,
          parent: Number(parent.number ?? 0) || null,
        };
        await appendAgentEvent(env, "sub_issues", detail);
        await stampDirtyWatermark(env, repoName, "sub_issues", nowIso);
        await mirrorSubIssueEvent(env, payload, repoName);
        await finishDelivery("processed");
        return json({ ok: true, repo: repoName, event: eventType });
      }

      if (eventType !== "workflow_run") {
        await finishDelivery("ignored");
        return new Response(`ignored event ${eventType}`, { status: 202 });
      }

      // -------------------------------------------------- workflow_run ---
      try {
        await reconcileCheckOnWorkflowRun(env, payload);
      } catch (e) {
        console.error(`github-ci check reconcile (${repoName}): ${e instanceof Error ? e.message : String(e)}`);
      }
      const { row, runId, action, conclusion } = buildRunRow(payload, repoName, eventType, queueNow());
      const skipped = skipReason(action, conclusion);
      if (skipped) {
        await finishDelivery("ignored");
        return json({ ok: true, skipped, repo: repoName, run_id: runId });
      }
      const platform = new Turso(env.TURSO_PLATFORM_URL, env.TURSO_PLATFORM_TOKEN);
      await platform.execute(
        `INSERT OR IGNORE INTO ci_events (received_at, source, event_type,
           action, repo, workflow_name, workflow_id, run_id, run_attempt,
           branch, sha, status, conclusion, actor, html_url, ci_started_at,
           ci_updated_at, payload, dedupe_key)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)`,
        [
          tArg(row.received_at),
          tArg(row.source),
          tArg(row.event_type),
          tArg(row.action),
          tArg(row.repo),
          tArg(row.workflow_name),
          iArg(row.workflow_id),
          iArg(row.run_id),
          iArg(row.run_attempt),
          tArg(row.branch),
          tArg(row.sha),
          tArg(row.status),
          tArg(row.conclusion),
          tArg(row.actor),
          tArg(row.html_url),
          tArg(row.ci_started_at),
          tArg(row.ci_updated_at),
          tArg(row.payload),
          tArg(row.dedupe_key),
        ],
      );
      // C2-S1 (#15834): a fleet repo's failed default-branch run
      // derives its ci_failure queue row in the event log (the raw
      // event's home is the ci_events row just written).
      if (isFleet) await appendDerived(deriveQueueRows(eventType, payload, repoName, deliveryId));
      await finishDelivery("processed");
      return json({
        ok: true,
        repo: repoName,
        run_id: runId,
        conclusion: row.conclusion,
      });
    } catch (e) {
      await finishDelivery("failed");
      const msg = e instanceof Error ? e.message : String(e);
      console.error(`github-ci worker failed (${eventType} ${repoName}): ${msg}`);
      return new Response(`receiver failed: ${msg}`, { status: 500 });
    }
  },

  // C2 age cron (#15834, design D4.2): every 5 minutes, raise
  // drain-due for any queued kind whose oldest item has reached its
  // age threshold — the age leg cannot fire on an append, and it
  // runs here so the signal is raised even while the Muse host is
  // down. The daily cron enforces the #5693 90-day ci_events hot
  // window. Both schedules are registered in doc/fleet-schedule-registry.md.
  async scheduled(event: ScheduledEvent, env: Env): Promise<void> {
    configureTursoGateway(env.D1GW);
    if (event.cron === "17 4 * * *") {
      const platform = new Turso(env.TURSO_PLATFORM_URL, env.TURSO_PLATFORM_TOKEN);
      await platform.execute(CI_EVENTS_RETENTION_DELETE);
      return;
    }
    if (event.cron === "*/5 * * * *") {
      await ageSweep(env, new Date());
      // #32397: the rehost sync-queue dispatcher shares this tick —
      // due rows are dispatched to the rehost-sync workflow and
      // running rows reconciled (src/dispatch.ts). Isolated from the
      // age sweep: a dispatcher failure must not fail the tick, and
      // per-repo failures are recorded on the rows themselves.
      try {
        const summary = await runSyncDispatch(env, { now: new Date() });
        if (summary.configured && summary.dispatched + summary.reconciledSynced + summary.failed > 0) {
          console.log(`github-ci sync dispatcher: ${JSON.stringify(summary)}`);
        }
      } catch (e) {
        console.error(`github-ci sync dispatcher failed: ${e instanceof Error ? e.message : String(e)}`);
      }
      // GitHub App check-run reconciler & Blacksmith -> GitHub-hosted fallback.
      try {
        const checkSummary = await runCheckReconcilerSweep(env, { now: new Date() });
        if (
          checkSummary.configured &&
          checkSummary.linked + checkSummary.fallbacks + checkSummary.completed + checkSummary.errors > 0
        ) {
          console.log(`github-ci check reconciler: ${JSON.stringify(checkSummary)}`);
        }
      } catch (e) {
        console.error(`github-ci check reconciler failed: ${e instanceof Error ? e.message : String(e)}`);
      }
    }
  },
};
