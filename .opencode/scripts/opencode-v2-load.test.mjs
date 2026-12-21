// #730 acceptance item 5: the repo's own agents, commands and skills load
// under the pinned OpenCode v2 CLI. The server starts in the repository
// root, so it reads the real .opencode/ tree and opencode.jsonc, not the
// isolated v2-profile that mcpx-v2-cli.test.mjs covers.
//
// Discovery is asynchronous in 2.1.4: the first answers after /api/info
// is ready list only the built-ins, so the test polls until every
// expected entry is present or the deadline passes.
import assert from "node:assert/strict";
import { createServer } from "node:net";
import { spawn } from "node:child_process";
import { existsSync, readFileSync, readdirSync } from "node:fs";
import { basename, resolve } from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import test from "node:test";
import { fileURLToPath } from "node:url";

const opencodeDir = resolve(fileURLToPath(new URL("..", import.meta.url)));
const repoRoot = resolve(opencodeDir, "..");

function markdownNames(dir) {
  if (!existsSync(dir)) return [];
  return readdirSync(dir)
    .filter((file) => file.endsWith(".md"))
    .map((file) => basename(file, ".md"));
}

// A skill is a directory holding SKILL.md; its id is the frontmatter
// name when one is given, else the directory name.
function skillIds(dir) {
  if (!existsSync(dir)) return [];
  const ids = [];
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    if (!entry.isDirectory()) continue;
    const skillFile = resolve(dir, entry.name, "SKILL.md");
    if (!existsSync(skillFile)) continue;
    const match = /^---\n[\s\S]*?^name:\s*["']?([^"'\n]+?)["']?\s*$/m.exec(readFileSync(skillFile, "utf8"));
    ids.push(match ? match[1] : entry.name);
  }
  return ids;
}

const expectedAgents = markdownNames(resolve(opencodeDir, "agents"));
const expectedCommands = [
  ...markdownNames(resolve(opencodeDir, "command")),
  ...markdownNames(resolve(opencodeDir, "commands")),
];
const expectedSkills = skillIds(resolve(opencodeDir, "skills"));

async function unusedLocalPort() {
  const probe = createServer();
  await new Promise((resolve, reject) => {
    probe.once("error", reject);
    probe.listen(0, "127.0.0.1", resolve);
  });
  const address = probe.address();
  assert.ok(address && typeof address === "object");
  await new Promise((resolve, reject) => probe.close((error) => (error ? reject(error) : resolve())));
  return address.port;
}

function names(body) {
  const list = Array.isArray(body) ? body : body?.data;
  assert.ok(Array.isArray(list), "the v2 list endpoint should return an array");
  return new Set(list.flatMap((item) => [item?.id, item?.name]).filter(Boolean).map((v) => String(v).toLowerCase()));
}

function missing(expected, present) {
  return expected.filter((name) => !present.has(name.toLowerCase()));
}

test("the repo tree holds agents, commands and skills to check", () => {
  assert.ok(expectedAgents.length > 0, "no .opencode/agents/*.md found");
  assert.ok(expectedCommands.length > 0, "no .opencode/command(s)/*.md found");
  assert.ok(expectedSkills.length > 0, "no .opencode/skills/*/SKILL.md found");
});

test("the pinned v2 CLI loads the repo's agents, commands and skills", { timeout: 180_000 }, async () => {
  const port = await unusedLocalPort();
  const password = "opencode-v2-load-smoke";
  const env = { ...process.env, OPENCODE_PASSWORD: password };
  delete env.OPENCODE_CONFIG;
  delete env.OPENCODE_CONFIG_DIR;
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
    { cwd: repoRoot, env, detached: true, stdio: ["ignore", "pipe", "pipe"] },
  );
  child.stdout.setEncoding("utf8").on("data", () => {});
  child.stderr.setEncoding("utf8").on("data", () => {});

  const auth = "Basic " + Buffer.from("opencode:" + password).toString("base64");
  const get = async (path) => {
    const response = await fetch("http://127.0.0.1:" + port + path, {
      headers: { authorization: auth },
      signal: AbortSignal.timeout(5_000),
    });
    assert.equal(response.status, 200, path + " should answer 200");
    return response.json();
  };

  try {
    const readyBy = Date.now() + 60_000;
    let ready = false;
    while (Date.now() < readyBy && child.exitCode === null) {
      try {
        await get("/api/info");
        ready = true;
        break;
      } catch {
        // The server has not finished starting yet.
      }
      await delay(250);
    }
    assert.ok(ready, "OpenCode v2 server did not become ready; exit=" + child.exitCode);

    // Agents declared in opencode.jsonc, read back from the server's own
    // normalized view of the repo config document.
    const sources = await get("/api/config");
    const repoDoc = (Array.isArray(sources) ? sources : []).find(
      (source) => source?.type === "document" && String(source.path).endsWith(".opencode/opencode.jsonc"),
    );
    assert.ok(repoDoc, "the v2 server should read the repo's .opencode/opencode.jsonc");
    const configAgents = Object.keys(repoDoc.info?.agents ?? repoDoc.info?.agent ?? {});
    assert.ok(configAgents.length > 0, "the repo config should declare agents");
    const wantAgents = [...new Set([...expectedAgents, ...configAgents])];

    let gaps = {};
    const loadedBy = Date.now() + 90_000;
    while (Date.now() < loadedBy) {
      gaps = {
        agents: missing(wantAgents, names(await get("/api/agent"))),
        commands: missing(expectedCommands, names(await get("/api/command"))),
        skills: missing(expectedSkills, names(await get("/api/skill"))),
      };
      if (Object.values(gaps).every((list) => list.length === 0)) break;
      await delay(1_000);
    }
    assert.deepEqual(gaps, { agents: [], commands: [], skills: [] }, "every repo agent, command and skill should load");
  } finally {
    try {
      process.kill(-child.pid, "SIGTERM");
    } catch {
      child.kill("SIGTERM");
    }
    await new Promise((resolve) => {
      if (child.exitCode !== null) return resolve();
      const timer = setTimeout(() => {
        try {
          process.kill(-child.pid, "SIGKILL");
        } catch {
          child.kill("SIGKILL");
        }
        resolve();
      }, 5_000);
      child.once("exit", () => {
        clearTimeout(timer);
        resolve();
      });
    });
  }
});
