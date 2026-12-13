import assert from "node:assert/strict";
import { chmodSync, copyFileSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { execFileSync, spawnSync } from "node:child_process";
import { delimiter, join } from "node:path";
import { fileURLToPath } from "node:url";
import test from "node:test";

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
