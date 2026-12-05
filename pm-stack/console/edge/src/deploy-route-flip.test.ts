// Failing-first contract for the edge's OIDC-authenticated route flip.
import { describe, expect, test } from "bun:test";
import { handleDeployRouteFlip, verifyRouteFlipToken } from "./deploy-route-flip.ts";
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
  const next = flipRoutes({}, ["pages", "projects", "not-found"], "hosted");
  expect(Object.keys(next).sort()).toEqual(["not-found", "pages", "projects"]);
  expect(Object.values(next).every((entry) => entry.tier === "hosted" && !entry.degraded)).toBe(true);
  expect(() => flipRoutes(next, ["bad/path"], "hosted")).toThrow();
});

test("only an exact-SHA OIDC release on workers.dev can invoke the route flip", async () => {
  const { key, token } = await makeClaims();
  const flips: unknown[] = [];
  const deps = {
    publicHost: "pm.security.cab",
    version: sha,
    jwksSource: async () => ({ keys: [key.jwk] }),
    flip: async (surfaces: readonly string[], tier: "hosted" | "tunnel") => {
      flips.push({ surfaces, tier });
      return { ok: true };
    },
  };
  const request = (host: string, method = "POST", bodySha = sha) =>
    (() => {
      const body = method === "POST" ? JSON.stringify({ sha: bodySha }) : undefined;
      return new Request(`https://${host}/internal/deploy-route-flip`, {
        method,
        headers: {
          authorization: `Bearer ${token}`,
          "content-type": "application/json",
          ...(body === undefined ? {} : { "content-length": String(body.length) }),
        },
        body,
      });
    })();

  expect((await handleDeployRouteFlip(request("pm-console-edge.account.workers.dev"), deps))?.status).toBe(200);
  expect(flips).toHaveLength(1);
  expect(flips[0]).toEqual({ surfaces: ["pages", "projects", "not-found"], tier: "hosted" });
  expect((await handleDeployRouteFlip(request("pm.security.cab"), deps))?.status).toBe(404);
  expect(
    (await handleDeployRouteFlip(request("pm-console-edge.account.workers.dev", "POST", "b".repeat(40)), deps))?.status,
  ).toBe(409);
  expect((await handleDeployRouteFlip(request("pm-console-edge.account.workers.dev", "GET"), deps))?.status).toBe(404);
  expect(flips).toHaveLength(1);
});

test("the public callback bounds requests before parsing or fetching signing keys", async () => {
  const { key, token } = await makeClaims();
  let jwksReads = 0;
  const deps = {
    publicHost: "pm.security.cab",
    version: sha,
    jwksSource: async () => {
      jwksReads++;
      return { keys: [key.jwk] };
    },
    flip: async () => ({ ok: true }),
  };
  const largeBody = "x".repeat(1_025);
  const oversized = await handleDeployRouteFlip(
    new Request("https://pm-console-edge.account.workers.dev/internal/deploy-route-flip", {
      method: "POST",
      headers: { authorization: `Bearer ${token}`, "content-length": String(largeBody.length) },
      body: largeBody,
    }),
    deps,
  );
  expect(oversized?.status).toBe(413);
  expect(jwksReads).toBe(0);

  const unauthenticated = await handleDeployRouteFlip(
    new Request("https://pm-console-edge.account.workers.dev/internal/deploy-route-flip", {
      method: "POST",
      headers: { "content-length": "10" },
      body: "{not json}",
    }),
    deps,
  );
  expect(unauthenticated?.status).toBe(401);
  expect(jwksReads).toBe(0);
});
