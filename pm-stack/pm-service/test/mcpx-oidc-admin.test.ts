import { afterEach, expect, test } from "bun:test";
import type { ResolvedPrincipal } from "../src/front-door.ts";
import { handleMcpxOidcAdmin, MCPX_OIDC_GRANTS_PATH } from "../src/mcpx-oidc-admin.ts";

const ORIGIN = "https://pm.security.cab";
const PRINCIPAL = {
  accountId: "acct-owner",
  bindingId: "bind-owner",
  providerSub: "sub-owner",
  issuer: "https://accounts.google.com",
  roles: ["owner"],
} as unknown as ResolvedPrincipal;

const originalFetch = globalThis.fetch;

afterEach(() => {
  globalThis.fetch = originalFetch;
});

function makeRegistry(canManage: boolean) {
  return { canManage: () => canManage };
}

function makeEnv(token = "door-token-fixture") {
  return {
    FLEET_HOSTED_BASE: "https://fleet.example.test",
    FLEET_SECRETS_DOOR_TOKEN: token,
  };
}

// Oracle: non-owners are refused with 403 before touching upstream.
test("handleMcpxOidcAdmin rejects unauthorized principals with 403", async () => {
  let fetched = false;
  globalThis.fetch = (async () => {
    fetched = true;
    return new Response("{}");
  }) as unknown as typeof fetch;

  const res = await handleMcpxOidcAdmin(
    new Request(`${ORIGIN}${MCPX_OIDC_GRANTS_PATH}`),
    PRINCIPAL,
    makeRegistry(false),
    ORIGIN,
    makeEnv(),
  );
  expect(res.status).toBe(403);
  expect(await res.json()).toEqual({ error: "forbidden" });
  expect(fetched).toBe(false);
});

// Oracle: missing FLEET_SECRETS_DOOR_TOKEN fails closed with 503.
test("handleMcpxOidcAdmin returns 503 when FLEET_SECRETS_DOOR_TOKEN is missing", async () => {
  let fetched = false;
  globalThis.fetch = (async () => {
    fetched = true;
    return new Response("{}");
  }) as unknown as typeof fetch;

  const res = await handleMcpxOidcAdmin(
    new Request(`${ORIGIN}${MCPX_OIDC_GRANTS_PATH}`),
    PRINCIPAL,
    makeRegistry(true),
    ORIGIN,
    makeEnv("   "),
  );
  expect(res.status).toBe(503);
  expect(await res.json()).toEqual({ error: "oidc_admin_unconfigured" });
  expect(fetched).toBe(false);
});

// Oracle: PUT and DELETE require exact origin === expectedOrigin, x-pm-mcpx-admin: 1,
// same-origin sec-fetch-site (when present), and content-type: application/json on PUT.
test("handleMcpxOidcAdmin enforces strict CSRF origin, header, sec-fetch-site, and content-type checks", async () => {
  let fetched = false;
  globalThis.fetch = (async () => {
    fetched = true;
    return new Response("{}");
  }) as unknown as typeof fetch;

  const putCases: Array<[string, Record<string, string>]> = [
    ["missing origin", { "x-pm-mcpx-admin": "1", "content-type": "application/json" }],
    ["wrong origin", { origin: "https://evil.example", "x-pm-mcpx-admin": "1", "content-type": "application/json" }],
    ["missing x-pm-mcpx-admin", { origin: ORIGIN, "content-type": "application/json" }],
    [
      "cross-site sec-fetch-site",
      { origin: ORIGIN, "x-pm-mcpx-admin": "1", "sec-fetch-site": "cross-site", "content-type": "application/json" },
    ],
    ["missing content-type", { origin: ORIGIN, "x-pm-mcpx-admin": "1" }],
    ["wrong content-type", { origin: ORIGIN, "x-pm-mcpx-admin": "1", "content-type": "text/plain" }],
  ];
  for (const [label, headers] of putCases) {
    const res = await handleMcpxOidcAdmin(
      new Request(`${ORIGIN}${MCPX_OIDC_GRANTS_PATH}`, {
        method: "PUT",
        headers,
        body: JSON.stringify({ id: "grant-1" }),
      }),
      PRINCIPAL,
      makeRegistry(true),
      ORIGIN,
      makeEnv(),
    );
    expect(res.status, label).toBe(403);
    expect(await res.json(), label).toEqual({ error: "invalid_origin_or_header" });
  }

  const deleteCases: Array<[string, Record<string, string>]> = [
    ["delete missing origin", { "x-pm-mcpx-admin": "1" }],
    ["delete wrong origin", { origin: "https://evil.example", "x-pm-mcpx-admin": "1" }],
    ["delete missing admin header", { origin: ORIGIN }],
    ["delete cross-site sec-fetch-site", { origin: ORIGIN, "x-pm-mcpx-admin": "1", "sec-fetch-site": "cross-site" }],
  ];
  for (const [label, headers] of deleteCases) {
    const res = await handleMcpxOidcAdmin(
      new Request(`${ORIGIN}${MCPX_OIDC_GRANTS_PATH}?id=grant-1`, {
        method: "DELETE",
        headers,
      }),
      PRINCIPAL,
      makeRegistry(true),
      ORIGIN,
      makeEnv(),
    );
    expect(res.status, label).toBe(403);
    expect(await res.json(), label).toEqual({ error: "invalid_origin_or_header" });
  }

  expect(fetched).toBe(false);
});

