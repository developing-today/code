import { createExecutionContext, env, waitOnExecutionContext } from "cloudflare:test";
import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";
import { fetchMock } from "./fetch-mock";
import worker from "../src/index";
import { FLEET_REPOS } from "../src/policy";
import { buildPrRow, isMirrorMetaStale, MIRROR_DDL, resetMirrorSchemaMemoForTests } from "../src/mirror";
import { resetDdlMemoForTests } from "../src/turso";
import {
  DELIVERY_PROCESSING_LEASE_MS,
  claimDelivery,
  insertDeliveryProcessingStmt,
  isZeroSha,
  normalizeEventTimestamp,
  normalizeRef,
  refEventAccepts,
  refUpsertStmt,
} from "../src/refs";
import {
  DEFAULT_MAX_ATTEMPTS,
  computeBackoffSeconds,
  enqueueRehostSyncStmt,
  mergeDirtyRefs,
  nextSyncStateOnFailure,
} from "../src/sync_queue";
import {
  EtagCache,
  computeRateLimitWaitMs,
  parseBackfillArgs,
  parseRateLimitInfo,
  parseRetryAfterMs,
} from "../src/github_http";

const SECRET = "test-webhook-secret";
const ADMIN = "test-admin-token";
const QUEUE = "https://fleet-queue-dezren39.aws-us-east-1.turso.io";

async function sign(body: string, secret = SECRET): Promise<string> {
  const key = await crypto.subtle.importKey(
    "raw",
    new TextEncoder().encode(secret),
    { name: "HMAC", hash: "SHA-256" },
    false,
    ["sign"],
  );
  const sig = await crypto.subtle.sign("HMAC", key, new TextEncoder().encode(body));
  return "sha256=" + [...new Uint8Array(sig)].map((b) => b.toString(16).padStart(2, "0")).join("");
}

function tursoRows(rows: unknown[][] = [], extra?: Record<string, unknown>) {
  return JSON.stringify({
    results: [{ type: "success", response: { type: "execute", result: { rows, ...extra } } }, { type: "success" }],
  });
}

async function postWebhook(
  body: string,
  event: string,
  opts: { deliveryId?: string; extraEnv?: Record<string, unknown> } = {},
): Promise<Response> {
  const req = new Request("https://github-ci.test/", {
    method: "POST",
    headers: {
      "x-github-event": event,
      "x-hub-signature-256": await sign(body),
      ...(opts.deliveryId ? { "x-github-delivery": opts.deliveryId } : {}),
    },
    body,
  });
  const ctx = createExecutionContext();
  const workerEnv = { ...env, GITHUB_WEBHOOK_SECRET: SECRET, ...opts.extraEnv } as unknown as Parameters<
    typeof worker.fetch
  >[1];
  const res = await worker.fetch(req, workerEnv);
  await waitOnExecutionContext(ctx);
  return res;
}

beforeAll(() => {
  fetchMock.activate();
  fetchMock.disableNetConnect();
});

afterEach(() => {
  vi.restoreAllMocks();
  fetchMock.assertNoPendingInterceptors();
  resetDdlMemoForTests();
  resetMirrorSchemaMemoForTests();
});

describe("F1: FLEET_REPOS drift fix", () => {
  it("oracle: includes developing-today/fleet alongside existing fleet repos", () => {
    expect(FLEET_REPOS.has("developing-today/fleet")).toBe(true);
    expect(FLEET_REPOS.has("developing-today/code")).toBe(true);
    expect(FLEET_REPOS.has("unrelated-org/repo")).toBe(false);
  });
});

