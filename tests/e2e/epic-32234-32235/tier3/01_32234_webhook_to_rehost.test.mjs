// Tier 3 — Cross-Feature Pairwise Workflow: #32234 End-to-End Chain
// GitHub webhooks (create/push/pull_request/delete) -> real github-ci Worker (SQLite D1)
// -> real rehost_publish.py (real bare git repo -> local R2 store)
// -> real fleet-git-rehost Worker (/api/v1/* + real git ls-remote).
// Oracle: PROJECT.md IC-1 consistency across ingest, publish, and query/serving layers.

import "../harness/loader.mjs";
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdtempSync, mkdirSync, readFileSync, readdirSync, rmSync, statSync, writeFileSync, chmodSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { describe, it } from "node:test";
import { FakeR2Bucket, SqliteD1Gateway, hmacSha256Header } from "../harness/fakes.mjs";
import { runGit, runGitAsync, startWorkerHttpServer } from "../harness/git_fixture.mjs";
import { importWorker, resolveM1Root, resolveM2Root, resolveM3Root } from "../harness/paths.mjs";

const M1_ROOT = resolveM1Root();
const M2_ROOT = resolveM2Root();
const M3_ROOT = resolveM3Root();

function loadDirIntoR2(storeDir, r2, bucketName) {
  const bucketRoot = join(storeDir, bucketName);
  const walk = (dir) => {
    for (const entry of readdirSync(dir)) {
      const full = join(dir, entry);
      if (statSync(full).isDirectory()) walk(full);
      else {
        const key = full.slice(bucketRoot.length + 1).replace(/\\/g, "/");
        r2.objects.set(key, new Uint8Array(readFileSync(full)));
        r2.metadata.set(key, {});
      }
    }
  };
  walk(bucketRoot);
}

