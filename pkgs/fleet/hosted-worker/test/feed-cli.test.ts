// Feed CLI tests (worker-route fix, 2026-12-11). Oracle: the
// seat's egress drops individual connection attempts while the
// door stays healthy; feed-cli must retry transport failures
// and still deliver the door's answer, and must fail (exit 1)
// when every attempt dies. The door's own wire behaviour is
// covered by feed-door.test.ts; here a loopback stub stands in
// for the door so transport behaviour is the only variable —
// it kills the first N connections without an HTTP answer,
// then serves a fixed health body to requests carrying the
// door token (passed by env, exactly as the seat resolves it).

import assert from "node:assert/strict";
import { execFile } from "node:child_process";
import { createServer, type Server } from "node:http";
import { dirname, join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { promisify } from "node:util";

const execFileAsync = promisify(execFile);
const CLI = join(dirname(fileURLToPath(import.meta.url)), "..", "feed-cli.ts");
const DOOR_TOKEN = "<redacted>";
const HEALTH_BODY = { found: true, state: "fresh", ageMs: 42, generatedAt: "2026-12-11T06:00:00.000Z" };

async function serveStubDoor(
  failFirst: number,
): Promise<{ base: string; close: () => Promise<void>; seen: () => number }> {
  let seen = 0;
  const server: Server = createServer((req, res) => {
    seen += 1;
    if (seen <= failFirst) {
      req.socket.destroy();
      return;
    }
    if (req.headers.authorization !== `Bearer ${DOOR_TOKEN}`) {
      res.writeHead(401, { "content-type": "application/json" });
      res.end(JSON.stringify({ error: "unauthorized" }));
      return;
    }
    res.writeHead(200, { "content-type": "application/json" });
    res.end(JSON.stringify(HEALTH_BODY));
  });
  await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", resolve));
  const address = server.address();
  if (!address || typeof address === "string") throw new Error("test server has no port");
  return {
    base: `http://127.0.0.1:${address.port}`,
    close: () => new Promise<void>((resolve) => server.close(() => resolve())),
    seen: () => seen,
  };
}

interface CliRun {
  code: number;
  stdout: string;
  stderr: string;
}

async function runCli(args: string[], env: Record<string, string>): Promise<CliRun> {
  try {
    const { stdout, stderr } = await execFileAsync(process.execPath, ["--experimental-transform-types", CLI, ...args], {
      env: { ...process.env, ...env },
      timeout: 60_000,
    });
    return { code: 0, stdout, stderr };
  } catch (e) {
    const err = e as { code?: number; stdout?: string; stderr?: string };
    return { code: err.code ?? -1, stdout: err.stdout ?? "", stderr: err.stderr ?? "" };
  }
}

test("feed health retries transport failures and succeeds when the door answers", async () => {
  const server = await serveStubDoor(2);
  try {
    const run = await runCli(["health"], { FEED_DOOR_URL: server.base, FEED_DOOR_TOKEN: DOOR_TOKEN });
    assert.equal(run.code, 0, run.stderr);
    assert.deepEqual(JSON.parse(run.stdout), HEALTH_BODY);
    assert.equal(server.seen(), 3);
  } finally {
    await server.close();
  }
});

test("feed health still fails when every attempt dies in transport", async () => {
  const server = await serveStubDoor(Number.MAX_SAFE_INTEGER);
  try {
    const run = await runCli(["health"], { FEED_DOOR_URL: server.base, FEED_DOOR_TOKEN: DOOR_TOKEN });
    assert.equal(run.code, 1, run.stdout);
    assert.match(run.stderr, /door unreachable/);
    assert.equal(server.seen(), 3);
  } finally {
    await server.close();
  }
});
