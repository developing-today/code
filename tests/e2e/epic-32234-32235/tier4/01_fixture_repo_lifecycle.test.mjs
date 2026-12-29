// Tier 4 / Scenario 1 — Full Fixture Git Repo Lifecycle (#32234 F17)
// Branch CRUD -> PR open/sync/close -> duplicate & out-of-order events -> missed event repair
// -> unauthorized git-receive-pack 403 -> simulated GitHub outage census via real git ls-remote & /api/v1/*.
// Oracle: PROJECT.md F17 & IC-1 invariants.

import "../harness/loader.mjs";
import assert from "node:assert/strict";
import { join } from "node:path";
import { describe, it } from "node:test";
import { FakeR2Bucket, SqliteD1Gateway, hmacSha256Header } from "../harness/fakes.mjs";
import { createFixtureBareRepo, publishFixtureRepoToR2, runGitAsync, startWorkerHttpServer } from "../harness/git_fixture.mjs";
import { importWorker, resolveM1Root, resolveM3Root } from "../harness/paths.mjs";

const M1_ROOT = resolveM1Root();
const M3_ROOT = resolveM3Root();
const SECRET = "e2e-t4-s1-secret";
const ADMIN = "e2e-t4-s1-admin";
const REPO = "developing-today/code";

describe("Tier 4 / S1: Full fixture git repo lifecycle", {
  skip: M1_ROOT && M3_ROOT ? false : `Missing worktree(s): M1=${Boolean(M1_ROOT)} M3=${Boolean(M3_ROOT)}`,
}, () => {
  it("runs branch CRUD, PR open/sync/close, duplicate/OOO, repair backfill, push 403, and outage census", async () => {
    const m1 = await importWorker(join(M1_ROOT, "pkgs/github-ci/worker/src/index.ts"));
    const m3 = await importWorker(join(M3_ROOT, "infra/github-backup/rehost/worker/src/index.js"));
    const gw = new SqliteD1Gateway();
    const r2 = new FakeR2Bucket();
    const fixture = createFixtureBareRepo("developing-today", "code");
    const envM1 = {
      GITHUB_WEBHOOK_SECRET: SECRET,
      TURSO_PLATFORM_URL: "d1gw://fleet-platform",
      TURSO_PLATFORM_TOKEN: "unused",
      TURSO_QUEUE_URL: "d1gw://fleet-queue",
      TURSO_QUEUE_TOKEN: "unused",
      ADMIN_TOKEN: ADMIN,
      D1GW: gw,
    };

    const webhook = async (event, id, payload) => {
      const raw = JSON.stringify(payload);
      const res = await m1.default.fetch(
        new Request("https://github-ci.security.cab/webhook", {
          method: "POST",
          headers: {
            "content-type": "application/json",
            "x-github-event": event,
            "x-github-delivery": id,
            "x-hub-signature-256": hmacSha256Header(SECRET, raw),
          },
          body: raw,
        }),
        envM1,
      );
      assert.equal(res.status, 200);
      return res.json();
    };

    try {
      // Branch create -> push -> duplicate push -> stale OOO push -> delete
      await webhook("create", "s1-c1", {
        ref: "feat/lifecycle",
        ref_type: "branch",
        repository: { full_name: REPO, pushed_at: "2026-12-26T01:00:00Z" },
      });
      await webhook("push", "s1-p1", {
        ref: "refs/heads/feat/lifecycle",
        before: "0".repeat(40),
        after: "a".repeat(40),
        head_commit: { timestamp: "2026-12-26T01:05:00Z" },
        repository: { full_name: REPO, default_branch: "main", pushed_at: "2026-12-26T01:05:00Z" },
      });
      const dup = await webhook("push", "s1-p1", {
        ref: "refs/heads/feat/lifecycle",
        before: "0".repeat(40),
        after: "b".repeat(40),
        repository: { full_name: REPO, default_branch: "main", pushed_at: "2026-12-26T01:06:00Z" },
      });
      assert.equal(dup.duplicate, true);
      await webhook("push", "s1-p-stale", {
        ref: "refs/heads/feat/lifecycle",
        before: "0".repeat(40),
        after: "1".repeat(40),
        head_commit: { timestamp: "2026-12-26T00:30:00Z" },
        repository: { full_name: REPO, default_branch: "main", pushed_at: "2026-12-26T00:30:00Z" },
      });
      const beforeDel = gw.queryAll("fleet-queue", "SELECT oid, deleted FROM github_mirror_refs WHERE repo = ? AND ref_name = ?", REPO, "refs/heads/feat/lifecycle");
      assert.equal(beforeDel[0].oid, "a".repeat(40));
      assert.equal(beforeDel[0].deleted, 0);

      // PR open -> synchronize -> closed
      for (const [id, action, sha, state, merged, mergedAt] of [
        ["s1-pr1", "opened", "a".repeat(40), "open", false, null],
        ["s1-pr2", "synchronize", "c".repeat(40), "open", false, null],
        ["s1-pr3", "closed", "c".repeat(40), "closed", true, "2026-12-26T01:20:00Z"],
      ]) {
        await webhook("pull_request", id, {
          action,
          repository: { full_name: REPO },
          pull_request: {
            number: 500,
            title: "Lifecycle PR",
            state,
            draft: false,
            merged,
            merged_at: mergedAt,
            created_at: "2026-12-26T01:06:00Z",
            updated_at: action === "closed" ? "2026-12-26T01:20:00Z" : action === "synchronize" ? "2026-12-26T01:10:00Z" : "2026-12-26T01:06:00Z",
            user: { login: "e2e-bot" },
            labels: [],
            head: { ref: "feat/lifecycle", sha, repo: { full_name: REPO } },
            base: { ref: "main", sha: "0".repeat(40), repo: { full_name: REPO } },
          },
        });
      }
      const prRow = gw.queryAll("fleet-queue", "SELECT state, merged_at, head_sha FROM github_mirror_pull_requests WHERE repo = ? AND number = 500", REPO)[0];
      assert.equal(prRow.state, "closed");
      assert.equal(prRow.merged_at, "2026-12-26T01:20:00Z");

      // Delete branch after merge
      await webhook("delete", "s1-d1", {
        ref: "feat/lifecycle",
        ref_type: "branch",
        repository: { full_name: REPO, pushed_at: "2026-12-26T01:25:00Z" },
      });
      const afterDel = gw.queryAll("fleet-queue", "SELECT deleted FROM github_mirror_refs WHERE repo = ? AND ref_name = ?", REPO, "refs/heads/feat/lifecycle");
      assert.equal(afterDel[0].deleted, 1);

      // Missed-event repair backfill trigger via /admin/repair
      const rep = await m1.default.fetch(
        new Request("https://github-ci.security.cab/admin/repair", {
          method: "POST",
          headers: { authorization: `Bearer ${ADMIN}`, "content-type": "application/json" },
          body: JSON.stringify({ repos: [REPO] }),
        }),
        envM1,
      );
      assert.equal(rep.status, 200);

      // Outage census + unauthorized push refusal against real fleet-git-rehost
      await publishFixtureRepoToR2(r2, "developing-today", "code", fixture, {
        generated_at: "2026-12-20T00:00:00Z", // stale
        tombstones: [{ ref: "refs/heads/feat/lifecycle", deleted_at: "2026-12-26T01:25:00Z", last_oid: "c".repeat(40) }],
      });
      const srv = await startWorkerHttpServer(m3.default.fetch, { REHOST: r2 });
      try {
        const status = await (await fetch(`${srv.baseUrl}/api/v1/${REPO}/status`)).json();
        assert.equal(status.stale, true);
        assert.equal(status.read_only, true);
        assert.equal(status.tombstones_count, 1);

        const pushRefusal = await fetch(`${srv.baseUrl}/${REPO}/info/refs?service=git-receive-pack`);
        assert.equal(pushRefusal.status, 403);

        const census = await runGitAsync(fixture.dir, ["ls-remote", `${srv.baseUrl}/${REPO}`]);
        assert.ok(census.includes("refs/heads/main"));
      } finally {
        await srv.close();
      }
    } finally {
      fixture.cleanup();
      gw.close();
    }
  });
});
