import assert from "node:assert/strict";
import { existsSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { resolve } from "node:path";
import { spawnSync } from "node:child_process";
import test from "node:test";
import { fileURLToPath } from "node:url";

const opencodeDir = resolve(fileURLToPath(new URL("..", import.meta.url)));
const repoRoot = resolve(opencodeDir, "..");
const profileDir = resolve(opencodeDir, "v2-profile");
const profileConfigPath = resolve(profileDir, "opencode.jsonc");
const profilePluginPath = resolve(profileDir, "plugins/mcpx-session-v2/index.ts");
const packageJson = JSON.parse(readFileSync(resolve(opencodeDir, "package.json"), "utf8"));
const profileConfig = existsSync(profileConfigPath) ? readFileSync(profileConfigPath, "utf8") : "";
const profilePlugin = existsSync(profilePluginPath) ? readFileSync(profilePluginPath, "utf8") : "";
const v1Deployed = readFileSync(resolve(opencodeDir, "plugin/mcpx-session.ts"));
const v1Packaged = readFileSync(resolve(repoRoot, "pkgs/mcpx/plugin/opencode/mcpx-session.ts"));

test("pins the v2 plugin SDK directly", () => {
  assert.equal(packageJson.dependencies?.["@opencode/plugin"], "2.1.4");
});

test("the isolated v2 profile selects the v2 mcpx adapter directory", () => {
  assert.notEqual(profileConfig, "", "the v2 profile needs its own opencode.jsonc");
  assert.match(profileConfig, /"plugins"\s*:\s*\[/);
  assert.match(profileConfig, /"package"\s*:\s*"\.\/plugins\/mcpx-session-v2"/);
  assert.match(profilePlugin, /pkgs\/mcpx\/plugin\/opencode\/v2\/index\.ts/);
});

test("the v1 deployed plugin remains byte-identical to its package mirror", () => {
  assert.deepEqual(v1Deployed, v1Packaged);
});

test(
  "the pinned v2 CLI loads the isolated mcpx runtime profile",
  { skip: profileConfig === "" || packageJson.dependencies?.["@opencode/plugin"] !== "2.1.4", timeout: 120_000 },
  () => {
    const projectDir = mkdtempSync(resolve(tmpdir(), "mcpx-v2-profile-"));
    const env = { ...process.env, OPENCODE_CONFIG_DIR: profileDir };
    delete env.OPENCODE_CONFIG;
    delete env.OPENCODE_CONFIG_CONTENT;

    let result;
    try {
      result = spawnSync(
        "npm",
        ["exec", "--yes", "--package=@opencode/cli@2.1.4", "--", "opencode", "--print-logs", "--log-level", "DEBUG", "debug", "info"],
        {
          cwd: projectDir,
          env,
          encoding: "utf8",
          timeout: 110_000,
          maxBuffer: 4 * 1024 * 1024,
        },
      );
    } finally {
      rmSync(projectDir, { recursive: true, force: true });
    }
    assert.equal(result?.status, 0, "OpenCode v2 debug info must load the isolated profile");
    assert.match(
      (result?.stdout ?? "") + (result?.stderr ?? ""),
      /mcpx-session-v2|mcpx/i,
      "OpenCode v2 startup should report the isolated mcpx adapter",
    );
  },
);
