import { afterAll, expect, spyOn, test } from "bun:test";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { GitHubClient } from "../src/github.ts";
import { OpenCodeClient } from "../src/opencode.ts";
import { QueueClient } from "../src/queue.ts";

const state = mkdtempSync(join(tmpdir(), "pm-dispatch-http-idempotency-"));
const priorEnv = {
  apiToken: process.env.DISPATCH_API_TOKEN,
  brokerToken: process.env.QUEUE_BROKER_TOKEN,
  worktreeRoot: process.env.PM_DISPATCH_WORKTREE_ROOT,
  idempotencyDir: process.env.PM_DISPATCH_SESSION_IDEMPOTENCY_DIR,
};
process.env.DISPATCH_API_TOKEN = "idempotency-http-test";
process.env.QUEUE_BROKER_TOKEN = "idempotency-test-broker";
process.env.PM_DISPATCH_WORKTREE_ROOT = "off";
process.env.PM_DISPATCH_SESSION_IDEMPOTENCY_DIR = state;

// The dispatch suite loads server.ts with other fixtures too. A query gives
// this test a fresh handler/config instance with the environment above.
const serverModuleUrl = new URL("../src/server.ts", import.meta.url);
serverModuleUrl.searchParams.set("test-instance", "session-idempotency");
const { handler } = await import(serverModuleUrl.href);
if (priorEnv.apiToken === undefined) delete process.env.DISPATCH_API_TOKEN;
else process.env.DISPATCH_API_TOKEN = priorEnv.apiToken;
if (priorEnv.brokerToken === undefined) delete process.env.QUEUE_BROKER_TOKEN;
else process.env.QUEUE_BROKER_TOKEN = priorEnv.brokerToken;
if (priorEnv.worktreeRoot === undefined) delete process.env.PM_DISPATCH_WORKTREE_ROOT;
else process.env.PM_DISPATCH_WORKTREE_ROOT = priorEnv.worktreeRoot;
if (priorEnv.idempotencyDir === undefined) delete process.env.PM_DISPATCH_SESSION_IDEMPOTENCY_DIR;
else process.env.PM_DISPATCH_SESSION_IDEMPOTENCY_DIR = priorEnv.idempotencyDir;

const calls = { issues: 0, tasks: 0, sessions: 0 };
const spies = [
  spyOn(GitHubClient.prototype, "createIssue").mockImplementation(async () => ({
    number: ++calls.issues,
    url: "https://github.com/developing-today/code/issues/" + calls.issues,
  })),
  spyOn(GitHubClient.prototype, "comment").mockResolvedValue(undefined),
  spyOn(GitHubClient.prototype, "addLabels").mockResolvedValue(undefined),
  spyOn(QueueClient.prototype, "enqueue").mockImplementation(async (_packet, _repo) => ({
    id: ++calls.tasks,
    queue: "repo-health-code-pilot",
    status: "queued",
    dedupe_key: "dispatch-" + calls.tasks,
  })),
  spyOn(QueueClient.prototype, "claimTask").mockImplementation(async (task) => task),
  spyOn(OpenCodeClient.prototype, "createSession").mockImplementation(async () => ({
    id: "ses_http_" + ++calls.sessions,
  })),
  spyOn(OpenCodeClient.prototype, "sendPrompt").mockResolvedValue(undefined),
];

afterAll(() => {
  for (const spy of spies) spy.mockRestore();
  rmSync(state, { recursive: true, force: true });
});

function request(key: string, prompt: string) {
  return new Request("http://dispatch/v1/sessions", {
    method: "POST",
    headers: {
      authorization: "Bearer idempotency-http-test",
      "content-type": "application/json",
      "idempotency-key": key,
    },
    body: JSON.stringify({ repo: "developing-today/code", title: "retry test", prompt, issue: true, wait: true }),
  });
}

test("HTTP lost-response retry replays one issue, task and session; different keys split and changed bodies conflict", async () => {
  const first = await handler(request("http-run-attempt-1", "fix the retry bug"));
  expect(first.status).toBe(201);
  const original = await first.json();

  // Discard the first response to model a gateway 502 after server commit.
  const retry = await handler(request("http-run-attempt-1", "fix the retry bug"));
  expect(retry.status).toBe(201);
  expect(await retry.json()).toEqual(original);
  expect(calls).toEqual({ issues: 1, tasks: 1, sessions: 1 });

  const conflict = await handler(request("http-run-attempt-1", "different request"));
  expect(conflict.status).toBe(409);
  expect(calls).toEqual({ issues: 1, tasks: 1, sessions: 1 });

  const independent = await handler(request("http-run-attempt-2", "fix the retry bug"));
  expect(independent.status).toBe(201);
  expect(calls).toEqual({ issues: 2, tasks: 2, sessions: 2 });
});