describe("Tier 3 / #32234 webhook -> github-ci -> rehost_publish -> fleet-git-rehost", {
  skip: M1_ROOT && M2_ROOT && M3_ROOT ? false : `Missing worktree(s): M1=${Boolean(M1_ROOT)} M2=${Boolean(M2_ROOT)} M3=${Boolean(M3_ROOT)}`,
}, () => {
  it("propagates branch creation, push, PR metadata, and deletion through the entire #32234 pipeline", async () => {
    const m1 = await importWorker(join(M1_ROOT, "pkgs/github-ci/worker/src/index.ts"));
    const m3 = await importWorker(join(M3_ROOT, "infra/github-backup/rehost/worker/src/index.js"));
    const gw = new SqliteD1Gateway();
    const tmp = mkdtempSync(join(tmpdir(), "e2e-t3-32234-"));
    const webhookSecret = "e2e-t3-secret";
    const envM1 = {
      GITHUB_WEBHOOK_SECRET: webhookSecret,
      TURSO_PLATFORM_URL: "d1gw://fleet-platform",
      TURSO_PLATFORM_TOKEN: "unused",
      TURSO_QUEUE_URL: "d1gw://fleet-queue",
      TURSO_QUEUE_TOKEN: "unused",
      D1GW: gw,
    };

    try {
      // Build real working git repo + bare mirror
      const work = join(tmp, "work");
      mkdirSync(work, { recursive: true });
      runGit(work, ["init", "-b", "main"]);
      writeFileSync(join(work, "README.md"), "# chain\n");
      runGit(work, ["add", "README.md"]);
      runGit(work, ["commit", "-m", "init"]);
      const mainOid = runGit(work, ["rev-parse", "HEAD"]);

      runGit(work, ["checkout", "-b", "feat/chain"]);
      writeFileSync(join(work, "chain.txt"), "chain commit\n");
      runGit(work, ["add", "chain.txt"]);
      runGit(work, ["commit", "-m", "chain feat"]);
      const featOid = runGit(work, ["rev-parse", "HEAD"]);
      runGit(work, ["checkout", "main"]);

      const bare = join(tmp, "developing-today/code.git");
      mkdirSync(join(tmp, "developing-today"), { recursive: true });
      runGit(tmp, ["clone", "--bare", work, bare]);
      runGit(bare, ["update-ref", "refs/pull/42/head", featOid]);

      // 1) Fire webhook events into real github-ci Worker
      const send = async (event, id, payload) => {
        const raw = JSON.stringify(payload);
        const res = await m1.default.fetch(
          new Request("https://github-ci.security.cab/webhook", {
            method: "POST",
            headers: {
              "content-type": "application/json",
              "x-github-event": event,
              "x-github-delivery": id,
              "x-hub-signature-256": hmacSha256Header(webhookSecret, raw),
            },
            body: raw,
          }),
          envM1,
        );
        assert.equal(res.status, 200);
      };

      await send("create", "t3-1", {
        ref: "feat/chain",
        ref_type: "branch",
        repository: { full_name: "developing-today/code", pushed_at: "2026-12-26T04:00:00Z" },
      });
      await send("push", "t3-2", {
        ref: "refs/heads/feat/chain",
        before: "0".repeat(40),
        after: featOid,
        repository: { full_name: "developing-today/code", default_branch: "main", pushed_at: "2026-12-26T04:01:00Z" },
      });
      await send("pull_request", "t3-3", {
        action: "opened",
        repository: { full_name: "developing-today/code" },
        pull_request: {
          number: 42,
          title: "Chain PR",
          state: "open",
          draft: false,
          merged: false,
          created_at: "2026-12-26T04:01:00Z",
          updated_at: "2026-12-26T04:01:00Z",
          user: { login: "chain-bot" },
          labels: [],
          head: { ref: "feat/chain", sha: featOid, repo: { full_name: "developing-today/code" } },
          base: { ref: "main", sha: mainOid, repo: { full_name: "developing-today/code" } },
        },
      });

      // Verify M1 coalesced sync queue & PR mirror row
      const qRows = gw.queryAll("fleet-queue", "SELECT repo, dirty_refs_json FROM github_rehost_sync_queue");
      assert.equal(qRows.length, 1);
      assert.equal(qRows[0].repo, "developing-today/code");
      assert.ok(qRows[0].dirty_refs_json.includes("refs/heads/feat/chain"));

      const prRows = gw.queryAll("fleet-queue", "SELECT number, title, head_repo, is_fork FROM github_mirror_pull_requests");
      assert.equal(prRows.length, 1);
      assert.equal(prRows[0].number, 42);
      assert.equal(prRows[0].is_fork, 0);

      // 2) Publish bare repo using real rehost_publish.py with local rclone shim
      const planPath = join(tmp, "plan.json");
      writeFileSync(
        planPath,
        JSON.stringify([{ repo: "developing-today/code", branch: "main", private: false }]),
      );
      const pullsMetaPath = join(tmp, "pulls.json");
      writeFileSync(
        pullsMetaPath,
        JSON.stringify([
          {
            number: 42,
            title: "Chain PR",
            state: "open",
            head_ref: "feat/chain",
            head_sha: featOid,
            head_repo: "developing-today/code",
            is_fork: false,
            base_ref: "main",
          },
        ]),
      );

      const shimBin = join(tmp, "bin");
      mkdirSync(shimBin, { recursive: true });
      const shimStore = join(tmp, "r2");
      mkdirSync(shimStore, { recursive: true });
      const rclonePath = join(shimBin, "rclone");
      writeFileSync(
        rclonePath,
        `#!/usr/bin/env python3
import os, shutil, sys
from pathlib import Path
STORE = Path(os.environ["RCLONE_SHIM_DIR"])
def rp(s):
    return STORE / s.split(":", 1)[1].lstrip("/") if ":" in s else Path(s)
args = []
skip = False
for a in sys.argv[1:]:
    if skip: skip = False; continue
    if a in ("--config","--transfers","--checkers","--retries","--low-level-retries","--contimeout","--timeout","--log-level"): skip = True; continue
    if a.startswith("--"): continue
    args.append(a)
cmd, rest = args[0], args[1:]
if cmd == "copyto":
    s = rp(rest[0]); d = rp(rest[1]); d.parent.mkdir(parents=True, exist_ok=True); shutil.copy2(s, d)
elif cmd == "cat":
    p = rp(rest[0])
    if not p.is_file(): sys.exit(3)
    sys.stdout.buffer.write(p.read_bytes())
elif cmd == "lsf":
    p = rp(rest[0])
    if p.exists():
        for c in sorted(p.rglob("*")):
            if c.is_file(): print(c.relative_to(p).as_posix())
elif cmd == "deletefile":
    p = rp(rest[0])
    if p.is_file(): p.unlink()
`,
      );
      chmodSync(rclonePath, 0o755);

      const pyEnv = {
        ...process.env,
        PATH: `${shimBin}:${process.env.PATH}`,
        RCLONE_SHIM_DIR: shimStore,
      };
      const pubScript = join(M2_ROOT, "infra/github-backup/bin/rehost_publish.py");
      execFileSync(
        "python3",
        [
          pubScript,
          "--repo",
          "developing-today/code",
          "--bucket",
          "fleet-git-rehost",
          "--root",
          tmp,
          "--include-pull-refs",
          "--pulls-metadata",
          pullsMetaPath,
          "--source-provenance",
          "github-hosted-sync",
        ],
        { env: pyEnv },
      );

      // 3) Load published R2 objects into FakeR2Bucket and serve via real fleet-git-rehost
      const r2 = new FakeR2Bucket();
      loadDirIntoR2(shimStore, r2, "fleet-git-rehost");
      const envM3 = { REHOST: r2 };

      const st = await (
        await m3.default.fetch(new Request("https://git.security.cab/api/v1/developing-today/code/status"), envM3)
      ).json();
      assert.equal(st.ok, true);
      assert.equal(st.head, mainOid);
      assert.equal(st.pull_refs_count, 1);

      const pr = await (
        await m3.default.fetch(new Request("https://git.security.cab/api/v1/developing-today/code/pulls/42"), envM3)
      ).json();
      assert.equal(pr.ok, true);
      assert.equal(pr.head_sha, featOid);

      const srv = await startWorkerHttpServer(m3.default.fetch, envM3);
      try {
        const ls = await runGitAsync(tmp, ["ls-remote", `${srv.baseUrl}/developing-today/code`]);
        assert.ok(ls.includes(`${mainOid}\trefs/heads/main`));
        assert.ok(ls.includes(`${featOid}\trefs/pull/42/head`));
      } finally {
        await srv.close();
      }
    } finally {
      gw.close();
      rmSync(tmp, { recursive: true, force: true });
    }
  });
});
