import assert from "node:assert/strict";
import { chmodSync, copyFileSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { execFileSync, spawnSync } from "node:child_process";
import { delimiter, join } from "node:path";
import { fileURLToPath } from "node:url";
import test from "node:test";
import { buildDeployProvenance } from "../deploy.mjs";

const packageRoot = fileURLToPath(new URL("..", import.meta.url));
const deployScript = join(packageRoot, "deploy.mjs");

test("deploy stamps full source SHA and census-readable version metadata", () => {
  // Keep git's real checkout but isolate deploy.mjs from the installed
  // node_modules/.bin/wrangler, which takes precedence over PATH in CI.
  const temp = mkdtempSync(join(packageRoot, ".version-metadata-"));
  try {
    const capture = join(temp, "wrangler-args.json");
    const fakeWrangler = join(temp, "wrangler");
    writeFileSync(
      fakeWrangler,
      `#!/usr/bin/env node\nimport { writeFileSync } from "node:fs";\nwriteFileSync(process.env.WRANGLER_CAPTURE_ARGS, JSON.stringify(process.argv.slice(2)));\n`,
    );
    chmodSync(fakeWrangler, 0o755);

    const script = join(temp, "deploy.mjs");
    copyFileSync(deployScript, script);
    const run = spawnSync(process.execPath, [script, "--dry-run"], {
      cwd: packageRoot,
      encoding: "utf8",
      env: {
        ...process.env,
        ACCESS_AUD_OVERRIDE: "test-access-audience",
        PATH: `${temp}${delimiter}${process.env.PATH ?? ""}`,
        WRANGLER_CAPTURE_ARGS: capture,
      },
    });
    assert.equal(run.status, 0, `deploy dry-run failed:\n${run.stderr}`);

    const args = JSON.parse(readFileSync(capture, "utf8"));
    const sourceSha = execFileSync("git", ["rev-parse", "HEAD"], {
      cwd: packageRoot,
      encoding: "utf8",
    }).trim();
    assert.match(sourceSha, /^[0-9a-f]{40}$/);
    assert.deepEqual(args.slice(0, 1), ["deploy"]);
    assert.ok(args.includes(`VERSION:${sourceSha}`), "VERSION must be the full source SHA");
    assert.ok(args.includes("--tag"), "the census needs the source tag annotation");
    assert.ok(args.includes(`git-${sourceSha.slice(0, 12)}`));
    assert.ok(args.includes("--message"), "the census needs the source message annotation");
    assert.ok(args.includes(`git ${sourceSha}`));
    assert.ok(args.includes("--dry-run"));
  } finally {
    rmSync(temp, { recursive: true, force: true });
  }
});

test("deploy --dry-run --json emits Repo/GitHubRepo/DtRepo/GitCommit/DeployRecord provenance and enforces strict #3352 flags (oracle: F16 deploy provenance)", () => {
  const temp = mkdtempSync(join(packageRoot, ".version-metadata-prov-"));
  const dtUrl = "https://git.security.cab/developing-today/code.git";
  try {
    const fakeWrangler = join(temp, "wrangler");
    writeFileSync(fakeWrangler, `#!/usr/bin/env node\nprocess.exit(0);\n`);
    chmodSync(fakeWrangler, 0o755);

    const script = join(temp, "deploy.mjs");
    copyFileSync(deployScript, script);

    const sourceSha = execFileSync("git", ["rev-parse", "HEAD"], {
      cwd: packageRoot,
      encoding: "utf8",
    }).trim();

    // Via DT_REPO_URL env var
    const envRun = spawnSync(process.execPath, [script, "--dry-run", "--json"], {
      cwd: packageRoot,
      encoding: "utf8",
      env: {
        ...process.env,
        ACCESS_AUD_OVERRIDE: "test-access-audience",
        DT_REPO_URL: dtUrl,
        PATH: `${temp}${delimiter}${process.env.PATH ?? ""}`,
      },
    });
    assert.equal(envRun.status, 0, `deploy --dry-run --json failed:\n${envRun.stderr}`);
    const payload = JSON.parse(envRun.stdout);
    assert.equal(payload.worker, "id-explorer");
    assert.equal(payload.version, sourceSha);
    assert.equal(payload.dryRun, true);
    assert.equal(payload.provenance.schema, "id.deploy-provenance/v1");
    assert.equal(payload.provenance.repo.fullName, "developing-today/code");
    assert.equal(payload.provenance.githubRepo.url, "https://github.com/developing-today/code");
    assert.equal(payload.provenance.dtRepo.url, dtUrl);
    assert.equal(payload.provenance.dtRepo.host, "git.security.cab");
    assert.equal(payload.provenance.dtRepo.provider, "cloudflare-r2");
    assert.equal(payload.provenance.gitCommit.sha, sourceSha);
    assert.equal(payload.provenance.gitCommit.url, `https://github.com/developing-today/code/commit/${sourceSha}`);
    assert.equal(payload.provenance.deployRecord.commitSha, sourceSha);
    assert.ok(payload.provenance.links.some((l) => l.from === "deployRecord" && l.relation === "deployed-commit" && l.to === "gitCommit"));
    assert.ok(payload.provenance.links.some((l) => l.from === "repo" && l.relation === "dt-repo" && l.to === "dtRepo"));
    assert.ok(payload.provenance.links.some((l) => l.from === "gitCommit" && l.relation === "in-dt-repo" && l.to === "dtRepo"));

    // Via explicit --dt-repo-url CLI flag
    const flagRun = spawnSync(process.execPath, [script, "--dry-run", "--json", "--dt-repo-url", dtUrl], {
      cwd: packageRoot,
      encoding: "utf8",
      env: {
        ...process.env,
        ACCESS_AUD_OVERRIDE: "test-access-audience",
        DT_REPO_URL: "",
        PATH: `${temp}${delimiter}${process.env.PATH ?? ""}`,
      },
    });
    assert.equal(flagRun.status, 0, `deploy --dt-repo-url failed:\n${flagRun.stderr}`);
    const flagPayload = JSON.parse(flagRun.stdout);
    assert.equal(flagPayload.provenance.dtRepo.url, dtUrl);

    // Strict #3352 usage errors exit 2
    for (const badArgs of [
      ["--dry-run", "--dt-repo-url"],
      ["--dry-run", "--dt-repo-url="],
      ["--dry-run", "--dt-repo-url", "http://git.security.cab/developing-today/code.git"],
      ["--dry-run", "--dt-repo-url", "https://git.security.cab\\..\\evil"],
      ["--dry-run", "--dt-repo-url", "https://git.security.cab/org\\.."],
      ["--dry-run", "--dt-repo-url", "https://git.security.cab/org/..%2f.."],
      ["--dry-run", "--dt-repo-url", "https://git.security.cab/org/%2e%2e%2fevil"],
      ["--dry-run", "--dt-repo-url", "https://git.security.cab/org/..%5cevil"],
      ["status", "--dt-repo-url", dtUrl],
      ["--unknown-flag"],
    ]) {
      const bad = spawnSync(process.execPath, [script, ...badArgs], {
        cwd: packageRoot,
        encoding: "utf8",
        env: { ...process.env, PATH: `${temp}${delimiter}${process.env.PATH ?? ""}` },
      });
      assert.equal(bad.status, 2, `expected exit 2 for args: ${badArgs.join(" ")}`);
    }
  } finally {
    rmSync(temp, { recursive: true, force: true });
  }
});

test("buildDeployProvenance export builds deterministic Repo/GitHubRepo/DtRepo/GitCommit/DeployRecord records and validates SHA (oracle: F16 deploy provenance export)", () => {
  const sha = "477b981ec2ac9cbb60900154ed92640456e7dca6";
  const dtUrl = "https://git.security.cab/developing-today/code.git";
  const deployedAt = "2026-12-28T04:00:00Z";

  const prov = buildDeployProvenance({
    commit: sha,
    org: "developing-today",
    repo: "code",
    dtRepoUrl: dtUrl,
    worker: "id-launchpad",
    deployedAt,
  });

  assert.equal(prov.schema, "id.deploy-provenance/v1");
  assert.equal(prov.worker, "id-launchpad");
  assert.equal(prov.deployedAt, deployedAt);
  assert.deepEqual(prov.repo, {
    schema: "id.repo/v1",
    fullName: "developing-today/code",
    org: "developing-today",
    name: "code",
  });
  assert.deepEqual(prov.githubRepo, {
    schema: "id.github-repo/v1",
    url: "https://github.com/developing-today/code",
    org: "developing-today",
    repo: "code",
    host: "github.com",
  });
  assert.deepEqual(prov.dtRepo, {
    schema: "id.dt-repo/v1",
    url: dtUrl,
    org: "developing-today",
    repo: "code",
    host: "git.security.cab",
    provider: "cloudflare-r2",
  });
  assert.deepEqual(prov.gitCommit, {
    schema: "id.git-commit/v1",
    sha,
    url: `https://github.com/developing-today/code/commit/${sha}`,
    repoFullName: "developing-today/code",
  });
  assert.deepEqual(prov.deployRecord, {
    schema: "id.deploy-record/v1",
    worker: "id-launchpad",
    commitSha: sha,
    deployedAt,
  });

  // Without dtRepoUrl, dtRepo is omitted
  const withoutDt = buildDeployProvenance({ commit: sha, dtRepoUrl: null, deployedAt });
  assert.equal(withoutDt.dtRepo, undefined);
  assert.ok(!withoutDt.links.some((l) => l.relation === "dt-repo"));

  // Rejects invalid / mutable commit SHAs
  assert.throws(() => buildDeployProvenance({ commit: "main" }), TypeError);
  assert.throws(() => buildDeployProvenance({ commit: "477b981" }), TypeError);

  // Rejects dot-segment and malformed org/repo slugs and dtRepoUrl traversal
  for (const bad of [
    { org: "..", repo: "evil" },
    { org: ".", repo: "evil" },
    { org: "developing-today", repo: ".." },
    { org: "developing-today", repo: "." },
    { org: "my org", repo: "code" },
    { org: "org/sub", repo: "code" },
  ]) {
    assert.throws(
      () => buildDeployProvenance({ commit: sha, ...bad }),
      TypeError,
      `expected TypeError for org=${bad.org} repo=${bad.repo}`,
    );
  }
  for (const badDtUrl of [
    "https://git.security.cab/../evil",
    "https://git.security.cab/org/..",
    "https://git.security.cab/./repo",
    "https://git.security.cab/%2e%2e/evil",
    "https://git.security.cab/%252e%252e/evil",
    "https://git.security.cab\\..\\evil",
    "https://git.security.cab/org\\..",
    "https://git.security.cab/org/..%2f..",
    "https://git.security.cab/org/%2e%2e%2fevil",
    "https://git.security.cab/org/..%5cevil",
    "https://git.security.cab/org/..%252f..",
    "https://git.security.cab/org/..%255cevil",
  ]) {
    assert.throws(
      () => buildDeployProvenance({ commit: sha, dtRepoUrl: badDtUrl }),
      TypeError,
      `expected TypeError for dtRepoUrl=${badDtUrl}`,
    );
  }
});


