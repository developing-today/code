// Failing-first contract for the edge's OIDC-authenticated route flip.
import { describe, expect, test } from "bun:test";
import { verifyRouteFlipToken } from "./deploy-route-flip.ts";
import { flipRoutes } from "./route-state.ts";
import { signer } from "../../test/support.ts";

const sha = "a".repeat(40);
const workflowRef = "developing-today/code/.github/workflows/pm-console-edge-deploy.yml@refs/heads/main";

async function makeClaims(overrides: Record<string, unknown> = {}) {
  const key = await signer("route-flip-test");
  const now = Math.floor(Date.now() / 1000);
  const claims = {
    iss: "https://token.actions.githubusercontent.com",
    aud: "pm-route-flip",
    exp: now + 300,
    nbf: now - 5,
    repository: "developing-today/code",
    ref: "refs/heads/main",
    workflow_ref: workflowRef,
    sha,
    ...overrides,
  };
  return { key, token: await key.sign(claims), claims };
}

describe("route flip release identity", () => {
  test("accepts the signed main edge workflow only for the exact deployed SHA", async () => {
    const { key, token } = await makeClaims();
    await expect(
      verifyRouteFlipToken(token, {
        version: sha,
        jwksSource: async () => ({ keys: [key.jwk] }),
      }),
    ).resolves.toMatchObject({ repository: "developing-today/code", sha, workflow_ref: workflowRef });
  });

  test.each([
    ["foreign repository", { repository: "someone/else" }],
    ["non-main ref", { ref: "refs/heads/feature" }],
    ["different workflow", { workflow_ref: "developing-today/code/.github/workflows/other.yml@refs/heads/main" }],
    ["different SHA", { sha: "b".repeat(40) }],
    ["expired token", { exp: 1 }],
    ["wrong audience", { aud: "pm-dispatch" }],
  ])("rejects %s before a route change", async (_label, overrides) => {
    const { key, token } = await makeClaims(overrides);
    await expect(
      verifyRouteFlipToken(token, {
        version: sha,
        jwksSource: async () => ({ keys: [key.jwk] }),
      }),
    ).rejects.toThrow();
  });
});

test("one route flip commits exactly the requested M1 surfaces", () => {
  const next = flipRoutes({}, ["health", "pages", "projects", "not-found"], "hosted");
  expect(Object.keys(next).sort()).toEqual(["health", "not-found", "pages", "projects"]);
  expect(Object.values(next).every((entry) => entry.tier === "hosted" && !entry.degraded)).toBe(true);
  expect(() => flipRoutes(next, ["not-a-surface"], "hosted")).toThrow();
});
