// Tier 1 — Feature Coverage: M1 (github-ci, F1–F7)
// Opaque-box tests invoking real pkgs/github-ci/worker/src/index.ts fetch()
// against a real node:sqlite D1Gateway backend.

import "../harness/loader.mjs";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, it } from "node:test";
import { SqliteD1Gateway, hmacSha256Header } from "../harness/fakes.mjs";
import { importWorker, resolveM1Root } from "../harness/paths.mjs";

const M1_ROOT = resolveM1Root();
const WEBHOOK_SECRET = "e2e-webhook-secret-m1-test";
const ADMIN_TOKEN = "e2e-admin-token-m1-test";

async function loadM1() {
  return importWorker(join(M1_ROOT, "pkgs/github-ci/worker/src/index.ts"));
}

function makeEnv(gw) {
  return {
    GITHUB_WEBHOOK_SECRET: WEBHOOK_SECRET,
    TURSO_PLATFORM_URL: "d1gw://fleet-platform",
    TURSO_PLATFORM_TOKEN: "unused-d1gw",
    TURSO_QUEUE_URL: "d1gw://fleet-queue",
    TURSO_QUEUE_TOKEN: "unused-d1gw",
    ADMIN_TOKEN,
    VERSION: "e2e-m1-sha",
    D1GW: gw,
  };
}

async function sendWebhook(worker, env, { event, deliveryId, payload, secret = WEBHOOK_SECRET }) {
  const raw = JSON.stringify(payload);
  const req = new Request("https://github-ci.security.cab/webhook", {
    method: "POST",
    headers: {
      "content-type": "application/json",
      "x-github-event": event,
      "x-hub-signature-256": hmacSha256Header(secret, raw),
      ...(deliveryId ? { "x-github-delivery": deliveryId } : {}),
    },
    body: raw,
  });
  const res = await worker.default.fetch(req, env);
  const body = await res.json();
  return { status: res.status, body };
}

