import { expect, test } from "bun:test";
import { readWithTailnetFallback } from "../public/tailnet-fallback.js";
import { stripTailscaleIdentity } from "../edge/src/entry.ts";
import { withTailnetCors } from "../src/server.ts";

const PRIMARY = "https://pm.security.cab";
const TAILNET = "https://amd-6.raptor-pumpkinseed.ts.net";

test("a failed canonical API read retries the same path over owner tailnet HTTPS", async () => {
  const calls: { url: string | URL | Request; init?: RequestInit }[] = [];
  const fetchImpl = async (url: string | URL | Request, init?: RequestInit) => {
    calls.push({ url, init });
    return calls.length === 1
      ? new Response("offline copy", { status: 200, headers: { "x-pm-offline": "1" } })
      : Response.json({ source: "tailnet" });
  };
  const response = await readWithTailnetFallback(
    "/console/api/doc/core?fresh=1",
    { headers: { "If-None-Match": "cached-tag", "X-PM-Probe": "1" } },
    { primaryOrigin: PRIMARY, tailnetOrigin: TAILNET, fetchImpl },
  );

  expect(await response.json()).toEqual({ source: "tailnet" });
  expect(calls).toHaveLength(2);
  expect(calls[0]?.url).toBe("/console/api/doc/core?fresh=1");
  expect(calls[1]?.url).toBe(`${TAILNET}/console/api/doc/core?fresh=1`);
  expect(calls[1]?.init).toMatchObject({ method: "GET", mode: "cors", credentials: "omit", cache: "no-store" });
  expect(calls[1]?.init?.headers).toBeUndefined();
});

test("a network failure falls to tailnet, but a 4xx response stays on the canonical route", async () => {
  let attempts = 0;
  const downThenUp = await readWithTailnetFallback(
    "/console/api/me",
    {},
    {
      primaryOrigin: PRIMARY,
      tailnetOrigin: TAILNET,
      fetchImpl: async () => {
        attempts++;
        if (attempts === 1) throw new Error("edge unavailable");
        return Response.json({ source: "tailnet" });
      },
    },
  );
  expect(await downThenUp.json()).toEqual({ source: "tailnet" });
  expect(attempts).toBe(2);

  attempts = 0;
  const denied = await readWithTailnetFallback(
    "/console/api/me",
    {},
    {
      primaryOrigin: PRIMARY,
      tailnetOrigin: TAILNET,
      fetchImpl: async () => {
        attempts++;
        return new Response("not signed in", { status: 401 });
      },
    },
  );
  expect(denied.status).toBe(401);
  expect(attempts).toBe(1);
});

test("writes, non-console URLs and non-HTTPS tailnet origins never fall back", async () => {
  const calls: string[] = [];
  const fetchImpl = async (url: string | URL | Request) => {
    calls.push(String(url));
    return new Response("failed", { status: 503 });
  };
  for (const [url, init, tailnetOrigin] of [
    ["/console/api/action", { method: "POST", body: "{}" }, TAILNET],
    ["/api/projects.json", {}, TAILNET],
    ["/console/api/me", {}, "http://amd-6.raptor-pumpkinseed.ts.net"],
  ] as [string, RequestInit, string][]) {
    const response = await readWithTailnetFallback(url, init, {
      primaryOrigin: PRIMARY,
      tailnetOrigin,
      fetchImpl,
    });
    expect(response.status).toBe(503);
  }
  expect(calls).toEqual([
    "/console/api/action",
    "/api/projects.json",
    "/console/api/me",
  ]);
});

test("only the canonical page origin can read an authenticated tailnet response", () => {
  const request = (origin: string, host = "amd-6.raptor-pumpkinseed.ts.net:443") =>
    new Request("https://amd-6.raptor-pumpkinseed.ts.net/console/api/me", {
      headers: { origin, host, "Tailscale-User-Login": "owner@example.com" },
    });
  const source = Response.json({ owner: true }, { headers: { etag: "read-tag", "x-as-of": "12" } });

  const allowed = withTailnetCors(request(PRIMARY), source.clone(), "127.0.0.1");
  expect(allowed.headers.get("access-control-allow-origin")).toBe(PRIMARY);
  expect(allowed.headers.get("access-control-expose-headers")).toContain("ETag");
  expect(allowed.headers.get("vary")).toContain("Origin");

  expect(withTailnetCors(request("https://evil.example"), source.clone(), "127.0.0.1").headers.get("access-control-allow-origin")).toBeNull();
  expect(withTailnetCors(request(PRIMARY, "pm.security.cab"), source.clone(), "127.0.0.1").headers.get("access-control-allow-origin")).toBeNull();
  expect(withTailnetCors(request(PRIMARY), source.clone(), "100.99.0.1").headers.get("access-control-allow-origin")).toBeNull();
});

test("the public edge strips client-supplied Tailscale identity before proxying to the laptop", () => {
  const request = new Request("https://pm.security.cab/console/api/me", {
    headers: {
      "Tailscale-User-Login": "owner@example.com",
      "Tailscale-User-Name": "Owner",
      "x-request-id": "keep-this",
    },
  });
  const forwarded = stripTailscaleIdentity(request);

  expect(forwarded.headers.has("Tailscale-User-Login")).toBe(false);
  expect(forwarded.headers.has("Tailscale-User-Name")).toBe(false);
  expect(forwarded.headers.get("x-request-id")).toBe("keep-this");
});