// Oracle: invalid grant id on DELETE is rejected with 400 before calling upstream.
test("handleMcpxOidcAdmin rejects invalid grant ids with 400 on DELETE", async () => {
  let fetched = false;
  globalThis.fetch = (async () => {
    fetched = true;
    return new Response("{}");
  }) as unknown as typeof fetch;

  for (const id of ["", "../etc", "bad space", "-leading-dash", "a".repeat(65)]) {
    const res = await handleMcpxOidcAdmin(
      new Request(`${ORIGIN}${MCPX_OIDC_GRANTS_PATH}?id=${encodeURIComponent(id)}`, {
        method: "DELETE",
        headers: { origin: ORIGIN, "x-pm-mcpx-admin": "1", "sec-fetch-site": "same-origin" },
      }),
      PRINCIPAL,
      makeRegistry(true),
      ORIGIN,
      makeEnv(),
    );
    expect(res.status, `id=${JSON.stringify(id)}`).toBe(400);
    expect(await res.json(), `id=${JSON.stringify(id)}`).toEqual({ error: "invalid_grant_id" });
  }
  expect(fetched).toBe(false);
});

// Oracle: 3xx upstream responses are never followed and return 502 upstream_redirect.
test("handleMcpxOidcAdmin rejects upstream 3xx redirects with 502", async () => {
  const seenRedirects: Array<RequestRedirect | undefined> = [];
  globalThis.fetch = (async (_url: string | URL | Request, init?: RequestInit) => {
    seenRedirects.push(init?.redirect);
    return new Response(null, { status: 302, headers: { location: "https://evil.example/steal" } });
  }) as unknown as typeof fetch;

  const res = await handleMcpxOidcAdmin(
    new Request(`${ORIGIN}${MCPX_OIDC_GRANTS_PATH}`),
    PRINCIPAL,
    makeRegistry(true),
    ORIGIN,
    makeEnv(),
  );
  expect(res.status).toBe(502);
  expect(await res.json()).toEqual({ error: "upstream_redirect" });
  expect(seenRedirects).toEqual(["manual"]);
});

