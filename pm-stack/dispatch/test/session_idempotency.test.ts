import { afterEach, expect, test } from "bun:test";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { IdempotencyError, requestDigest, SessionIdempotencyStore } from "../src/session_idempotency.ts";

const directories: string[] = [];
function store(): SessionIdempotencyStore {
  const directory = mkdtempSync(join(tmpdir(), "pm-dispatch-idempotency-"));
  directories.push(directory);
  return new SessionIdempotencyStore(directory);
}

afterEach(() => {
  for (const directory of directories.splice(0)) rmSync(directory, { recursive: true, force: true });
});

test("same key replays one issue, task, session receipt after a lost response", async () => {
  const directory = mkdtempSync(join(tmpdir(), "pm-dispatch-idempotency-"));
  directories.push(directory);
  const firstStore = new SessionIdempotencyStore(directory);
  const body = { repo: "developing-today/code", title: "retry me", issue: true, wait: true };
  const digest = requestDigest(body.repo, body);
  const effects = { issues: 0, tasks: 0, sessions: 0 };
  const execute = async () => {
    effects.issues += 1;
    effects.tasks += 1;
    effects.sessions += 1;
    return {
      status: 201,
      body: { task_id: 41, issue_number: 21835, session_id: "ses_stable" },
    };
  };

  // The caller loses this response after commit, then retries on a fresh
  // store instance as it would after a dispatcher restart.
  const original = await firstStore.run("run-attempt-uuid", body.repo, digest, execute);
  const recovered = await new SessionIdempotencyStore(directory).run("run-attempt-uuid", body.repo, digest, execute);

  expect(recovered).toEqual(original);
  expect(effects).toEqual({ issues: 1, tasks: 1, sessions: 1 });
});

test("different keys create independent dispatch receipts", async () => {
  const idempotency = store();
  const body = { repo: "developing-today/code", title: "same request", issue: true };
  const digest = requestDigest(body.repo, body);
  let sessions = 0;
  const execute = async () => ({ status: 201, body: { session_id: "ses_" + ++sessions } });

  const first = await idempotency.run("dispatch-one", body.repo, digest, execute);
  const second = await idempotency.run("dispatch-two", body.repo, digest, execute);

  expect(first.body).not.toEqual(second.body);
  expect(sessions).toBe(2);
});

test("changed request digest is refused before creating any additional work", async () => {
  const idempotency = store();
  const original = { repo: "developing-today/code", title: "original", issue: true };
  let sideEffects = 0;
  await idempotency.run("fixed-key", original.repo, requestDigest(original.repo, original), async () => {
    sideEffects += 1;
    return { status: 201, body: { task_id: 7 } };
  });

  const changed = { ...original, title: "changed" };
  await expect(
    idempotency.run("fixed-key", changed.repo, requestDigest(changed.repo, changed), async () => {
      sideEffects += 1;
      return { status: 201, body: { task_id: 8 } };
    }),
  ).rejects.toBeInstanceOf(IdempotencyError);
  expect(sideEffects).toBe(1);
});

test("canonical digest ignores object property order", () => {
  expect(requestDigest("repo", { a: 1, b: { x: 2, y: 3 } })).toBe(requestDigest("repo", { b: { y: 3, x: 2 }, a: 1 }));
});

test("pm-dispatch-start passes one idempotency key to the retrying request script", () => {
  const action = readFileSync(
    new URL("../../../.github/actions/pm-dispatch-start/action.yml", import.meta.url),
    "utf8",
  );
  const request = readFileSync(
    new URL("../../../.github/actions/pm-dispatch-start/post-session.sh", import.meta.url),
    "utf8",
  );
  const generated = action.indexOf('idempotency_key="$(python3 -c');
  const requestInvocation = action.indexOf('IDEMPOTENCY_KEY="$idempotency_key"', generated);
  const retryLoop = request.indexOf("while :; do");
  const requestHeader = request.indexOf('-H "Idempotency-Key: $IDEMPOTENCY_KEY"', retryLoop);

  expect(generated).toBeGreaterThan(-1);
  expect(requestInvocation).toBeGreaterThan(generated);
  expect(retryLoop).toBeGreaterThan(-1);
  expect(requestHeader).toBeGreaterThan(retryLoop);
});