describe("F2: create, delete, installation, and installation_repositories handlers", () => {
  it("oracle: create branch records ref (deleted=0) in github_mirror_refs and enqueues sync", async () => {
    const seen: string[] = [];
    const queueMock = fetchMock.get(QUEUE);
    // claimDelivery (DDL + SELECT + INSERT) + ref+sync batch + watermark + event + finishDelivery
    for (let i = 0; i < 7; i++) {
      queueMock.intercept({ path: "/v2/pipeline", method: "POST" }).reply(200, (opts) => {
        seen.push(String(opts.body));
        return tursoRows();
      });
    }
    const payload = JSON.stringify({
      ref: "feat/live-sync",
      ref_type: "branch",
      repository: { full_name: "developing-today/fleet", pushed_at: 1766700000 },
    });
    const res = await postWebhook(payload, "create", { deliveryId: "del-create-1" });
    expect(res.status).toBe(200);
    expect(await res.json()).toMatchObject({
      ok: true,
      repo: "developing-today/fleet",
      event: "create",
      ref: "refs/heads/feat/live-sync",
      ref_type: "branch",
    });
    const all = seen.join("\n");
    expect(all).toContain("github_mirror_refs");
    expect(all).toContain("refs/heads/feat/live-sync");
    expect(all).toContain("github_rehost_sync_queue");
    expect(all).toContain("webhook:create");
  });

  it("oracle: delete branch records tombstone (deleted=1) in github_mirror_refs and enqueues sync", async () => {
    const seen: string[] = [];
    const queueMock = fetchMock.get(QUEUE);
    for (let i = 0; i < 7; i++) {
      queueMock.intercept({ path: "/v2/pipeline", method: "POST" }).reply(200, (opts) => {
        seen.push(String(opts.body));
        return tursoRows();
      });
    }
    const payload = JSON.stringify({
      ref: "feat/old-branch",
      ref_type: "branch",
      repository: { full_name: "developing-today/code" },
    });
    const res = await postWebhook(payload, "delete", { deliveryId: "del-delete-1" });
    expect(res.status).toBe(200);
    expect(await res.json()).toMatchObject({
      ok: true,
      repo: "developing-today/code",
      event: "delete",
      ref: "refs/heads/feat/old-branch",
    });
    const all = seen.join("\n");
    expect(all).toContain("github_mirror_refs");
    expect(all).toContain("COALESCE(excluded.oid, github_mirror_refs.oid)");
    expect(all).toContain("webhook:delete");
  });

  it("oracle: installation created enqueues sync for fleet repos only", async () => {
    const seen: string[] = [];
    const queueMock = fetchMock.get(QUEUE);
    // claimDelivery (DDL + SELECT + INSERT) + sync batch + watermark(code) + watermark(fleet) + event + finishDelivery
    for (let i = 0; i < 8; i++) {
      queueMock.intercept({ path: "/v2/pipeline", method: "POST" }).reply(200, (opts) => {
        seen.push(String(opts.body));
        return tursoRows();
      });
    }
    const payload = JSON.stringify({
      action: "created",
      installation: { id: 5562183, account: { login: "developing-today" }, repository_selection: "selected" },
      repositories: [
        { full_name: "developing-today/code" },
        { full_name: "developing-today/fleet" },
        { full_name: "other-org/not-fleet" },
      ],
    });
    const res = await postWebhook(payload, "installation", { deliveryId: "del-inst-1" });
    expect(res.status).toBe(200);
    const body = (await res.json()) as { enqueued: string[] };
    expect(body.enqueued).toEqual(["developing-today/code", "developing-today/fleet"]);
    const all = seen.join("\n");
    expect(all).toContain("github_rehost_sync_queue");
    expect(all).toContain("webhook:installation:created");
  });

  it("oracle: installation_repositories added enqueues added fleet repos and ignores removed/non-fleet", async () => {
    const seen: string[] = [];
    const queueMock = fetchMock.get(QUEUE);
    // claimDelivery (3) + sync batch (1) + watermark (1) + event (1) + finishDelivery (1)
    for (let i = 0; i < 7; i++) {
      queueMock.intercept({ path: "/v2/pipeline", method: "POST" }).reply(200, (opts) => {
        seen.push(String(opts.body));
        return tursoRows();
      });
    }
    const payload = JSON.stringify({
      action: "added",
      installation: { id: 5562183, account: { login: "developing-today" } },
      repositories_added: [{ full_name: "developing-today/fleet" }, { full_name: "other/repo" }],
      repositories_removed: [{ full_name: "developing-today/code" }],
    });
    const res = await postWebhook(payload, "installation_repositories", { deliveryId: "del-inst-repo-1" });
    expect(res.status).toBe(200);
    expect(await res.json()).toMatchObject({
      ok: true,
      event: "installation_repositories",
      action: "added",
      added: ["developing-today/fleet", "other/repo"],
      removed: ["developing-today/code"],
    });
    expect(seen.join("\n")).toContain("webhook:installation_repositories:added");
  });
});