describe("Tier 1 / M1 github-ci features (F1–F7)", { skip: M1_ROOT ? false : "M1 worktree not found" }, () => {
  it("F1: GET /version and FLEET_REPOS includes developing-today/fleet", async () => {
    // Oracle: PROJECT.md F1 + IC contract GET /version returns deployed VERSION.
    const worker = await loadM1();
    const gw = new SqliteD1Gateway();
    try {
      const env = makeEnv(gw);
      const verRes = await worker.default.fetch(new Request("https://github-ci.security.cab/version"), env);
      assert.equal(verRes.status, 200);
      const verBody = await verRes.json();
      assert.equal(verBody.ok, true);
      assert.equal(verBody.service, "github-ci");
      assert.equal(verBody.version, "e2e-m1-sha");

      // Send a push event for developing-today/fleet — must be accepted as a fleet repo (200, not 202 ignored).
      const push = await sendWebhook(worker, env, {
        event: "push",
        deliveryId: "del-f1-fleet-push",
        payload: {
          ref: "refs/heads/main",
          before: "0".repeat(40),
          after: "1".repeat(40),
          repository: { full_name: "developing-today/fleet", default_branch: "main", pushed_at: "2026-12-26T04:00:00Z" },
        },
      });
      assert.equal(push.status, 200);
      assert.equal(push.body.ok, true);
      assert.equal(push.body.repo, "developing-today/fleet");
    } finally {
      gw.close();
    }
  });

  it("F2: handles create, delete, installation, and installation_repositories events + config.json lists them", async () => {
    // Oracle: PROJECT.md F2 — all four lifecycle events return 200 ok and appear in infra/github-backup/config.json.
    const cfg = JSON.parse(readFileSync(join(M1_ROOT, "infra/github-backup/config.json"), "utf8"));
    const events = cfg.app?.events ?? cfg.github_app?.events ?? [];
    for (const ev of ["create", "delete", "installation", "installation_repositories", "push", "pull_request"]) {
      assert.ok(events.includes(ev), `config.json must include webhook event ${ev}`);
    }

    const worker = await loadM1();
    const gw = new SqliteD1Gateway();
    try {
      const env = makeEnv(gw);
      const rCreate = await sendWebhook(worker, env, {
        event: "create",
        deliveryId: "del-f2-create",
        payload: {
          ref: "feat/new-branch",
          ref_type: "branch",
          repository: { full_name: "developing-today/code", pushed_at: "2026-12-26T04:01:00Z" },
        },
      });
      assert.equal(rCreate.status, 200);
      assert.equal(rCreate.body.ok, true);
      assert.equal(rCreate.body.ref, "refs/heads/feat/new-branch");

      const rDelete = await sendWebhook(worker, env, {
        event: "delete",
        deliveryId: "del-f2-delete",
        payload: {
          ref: "feat/new-branch",
          ref_type: "branch",
          repository: { full_name: "developing-today/code", pushed_at: "2026-12-26T04:02:00Z" },
        },
      });
      assert.equal(rDelete.status, 200);
      assert.equal(rDelete.body.ok, true);
      assert.equal(rDelete.body.event, "delete");

      const rInst = await sendWebhook(worker, env, {
        event: "installation",
        deliveryId: "del-f2-inst",
        payload: {
          action: "created",
          installation: { id: 4242, account: { login: "developing-today" }, repository_selection: "selected" },
          repositories: [{ full_name: "developing-today/code" }, { full_name: "developing-today/fleet" }],
        },
      });
      assert.equal(rInst.status, 200);
      assert.equal(rInst.body.ok, true);
      assert.deepEqual(rInst.body.enqueued.sort(), ["developing-today/code", "developing-today/fleet"]);

      const rInstRepo = await sendWebhook(worker, env, {
        event: "installation_repositories",
        deliveryId: "del-f2-inst-repos",
        payload: {
          action: "added",
          installation: { id: 4242 },
          repositories_added: [{ full_name: "developing-today/fleet" }],
          repositories_removed: [],
        },
      });
      assert.equal(rInstRepo.status, 200);
      assert.equal(rInstRepo.body.ok, true);
    } finally {
      gw.close();
    }
  });

  it("F3 & F4: delivery-ID idempotency and non-default branch tracking in github_mirror_refs", async () => {
    // Oracle: PROJECT.md F3 & F4 — pushing refs/heads/topic records it in github_mirror_refs and duplicate delivery is deduplicated.
    const worker = await loadM1();
    const gw = new SqliteD1Gateway();
    try {
      const env = makeEnv(gw);
      const first = await sendWebhook(worker, env, {
        event: "push",
        deliveryId: "del-f3-push-1",
        payload: {
          ref: "refs/heads/topic/e2e",
          before: "0".repeat(40),
          after: "a".repeat(40),
          repository: { full_name: "developing-today/code", default_branch: "main", pushed_at: "2026-12-26T04:05:00Z" },
        },
      });
      assert.equal(first.status, 200);
      assert.equal(first.body.ok, true);

      const refs = gw.queryAll(
        "fleet-queue",
        "SELECT repo, ref_name, oid, kind, deleted FROM github_mirror_refs WHERE repo = ? AND ref_name = ?",
        "developing-today/code",
        "refs/heads/topic/e2e",
      );
      assert.equal(refs.length, 1);
      assert.equal(refs[0].oid, "a".repeat(40));
      assert.equal(refs[0].kind, "head");
      assert.equal(refs[0].deleted, 0);

      const eventsBefore = gw.queryAll("fleet-queue", "SELECT COUNT(*) AS cnt FROM events")[0].cnt;
      const dup = await sendWebhook(worker, env, {
        event: "push",
        deliveryId: "del-f3-push-1",
        payload: {
          ref: "refs/heads/topic/e2e",
          before: "0".repeat(40),
          after: "b".repeat(40),
          repository: { full_name: "developing-today/code", default_branch: "main", pushed_at: "2026-12-26T04:06:00Z" },
        },
      });
      assert.equal(dup.status, 200);
      assert.equal(dup.body.duplicate, true);
      const eventsAfter = gw.queryAll("fleet-queue", "SELECT COUNT(*) AS cnt FROM events")[0].cnt;
      assert.equal(eventsAfter, eventsBefore);
    } finally {
      gw.close();
    }
  });

  it("F5: pull_request webhook persists extended metadata (head_repo, is_fork, merged_at, mergeable, provenance)", async () => {
    // Oracle: PROJECT.md F5 — github_mirror_pull_requests captures fork & merge metadata.
    const worker = await loadM1();
    const gw = new SqliteD1Gateway();
    try {
      const env = makeEnv(gw);
      const res = await sendWebhook(worker, env, {
        event: "pull_request",
        deliveryId: "del-f5-pr-1",
        payload: {
          action: "opened",
          repository: { full_name: "developing-today/code" },
          pull_request: {
            number: 777,
            title: "Forked feature PR",
            body: "Testing F5 metadata",
            state: "open",
            draft: false,
            merged: false,
            merged_at: null,
            mergeable: true,
            created_at: "2026-12-26T04:00:00Z",
            updated_at: "2026-12-26T04:05:00Z",
            user: { login: "external-contrib" },
            labels: [{ name: "enhancement" }],
            head: { ref: "feat/fork", sha: "c".repeat(40), repo: { full_name: "external-contrib/code" } },
            base: { ref: "main", sha: "d".repeat(40), repo: { full_name: "developing-today/code" } },
          },
        },
      });
      assert.equal(res.status, 200);
      assert.equal(res.body.ok, true);

      const rows = gw.queryAll(
        "fleet-queue",
        "SELECT number, head_repo, is_fork, mergeable, source_provenance FROM github_mirror_pull_requests WHERE repo = ? AND number = ?",
        "developing-today/code",
        777,
      );
      assert.equal(rows.length, 1);
      assert.equal(rows[0].head_repo, "external-contrib/code");
      assert.equal(rows[0].is_fork, 1);
      assert.equal(rows[0].mergeable, "true");
      assert.ok(String(rows[0].source_provenance).includes("webhook"));
    } finally {
      gw.close();
    }
  });

  it("F6: coalescing sync queue aggregates multiple pushes and exposes /admin/sync-queue + /admin/repair", async () => {
    // Oracle: PROJECT.md F6 — two pushes coalesce into 1 repo row with both dirty refs; admin endpoints require bearer token.
    const worker = await loadM1();
    const gw = new SqliteD1Gateway();
    try {
      const env = makeEnv(gw);
      await sendWebhook(worker, env, {
        event: "push",
        deliveryId: "del-f6-1",
        payload: {
          ref: "refs/heads/alpha",
          before: "0".repeat(40),
          after: "1".repeat(40),
          repository: { full_name: "developing-today/code", default_branch: "main", pushed_at: "2026-12-26T04:10:00Z" },
        },
      });
      await sendWebhook(worker, env, {
        event: "push",
        deliveryId: "del-f6-2",
        payload: {
          ref: "refs/heads/beta",
          before: "0".repeat(40),
          after: "2".repeat(40),
          repository: { full_name: "developing-today/code", default_branch: "main", pushed_at: "2026-12-26T04:11:00Z" },
        },
      });

      const listRes = await worker.default.fetch(
        new Request("https://github-ci.security.cab/admin/sync-queue", {
          headers: { authorization: `Bearer ${ADMIN_TOKEN}` },
        }),
        env,
      );
      assert.equal(listRes.status, 200);
      const listBody = await listRes.json();
      assert.equal(listBody.ok, true);
      const codeItem = listBody.items.find((i) => i.repo === "developing-today/code");
      assert.ok(codeItem, "sync queue should contain developing-today/code");
      const dirty = codeItem.dirty_refs ?? JSON.parse(codeItem.dirty_refs_json ?? "[]");
      assert.ok(dirty.includes("refs/heads/alpha"));
      assert.ok(dirty.includes("refs/heads/beta"));

      const repairRes = await worker.default.fetch(
        new Request("https://github-ci.security.cab/admin/repair", {
          method: "POST",
          headers: {
            authorization: `Bearer ${ADMIN_TOKEN}`,
            "content-type": "application/json",
          },
          body: JSON.stringify({ repos: ["developing-today/fleet"] }),
        }),
        env,
      );
      assert.equal(repairRes.status, 200);
      const repairBody = await repairRes.json();
      assert.equal(repairBody.ok, true);
    } finally {
      gw.close();
    }
  });

  it("F7: github_http.ts handles Retry-After backoff, rate limits, and ETag caching", async () => {
    // Oracle: PROJECT.md F7 — Retry-After parses seconds, computeRateLimitWaitMs honors remaining=0, EtagCache stores/returns ETags.
    const ghHttp = await importWorker(join(M1_ROOT, "pkgs/github-ci/worker/src/github_http.ts"));
    assert.equal(typeof ghHttp.parseRetryAfterMs, "function");
    assert.equal(typeof ghHttp.parseRateLimitInfo, "function");
    assert.equal(typeof ghHttp.computeRateLimitWaitMs, "function");
    assert.equal(typeof ghHttp.EtagCache, "function");

    assert.equal(ghHttp.parseRetryAfterMs("5", 1000), 5000);
    const cache = new ghHttp.EtagCache();
    const sampleUrl = "https://api.github.com/repos/developing-today/code/issues";
    cache.record(sampleUrl, '"etag-1"', [{ number: 1 }]);
    assert.equal(cache.getEntry(sampleUrl).etag, '"etag-1"');
    assert.equal(cache.conditionalHeaders(sampleUrl)["If-None-Match"], '"etag-1"');
    assert.deepEqual(cache.resolveNotModified(sampleUrl).value, [{ number: 1 }]);

    const backfillSrc = readFileSync(join(M1_ROOT, "pkgs/github-ci/worker/scripts/backfill.ts"), "utf8");
    assert.ok(backfillSrc.includes("github_http") || backfillSrc.includes("If-None-Match"), "backfill.ts must use ETag/rate-limit helper");
  });
});
