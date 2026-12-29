// Real git fixture & smart-HTTP bridge helpers (zero external packages).
// Creates real temp bare/working git repos, real commits/branches/tags/packs,
// and exposes any fleet-git-rehost Worker fetch() handler over a real loopback
// node:http server so genuine `git ls-remote` / `git clone` / `git fetch` run
// end-to-end against the Worker!

import { execFileSync, spawn } from "node:child_process";
import { createHash } from "node:crypto";
import { mkdtempSync, readFileSync, rmSync, writeFileSync, mkdirSync } from "node:fs";
import http from "node:http";
import { tmpdir } from "node:os";
import { join } from "node:path";

const GIT_ENV = {
  ...process.env,
  GIT_AUTHOR_NAME: "E2E Fixture",
  GIT_AUTHOR_EMAIL: "e2e@example.invalid",
  GIT_COMMITTER_NAME: "E2E Fixture",
  GIT_COMMITTER_EMAIL: "e2e@example.invalid",
  GIT_TERMINAL_PROMPT: "0",
};

export function runGit(cwd, args, extraEnv = {}) {
  return execFileSync("git", args, {
    cwd,
    env: { ...GIT_ENV, ...extraEnv },
    encoding: "utf8",
    stdio: ["ignore", "pipe", "pipe"],
  }).trim();
}

export function runGitAsync(cwd, args, extraEnv = {}) {
  return new Promise((resolve, reject) => {
    const child = spawn("git", args, {
      cwd,
      env: { ...GIT_ENV, ...extraEnv },
      stdio: ["ignore", "pipe", "pipe"],
    });
    let stdout = "";
    let stderr = "";
    child.stdout.on("data", (d) => (stdout += d));
    child.stderr.on("data", (d) => (stderr += d));
    child.on("error", reject);
    child.on("close", (code) => {
      if (code === 0) resolve(stdout.trim());
      else reject(new Error(`git ${args.join(" ")} exited ${code}: ${stderr}`));
    });
  });
}

export function createTempDir(prefix = "e2e-32234-") {
  const dir = mkdtempSync(join(tmpdir(), prefix));
  return {
    dir,
    cleanup() {
      rmSync(dir, { recursive: true, force: true });
    },
  };
}

export function createFixtureBareRepo(owner, repo) {
  const tmp = createTempDir("e2e-git-");
  const work = join(tmp.dir, "work");
  const bare = join(tmp.dir, `${owner}__${repo}.git`);
  mkdirSync(work, { recursive: true });
  runGit(work, ["init", "-b", "main"]);
  writeFileSync(join(work, "README.md"), `# ${owner}/${repo}\n`);
  runGit(work, ["add", "README.md"]);
  runGit(work, ["commit", "-m", "initial commit"]);
  const mainOid = runGit(work, ["rev-parse", "HEAD"]);

  runGit(work, ["tag", "-a", "v1.0.0", "-m", "release v1.0.0"]);
  const tagOid = runGit(work, ["rev-parse", "refs/tags/v1.0.0"]);
  const tagPeeledOid = runGit(work, ["rev-parse", "refs/tags/v1.0.0^{commit}"]);

  runGit(work, ["checkout", "-b", "feat/sync"]);
  writeFileSync(join(work, "sync.txt"), "feature branch content\n");
  runGit(work, ["add", "sync.txt"]);
  runGit(work, ["commit", "-m", "add sync feature"]);
  const featOid = runGit(work, ["rev-parse", "HEAD"]);

  runGit(work, ["checkout", "main"]);
  runGit(tmp.dir, ["clone", "--bare", work, bare]);
  runGit(bare, ["update-ref", "refs/pull/10/head", featOid]);

  // Build self-contained base pack from bare repo
  const packPrefix = join(tmp.dir, "basepack");
  const packHash = runGit(bare, ["pack-objects", "--all", "--stdout"], {});
  void packHash;
  const packBytes = execFileSync("git", ["pack-objects", "--all", "--stdout"], {
    cwd: bare,
    env: GIT_ENV,
  });
  const sha256 = createHash("sha256").update(packBytes).digest("hex");
  void packPrefix;

  return {
    dir: tmp.dir,
    work,
    bare,
    mainOid,
    featOid,
    tagOid,
    tagPeeledOid,
    packBytes,
    packSha256: sha256,
    cleanup: () => tmp.cleanup(),
  };
}