describe("F3: delivery-ID idempotency and out-of-order safety", () => {
  it("oracle: duplicate X-GitHub-Delivery short-circuits with 200 { ok: true, duplicate: true } and zero writes", async () => {
    const seen: string[] = [];
    const queueMock = fetchMock.get(QUEUE);
    // DDL (1) + SELECT status returning 'processed' (1)
    queueMock.intercept({ path: "/v2/pipeline", method: "POST" }).reply(200, (opts) => {
      seen.push(String(opts.body));
      return tursoRows();
    });
    queueMock.intercept({ path: "/v2/pipeline", method: "POST" }).reply(200, (opts) => {
      seen.push(String(opts.body));
      return tursoRows([[{ type: "text", value: "processed" }]]);
    });
    const payload = JSON.stringify({
      ref: "refs/heads/main",
      after: "deadbeef",
      repository: { full_name: "developing-today/code" },
    });
    const res = await postWebhook(payload, "push", { deliveryId: "dup-delivery-1" });
    expect(res.status).toBe(200);
    expect(await res.json()).toEqual({ ok: true, duplicate: true, delivery_id: "dup-delivery-1" });
    const all = seen.join("\n");
    expect(all).not.toContain("agent_repo_snapshots");
    expect(all).not.toContain("github_mirror_refs");
    expect(all).not.toContain("INSERT INTO events");
  });

  it("oracle: property — refEventAccepts is monotonic (older event never beats newer timestamp across mixed ISO formats)", () => {
    const baseMs = Date.UTC(2026, 11, 25, 12, 0, 0);
    for (let i = 0; i < 200; i++) {
      const aMs = baseMs + ((i * 7919) % 100_000) * 1000;
      const bMs = baseMs + ((i * 6271) % 100_000) * 1000;
      const aIso = i % 2 === 0 ? new Date(aMs).toISOString() : new Date(aMs).toISOString().replace(/\.\d{3}Z$/, "Z");
      const bIso = i % 3 === 0 ? new Date(bMs).toISOString() : new Date(bMs).toISOString().replace(/\.\d{3}Z$/, "Z");
      expect(refEventAccepts(aIso, bIso)).toBe(aMs >= bMs);
    }
    expect(refEventAccepts("2026-12-25T12:00:00Z", null)).toBe(true);
  });

  it("oracle: normalizeEventTimestamp canonicalizes Unix seconds, ms, and ISO strings to millisecond UTC .sssZ", () => {
    expect(normalizeEventTimestamp(1766700000, "2026-01-01T00:00:00Z")).toBe(new Date(1766700000 * 1000).toISOString());
    expect(normalizeEventTimestamp(1766700000123, "2026-01-01T00:00:00Z")).toBe(new Date(1766700000123).toISOString());
    expect(normalizeEventTimestamp("2026-12-25T12:34:56.789Z", "2026-01-01T00:00:00Z")).toBe(
      "2026-12-25T12:34:56.789Z",
    );
    expect(normalizeEventTimestamp("2026-12-25T14:34:56.100+02:00", "2026-01-01T00:00:00Z")).toBe(
      "2026-12-25T12:34:56.100Z",
    );
    expect(normalizeEventTimestamp("not-a-date", "2026-12-25T12:00:00.500Z")).toBe("2026-12-25T12:00:00.500Z");
    expect(refEventAccepts("2026-12-25T12:00:00.100Z", "2026-12-25T12:00:00.999Z")).toBe(false);
    expect(refEventAccepts("2026-12-25T12:00:00Z", "2026-12-25T12:00:00.999Z")).toBe(false);
    expect(refEventAccepts("2026-12-25T12:00:00.999Z", "2026-12-25T12:00:00.100Z")).toBe(true);
  });
});

describe("F4: non-default branch ref tracking", () => {
  it("oracle: normalizeRef classifies branch, tag, pull, and push full refs accurately", () => {
    expect(normalizeRef("feat/x", "branch")).toEqual({ refName: "refs/heads/feat/x", kind: "head" });
    expect(normalizeRef("v1.2.3", "tag")).toEqual({ refName: "refs/tags/v1.2.3", kind: "tag" });
    expect(normalizeRef("refs/heads/feature/a")).toEqual({ refName: "refs/heads/feature/a", kind: "head" });
    expect(normalizeRef("refs/tags/release-1")).toEqual({ refName: "refs/tags/release-1", kind: "tag" });
    expect(normalizeRef("refs/pull/42/head")).toEqual({ refName: "refs/pull/42/head", kind: "pull" });
    expect(normalizeRef("")).toBeNull();
    expect(isZeroSha("0".repeat(40))).toBe(true);
    expect(isZeroSha("a".repeat(40))).toBe(false);
  });

  it("oracle: refUpsertStmt uses millisecond-precision chronological guard and preserves oid on delete tombstone", () => {
    const stmt = refUpsertStmt({
      repo: "developing-today/code",
      refName: "refs/heads/feat/branch",
      oid: null,
      kind: "head",
      deleted: true,
      lastEventAt: "2026-12-25T12:00:00.999Z",
      lastDeliveryId: "d-1",
      sourceProvenance: "webhook:delete",
    });
    expect(stmt.sql).toContain("INSERT INTO github_mirror_refs");
    expect(stmt.sql).toContain("WHEN excluded.deleted = 1 THEN COALESCE(excluded.oid, github_mirror_refs.oid)");
    expect(stmt.sql).toContain(
      "WHERE strftime('%Y-%m-%dT%H:%M:%fZ', excluded.last_event_at) >= strftime('%Y-%m-%dT%H:%M:%fZ', github_mirror_refs.last_event_at)",
    );
    expect(stmt.args?.[4]).toEqual({ type: "integer", value: "1" });
  });
});

