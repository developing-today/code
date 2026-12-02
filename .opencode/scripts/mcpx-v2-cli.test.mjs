import assert from "node:assert/strict";
import { existsSync, readFileSync } from "node:fs";
import { resolve } from "node:path";
import { spawnSync } from "node:child_process";
import test from "node:test";
import { fileURLToPath } from "node:url";

const opencodeDir = resolve(fileURLToPath(new URL("..", import.meta.url)));
const repoRoot = resolve(opencodeDir, "..");
const packageJson = JSON.parse(readFileSync(resolve(opencodeDir, "package.json"), "utf8"));
const config = readFileSync(resolve(opencodeDir, "opencode.jsonc"), "utf8");
const v2Entry = readFileSync(resolve(repoRoot, "pkgs/mcpx/plugin/opencode/v2/index.ts"), "utf8");
const v1Deployed = readFileSync(resolve(opencodeDir, "plugin/mcpx-session.ts"));
const v1Packaged = readFileSync(resolve(repoRoot, "pkgs/mcpx/plugin/opencode/mcpx-session.ts"));
const cli = resolve(opencodeDir, "node_modules/.bin/opencode");

test("pins the v2 plugin SDK and CLI directly", () => {
  assert.equal(packageJson.dependencies?.["@opencode/plugin"], "2.1.4");
  assert.equal(packageJson.devDependencies?.["@opencode/cli"], "2.1.4");
});

test("the project v2 config selects the packaged v2 mcpx adapter", () => {
  assert.match(config, /"plugins"\s*:\s*\[/);
  assert.match(
    config,
    /"package"\s*:\s*"\.\.\/pkgs\/mcpx\/plugin\/opencode\/v2"/,
  );
  assert.match(v2Entry, /id:\s*"mcpx"/);
  assert.match(v2Entry, /setup:\s*\(ctx:\s*McpxV2Context\)/);
});

test("the v1 deployed plugin remains byte-identical to its package mirror", () => {
  assert.deepEqual(v1Deployed, v1Packaged);
});

test(
  "the pinned v2 CLI loads the project configuration and mcpx plugin",
  { skip: !existsSync(cli), timeout: 60_000 },
  () => {
    const env = { ...process.env };
    delete env.OPENCODE_CONFIG;
    delete env.OPENCODE_CONFIG_DIR;
    delete env.OPENCODE_CONFIG_CONTENT;

    const result = spawnSync(cli, ["debug", "info"], {
      cwd: repoRoot,
      env,
      encoding: "utf8",
      timeout: 55_000,
      maxBuffer: 4 * 1024 * 1024,
    });
    assert.equal(result.status, 0, "OpenCode v2 debug info must load successfully");
    assert.match(
      (result.stdout ?? "") + (result.stderr ?? ""),
      /mcpx/i,
      "OpenCode v2 startup should report the configured mcpx adapter",
    );
  },
);
