import { expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { pmServiceProxyRoute } from "../edge/src/pm-service-proxy.ts";
import { isKnownPagePath } from "../edge/src/route-manifest.ts";

const host = "pm.security.cab";
const origin = "https://" + host;

// Oracle: same-origin proxy matches only the declared MCPX client, bootstrap
// mint, and agent credential routes and methods; unrelated paths return null.
test("pmServiceProxyRoute matches all allowed routes and methods", async () => {
  const allowedCases: Array<[string, string]> = [
    ["GET", "/settings/mcpx-clients"],
    ["HEAD", "/settings/mcpx-clients"],
    ["GET", "/api/mcpx/clients"],
    ["POST", "/api/mcpx/clients"],
    ["PATCH", "/api/mcpx/clients/client-1"],
    ["PUT", "/api/mcpx/clients/client-1/identity"],
    ["PUT", "/api/mcpx/clients/client-1/host-config"],
    ["DELETE", "/api/mcpx/clients/client-1"],
    ["GET", "/api/mcpx/clients/client-1/audit"],
    ["GET", "/api/mcpx/oidc/grants"],
    ["PUT", "/api/mcpx/oidc/grants"],
    ["DELETE", "/api/mcpx/oidc/grants"],
    ["POST", "/api/mcpx/bootstrap/mint"],
    ["GET", "/agent-credentials"],
    ["HEAD", "/agent-credentials"],
    ["GET", "/api/agent-credentials"],
    ["POST", "/api/agent-credentials"],
    ["DELETE", "/api/agent-credentials/cred-1"],
    ["GET", "/api/agent-credentials/cred-1"],
    ["GET", "/settings/hosts"],
    ["HEAD", "/settings/hosts"],
    ["GET", "/settings/pools"],
    ["HEAD", "/settings/pools"],
    ["GET", "/settings/enroll"],
    ["HEAD", "/settings/enroll"],
    ["GET", "/e/my-host"],
    ["HEAD", "/e/my-host"],
    ["GET", "/api/hosts"],
    ["GET", "/api/hosts/amd-6"],
    ["PATCH", "/api/hosts/amd-6"],
    ["DELETE", "/api/hosts/amd-6"],
    ["GET", "/api/hosts/amd-6/telemetry"],
    ["POST", "/api/hosts/amd-6/selftest"],
    ["POST", "/api/hosts/amd-6/configure"],
    ["GET", "/api/hosts/sessions"],
    ["GET", "/api/hosts/sessions/sess-1/history"],
    ["POST", "/api/hosts/sessions/sess-1/close"],
    ["GET", "/api/pools"],
    ["POST", "/api/pools"],
    ["PATCH", "/api/pools/builders"],
    ["DELETE", "/api/pools/builders"],
    ["POST", "/api/pools/builders/members"],
    ["DELETE", "/api/pools/builders/members/amd-6"],
    ["GET", "/api/pools/builders/select-preview"],
    ["GET", "/api/enroll-links"],
    ["POST", "/api/enroll-links"],
    ["DELETE", "/api/enroll-links/my-host"],
    ["GET", "/api/mcpx/enroll/device"],
    ["POST", "/api/mcpx/enroll/device"],
    ["GET", "/api/mcp/commands"],
  ];

  for (const [method, path] of allowedCases) {
    const calls: Request[] = [];
    const expected = new Response(method === "HEAD" ? null : JSON.stringify({ ok: true }), {
      status: 200,
      headers: {
        "content-type": "application/json",
        "cache-control": "no-store",
        "content-security-policy": "default-src 'self'",
        "set-cookie": "__Host-pm_session=rotated; Path=/; HttpOnly; Secure",
      },
    });
    const req = new Request(origin + path, {
      method,
      headers: {
        origin,
        "x-pm-mcpx-admin": "1",
        "sec-fetch-site": "same-origin",
        "content-type": "application/json",
        accept: "application/json",
        "user-agent": "PM-Android-TWA/1.0",
        cookie:
          "CF_Authorization=cf-tok; __Host-pm_oauth_state=st1; __Host-pm_oauth_next=/settings/mcpx-clients; __Host-pm_session=sess1; other=drop",
        authorization: "Bearer should-be-stripped",
        "cf-access-jwt-assertion": "signed-access-jwt",
        "cf-access-authenticated-user-email": "spoof@example.com",
        "cf-access-authenticated-user-id": "spoof-id",
        "x-forwarded-for": "1.2.3.4",
        "x-forwarded-host": "evil.example",
      },
      body:
        method === "POST" || method === "PUT" || method === "PATCH" || method === "DELETE"
          ? JSON.stringify({ a: 1 })
          : undefined,
    });

    const res = await pmServiceProxyRoute(req, host, {
      fetch: async (r) => {
        calls.push(r);
        return expected;
      },
    });

    expect(res).toBe(expected);
    expect(res?.status).toBe(200);
    expect(res?.headers.get("content-security-policy")).toBe("default-src 'self'");
    expect(res?.headers.get("cache-control")).toBe("no-store");
    expect(res?.headers.get("set-cookie")).toContain("__Host-pm_session=rotated");
    expect(calls.length).toBe(1);

    const forwarded = calls[0];
    expect(forwarded.url).toBe(origin + path);
    expect(forwarded.method).toBe(method);
    expect(forwarded.redirect).toBe("manual");

    // Cookie allowlist (CF_Authorization and untrusted cookies dropped)
    expect(forwarded.headers.get("cookie")).toBe(
      "__Host-pm_oauth_state=st1; __Host-pm_oauth_next=/settings/mcpx-clients; __Host-pm_session=sess1",
    );

    // Header allowlist + signed Access JWT (header takes precedence over cookie)
    expect(forwarded.headers.get("content-type")).toBe("application/json");
    expect(forwarded.headers.get("origin")).toBe(origin);
    expect(forwarded.headers.get("x-pm-mcpx-admin")).toBe("1");
    expect(forwarded.headers.get("sec-fetch-site")).toBe("same-origin");
    expect(forwarded.headers.get("accept")).toBe("application/json");
    expect(forwarded.headers.get("user-agent")).toBe("PM-Android-TWA/1.0");
    expect(forwarded.headers.get("cf-access-jwt-assertion")).toBe("signed-access-jwt");

    // Untrusted identity headers stripped
    expect(forwarded.headers.has("authorization")).toBe(false);
    expect(forwarded.headers.has("cf-access-authenticated-user-email")).toBe(false);
    expect(forwarded.headers.has("cf-access-authenticated-user-id")).toBe(false);
    expect(forwarded.headers.has("x-forwarded-for")).toBe(false);
    expect(forwarded.headers.has("x-forwarded-host")).toBe(false);

    // Body forwarded for mutating methods
    if (method === "POST" || method === "PUT" || method === "PATCH" || method === "DELETE") {
      expect(await forwarded.text()).toBe(JSON.stringify({ a: 1 }));
    }
  }
});

// Oracle: non-matching paths fall through as null.
test("pmServiceProxyRoute returns null for non-matching paths", async () => {
  const service = {
    fetch: async (): Promise<Response> => {
      throw new Error("should not be called");
    },
  };
  for (const path of [
    "/console/",
    "/board",
    "/login",
    "/settings/other",
    "/settings/mcpx-clients/extra",
    "/api/mcpx/other",
    "/api/mcpx/oidc/grants/extra",
    "/api/mcpx/bootstrap",
    "/api/mcpx/bootstrap/mint/extra",
    "/agent-credentials/extra",
    "/api/other",
  ]) {
    expect(await pmServiceProxyRoute(new Request(origin + path), host, service)).toBeNull();
  }
});

// Oracle: wrong protocol, wrong host, disallowed method, missing binding, or
// upstream fetch failure all fail closed at the edge.
test("pmServiceProxyRoute fails closed on host, protocol, method, and binding errors", async () => {
  const failing = {
    fetch: async (): Promise<Response> => {
      throw new Error("boom");
    },
  };

  // Wrong host / http protocol -> 404
  expect(
    (await pmServiceProxyRoute(new Request("https://evil.example/settings/mcpx-clients"), host, failing))?.status,
  ).toBe(404);
  expect(
    (await pmServiceProxyRoute(new Request("http://pm.security.cab/settings/mcpx-clients"), host, failing))?.status,
  ).toBe(404);
  expect(
    (
      await pmServiceProxyRoute(
        new Request("https://evil.example/api/mcpx/bootstrap/mint", { method: "POST" }),
        host,
        failing,
      )
    )?.status,
  ).toBe(404);

  // Disallowed methods -> 405
  expect(
    (await pmServiceProxyRoute(new Request(origin + "/settings/mcpx-clients", { method: "POST" }), host, failing))
      ?.status,
  ).toBe(405);
  expect(
    (await pmServiceProxyRoute(new Request(origin + "/agent-credentials", { method: "DELETE" }), host, failing))
      ?.status,
  ).toBe(405);
  expect(
    (await pmServiceProxyRoute(new Request(origin + "/api/mcpx/bootstrap/mint", { method: "GET" }), host, failing))
      ?.status,
  ).toBe(405);
  expect(
    (await pmServiceProxyRoute(new Request(origin + "/api/mcpx/oidc/grants", { method: "POST" }), host, failing))
      ?.status,
  ).toBe(405);
  expect(
    (await pmServiceProxyRoute(new Request(origin + "/api/mcpx/oidc/grants", { method: "PATCH" }), host, failing))
      ?.status,
  ).toBe(405);
  expect(
    (await pmServiceProxyRoute(new Request(origin + "/api/agent-credentials", { method: "PATCH" }), host, failing))
      ?.status,
  ).toBe(405);

  // Missing binding -> 503 { error: "pm_service_unavailable" }
  const missingRes = await pmServiceProxyRoute(new Request(origin + "/api/mcpx/clients"), host);
  expect(missingRes?.status).toBe(503);
  expect(missingRes?.headers.get("cache-control")).toBe("no-store");
  expect(await missingRes?.json()).toEqual({ error: "pm_service_unavailable" });

  // Upstream throw -> 503 { error: "pm_service_unavailable" }
  const throwRes = await pmServiceProxyRoute(new Request(origin + "/api/mcpx/clients"), host, failing);
  expect(throwRes?.status).toBe(503);
  expect(await throwRes?.json()).toEqual({ error: "pm_service_unavailable" });
});

// Oracle: redirects from pm-service pass through manually without edge chasing.
test("pmServiceProxyRoute preserves redirect responses and query strings", async () => {
  const redirectRes = new Response(null, {
    status: 303,
    headers: { location: "/login?next=%2Fsettings%2Fmcpx-clients", "cache-control": "no-store" },
  });
  let seenUrl = "";
  const res = await pmServiceProxyRoute(new Request(origin + "/settings/mcpx-clients?tab=audit"), host, {
    fetch: async (r) => {
      seenUrl = r.url;
      return redirectRes;
    },
  });
  expect(seenUrl).toBe(origin + "/settings/mcpx-clients?tab=audit");
  expect(res?.status).toBe(303);
  expect(res?.headers.get("location")).toBe("/login?next=%2Fsettings%2Fmcpx-clients");
});

// Oracle: front-door manifest and Console More view include both routes.
test("route-manifest and viewMore() expose /settings/mcpx-clients and /agent-credentials", () => {
  expect(isKnownPagePath("/settings/mcpx-clients")).toBe(true);
  expect(isKnownPagePath("/settings/hosts")).toBe(true);
  expect(isKnownPagePath("/settings/pools")).toBe(true);
  expect(isKnownPagePath("/settings/enroll")).toBe(true);
  expect(isKnownPagePath("/e/my-host")).toBe(true);
  expect(isKnownPagePath("/agent-credentials")).toBe(true);

  const appJs = readFileSync(join(import.meta.dir, "../public/app.js"), "utf8");
  const start = appJs.indexOf("function viewMore()");
  const end = appJs.indexOf("// ---- appearance", start);
  expect(start).toBeGreaterThan(-1);
  expect(end).toBeGreaterThan(start);
  const viewMoreSrc = appJs.slice(start, end);
  expect(viewMoreSrc).toContain('href: "/settings/mcpx-clients"');
  expect(viewMoreSrc).toContain('href: "/settings/hosts"');
  expect(viewMoreSrc).toContain('href: "/settings/pools"');
  expect(viewMoreSrc).toContain('href: "/settings/enroll"');
  expect(viewMoreSrc).toContain("MCPX clients");
  expect(viewMoreSrc).toContain("dynamic GitHub OIDC grants");
  expect(viewMoreSrc).toContain('href: "/agent-credentials"');
  expect(viewMoreSrc).toContain("Agent credentials");
});

// Oracle: when cf-access-jwt-assertion header is absent, CF_Authorization cookie
// is extracted into cf-access-jwt-assertion while dropped from cookie header.
test("pmServiceProxyRoute derives cf-access-jwt-assertion from CF_Authorization cookie when header is absent", async () => {
  const calls: Request[] = [];
  const req = new Request(origin + "/settings/mcpx-clients", {
    headers: {
      cookie: "CF_Authorization=cookie-jwt-value; __Host-pm_oauth_next=/settings/mcpx-clients; other=drop",
      "cf-access-authenticated-user-email": "spoof@example.com",
    },
  });
  await pmServiceProxyRoute(req, host, {
    fetch: async (r) => {
      calls.push(r);
      return new Response("ok", { status: 200 });
    },
  });
  expect(calls.length).toBe(1);
  expect(calls[0].headers.get("cf-access-jwt-assertion")).toBe("cookie-jwt-value");
  expect(calls[0].headers.get("cookie")).toBe("__Host-pm_oauth_next=/settings/mcpx-clients");
  expect(calls[0].headers.has("cf-access-authenticated-user-email")).toBe(false);
});

// Oracle: an empty CF_Authorization= cookie does not shadow a subsequent valid one.
test("pmServiceProxyRoute skips empty leading CF_Authorization cookie", async () => {
  const calls: Request[] = [];
  const req = new Request(origin + "/settings/mcpx-clients", {
    headers: {
      cookie: "CF_Authorization=; other=drop; CF_Authorization=valid-later-jwt; __Host-pm_session=s1",
    },
  });
  await pmServiceProxyRoute(req, host, {
    fetch: async (r) => {
      calls.push(r);
      return new Response("ok", { status: 200 });
    },
  });
  expect(calls.length).toBe(1);
  expect(calls[0].headers.get("cf-access-jwt-assertion")).toBe("valid-later-jwt");
  expect(calls[0].headers.get("cookie")).toBe("__Host-pm_session=s1");
});

// Oracle: M5A-2 bodyless DELETE endpoints (/api/pools/:id/members/:host_id,
// /api/pools/:id, /api/enroll-links/:slug) forward empty body without injecting
// a content-type header, while preserving CSRF/Access headers and query strings.
test("oracle: M5A-2 PM UI bodyless DELETE and telemetry/preview query routes proxy cleanly", async () => {
  const deletePaths = [
    "/api/pools/builders/members/amd-6",
    "/api/pools/builders",
    "/api/enroll-links/lab-box",
  ];
  for (const path of deletePaths) {
    const calls: Request[] = [];
    const req = new Request(origin + path, {
      method: "DELETE",
      headers: {
        origin,
        "x-pm-mcpx-admin": "1",
        "sec-fetch-site": "same-origin",
        "cf-access-jwt-assertion": "signed-access-jwt",
      },
    });
    const res = await pmServiceProxyRoute(req, host, {
      fetch: async (r) => {
        calls.push(r);
        return new Response(JSON.stringify({ ok: true }), { status: 200 });
      },
    });
    expect(res?.status).toBe(200);
    expect(calls).toHaveLength(1);
    expect(calls[0].method).toBe("DELETE");
    expect(calls[0].headers.has("content-type")).toBe(false);
    expect(calls[0].headers.get("origin")).toBe(origin);
    expect(calls[0].headers.get("x-pm-mcpx-admin")).toBe("1");
    expect(calls[0].headers.get("sec-fetch-site")).toBe("same-origin");
    expect(calls[0].headers.get("cf-access-jwt-assertion")).toBe("signed-access-jwt");
    expect(await calls[0].text()).toBe("");
  }

  // Query parameters on telemetry, session history, select-preview, and device lookup pass through verbatim.
  for (const pathWithQuery of [
    "/api/hosts/amd-6/telemetry?limit=5",
    "/api/hosts/sessions/sess-1/history?limit=50",
    "/api/pools/builders/select-preview?capability=opencode",
    "/api/mcpx/enroll/device?user_code=ABCD-EFGH",
  ]) {
    let forwardedUrl = "";
    const res = await pmServiceProxyRoute(new Request(origin + pathWithQuery), host, {
      fetch: async (r) => {
        forwardedUrl = r.url;
        return new Response(JSON.stringify({ ok: true }), { status: 200 });
      },
    });
    expect(res?.status).toBe(200);
    expect(forwardedUrl).toBe(origin + pathWithQuery);
  }

  // Disallowed methods on hosts/pools/enroll pages and device approval endpoint fail closed with 405.
  const failing = {
    fetch: async (): Promise<Response> => {
      throw new Error("should not reach service");
    },
  };
  for (const [method, path] of [
    ["POST", "/settings/hosts"],
    ["POST", "/settings/pools"],
    ["POST", "/settings/enroll"],
    ["DELETE", "/api/mcpx/enroll/device"],
    ["PUT", "/api/mcpx/enroll/device"],
  ]) {
    const res = await pmServiceProxyRoute(new Request(origin + path, { method }), host, failing);
    expect(res?.status).toBe(405);
  }
});