describe("F5: extended PR metadata and staleness watermark", () => {
  it("oracle: buildPrRow distinguishes same-repo branch vs cross-repo fork vs deleted fork", () => {
    const sameRepo = buildPrRow(
      {
        pull_request: {
          number: 1,
          head: { sha: "s1", ref: "feat", repo: { full_name: "developing-today-forks/opencode", fork: true } },
          base: { ref: "main" },
          mergeable: true,
        },
      },
      "developing-today-forks/opencode",
      "h1",
    );
    expect(sameRepo.is_fork).toBe(0);
    expect(sameRepo.head_repo).toBe("developing-today-forks/opencode");
    expect(sameRepo.mergeable).toBe("true");
    expect(sameRepo.source_provenance).toBe("webhook:pull_request");

    const forkPr = buildPrRow(
      {
        pull_request: {
          number: 2,
          merged_at: "2026-12-25T10:00:00Z",
          head: { sha: "s2", ref: "patch", repo: { full_name: "external-user/code" } },
          base: { ref: "main" },
          mergeable: false,
        },
      },
      "developing-today/code",
      "h2",
      "backfill",
    );
    expect(forkPr.is_fork).toBe(1);
    expect(forkPr.head_repo).toBe("external-user/code");
    expect(forkPr.merged_at).toBe("2026-12-25T10:00:00Z");
    expect(forkPr.mergeable).toBe("false");
    expect(forkPr.source_provenance).toBe("backfill");

    const deletedFork = buildPrRow(
      {
        pull_request: {
          number: 3,
          head: { sha: "s3", ref: "gone", repo: null },
          base: { ref: "main" },
        },
      },
      "developing-today/code",
      "h3",
    );
    expect(deletedFork.is_fork).toBe(1);
    expect(deletedFork.head_repo).toBeNull();
  });

  it("oracle: isMirrorMetaStale matches IC-1 rule (missing/unparseable or age > stale_after_seconds)", () => {
    const now = Date.UTC(2026, 11, 25, 12, 0, 0);
    expect(isMirrorMetaStale({}, now)).toBe(true);
    expect(isMirrorMetaStale({ last_webhook_at: "bad-date", stale_after_seconds: 3600 }, now)).toBe(true);
    expect(
      isMirrorMetaStale({ last_webhook_at: new Date(now - 3599_000).toISOString(), stale_after_seconds: 3600 }, now),
    ).toBe(false);
    expect(
      isMirrorMetaStale({ last_webhook_at: new Date(now - 3601_000).toISOString(), stale_after_seconds: 3600 }, now),
    ).toBe(true);
    expect(
      isMirrorMetaStale(
        {
          last_webhook_at: new Date(now - 7200_000).toISOString(),
          last_sync_at: new Date(now - 60_000).toISOString(),
          stale_after_seconds: 3600,
        },
        now,
      ),
    ).toBe(false);
  });

  it("oracle: MIRROR_DDL contains all Epic #32234 tables", () => {
    const ddl = MIRROR_DDL.join("\n");
    expect(ddl).toContain("CREATE TABLE IF NOT EXISTS github_webhook_deliveries");
    expect(ddl).toContain("CREATE TABLE IF NOT EXISTS github_mirror_refs");
    expect(ddl).toContain("CREATE TABLE IF NOT EXISTS github_rehost_sync_queue");
    expect(ddl).toContain("head_repo TEXT");
    expect(ddl).toContain("stale_after_seconds INTEGER");
  });
});

