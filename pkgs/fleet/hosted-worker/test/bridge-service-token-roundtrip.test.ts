// Bridge-door service-token round-trip (#14951 CF-11). Oracle: the
// recorded next slice on #14951 (lane code-g's correction, 2026-11-27)
// — after #14978 / PR #15551, an opaque service token is validated
// against the tenancy directory alone (SHA-256 lookup, route scope,
// active flag), so the hosted bridge door's live round trip runs on
// a bridge-scoped service token in a deployment with NO RP issuer
// configured (#9077 is still design-stage). bridge.test.ts covers
// only the RP-signed JWT caller; queue-service-token-roundtrip
// .test.ts pins this same auth route for the queue door. This file
// pins it for the bridge door: the full send/agents/messages
// round-trip through the binding as service:pm-stack, with the
// fail-closed refusals named — a JWT-shaped caller gets the 503 of
// the unconfigured issuer, a token scoped to other doors gets the
// 403 of route scope (in both directions), an inactive token the
// 403 of the active flag, and an unknown token the 401. The bridge
// here is the same recording stand-in binding as bridge.test.ts;
// every credential in it is a fixture, never a real one.

import assert from "node:assert/strict";
import { test } from "node:test";
import { sha256Hex } from "../src/auth.ts";
import { BindingBridgeSurface } from "../src/bridge.ts";
import { configFromEnv } from "../src/config.ts";
import { dispatch } from "../src/router.ts";
import { bearerReq, BINDING_A } from "./helpers.ts";

const PM_TOKEN = "p".repeat(43);

export const BRIDGE_SERVICE_TOKEN = "svc-token-for-bridge-door-a-0123456789abcdef";
const QUEUE_ONLY_TOKEN = "svc-token-for-queue-only-a-0123456789abcdef";
const INACTIVE_BRIDGE_TOKEN = "svc-token-for-bridge-inactive-0123456789abc";

/** The tenancy fixture for the no-RP deployment: no subjects at all
 * (no RP caller can exist), three service tokens — bridge-scoped
 * and active, queue-scoped (the cross-door refusal), bridge-scoped
 * but inactive (the active-flag refusal). */
const fixture = JSON.stringify({
  subjects: [],
  service_tokens: [
    {
      sha256: await sha256Hex(BRIDGE_SERVICE_TOKEN),
      binding_id: BINDING_A,
      routes: ["bridge"],
      active: true,
      label: "bridge-door-roundtrip-probe",
    },
    {
      sha256: await sha256Hex(QUEUE_ONLY_TOKEN),
      binding_id: BINDING_A,
      routes: ["queue"],
      active: true,
      label: "queue-only-cross-check",
    },
    {
      sha256: await sha256Hex(INACTIVE_BRIDGE_TOKEN),
      binding_id: BINDING_A,
      routes: ["bridge"],
      active: false,
      label: "bridge-door-inactive",
    },
  ],
});

/** The deployment under test: tenancy directory + the PM credential
 * by name, and deliberately NO RP_ISSUER — the #14951 live shape. */
const config = configFromEnv({ TENANCY_FIXTURE_JSON: fixture, BRIDGE_PM_TOKEN: PM_TOKEN });

/** The bridge binding, standing in: records requests, answers as
 * the bridge does (its send/agents/messages shapes). */
function fakeBridge() {
  const calls: { method: string; url: string; body?: unknown }[] = [];
  const binding = {
    async fetch(request: Request): Promise<Response> {
      const text = request.method === "POST" ? await request.text() : "";
      calls.push({
        method: request.method,
        url: request.url,
        ...(text === "" ? {} : { body: JSON.parse(text) }),
      });
      if (request.url.endsWith("/send")) {
        return Response.json({ messages: [], fleet: [{ id: 5, agent: "felix-1" }] }, { status: 201 });
      }
      if (request.url.endsWith("/agents")) {
        return Response.json({ agents: [{ name: "felix-1", groups: ["muse"] }] });
      }
      return Response.json({ messages: [{ id: 5, body: "earlier" }] });
    },
  };
  return { calls, binding };
}

function bridgeDeps() {
  const fake = fakeBridge();
  return { deps: { config, bridge: new BindingBridgeSurface(fake.binding, PM_TOKEN) }, calls: fake.calls };
}