// Oracle: valid GET, PUT, and DELETE forward to fleet-hosted /v1/oidc/grants with
// bearer auth, redirect: manual, and no-store cache headers.
test("handleMcpxOidcAdmin proxies valid GET, PUT, and DELETE requests", async () => {
  const calls: Array<{ url: string; method?: string; auth?: string; body?: string; redirect?: RequestRedirect }> = [];
  globalThis.fetch = (async (url: string | URL | Request, init?: RequestInit) => {
    const headers = new Headers(init?.headers);
    calls.push({
      url: String(url),
      method: init?.method,
      auth: headers.get("authorization") ?? undefined,
      body: typeof init?.body === "string" ? init.body : undefined,
      redirect: init?.redirect,
    });
    return new Response(JSON.stringify({ ok: true, method: init?.method }), { status: 200 });
  }) as unknown as typeof fetch;

  const getRes = await handleMcpxOidcAdmin(
    new Request(`${ORIGIN}${MCPX_OIDC_GRANTS_PATH}`),
    PRINCIPAL,
    makeRegistry(true),
    ORIGIN,
    makeEnv(),
  );
  expect(getRes.status).toBe(200);
  expect(getRes.headers.get("cache-control")).toBe("no-store");
  expect(getRes.headers.get("pragma")).toBe("no-cache");
  expect(await getRes.json()).toEqual({ ok: true, method: "GET" });

  const payload = JSON.stringify({
    id: "ci-read",
    repo: "developing-today/code",
    workflow: "ci.yml",
    ref: "refs/heads/main",
    events: ["push"],
    mode: "read",
    names: ["sample.secret"],
  });
  const putRes = await handleMcpxOidcAdmin(
    new Request(`${ORIGIN}${MCPX_OIDC_GRANTS_PATH}`, {
      method: "PUT",
      headers: {
        origin: ORIGIN,
        "x-pm-mcpx-admin": "1",
        "sec-fetch-site": "same-origin",
        "content-type": "application/json; charset=utf-8",
      },
      body: payload,
    }),
    PRINCIPAL,
    makeRegistry(true),
    ORIGIN,
    makeEnv(),
  );
  expect(putRes.status).toBe(200);
  expect(putRes.headers.get("cache-control")).toBe("no-store");
  expect(await putRes.json()).toEqual({ ok: true, method: "PUT" });

  const delRes = await handleMcpxOidcAdmin(
    new Request(`${ORIGIN}${MCPX_OIDC_GRANTS_PATH}?id=ci-read`, {
      method: "DELETE",
      headers: {
        origin: ORIGIN,
        "x-pm-mcpx-admin": "1",
        "sec-fetch-site": "same-origin",
      },
    }),
    PRINCIPAL,
    makeRegistry(true),
    ORIGIN,
    makeEnv(),
  );
  expect(delRes.status).toBe(200);
  expect(delRes.headers.get("cache-control")).toBe("no-store");
  expect(await delRes.json()).toEqual({ ok: true, method: "DELETE" });

  expect(calls).toEqual([
    {
      url: "https://fleet.example.test/v1/oidc/grants",
      method: "GET",
      auth: "Bearer door-token-fixture",
      body: undefined,
      redirect: "manual",
    },
    {
      url: "https://fleet.example.test/v1/oidc/grants",
      method: "PUT",
      auth: "Bearer door-token-fixture",
      body: payload,
      redirect: "manual",
    },
    {
      url: "https://fleet.example.test/v1/oidc/grants?id=ci-read",
      method: "DELETE",
      auth: "Bearer door-token-fixture",
      body: undefined,
      redirect: "manual",
    },
  ]);
});

// Oracle: P0-1 service binding preference — when env.FLEET_HOSTED is bound,
// handleMcpxOidcAdmin routes through env.FLEET_HOSTED.fetch instead of global fetch.
test("handleMcpxOidcAdmin prefers env.FLEET_HOSTED service binding over global fetch", async () => {
  let globalCalled = false;
  globalThis.fetch = (async () => {
    globalCalled = true;
    return new Response("{}");
  }) as unknown as typeof fetch;

  const bindingCalls: Array<{ url: string; method?: string; auth?: string | null }> = [];
  const res = await handleMcpxOidcAdmin(
    new Request(`${ORIGIN}${MCPX_OIDC_GRANTS_PATH}`),
    PRINCIPAL,
    makeRegistry(true),
    ORIGIN,
    {
      ...makeEnv(),
      FLEET_HOSTED: {
        fetch: async (input: RequestInfo | URL, init?: RequestInit) => {
          bindingCalls.push({
            url: String(input),
            method: init?.method,
            auth: new Headers(init?.headers).get("authorization"),
          });
          return new Response(JSON.stringify({ ok: true, via: "service-binding" }), { status: 200 });
        },
      },
    },
  );
  expect(res.status).toBe(200);
  expect(await res.json()).toEqual({ ok: true, via: "service-binding" });
  expect(globalCalled).toBe(false);
  expect(bindingCalls).toEqual([
    { url: "https://fleet.example.test/v1/oidc/grants", method: "GET", auth: "Bearer door-token-fixture" },
  ]);
});