describe("F6: coalescing sync queue, bounded backoff retry, DLQ, and admin endpoints", () => {
  it("oracle: property — computeBackoffSeconds is positive, monotonically non-decreasing, and bounded by maxSeconds", () => {
    let prev = 0;
    for (let attempt = 1; attempt <= 50; attempt++) {
      const wait = computeBackoffSeconds(attempt, 30, 3600);
      expect(wait).toBeGreaterThanOrEqual(prev);
      expect(wait).toBeGreaterThanOrEqual(30);
      expect(wait).toBeLessThanOrEqual(3600);
      prev = wait;
    }
    expect(computeBackoffSeconds(1, 30, 3600)).toBe(30);
    expect(computeBackoffSeconds(2, 30, 3600)).toBe(60);
    expect(computeBackoffSeconds(3, 30, 3600)).toBe(120);
    expect(computeBackoffSeconds(20, 30, 3600)).toBe(3600);
  });

  it("oracle: mergeDirtyRefs deduplicates, sorts, and collapses overflow/wildcard to ['*']", () => {
    expect(mergeDirtyRefs('["refs/heads/b","refs/heads/a"]', ["refs/heads/c", "refs/heads/a"])).toEqual([
      "refs/heads/a",
      "refs/heads/b",
      "refs/heads/c",
    ]);
    expect(mergeDirtyRefs('["refs/heads/a"]', ["*"])).toEqual(["*"]);
    expect(mergeDirtyRefs("not-json", ["refs/heads/a"])).toEqual(["*"]);
    const many = Array.from({ length: 205 }, (_, i) => `refs/heads/b-${i}`);
    expect(mergeDirtyRefs(null, many, 200)).toEqual(["*"]);
  });

  it("oracle: nextSyncStateOnFailure transitions retry -> dead_letter at maxAttempts", () => {
    const now = "2026-12-25T12:00:00Z";
    const t1 = nextSyncStateOnFailure({ attempts: 0, maxAttempts: DEFAULT_MAX_ATTEMPTS }, "boom 1", now, 30, 3600);
    expect(t1).toEqual({
      status: "retry",
      attempts: 1,
      nextRetryAt: "2026-12-25T12:00:30Z",
      lastError: "boom 1",
    });
    const dead = nextSyncStateOnFailure({ attempts: 4, maxAttempts: DEFAULT_MAX_ATTEMPTS }, "boom 5", now, 30, 3600);
    expect(dead).toEqual({
      status: "dead_letter",
      attempts: 5,
      nextRetryAt: null,
      lastError: "boom 5",
    });
  });

  it("oracle: enqueueRehostSyncStmt coalesces generation_seq and merges dirty refs", () => {
    const stmt = enqueueRehostSyncStmt({
      repo: "developing-today/code",
      dirtyRefs: ["refs/heads/feat", "refs/heads/feat"],
      sourceProvenance: "webhook:push",
    });
    expect(stmt.sql).toContain("generation_seq = github_rehost_sync_queue.generation_seq + 1");
    expect(stmt.sql).toContain("json_each");
    expect(stmt.args?.[1]).toEqual({ type: "text", value: '["refs/heads/feat"]' });
  });

  it("oracle: admin endpoints fail closed without ADMIN_TOKEN and reject wrong bearer token", async () => {
    const reqNoEnv = new Request("https://github-ci.test/admin/sync-queue", { method: "GET" });
    const res503 = await worker.fetch(reqNoEnv, { ...env, ADMIN_TOKEN: "" } as unknown as Parameters<
      typeof worker.fetch
    >[1]);
    expect(res503.status).toBe(503);

    const reqBad = new Request("https://github-ci.test/admin/repair", {
      method: "POST",
      headers: { Authorization: "Bearer wrong" },
    });
    const res401 = await worker.fetch(reqBad, { ...env, ADMIN_TOKEN: ADMIN } as unknown as Parameters<
      typeof worker.fetch
    >[1]);
    expect(res401.status).toBe(401);
  });

  it("oracle: POST /admin/repair rejects unknown repos (400) and enqueues valid fleet repos (200)", async () => {
    const reqBadRepo = new Request("https://github-ci.test/admin/repair", {
      method: "POST",
      headers: { Authorization: `Bearer ${ADMIN}`, "content-type": "application/json" },
      body: JSON.stringify({ repos: ["evil/repo"] }),
    });
    const res400 = await worker.fetch(reqBadRepo, { ...env, ADMIN_TOKEN: ADMIN } as unknown as Parameters<
      typeof worker.fetch
    >[1]);
    expect(res400.status).toBe(400);

    const queueMock = fetchMock.get(QUEUE);
    let captured = "";
    queueMock.intercept({ path: "/v2/pipeline", method: "POST" }).reply(200, (opts) => {
      captured = String(opts.body);
      return tursoRows();
    });
    const reqOk = new Request("https://github-ci.test/admin/repair", {
      method: "POST",
      headers: { Authorization: `Bearer ${ADMIN}`, "content-type": "application/json" },
      body: JSON.stringify({ repos: ["developing-today/fleet"] }),
    });
    const res200 = await worker.fetch(reqOk, { ...env, ADMIN_TOKEN: ADMIN } as unknown as Parameters<
      typeof worker.fetch
    >[1]);
    expect(res200.status).toBe(200);
    expect(await res200.json()).toEqual({ ok: true, enqueued: ["developing-today/fleet"] });
    expect(captured).toContain("github_rehost_sync_queue");
    expect(captured).toContain("repair:admin");
  });
});

