// Tests for mcpx Smart HTTP Git front door (src/git-http.ts).
// Oracles:
//   - Unauthenticated requests fail closed with 401 and `WWW-Authenticate: Basic realm="mcpx-git"`.
//   - Both Bearer and Basic auth are accepted for OAuth/bootstrap tokens and PM-managed `pmat_` tokens.
//   - Repo allowlist, scope (`fleet:read` vs `fleet:pr:write`), and capability (`fleet.repo.git.push`)
//     are enforced before proxying to `fleet-hosted`.
//   - Upstream service token and caller token are scrubbed from error responses.

import { describe, expect, it } from "vitest";
import { handleGitHttpRequest, isGitHttpPath, type GitHttpEnv } from "../src/git-http";

const SERVICE_TOKEN = "fleet-svc-secret-token-for-git-http-test";
const MANAGED_TOKEN = "pmat_valid_managed_token_12345";

function makeBaseEnv(opts: {
  upstreamFetch?: (url: string, init?: RequestInit) => Promise<Response>;
  authorize?: (token: string, resource: string, alias: string, args: unknown) => Promise<any>;
}): GitHttpEnv {
  return {
    FLEET_HOSTED_BASE: "https://fleet-hosted.internal",
    FLEET_HOSTED_SERVICE_TOKEN: SERVICE_TOKEN,
    FLEET_HOSTED: {
      fetch:
        opts.upstreamFetch ??
        (async () =>
          new Response("ok", {
            status: 200,
            headers: { "content-type": "application/x-git-receive-pack-advertisement" },
          })),
    } as any,
    PM_MANAGED_AUTHORITY: opts.authorize
      ? {
          discover: async () => ({ ok: true, tools: [] }),
          authorize: opts.authorize,
        }
      : undefined,
  } as GitHttpEnv;
}

