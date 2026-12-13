import { spawnSync } from "node:child_process";
import { resolve } from "node:path";
import { expect, test } from "bun:test";
import { resolveConductorClaimIdentity } from "../client/claim-identity.ts";

const priorSession = "ses_e5df44a0a8af0123456789abcdef";
const currentSession = "ses_e5d92ba7ae1ffe0dNn01l4n1wV";

test("a fresh conductor session gets an identity pair distinct from the prior session", () => {
  // Oracle: the broker binds one worker to each lane; separate sessions
  // must never reuse the prior session's worker/lane pair.
  const prior = resolveConductorClaimIdentity(priorSession);
  const current = resolveConductorClaimIdentity(currentSession);

  expect(current.session_id).toBe(currentSession);
  expect(current.worker).toBe(current.lane);
  expect(current.worker).not.toBe("conductor");
  expect(current.lane).not.toBe("conductor");
  expect(current.worker).not.toBe(prior.worker);
  expect(current.lane).not.toBe(prior.lane);
});

test("a missing current session id fails closed instead of reusing a shared lane", () => {
  expect(() => resolveConductorClaimIdentity(undefined)).toThrow("OPENCODE_SESSION_ID is required");
  expect(() => resolveConductorClaimIdentity("  ")).toThrow("OPENCODE_SESSION_ID is required");
});

test("the identity command prefers the current OpenCode session over a stale Fleet session", () => {
  // Oracle: the returned session stamp and worker/lane pair derive from the
  // fresh OpenCode session; a stale FLEET_SESSION_ID cannot shadow it.
  const result = spawnSync(
    process.execPath,
    [resolve(import.meta.dir, "../client/conductor.ts"), "identity"],
    {
      encoding: "utf8",
      env: {
        PATH: process.env.PATH ?? "",
        HOME: process.env.HOME ?? "",
        OPENCODE_SESSION_ID: currentSession,
        FLEET_SESSION_ID: priorSession,
      },
    },
  );

  expect(result.status).toBe(0, result.stderr);
  const current = resolveConductorClaimIdentity(currentSession);
  expect(JSON.parse(result.stdout)).toEqual(current);
});
