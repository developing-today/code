import { expect, test } from "bun:test";
import { browserAuthRoute } from "../edge/src/browser-auth.ts";

const host = "pm.security.cab";
const origin = "https://" + host;

// Oracle: a one-time code has exactly one destination, with no ambient identity.
test("PM auth forwards only the canonical OAuth requests and preserves redirects and cookies", async () => {
  for (const path of ["/login", "/oauth/callback?code=fixture&state=check", "/logout"]) {
    const method = path === "/logout" ? "POST" : "GET";
    const request = new Request(origin + path, {
      method,
      headers: {
        origin,
        cookie:
          "CF_Authorization=fixture; __Host-pm_oauth_state=check; __Host-pm_oauth_next=/settings/mcpx-clients; __Host-pm_session=test; untrusted=value",
        authorization: "Bearer fixture",
        "x-binding-id": "untrusted",
      },
    });
    const calls: Request[] = [];
    const response = new Response(null, { status: 303, headers: { location: "/", "set-cookie": "session=ok" } });
    expect(
      await browserAuthRoute(request, host, {
        fetch: async (r) => {
          calls.push(r);
          return response;
        },
      }),
    ).toBe(response);
    expect(calls.length).toBe(1);
    expect(calls[0].url).toBe(request.url);
    expect(calls[0].method).toBe(method);
    expect(calls[0].redirect).toBe("manual");
    expect(calls[0].headers.get("cookie")).toBe(
      "__Host-pm_oauth_state=check; __Host-pm_oauth_next=/settings/mcpx-clients; __Host-pm_session=test",
    );
    expect(calls[0].headers.has("authorization")).toBe(false);
    expect(calls[0].headers.has("x-binding-id")).toBe(false);
  }
});

// Oracle: every failure terminates at the edge. Only non-auth paths fall through.
test("PM auth fails closed on unavailable service, wrong origin, host or method", async () => {
  const service = {
    fetch: async (): Promise<Response> => {
      throw Error("unreachable");
    },
  };
  for (const path of ["/login", "/oauth/callback", "/logout"]) {
    const method = path === "/logout" ? "POST" : "GET";
    const request = new Request(origin + path, { method, headers: { origin } });
    expect((await browserAuthRoute(request, host, service))?.status).toBe(503);
    expect((await browserAuthRoute(request, host))?.status).toBe(503);
    expect((await browserAuthRoute(new Request("https://edge.workers.dev" + path), host))?.status).toBe(404);
    expect((await browserAuthRoute(new Request(origin + path, { method: "PUT" }), host))?.status).toBe(405);
  }
  const crossSite = new Request(origin + "/logout", { method: "POST", headers: { origin: "https://example.org" } });
  expect((await browserAuthRoute(crossSite, host, service))?.status).toBe(403);
  expect(await browserAuthRoute(new Request(origin + "/board"), host)).toBeNull();
});