describe("mcpx Smart HTTP Git front door (git-http.ts)", () => {
  it("mcpx git-http oracle: isGitHttpPath matches /git/* only", () => {
    expect(isGitHttpPath("/git/developing-today/code.git/info/refs")).toBe(true);
    expect(isGitHttpPath("/mcp")).toBe(false);
    expect(isGitHttpPath("/.well-known/oauth-authorization-server")).toBe(false);
  });

  it("mcpx git-http oracle: unauthenticated request returns 401 with WWW-Authenticate Basic", async () => {
    const env = makeBaseEnv({});
    const req = new Request(
      "https://mcpx.security.cab/git/developing-today/code.git/info/refs?service=git-receive-pack",
    );
    const res = await handleGitHttpRequest(req, env);
    expect(res.status).toBe(401);
    expect(res.headers.get("www-authenticate")).toBe('Basic realm="mcpx-git"');
  });

  it("mcpx git-http oracle: Basic auth with pmat_ token forwards to fleet-hosted with delegated headers", async () => {
    let seenUrl = "";
    let seenAuth = "";
    const env = makeBaseEnv({
      authorize: async (token, _resource, alias, args) => {
        expect(token).toBe(MANAGED_TOKEN);
        expect(alias).toBe("fleet.repo.git.push");
        expect(args).toEqual({ repo: "developing-today/code" });
        return {
          ok: true,
          alias,
          tool: alias,
          args: args as Record<string, unknown>,
          repos: ["developing-today/code"],
        };
      },
      upstreamFetch: async (url, init) => {
        seenUrl = url;
        seenAuth = new Headers(init?.headers).get("authorization") ?? "";
        return new Response("0000", {
          status: 200,
          headers: { "content-type": "application/x-git-receive-pack-advertisement" },
        });
      },
    });

    const basic = btoa(`x-mcpx:${MANAGED_TOKEN}`);
    const req = new Request(
      "https://mcpx.security.cab/git/developing-today/code.git/info/refs?service=git-receive-pack",
      { headers: { authorization: `Basic ${basic}` } },
    );
    const res = await handleGitHttpRequest(req, env);
    expect(res.status).toBe(200);
    expect(seenAuth).toBe(`Bearer ${SERVICE_TOKEN}`);
    const u = new URL(seenUrl);
    expect(u.pathname).toBe("/v1/git/developing-today/code/info/refs");
    expect(u.searchParams.get("service")).toBe("git-receive-pack");
    expect(u.searchParams.get("scopes")).toBe("fleet:pr:write");
    expect(u.searchParams.get("repos")).toBe("developing-today/code");
    expect(u.searchParams.get("capabilities")).toBe("fleet.repo.git.push");
  });

  it("mcpx git-http oracle: pmat_ denied returns 403 and invalid returns 401 Basic", async () => {
    const deniedEnv = makeBaseEnv({
      authorize: async () => ({ ok: false, reason: "not_allowed" }),
    });
    const deniedRes = await handleGitHttpRequest(
      new Request("https://mcpx.security.cab/git/developing-today/code/git-receive-pack", {
        method: "POST",
        headers: { authorization: `Bearer ${MANAGED_TOKEN}` },
        body: "0000",
      }),
      deniedEnv,
    );
    expect(deniedRes.status).toBe(403);

    const invalidEnv = makeBaseEnv({
      authorize: async () => ({ ok: false, reason: "invalid_token" }),
    });
    const invalidRes = await handleGitHttpRequest(
      new Request("https://mcpx.security.cab/git/developing-today/code/info/refs?service=git-upload-pack", {
        headers: { authorization: `Bearer ${MANAGED_TOKEN}` },
      }),
      invalidEnv,
    );
    expect(invalidRes.status).toBe(401);
    expect(invalidRes.headers.get("www-authenticate")).toBe('Basic realm="mcpx-git"');
  });

  it("mcpx git-http oracle: pmat_ with empty or omitted grant.repos fails closed with 403", async () => {
    let upstreamCalled = false;
    const env = makeBaseEnv({
      authorize: async () => ({
        ok: true,
        alias: "fleet.repo.git.push",
        tool: "fleet.repo.git.push",
        args: { repo: "developing-today/code" },
        repos: [],
      }),
      upstreamFetch: async () => {
        upstreamCalled = true;
        return new Response("ok", { status: 200 });
      },
    });
    const res = await handleGitHttpRequest(
      new Request("https://mcpx.security.cab/git/developing-today/code/info/refs?service=git-receive-pack", {
        headers: { authorization: `Bearer ${MANAGED_TOKEN}` },
      }),
      env,
    );
    expect(res.status).toBe(403);
    expect(upstreamCalled).toBe(false);
    const body = (await res.json()) as { error: string; message: string };
    expect(body.error).toBe("forbidden_capability");
    expect(body.message).toContain("repo_allowlist_required");
  });

  it("mcpx git-http oracle: upstream errors scrub service token and caller token", async () => {
    const env = makeBaseEnv({
      authorize: async () => ({
        ok: true,
        alias: "fleet.repo.git.push",
        tool: "fleet.repo.git.push",
        args: {},
        repos: ["developing-today/code"],
      }),
      upstreamFetch: async () =>
        new Response(`error leaked ${SERVICE_TOKEN} and ${MANAGED_TOKEN}`, {
          status: 502,
          headers: { "content-type": "text/plain" },
        }),
    });
    const res = await handleGitHttpRequest(
      new Request("https://mcpx.security.cab/git/developing-today/code/info/refs?service=git-receive-pack", {
        headers: { authorization: `Bearer ${MANAGED_TOKEN}` },
      }),
      env,
    );
    expect(res.status).toBe(502);
    const text = await res.text();
    expect(text.includes(SERVICE_TOKEN)).toBe(false);
    expect(text.includes(MANAGED_TOKEN)).toBe(false);
    expect(text.includes("[REDACTED]")).toBe(true);
  });
});
