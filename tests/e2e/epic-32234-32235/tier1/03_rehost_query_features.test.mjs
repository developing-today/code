// Tier 1 — Feature Coverage: M3 (fleet-git-rehost query API & smart-HTTP, F13–F15)
// Invokes real infra/github-backup/rehost/worker/src/index.js fetch() over
// FakeR2Bucket AND real loopback HTTP with genuine `git ls-remote`!

import assert from "node:assert/strict";
import { existsSync } from "node:fs";
import { join } from "node:path";
import { describe, it } from "node:test";
import { FakeR2Bucket } from "../harness/fakes.mjs";
import {
  createFixtureBareRepo,
  publishFixtureRepoToR2,
  runGitAsync,
  startWorkerHttpServer,
} from "../harness/git_fixture.mjs";
import { importWorker, resolveM3Root } from "../harness/paths.mjs";

const M3_ROOT = resolveM3Root();

async function loadM3() {
  return importWorker(join(M3_ROOT, "infra/github-backup/rehost/worker/src/index.js"));
}

describe("Tier 1 / M3 fleet-git-rehost features (F13–F15)", { skip: M3_ROOT ? false : "M3 worktree not found" }, () => {
  it("F14: /version, /api/v1/repos, /status, /refs, /pulls, and /pulls/<N> follow IC-1", async () => {
    // Oracle: PROJECT.md IC-1 JSON shapes, cache-control: public, max-age=15, read_only: true.
    const worker = await loadM3();
    const r2 = new FakeR2Bucket();
    const fixture = createFixtureBareRepo("developing-today", "code");
    try {
      await publishFixtureRepoToR2(r2, "developing-today", "code", fixture, {
        pulls: [
          {
            number: 10,
            title: "Sync PR",
            state: "open",
            draft: false,
            merged: false,
            merged_at: null,
            head_ref: "refs/heads/feat/sync",
            head_sha: fixture.featOid,
            head_repo: "developing-today/code",
            is_fork: false,
            base_ref: "refs/heads/main",
            labels: ["enhancement"],
            author: "agent-1",
            html_url: "https://github.com/developing-today/code/pull/10",
            gh_updated_at: "2026-12-26T04:00:00Z",
          },
        ],
      });
      const env = { REHOST: r2, VERSION: "e2e-m3-sha" };

      const verRes = await worker.default.fetch(new Request("https://git.security.cab/version"), env);
      assert.equal(verRes.status, 200);
      assert.equal((await verRes.json()).version, "e2e-m3-sha");

      const reposRes = await worker.default.fetch(new Request("https://git.security.cab/api/v1/repos"), env);
      assert.equal(reposRes.status, 200);
      assert.equal(reposRes.headers.get("cache-control"), "public, max-age=15");
      const reposBody = await reposRes.json();
      assert.equal(reposBody.ok, true);
      assert.equal(reposBody.service, "fleet-git-rehost");
      const entry = reposBody.repos.find((r) => r.repo === "developing-today/code");
      assert.ok(entry);
      assert.equal(entry.read_only, true);
      assert.equal(entry.stale, false);

      const statusRes = await worker.default.fetch(
        new Request("https://git.security.cab/api/v1/developing-today/code/status"),
        env,
      );
      assert.equal(statusRes.status, 200);
      const statusBody = await statusRes.json();
      assert.equal(statusBody.ok, true);
      assert.equal(statusBody.repo, "developing-today/code");
      assert.equal(statusBody.head, fixture.mainOid);
      assert.equal(statusBody.read_only, true);
      assert.equal(statusBody.pull_refs_count, 1);

      const refsRes = await worker.default.fetch(
        new Request("https://git.security.cab/api/v1/developing-today/code/refs?prefix=refs/heads/&limit=10"),
        env,
      );
      assert.equal(refsRes.status, 200);
      const refsBody = await refsRes.json();
      assert.equal(refsBody.ok, true);
      assert.deepEqual(
        refsBody.refs.map((r) => r.name),
        ["refs/heads/feat/sync", "refs/heads/main"],
      );

      const pullsRes = await worker.default.fetch(
        new Request("https://git.security.cab/api/v1/developing-today/code/pulls?state=open&limit=10"),
        env,
      );
      assert.equal(pullsRes.status, 200);
      const pullsBody = await pullsRes.json();
      assert.equal(pullsBody.ok, true);
      assert.equal(pullsBody.source, "pulls_manifest");
      assert.equal(pullsBody.pulls.length, 1);
      assert.equal(pullsBody.pulls[0].number, 10);

      const prRes = await worker.default.fetch(
        new Request("https://git.security.cab/api/v1/developing-today/code/pulls/10"),
        env,
      );
      assert.equal(prRes.status, 200);
      const prBody = await prRes.json();
      assert.equal(prBody.ok, true);
      assert.equal(prBody.number, 10);
      assert.equal(prBody.stale, false);
    } finally {
      fixture.cleanup();
    }
  });

  it("F13: real git ls-remote and smart-HTTP upload-pack serve heads, tags, and eligible PR refs; receive-pack is 403", async () => {
    // Oracle: real git CLI matches fixture OIDs; git-receive-pack returns 403 read-only.
    const worker = await loadM3();
    const r2 = new FakeR2Bucket();
    const fixture = createFixtureBareRepo("developing-today", "code");
    await publishFixtureRepoToR2(r2, "developing-today", "code", fixture);
    const srv = await startWorkerHttpServer(worker.default.fetch, { REHOST: r2 });
    try {
      const remoteUrl = `${srv.baseUrl}/developing-today/code`;
      const lsOut = await runGitAsync(fixture.dir, ["ls-remote", remoteUrl]);
      assert.ok(lsOut.includes(`${fixture.mainOid}\trefs/heads/main`), lsOut);
      assert.ok(lsOut.includes(`${fixture.featOid}\trefs/heads/feat/sync`), lsOut);
      assert.ok(lsOut.includes(`${fixture.featOid}\trefs/pull/10/head`), lsOut);
      assert.ok(lsOut.includes(`${fixture.tagOid}\trefs/tags/v1.0.0`), lsOut);

      // Smart-HTTP git-receive-pack must be hard refused 403
      const recvRes = await fetch(`${remoteUrl}/info/refs?service=git-receive-pack`);
      assert.equal(recvRes.status, 403);
    } finally {
      await srv.close();
      fixture.cleanup();
    }
  });

  it("F15: Workers vs @cloudflare/containers evaluation doc exists", () => {
    // Oracle: PROJECT.md F15 deliverable CLOUDFLARE-REHOST-EVALUATION.md.
    const docPath = join(M3_ROOT, "infra/github-backup/docs/CLOUDFLARE-REHOST-EVALUATION.md");
    assert.ok(existsSync(docPath), `Missing ${docPath}`);
  });
});
