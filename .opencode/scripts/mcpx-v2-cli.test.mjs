import assert from "node:assert/strict";
import { createServer } from "node:net";
import { spawn } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { resolve } from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import test from "node:test";
import { fileURLToPath } from "node:url";

const opencodeDir = resolve(fileURLToPath(new URL("..", import.meta.url)));
const repoRoot = resolve(opencodeDir, "..");
const profileDir = resolve(opencodeDir, "v2-profile");
const profileConfig = readFileSync(resolve(profileDir, "opencode.jsonc"), "utf8");
const profilePlugin = readFileSync(resolve(profileDir, "plugins/mcpx-session-v2/index.ts"), "utf8");
const packageJson = JSON.parse(readFileSync(resolve(opencodeDir, "package.json"), "utf8"));
const retiredV1Paths = [
  resolve(opencodeDir, "plugin/mcpx-session.ts"),
  resolve(opencodeDir, "plugin/mcpx-tui.tsx"),
  resolve(opencodeDir, "plugin/mcpx"),
  resolve(opencodeDir, "plugin/core"),
  resolve(repoRoot, "pkgs/mcpx/plugin/opencode/mcpx-session.ts"),
  resolve(repoRoot, "pkgs/mcpx/plugin/opencode/mcpx-tui.tsx"),
  resolve(repoRoot, "pkgs/mcpx/plugin/opencode/mcpx"),
];

test("pins the repository's V2 plugin SDK directly", () => {
  // Oracle: npm ci uses the reviewed lockfile. A range, alias, or drift in
  // either the root request or resolved package must fail before plugin load.
  const sdk = "@opencode/plugin";
  const lock = JSON.parse(readFileSync(resolve(opencodeDir, "package-lock.json"), "utf8"));
  const version = packageJson.dependencies?.[sdk];
  assert.match(version, /^\d+\.\d+\.\d+$/);
  assert.equal(lock.packages[""].dependencies[sdk], version);
  assert.equal(lock.packages[`node_modules/${sdk}`].version, version);
});

// Bun emits JSON with trailing commas, including inside inline arrays.
// Skip quoted tokens so an integrity string or URL stays byte-for-byte intact.
function readBunLock() {
  const text = readFileSync(resolve(opencodeDir, "bun.lock"), "utf8");
  return JSON.parse(text.replace(/"(?:\\.|[^"\\])*"|,(?=\s*[\]}])/g, token => token === "," ? "" : token));
}

function checkBunPins(bun) {
  const npm = JSON.parse(readFileSync(resolve(opencodeDir, "package-lock.json"), "utf8"));
  assert.deepEqual(bun.workspaces[""].dependencies, packageJson.dependencies, "Bun requests");
  // Bun wraps version-qualified overrides in a "." map.
  const overrides = Object.fromEntries(Object.entries(bun.overrides).map(([name, rule]) => [
    name, typeof rule === "object" && Object.keys(rule).length === 1 && "." in rule ? rule["."] : rule,
  ]));
  assert.deepEqual(overrides, packageJson.overrides, "Bun overrides");
  for (const [name, version] of Object.entries(packageJson.dependencies)) {
    if (!/^\d+\.\d+\.\d+$/.test(version)) continue;
    const entry = bun.packages[name];
    const resolved = npm.packages["node_modules/" + name];
    assert.equal(entry[0], name + "@" + version, "Bun resolution for " + name);
    assert.match(resolved.integrity, /^sha512-/);
    assert.equal(entry[3], resolved.integrity, "Bun integrity for " + name);
  }
}

test("Bun mirrors OpenCode requests, overrides and exact npm package pins", () => {
  checkBunPins(readBunLock());
  for (const change of [
    lock => { lock.workspaces[""].dependencies["@opencode/plugin"] = "2.4.5"; },
    lock => { delete lock.overrides.tar; },
    lock => { lock.packages["@opencode/plugin"][0] = "@opencode/plugin@2.4.5"; },
    lock => { lock.packages["opencode-mem"][3] = ""; },
  ]) {
    const altered = readBunLock();
    change(altered);
    assert.throws(() => checkBunPins(altered), assert.AssertionError);
  }
});

