// Tier 2 — Boundary, Corner & Security Cases: M3 (fleet-git-rehost)
// Oracle: PROJECT.md IC-1 fail-closed error handling, path safety, fork isolation, tombstone refusal.

import assert from "node:assert/strict";
import { join } from "node:path";
import { describe, it } from "node:test";
import { FakeR2Bucket } from "../harness/fakes.mjs";
import { createFixtureBareRepo, publishFixtureRepoToR2 } from "../harness/git_fixture.mjs";
import { importWorker, resolveM3Root } from "../harness/paths.mjs";

const M3_ROOT = resolveM3Root();

async function loadM3() {
  return importWorker(join(M3_ROOT, "infra/github-backup/rehost/worker/src/index.js"));
}

function pkt(line) {
  const len = (line.length + 4).toString(16).padStart(4, "0");
  return `${len}${line}`;
}

describe("Tier 2 / M3 fleet-git-rehost security & boundary cases", { skip: M3_ROOT ? false : "M3 worktree not found" }, () => {
  it("rejects path traversal and encoded slashes without reading R2", async () => {
    const worker = await loadM3();
    const r2 = new FakeR2Bucket();
    const env = { REHOST: r2 };
    const badPaths = [
      "/api/v1/..%2Fetc/passwd/status",
      "/api/v1/developing-today%2Fcode/code/status",
      "/api/v1/developing-today/code%5Cevil/status",
      "/developing-today/../secret/info/refs?service=git-upload-pack",
    ];
    for (const p of badPaths) {
      const res = await worker.default.fetch(new Request(`https://git.security.cab${p}`), env);
      assert.ok([400, 404].includes(res.status), `Expected 400/404 for ${p}, got ${res.status}`);
    }
  });

  it("returns 404 for unknown repo and 503 stale:true for corrupt R2 manifest", async () => {
    const worker = await loadM3();
    const r2 = new FakeR2Bucket();
    const env = { REHOST: r2 };

    const missing = await worker.default.fetch(
      new Request("https://git.security.cab/api/v1/unknown-org/unknown-repo/status"),
      env,
    );
    assert.equal(missing.status, 404);
    const missingBody = await missing.json();
    assert.equal(missingBody.ok, false);
    assert.equal(missingBody.error, "repo_not_found");

    // Corrupt JSON for a known repo
    await r2.put("developing-today/code/refs.json", "{corrupt-json!!!");
    const corrupt = await worker.default.fetch(
      new Request("https://git.security.cab/api/v1/developing-today/code/status"),
      env,
    );
    assert.equal(corrupt.status, 503);
    const corruptBody = await corrupt.json();
    assert.equal(corruptBody.ok, false);
    assert.equal(corruptBody.error, "manifest_unavailable");
    assert.equal(corruptBody.stale, true);
    assert.equal(corruptBody.read_only, true);
  });

  it("rejects invalid limits, malformed cursors, and invalid PR numbers", async () => {
    const worker = await loadM3();
    const r2 = new FakeR2Bucket();
    const fixture = createFixtureBareRepo("developing-today", "code");
    try {
      await publishFixtureRepoToR2(r2, "developing-today", "code", fixture, { pulls: [] });
      const env = { REHOST: r2 };

      for (const q of ["limit=0", "limit=501", "limit=-1", "limit=abc", "cursor=!!!not-base64!!!"]) {
        const res = await worker.default.fetch(
          new Request(`https://git.security.cab/api/v1/developing-today/code/refs?${q}`),
          env,
        );
        assert.equal(res.status, 400, `Expected 400 for refs?${q}, got ${res.status}`);
      }

      for (const prPath of ["pulls/0", "pulls/-5", "pulls/abc", "pulls/1.5"]) {
        const res = await worker.default.fetch(
          new Request(`https://git.security.cab/api/v1/developing-today/code/${prPath}`),
          env,
        );
        assert.equal(res.status, 400, `Expected 400 for ${prPath}, got ${res.status}`);
      }

      const badState = await worker.default.fetch(
        new Request("https://git.security.cab/api/v1/developing-today/code/pulls?state=bogus"),
        env,
      );
      assert.equal(badState.status, 400);
    } finally {
      fixture.cleanup();
    }
  });

  it("filters untrusted fork refs/pull/* and refuses tombstoned refs in upload-pack", async () => {
    const worker = await loadM3();
    const r2 = new FakeR2Bucket();
    const fixture = createFixtureBareRepo("developing-today", "code");
    try {
      const tombOid = "9".repeat(40);
      await publishFixtureRepoToR2(r2, "developing-today", "code", fixture, {
        refs: [
          { name: "refs/heads/main", oid: fixture.mainOid },
          { name: "refs/pull/10/head", oid: fixture.featOid, eligible: true, is_fork: false, head_repo: "developing-today/code" },
          { name: "refs/pull/99/head", oid: "8".repeat(40), eligible: false, is_fork: true, head_repo: "untrusted-fork/code" },
          { name: "refs/heads/deleted-branch", oid: tombOid },
        ],
        tombstones: [{ ref: "refs/heads/deleted-branch", deleted_at: "2026-12-26T04:00:00Z", last_oid: tombOid }],
      });
      const env = { REHOST: r2 };

      // info/refs must NOT advertise untrusted fork PR #99 or tombstoned branch
      const infoRes = await worker.default.fetch(
        new Request("https://git.security.cab/developing-today/code/info/refs?service=git-upload-pack"),
        env,
      );
      assert.equal(infoRes.status, 200);
      const adv = await infoRes.text();
      assert.ok(adv.includes("refs/pull/10/head"), "eligible PR 10 must be advertised");
      assert.ok(!adv.includes("refs/pull/99/head"), "untrusted fork PR 99 must NOT be advertised");
      assert.ok(!adv.includes("refs/heads/deleted-branch"), "tombstoned branch must NOT be advertised");

      // upload-pack requesting tombstoned OID must return in-band ERR
      const upTomb = await worker.default.fetch(
        new Request("https://git.security.cab/developing-today/code/git-upload-pack", {
          method: "POST",
          headers: { "content-type": "application/x-git-upload-pack-request" },
          body: `${pkt(`want ${tombOid}\n`)}0000${pkt("done\n")}`,
        }),
        env,
      );
      assert.equal(upTomb.status, 200);
      const tombBody = await upTomb.text();
      assert.ok(tombBody.includes("ERR"), `Expected in-band ERR for tombstoned OID, got: ${tombBody}`);

      // upload-pack requesting untrusted fork PR OID must return in-band ERR
      const upFork = await worker.default.fetch(
        new Request("https://git.security.cab/developing-today/code/git-upload-pack", {
          method: "POST",
          headers: { "content-type": "application/x-git-upload-pack-request" },
          body: `${pkt(`want ${"8".repeat(40)}\n`)}0000${pkt("done\n")}`,
        }),
        env,
      );
      assert.equal(upFork.status, 200);
      const forkBody = await upFork.text();
      assert.ok(forkBody.includes("ERR"), `Expected in-band ERR for untrusted fork OID, got: ${forkBody}`);
    } finally {
      fixture.cleanup();
    }
  });
});