describe("F7: backfill rate-limit headers, ETag cache, and strict CLI args (#3352)", () => {
  it("oracle: parseRetryAfterMs supports delta-seconds and HTTP-date", () => {
    const now = Date.UTC(2026, 11, 25, 12, 0, 0);
    expect(parseRetryAfterMs("45", now)).toBe(45_000);
    expect(parseRetryAfterMs(new Date(now + 12_000).toUTCString(), now)).toBe(12_000);
    expect(parseRetryAfterMs(new Date(now - 5_000).toUTCString(), now)).toBe(0);
    expect(parseRetryAfterMs("garbage", now)).toBeNull();
    expect(parseRetryAfterMs(null, now)).toBeNull();
  });

  it("oracle: computeRateLimitWaitMs honors Retry-After and X-RateLimit-Remaining/Reset", () => {
    const now = Date.UTC(2026, 11, 25, 12, 0, 0);
    const resetSec = Math.floor((now + 30_000) / 1000);

    const h429 = new Headers({ "retry-after": "15" });
    expect(computeRateLimitWaitMs(429, h429, now, 120_000)).toBe(15_000);

    const h403Rate = new Headers({ "x-ratelimit-remaining": "0", "x-ratelimit-reset": String(resetSec) });
    expect(parseRateLimitInfo(h403Rate, now).remaining).toBe(0);
    expect(computeRateLimitWaitMs(403, h403Rate, now, 120_000)).toBe(31_000);

    const h403Perm = new Headers({ "x-ratelimit-remaining": "4000" });
    expect(computeRateLimitWaitMs(403, h403Perm, now, 120_000)).toBeNull();

    // Proactive pause on 200 when remaining == 0, clamped to maxWaitMs
    const h200Zero = new Headers({ "x-ratelimit-remaining": "0", "x-ratelimit-reset": String(resetSec + 500) });
    expect(computeRateLimitWaitMs(200, h200Zero, now, 60_000)).toBe(60_000);

    // Non-exhausted 200 never waits
    expect(computeRateLimitWaitMs(200, new Headers({ "x-ratelimit-remaining": "10" }), now, 60_000)).toBeNull();
  });

  it("oracle: EtagCache emits If-None-Match and returns cached items + linkNext on 304", () => {
    const cache = new EtagCache();
    const url = "https://api.github.com/repos/developing-today/code/pulls?per_page=100";
    expect(cache.conditionalHeaders(url)).toEqual({});
    cache.record(url, 'W/"abc123"', [{ number: 1 }], "https://api.github.com/next");
    expect(cache.conditionalHeaders(url)).toEqual({ "If-None-Match": 'W/"abc123"' });
    expect(cache.resolveNotModified(url)).toEqual({
      etag: 'W/"abc123"',
      value: [{ number: 1 }],
      linkNext: "https://api.github.com/next",
    });

    const restored = new EtagCache();
    restored.loadJSON(cache.toJSON());
    expect(restored.resolveNotModified(url)).toEqual({
      etag: 'W/"abc123"',
      value: [{ number: 1 }],
      linkNext: "https://api.github.com/next",
    });
  });

  it("oracle: parseBackfillArgs strictly rejects unknown flags, invalid numbers, and bad slugs (#3352)", () => {
    expect(parseBackfillArgs([])).toEqual({
      ok: true,
      options: {
        help: false,
        maxPointerRepairs: 400,
        maxRateLimitWaitMs: 120_000,
        etagCachePath: null,
        repos: [],
      },
    });
    expect(
      parseBackfillArgs([
        "--max-pointer-repairs=50",
        "--max-rate-limit-wait-ms=5000",
        "--etag-cache=/tmp/etag.json",
        "developing-today/fleet",
      ]),
    ).toEqual({
      ok: true,
      options: {
        help: false,
        maxPointerRepairs: 50,
        maxRateLimitWaitMs: 5000,
        etagCachePath: "/tmp/etag.json",
        repos: ["developing-today/fleet"],
      },
    });
    expect(parseBackfillArgs(["--bogus"]).ok).toBe(false);
    expect(parseBackfillArgs(["--max-pointer-repairs=-1"]).ok).toBe(false);
    expect(parseBackfillArgs(["--etag-cache="]).ok).toBe(false);
    expect(parseBackfillArgs(["not-a-repo"]).ok).toBe(false);
    expect(parseBackfillArgs(["../repo"]).ok).toBe(false);
    expect(parseBackfillArgs(["./."]).ok).toBe(false);
    expect(parseBackfillArgs(["../.."]).ok).toBe(false);
    expect(parseBackfillArgs(["owner/a..b"]).ok).toBe(false);
  });
});

