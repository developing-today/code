// Exercise the documented entry command, including graceful shutdown.
// The local development certificate applies only to this loopback client.
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { createInterface } from "node:readline";
import { request } from "playwright-core";

const state = await mkdtemp(join(tmpdir(), "launchpad-cli-"));
const port = "18971";
const home = "https://127.0.0.1:" + port;
const child = spawn(process.execPath, ["scripts/local-launchpad.mjs", port], {
  env: { PATH: process.env.PATH, HOME: state, ID_LOCAL_STATE: state },
  stdio: ["ignore", "pipe", "inherit"],
});
const exited = once(child, "exit");
const deadline = setTimeout(() => child.kill("SIGKILL"), 30_000);
const lines = createInterface({ input: child.stdout });
const client = await request.newContext({ ignoreHTTPSErrors: true });
try {
  let ready = false;
  for await (const line of lines) {
    if (line === "Local Launchpad " + home + "/try/store/") { ready = true; break; }
  }
  assert.ok(ready);
  assert.equal((await (await client.get(home + "/version")).json()).version, "local");
  assert.equal((await client.get(home + "/try/store/")).status(), 200);
  assert.equal((await client.get(home + "/try/store/api")).status(), 200);
  const response = await client.get(home + "/version", { headers: { origin: "https://example.org" } });
  assert.equal(response.status(), 403);
  child.kill("SIGINT");
  // The pinned local runtime handles Ctrl+C itself with status 128 + SIGINT.
  assert.deepEqual(await exited, [130, null]);
  console.log("PASS local CLI, loopback Store API, foreign origin refusal and Ctrl+C exit");
} finally {
  if (child.exitCode === null && child.signalCode === null) child.kill("SIGKILL");
  await exited;
  clearTimeout(deadline);
  await client.dispose();
  await rm(state, { recursive: true, force: true });
}