export async function publishFixtureRepoToR2(r2, owner, repo, fixture, overrides = {}) {
  const packKey = `packs/${fixture.packSha256}.pack`;
  await r2.put(`${owner}/${repo}/${packKey}`, fixture.packBytes);
  const refs = overrides.refs ?? [
    { name: "refs/heads/main", oid: fixture.mainOid },
    { name: "refs/heads/feat/sync", oid: fixture.featOid },
    { name: "refs/tags/v1.0.0", oid: fixture.tagOid, peeled: fixture.tagPeeledOid },
    { name: "refs/pull/10/head", oid: fixture.featOid, eligible: true, is_fork: false, head_repo: `${owner}/${repo}` },
  ];
  const generatedAt = overrides.generated_at ?? new Date().toISOString().replace(/\.\d{3}Z$/, "Z");
  const manifest = {
    version: 1,
    repo: `${owner}/${repo}`,
    head_ref: "refs/heads/main",
    head: fixture.mainOid,
    pack: packKey,
    pack_bytes: fixture.packBytes.byteLength,
    pack_sha256: fixture.packSha256,
    generated_at: generatedAt,
    generation_id: overrides.generation_id ?? "gen-e2e-001",
    source_provenance: overrides.source_provenance ?? "github-hosted-sync",
    stale_after_seconds: overrides.stale_after_seconds ?? 3600,
    pull_refs_count: refs.filter((r) => r.name.startsWith("refs/pull/") && r.eligible !== false).length,
    tombstones: overrides.tombstones ?? [],
    refs,
    ...(overrides.packs ? { packs: overrides.packs } : {}),
  };
  if (manifest.generation_id) {
    await r2.put(
      `${owner}/${repo}/generations/${manifest.generation_id}/manifest.json`,
      JSON.stringify({ ...manifest, packs: overrides.packs ?? [{ key: packKey, bytes: fixture.packBytes.byteLength, sha256: fixture.packSha256, kind: "base" }] }),
    );
  }
  if (overrides.pulls) {
    await r2.put(
      `${owner}/${repo}/pulls.json`,
      JSON.stringify({
        generated_at: generatedAt,
        repo: `${owner}/${repo}`,
        source_provenance: manifest.source_provenance,
        pulls: overrides.pulls,
      }),
    );
  }
  await r2.put(`${owner}/${repo}/refs.json`, JSON.stringify(manifest));
  return manifest;
}

export async function startWorkerHttpServer(workerFetch, env) {
  const server = http.createServer(async (req, res) => {
    try {
      const origin = `http://127.0.0.1:${server.address().port}`;
      const fullUrl = new URL(req.url ?? "/", origin);
      const chunks = [];
      for await (const chunk of req) chunks.push(chunk);
      const bodyBuf = Buffer.concat(chunks);
      const headers = new Headers();
      for (const [k, v] of Object.entries(req.headers)) {
        if (v === undefined) continue;
        if (Array.isArray(v)) {
          for (const item of v) headers.append(k, item);
        } else {
          headers.set(k, v);
        }
      }
      const webReq = new Request(fullUrl.toString(), {
        method: req.method,
        headers,
        body: req.method === "GET" || req.method === "HEAD" ? undefined : bodyBuf,
      });
      const webRes = await workerFetch(webReq, env);
      res.statusCode = webRes.status;
      webRes.headers.forEach((v, k) => {
        res.setHeader(k, v);
      });
      const ab = await webRes.arrayBuffer();
      res.end(Buffer.from(ab));
    } catch (err) {
      res.statusCode = 500;
      res.end(String(err));
    }
  });
  await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
  const port = server.address().port;
  return {
    baseUrl: `http://127.0.0.1:${port}`,
    close: () =>
      new Promise((resolve) => {
        server.closeAllConnections?.();
        server.close(resolve);
      }),
  };
}
