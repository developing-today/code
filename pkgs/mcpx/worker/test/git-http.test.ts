// Tests for mcpx Smart HTTP Git front door (src/git-http.ts).
// Oracles:
//   - Unauthenticated requests fail closed with 401 and `WWW-Authenticate: Basic realm="mcpx-git"`.
//   - Both Bearer and Basic auth are accepted for OAuth/bootstrap tokens and PM-managed `pmat_` tokens.
//   - Repo allowlist, scope (`fleet:read` vs `fleet:pr:write`), and capability (`fleet.repo.git.push`)
//     are enforced before proxying to `fleet-hosted`.
//   - Upstream service token and caller token are scrubbed from error responses.

import assert from "node:assert/strict";
import { test } from "node:test";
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
      fetch: opts.upstreamFetch ?? (async () => new Response("ok", { status: 200, headers: { "content-type": "application/x-git-receive-pack-advertisement" } })),
    } as any,
    PM_MANAGED_AUTHORITY: opts.authorize
      ? {
          discover: async () => ({ ok: true, tools: [] }),
          authorize: opts.authorize,
        }
      : undefined,
  } as GitHttpEnv;
}

test("mcpx git-http oracle: isGitHttpPath matches /git/* only", () => {
  assert.equal(isGitHttpPath("/git/developing-today/code.git/info/refs"), true);
  assert.equal(isGitHttpPath("/mcp"), false);
  assert.equal(isGitHttpPath("/.well-known/oauth-authorization-server"), false);
});

test("mcpx git-http oracle: unauthenticated request returns 401 with WWW-Authenticate Basic", async () => {
  const env = makeBaseEnv({});
  const req = new Request("https://mcpx.security.cab/git/developing-today/code.git/info/refs?service=git-receive-pack");
  const res = await handleGitHttpRequest(req, env);
  assert.equal(res.status, 401);
  assert.equal(res.headers.get("www-authenticate"), 'Basic realm="mcpx-git"');
});

test("mcpx git-http oracle: Basic auth with pmat_ token forwards to fleet-hosted with delegated headers", async () => {
  let seenUrl = "";
  let seenAuth = "";
  const env = makeBaseEnv({
    authorize: async (token, _resource, alias, args) => {
      assert.equal(token, MANAGED_TOKEN);
      assert.equal(alias, "fleet.repo.git.push");
      assert.deepEqual(args, { repo: "developing-today/code" });
      return { ok: true, alias, tool: alias, args: args as Record<string, unknown> };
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
  const req = new Request("https://mcpx.security.cab/git/developing-today/code.git/info/refs?service=git-receive-pack", {
    headers: { authorization: `Basic ${basic}` },
  });
  const res = await handleGitHttpRequest(req, env);
  assert.equal(res.status, 200);
  assert.equal(seenAuth, `Bearer ${SERVICE_TOKEN}`);
  const u = new URL(seenUrl);
  assert.equal(u.pathname, "/v1/git/developing-today/code/info/refs");
  assert.equal(u.searchParams.get("service"), "git-receive-pack");
  assert.equal(u.searchParams.get("scopes"), "fleet:pr:write");
  assert.equal(u.searchParams.get("repos"), "developing-today/code");
  assert.equal(u.searchParams.get("capabilities"), "fleet.repo.git.push");
});

test("mcpx git-http oracle: pmat_ denied returns 403 and invalid returns 401 Basic", async () => {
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
  assert.equal(deniedRes.status, 403);

  const invalidEnv = makeBaseEnv({
    authorize: async () => ({ ok: false, reason: "invalid_token" }),
  });
  const invalidRes = await handleGitHttpRequest(
    new Request("https://mcpx.security.cab/git/developing-today/code/info/refs?service=git-upload-pack", {
      headers: { authorization: `Bearer ${MANAGED_TOKEN}` },
    }),
    invalidEnv,
  );
  assert.equal(invalidRes.status, 401);
  assert.equal(invalidRes.headers.get("www-authenticate"), 'Basic realm="mcpx-git"');
});

test("mcpx git-http oracle: upstream errors scrub service token and caller token", async () => {
  const env = makeBaseEnv({
    authorize: async () => ({ ok: true, alias: "fleet.repo.git.push", tool: "fleet.repo.git.push", args: {} }),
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
  assert.equal(res.status, 502);
  const text = await res.text();
  assert.equal(text.includes(SERVICE_TOKEN), false);
  assert.equal(text.includes(MANAGED_TOKEN), false);
  assert.equal(text.includes("[REDACTED]"), true);
});