describe("Epic #32234 M1 remediation regression suite", () => {
  it("oracle: parseRetryAfterMs rejects signed/float numeric strings before Date.parse()", () => {
    const now = Date.UTC(2026, 11, 26, 12, 0, 0);
    for (const bad of ["-5", "-1", "-100", "1.5", "+10", "0.5", "-0"]) {
      expect(parseRetryAfterMs(bad, now), bad).toBeNull();
    }
    // 429 with Retry-After: -5 falls back to 60_000 ms (not 0 ms)
    expect(computeRateLimitWaitMs(429, new Headers({ "retry-after": "-5" }), now, 120_000)).toBe(60_000);
    // Permanent 403 with Retry-After: -5 is NOT misclassified as retryable
    expect(computeRateLimitWaitMs(403, new Headers({ "retry-after": "-5" }), now, 120_000)).toBeNull();
  });

  it("oracle: enqueueRehostSyncStmt guards json_each with json_valid and json_type='array'", () => {
    const stmt = enqueueRehostSyncStmt({
      repo: "developing-today/code",
      dirtyRefs: ["refs/heads/main"],
      sourceProvenance: "webhook:push",
    });
    expect(stmt.sql).toContain("NOT json_valid(github_rehost_sync_queue.dirty_refs_json)");
    expect(stmt.sql).toContain("json_type(github_rehost_sync_queue.dirty_refs_json) != 'array'");
    expect(stmt.sql).toContain("THEN '[\"*\"]'");
  });

  it("oracle: buildPrRow fails closed (is_fork=1) when head.repo is omitted or lacks full_name", () => {
    const cases: Array<{ label: string; head: Record<string, unknown> }> = [
      { label: "omitted head.repo", head: { sha: "s1", ref: "feat" } },
      { label: "head.repo null", head: { sha: "s2", ref: "feat", repo: null } },
      { label: "head.repo empty obj", head: { sha: "s3", ref: "feat", repo: {} } },
      { label: "head.repo blank full_name", head: { sha: "s4", ref: "feat", repo: { full_name: "   " } } },
      { label: "head.repo fork:true no name", head: { sha: "s5", ref: "feat", repo: { fork: true } } },
    ];
    for (const tc of cases) {
      const row = buildPrRow(
        { pull_request: { number: 99, head: tc.head, base: { ref: "main" } } },
        "developing-today/code",
        "h",
      );
      expect(row.is_fork, tc.label).toBe(1);
    }
    const sameCase = buildPrRow(
      {
        pull_request: {
          number: 100,
          head: { sha: "s6", ref: "feat", repo: { full_name: "Developing-Today/Code" } },
          base: { ref: "main" },
        },
      },
      "developing-today/code",
      "h",
    );
    expect(sameCase.is_fork).toBe(0);
  });

  it("oracle: claimDelivery reclaims expired 'processing' leases (>5 min) and blocks fresh ones", async () => {
    const rec = {
      deliveryId: "lease-test-1",
      event: "push",
      repo: "developing-today/code",
      action: null,
      receivedAt: "2026-12-26T12:10:00.000Z",
      payloadHash: "abc",
    };
    const stmt = insertDeliveryProcessingStmt(rec);
    expect(stmt.sql).toContain("github_webhook_deliveries.status = 'processing'");
    expect(stmt.sql).toContain("'+5 minutes'");
    expect(DELIVERY_PROCESSING_LEASE_MS).toBe(300_000);

    // Fresh processing row (< 5 min old) -> duplicate: true
    const queueMock = fetchMock.get(QUEUE);
    queueMock.intercept({ path: "/v2/pipeline", method: "POST" }).reply(200, () => tursoRows());
    queueMock.intercept({ path: "/v2/pipeline", method: "POST" }).reply(200, () =>
      tursoRows([
        [
          { type: "text", value: "processing" },
          { type: "text", value: "2026-12-26T12:08:00.000Z" },
        ],
      ]),
    );
    const workerEnv = { ...env } as unknown as Parameters<typeof claimDelivery>[0];
    const fresh = await claimDelivery(workerEnv, rec);
    expect(fresh).toEqual({ duplicate: true, priorStatus: "processing" });

    // Stale processing row (>= 5 min old) -> falls through to conditional UPSERT and reclaims
    queueMock.intercept({ path: "/v2/pipeline", method: "POST" }).reply(200, () => tursoRows());
    queueMock.intercept({ path: "/v2/pipeline", method: "POST" }).reply(200, () =>
      tursoRows([
        [
          { type: "text", value: "processing" },
          { type: "text", value: "2026-12-26T12:04:00.000Z" },
        ],
      ]),
    );
    queueMock
      .intercept({ path: "/v2/pipeline", method: "POST" })
      .reply(200, () => tursoRows([], { affected_row_count: 1 }));
    const stale = await claimDelivery(workerEnv, rec);
    expect(stale).toEqual({ duplicate: false, priorStatus: "processing" });

    // Losing race on UPSERT (affected_row_count: 0) -> duplicate: true
    queueMock.intercept({ path: "/v2/pipeline", method: "POST" }).reply(200, () => tursoRows());
    queueMock.intercept({ path: "/v2/pipeline", method: "POST" }).reply(200, () =>
      tursoRows([
        [
          { type: "text", value: "processing" },
          { type: "text", value: "2026-12-26T12:00:00.000Z" },
        ],
      ]),
    );
    queueMock
      .intercept({ path: "/v2/pipeline", method: "POST" })
      .reply(200, () => tursoRows([], { affected_row_count: 0 }));
    const lost = await claimDelivery(workerEnv, rec);
    expect(lost).toEqual({ duplicate: true, priorStatus: "processing" });
  });

  it("oracle: computeBackoffSeconds returns safeMax on Infinity/NaN and honors maxSeconds < baseSeconds", () => {
    expect(computeBackoffSeconds(Infinity, 30, 3600)).toBe(3600);
    expect(computeBackoffSeconds(NaN, 30, 3600)).toBe(3600);
    expect(computeBackoffSeconds(-Infinity, 30, 3600)).toBe(3600);
    expect(computeBackoffSeconds(1, 60, 15)).toBe(15);
    expect(computeBackoffSeconds(3, 60, 15)).toBe(15);
  });

  it("oracle: parseRetryAfterMs accepts only unsigned integer seconds or strict RFC 9110 HTTP-dates", () => {
    const now = Date.UTC(2026, 11, 26, 12, 0, 0);
    for (const bad of [".5", "1.", "1 2", "2026-12-26T12:01:00Z", "1e5", "0x10", "123abc", "1_0", "  ", ""]) {
      expect(parseRetryAfterMs(bad, now), JSON.stringify(bad)).toBeNull();
    }
    expect(computeRateLimitWaitMs(429, new Headers({ "retry-after": ".5" }), now, 120_000)).toBe(60_000);
    expect(computeRateLimitWaitMs(429, new Headers({ "retry-after": "1." }), now, 120_000)).toBe(60_000);
    expect(computeRateLimitWaitMs(429, new Headers({ "retry-after": "1 2" }), now, 120_000)).toBe(60_000);
    // Strict RFC 9110 IMF-fixdate, RFC 850, and asctime formats
    expect(parseRetryAfterMs("Sat, 26 Dec 2026 12:01:30 GMT", now)).toBe(90_000);
    expect(parseRetryAfterMs("Saturday, 26-Dec-26 12:01:30 GMT", now)).toBe(90_000);
    expect(parseRetryAfterMs("Sat Dec 26 12:01:30 2026", now)).toBe(90_000);
    expect(parseRetryAfterMs("Sat Dec  5 12:00:00 2026", Date.UTC(2026, 11, 5, 11, 59, 0))).toBe(60_000);
  });

  it('oracle: enqueueRehostSyncStmt collapses dirty_refs_json containing non-string elements to ["*"]', () => {
    const stmt = enqueueRehostSyncStmt({
      repo: "developing-today/code",
      dirtyRefs: ["refs/heads/main"],
      sourceProvenance: "webhook:push",
    });
    expect(stmt.sql).toContain("SELECT 1 FROM json_each(github_rehost_sync_queue.dirty_refs_json)");
    expect(stmt.sql).toContain("WHERE type != 'text'");
  });

  it("oracle: refUpsertStmt and claimDelivery recover from malformed existing timestamps", async () => {
    const refStmt = refUpsertStmt({
      repo: "developing-today/code",
      refName: "refs/heads/main",
      oid: "aaa",
      kind: "head",
      deleted: false,
      lastEventAt: "2026-12-26T12:00:00.000Z",
      lastDeliveryId: "d-mal",
      sourceProvenance: "webhook:push",
    });
    expect(refStmt.sql).toContain("strftime('%Y-%m-%dT%H:%M:%fZ', github_mirror_refs.last_event_at) IS NULL");
    expect(refStmt.sql).toContain("strftime('%Y-%m-%dT%H:%M:%fZ', excluded.last_event_at) IS NOT NULL");

    const delStmt = insertDeliveryProcessingStmt({
      deliveryId: "mal-ts-1",
      event: "push",
      repo: "developing-today/code",
      action: null,
      receivedAt: "2026-12-26T12:10:00.000Z",
      payloadHash: "h2",
    });
    expect(delStmt.sql).toContain("strftime('%Y-%m-%dT%H:%M:%fZ', github_webhook_deliveries.received_at) IS NULL");
    expect(delStmt.sql).toContain("strftime('%Y-%m-%dT%H:%M:%fZ', excluded.received_at) IS NOT NULL");

    const queueMock = fetchMock.get(QUEUE);
    queueMock.intercept({ path: "/v2/pipeline", method: "POST" }).reply(200, () => tursoRows());
    queueMock.intercept({ path: "/v2/pipeline", method: "POST" }).reply(200, () =>
      tursoRows([
        [
          { type: "text", value: "processing" },
          { type: "text", value: "bad-ts" },
        ],
      ]),
    );
    queueMock
      .intercept({ path: "/v2/pipeline", method: "POST" })
      .reply(200, () => tursoRows([], { affected_row_count: 1 }));
    const workerEnv = { ...env } as unknown as Parameters<typeof claimDelivery>[0];
    const reclaimed = await claimDelivery(workerEnv, {
      deliveryId: "mal-ts-1",
      event: "push",
      repo: "developing-today/code",
      action: null,
      receivedAt: "2026-12-26T12:10:00.000Z",
      payloadHash: "h2",
    });
    expect(reclaimed).toEqual({ duplicate: false, priorStatus: "processing" });
  });
});