test("the isolated v2 profile selects the v2 mcpx adapter directory", () => {
  assert.match(profileConfig, /"plugins"\s*:\s*\[/);
  assert.match(profileConfig, /"package"\s*:\s*"\.\/plugins\/mcpx-session-v2"/);
  assert.match(profilePlugin, /pkgs\/mcpx\/plugin\/opencode\/v2\/index\.ts/);
});

test("the v1 mcpx plugin is retired from source and the deployed tree", () => {
  assert.deepEqual(
    retiredV1Paths.filter(existsSync),
    [],
    "v1 plugin entrypoints and their copied package tree must not ship",
  );
});

async function unusedLocalPort() {
  const probe = createServer();
  await new Promise((resolve, reject) => {
    probe.once("error", reject);
    probe.listen(0, "127.0.0.1", resolve);
  });
  const address = probe.address();
  assert.ok(address && typeof address === "object");
  await new Promise((resolve, reject) => probe.close((error) => error ? reject(error) : resolve()));
  return address.port;
}

test("the pinned v2 CLI loads the profile and reports mcpx as enabled", { timeout: 120_000 }, async () => {
  const projectDir = mkdtempSync(resolve(tmpdir(), "mcpx-v2-profile-"));
  const port = await unusedLocalPort();
  const password = "mcpx-v2-profile-smoke";
  const env = {
    ...process.env,
    OPENCODE_CONFIG_DIR: profileDir,
    OPENCODE_PASSWORD: password,
  };
  delete env.OPENCODE_CONFIG;
  delete env.OPENCODE_CONFIG_CONTENT;

  const child = spawn(
    "npm",
    [
      "exec",
      "--yes",
      "--package=@opencode/cli@2.1.4",
      "--",
      "opencode",
      "serve",
      "--hostname",
      "127.0.0.1",
      "--port",
      String(port),
    ],
    {
      cwd: projectDir,
      env,
      detached: true,
      stdio: ["ignore", "pipe", "pipe"],
    },
  );
  child.stdout.setEncoding("utf8").on("data", () => {});
  child.stderr.setEncoding("utf8").on("data", () => {});

  try {
    const auth = "Basic " + Buffer.from("opencode:" + password).toString("base64");
    const deadline = Date.now() + 60_000;
    let ready = false;
    while (Date.now() < deadline) {
      if (child.exitCode !== null) break;
      try {
        const response = await fetch("http://127.0.0.1:" + port + "/api/info", {
          headers: { authorization: auth },
          signal: AbortSignal.timeout(2_000),
        });
        if (response.ok) {
          ready = true;
          break;
        }
      } catch {
        // The foreground server has not finished loading its profile yet.
      }
      await delay(250);
    }
    assert.ok(ready, "OpenCode v2 server did not become ready; exit=" + child.exitCode);

    const response = await fetch("http://127.0.0.1:" + port + "/api/plugin", {
      headers: { authorization: auth },
      signal: AbortSignal.timeout(5_000),
    });
    assert.equal(response.status, 200, "the v2 plugin API should be available after startup");
    const plugins = await response.json();
    assert.match(JSON.stringify(plugins), /mcpx/, "the v2 server should report the mcpx plugin enabled");
  } finally {
    try {
      process.kill(-child.pid, "SIGTERM");
    } catch {
      child.kill("SIGTERM");
    }
    await new Promise((resolve) => {
      if (child.exitCode !== null) return resolve();
      const timer = setTimeout(() => {
        try { process.kill(-child.pid, "SIGKILL"); } catch { child.kill("SIGKILL"); }
        resolve();
      }, 5_000);
      child.once("exit", () => { clearTimeout(timer); resolve(); });
    });
    rmSync(projectDir, { recursive: true, force: true });
  }
});