test("the deployment premise: tenancy configured, no RP issuer, service auth on", async () => {
  assert.equal(config.rp, null);
  assert.equal(config.serviceAuthConfigured, true);
  const res = await dispatch(new Request("https://fleet-hosted.test/health"), bridgeDeps().deps);
  assert.equal(res.status, 200);
  const auth = ((await res.json()) as { auth: Record<string, boolean> }).auth;
  assert.equal(auth.rp_configured, false);
  assert.equal(auth.tenancy_configured, true);
  assert.equal(auth.service_auth_configured, true);
});

test("the bridge-scoped service token round-trips send, agents and messages with no RP issuer", async () => {
  const { deps, calls } = bridgeDeps();
  const send = await dispatch(
    bearerReq("/v1/bridge/send", BRIDGE_SERVICE_TOKEN, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ to: ["agent:felix-1", "group:muse"], body: "from the service", kind: "command" }),
    }),
    deps,
  );
  assert.equal(send.status, 201);
  assert.deepEqual(((await send.json()) as { fleet: unknown[] }).fleet, [{ id: 5, agent: "felix-1" }]);

  const agents = await dispatch(bearerReq("/v1/bridge/agents", BRIDGE_SERVICE_TOKEN), deps);
  assert.equal(agents.status, 200);
  assert.deepEqual(((await agents.json()) as { agents: unknown[] }).agents, [{ name: "felix-1", groups: ["muse"] }]);

  const log = await dispatch(bearerReq("/v1/bridge/messages?limit=5&order=desc", BRIDGE_SERVICE_TOKEN), deps);
  assert.equal(log.status, 200);
  assert.deepEqual(((await log.json()) as { messages: unknown[] }).messages, [{ id: 5, body: "earlier" }]);

  assert.deepEqual(
    calls.map((c) => `${c.method} ${c.url}`),
    [
      `POST https://bridge.internal/fleet/${PM_TOKEN}/send`,
      `GET https://bridge.internal/fleet/${PM_TOKEN}/agents`,
      `GET https://bridge.internal/fleet/${PM_TOKEN}/messages?limit=5&order=desc`,
    ],
  );
  assert.deepEqual(calls[0].body, {
    agent: "pm-stack",
    to: ["agent:felix-1", "group:muse"],
    body: "from the service",
    kind: "command",
  });
});

test("a JWT-shaped caller fails closed 503 in the no-RP deployment, and never reaches the bridge", async () => {
  const { deps, calls } = bridgeDeps();
  const res = await dispatch(bearerReq("/v1/bridge/agents", "aaa.bbb.ccc"), deps);
  assert.equal(res.status, 503);
  assert.equal(((await res.json()) as { error: string }).error, "auth_not_configured");
  assert.equal(calls.length, 0);
});

test("a token scoped to other doors is refused on the bridge door, and never reaches the bridge", async () => {
  const { deps, calls } = bridgeDeps();
  const res = await dispatch(
    bearerReq("/v1/bridge/send", QUEUE_ONLY_TOKEN, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ to: ["agent:felix-1"], body: "never sent" }),
    }),
    deps,
  );
  assert.equal(res.status, 403);
  assert.equal(((await res.json()) as { error: string }).error, "service_token_route_scope");
  assert.equal(calls.length, 0);
});

test("the bridge-scoped token is refused on other doors: route scope is enforced in both directions", async () => {
  const { deps } = bridgeDeps();
  const res = await dispatch(
    bearerReq("/v1/queue/enqueue", BRIDGE_SERVICE_TOKEN, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({}),
    }),
    deps,
  );
  assert.equal(res.status, 403);
  assert.equal(((await res.json()) as { error: string }).error, "service_token_route_scope");
});

test("an inactive bridge-scoped token is refused with the active flag named", async () => {
  const { deps, calls } = bridgeDeps();
  const res = await dispatch(bearerReq("/v1/bridge/agents", INACTIVE_BRIDGE_TOKEN), deps);
  assert.equal(res.status, 403);
  assert.equal(((await res.json()) as { error: string }).error, "service_token_inactive");
  assert.equal(calls.length, 0);
});

test("an unknown opaque token is refused 401, and never reaches the bridge", async () => {
  const { deps, calls } = bridgeDeps();
  const res = await dispatch(bearerReq("/v1/bridge/agents", "svc-token-that-is-not-recorded-0123456789"), deps);
  assert.equal(res.status, 401);
  assert.equal(((await res.json()) as { error: string }).error, "invalid_token");
  assert.equal(calls.length, 0);
});
