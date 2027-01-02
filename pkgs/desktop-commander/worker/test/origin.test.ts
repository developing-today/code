import { afterEach, describe, expect, it, vi } from "vitest";
import worker, { type Env } from "../src/index";
import { sha256Hex } from "../src/oauth";
import { MemoryKV } from "./memory-kv";

// Oracle: the front-door admission model is URL.origin === the fixed OAuth
// issuer, independent of method, route, credentials and forwarding headers.
// Rejection is 421 with no redirect, body consumption, KV access or fetch.
// The route table also records the existing canonical statuses/side effects;
// oauth.test.ts remains the oracle for the full signed Access/PKCE flow.
const CANONICAL = "https://commander.security.cab";
const MACHINE_TOKEN = "origin-test-machine-bearer";
const OAUTH_TOKEN = "origin-test-oauth-bearer";

interface RouteCase {
  name: string;
  path: string;
  method?: string;
  headers?: Record<string, string>;
  body?: string;
  status: number;
  gets?: number;
  puts?: number;
  fetches?: number;
}

const routes: RouteCase[] = [
  { name: "version", path: "/version", status: 200 },
  { name: "version POST", path: "/version", method: "POST", status: 405 },
  { name: "health", path: "/healthz", status: 200 },
  { name: "resource discovery", path: "/.well-known/oauth-protected-resource", status: 200 },
  { name: "MCP resource discovery", path: "/.well-known/oauth-protected-resource/mcp", status: 200 },
  { name: "server discovery", path: "/.well-known/oauth-authorization-server", status: 200 },
  {
    name: "registration",
    path: "/register",
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({ redirect_uris: ["https://client.example/callback"] }),
    status: 201,
    puts: 1,
  },
  { name: "registration GET", path: "/register", status: 405 },
  {
    name: "authorize GET",
    path: "/authorize?client_id=client&response_type=code&state=keep",
    status: 403,
  },
  {
    name: "authorize POST",
    path: "/authorize",
    method: "POST",
    headers: { "content-type": "application/x-www-form-urlencoded" },
    body: "nonce=pending&decision=approve",
    status: 403,
  },
  { name: "authorize PUT", path: "/authorize", method: "PUT", status: 405 },
  {
    name: "token",
    path: "/token",
    method: "POST",
    headers: { "content-type": "application/x-www-form-urlencoded" },
    body: "grant_type=authorization_code&code=unknown&client_id=client&redirect_uri=https%3A%2F%2Fclient.example%2Fcallback&code_verifier=verifier",
    status: 400,
    gets: 1,
  },
  { name: "token GET", path: "/token", status: 405 },
  { name: "MCP anonymous", path: "/mcp", status: 401 },
  {
    name: "MCP invalid bearer",
    path: "/mcp",
    headers: { authorization: "Bearer invalid" },
    status: 401,
    gets: 1,
  },
  {
    name: "MCP machine bearer",
    path: "/mcp?session=keep",
    method: "POST",
    headers: { authorization: `Bearer ${MACHINE_TOKEN}`, "content-type": "application/json" },
    body: JSON.stringify({ jsonrpc: "2.0", id: 1, method: "tools/list" }),
    status: 200,
    // Machine bearer is checked before the OAuth KV lookup (#37270):
    // zero KV reads.
    fetches: 1,
  },
  {
    name: "MCP OAuth bearer",
    path: "/mcp",
    headers: { authorization: `Bearer ${OAUTH_TOKEN}` },
    status: 200,
    gets: 1,
    fetches: 1,
  },
  { name: "OPTIONS MCP", path: "/mcp", method: "OPTIONS", status: 401 },
  { name: "OPTIONS health", path: "/healthz", method: "OPTIONS", status: 200 },
  { name: "OPTIONS unknown", path: "/unknown", method: "OPTIONS", status: 404 },
  { name: "HEAD version", path: "/version", method: "HEAD", status: 405 },
  { name: "unknown", path: "/unknown", status: 404 },
];

const rejectedOrigins = [
  "https://desktop-commander.example.workers.dev",
  "https://other.example",
  "http://commander.security.cab",
  "https://commander.security.cab:8443",
  "https://commander.security.cab.",
  "https://commander.security.cab.other.example",
];

const headerCases: { name: string; headers: Record<string, string> }[] = [
  { name: "no forwarding headers", headers: {} },
  {
    name: "spoofed canonical headers",
    headers: {
      host: "commander.security.cab",
      forwarded: 'for=192.0.2.1;host="commander.security.cab";proto=https',
      "x-forwarded-host": "commander.security.cab",
      "x-forwarded-proto": "https",
      "x-forwarded-port": "443",
      "x-original-url": `${CANONICAL}/mcp`,
    },
  },
];

async function fixture() {
  const kv = new MemoryKV();
  await kv.put(
    `at:${await sha256Hex(OAUTH_TOKEN)}`,
    JSON.stringify({
      client_id: "client",
      scope: "mcp",
      exp: Math.floor(Date.now() / 1000) + 3600,
    }),
  );
  const get = vi.spyOn(kv, "get");
  const put = vi.spyOn(kv, "put");
  const del = vi.spyOn(kv, "delete");
  const upstream = vi.fn(
    async (_input: unknown, _init?: RequestInit) =>
      new Response("bridge response", {
        headers: { "mcp-session-id": "origin-test-session" },
      }),
  );
  vi.stubGlobal("fetch", upstream);
  const env: Env = {
    BRIDGE_BASE: "https://commander-link.security.cab",
    ACCESS_CLIENT_ID: "bridge-id",
    ACCESS_CLIENT_SECRET: "bridge-secret",
    MACHINE_BEARER: MACHINE_TOKEN,
    ACCESS_AUD: "authorize-app-aud",
    ACCESS_TEAM_DOMAIN: "team.example.com",
    VERSION: "origin-test-version",
    OAUTH_KV: kv as unknown as KVNamespace,
    REGISTRATION_LIMITER: { limit: async () => ({ success: true }) },
  };
  return { env, get, put, del, upstream };
}

function requestFor(origin: string, route: RouteCase, extraHeaders: Record<string, string>): Request {
  return new Request(`${origin}${route.path}`, {
    method: route.method ?? "GET",
    body: route.body,
    headers: { ...route.headers, ...extraHeaders },
  });
}

afterEach(() => {
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

describe.each(rejectedOrigins)("noncanonical origin %s", (origin) => {
  describe.each(headerCases)("$name", ({ headers }) => {
    it.each(routes)("rejects $name before routing or side effects (admission-model oracle)", async (route) => {
      const { env, get, put, del, upstream } = await fixture();
      const request = requestFor(origin, route, headers);
      const response = await worker.fetch(request, env);
      expect(response.status).toBe(421);
      expect(response.headers.get("location")).toBeNull();
      expect(request.bodyUsed).toBe(false);
      expect(get).not.toHaveBeenCalled();
      expect(put).not.toHaveBeenCalled();
      expect(del).not.toHaveBeenCalled();
      expect(upstream).not.toHaveBeenCalled();
    });
  });
});

const canonicalOrigins: Array<{ name: string; origin: string; headers: Record<string, string> }> = [
  { name: "canonical", origin: CANONICAL, headers: {} },
  { name: "normalized default HTTPS port", origin: `${CANONICAL}:443`, headers: {} },
  {
    name: "canonical URL with misleading headers",
    origin: CANONICAL,
    headers: {
      host: "other.example",
      forwarded: "host=other.example;proto=http",
      "x-forwarded-host": "other.example",
      "x-forwarded-proto": "http",
    },
  },
];

describe.each(canonicalOrigins)("$name", ({ origin, headers }) => {
  it.each(routes)("retains $name behavior (canonical route-table oracle)", async (route) => {
    const { env, get, put, del, upstream } = await fixture();
    const response = await worker.fetch(requestFor(origin, route, headers), env);
    expect(response.status).toBe(route.status);
    expect(get).toHaveBeenCalledTimes(route.gets ?? 0);
    expect(put).toHaveBeenCalledTimes(route.puts ?? 0);
    expect(del).not.toHaveBeenCalled();
    expect(upstream).toHaveBeenCalledTimes(route.fetches ?? 0);
    if (route.fetches) {
      expect(response.headers.get("mcp-session-id")).toBe("origin-test-session");
      expect(await response.text()).toBe("bridge response");
      expect(String(upstream.mock.calls[0][0])).toBe(`https://commander-link.security.cab${route.path}`);
    }
  });
});
