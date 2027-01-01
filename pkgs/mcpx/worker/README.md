# mcpx Worker — public MCP endpoint (#13657)

The public front door for mcpx at `mcpx.security.cab`, mirroring the
proven desktop-commander Worker build (#13404). Hosted MCP clients
(Claude, ChatGPT) and the owner's own tooling reach the laptop's mcpx
daemon through this Worker; nothing else on the laptop is exposed.

## Path of a request

```
AI client
  -> POST https://mcpx.security.cab/mcp   (bare https://mcpx.security.cab/ is identical)
     Guarded by this Worker's OAuth 2.1 authorization server
     (src/oauth.ts). Hosted clients connect from their own servers
     and cannot pass a Cloudflare Access login, so /mcp takes a
     Bearer token instead — or the machine bearer for the owner's
     own tooling.
  -> this Worker (src/index.ts): checks the Bearer, computes the
     filter selector (src/filter.ts), then proxies the streamable-HTTP
     MCP request, swapping the caller's credentials for its own
     bridge egress token.
  -> https://mcpx-link.security.cab/mcp
     Access app "mcpx link (bridge)": service-token-only policy.
  -> sandbox-link Cloudflare Tunnel -> http://localhost:8932 on amd
  -> the mcpx bridge proxy on 127.0.0.1:8932
  -> the mcpx daemon's /mcp endpoint, discovered via the daemon's
     state descriptor
```

`workers_dev` is off. `mcpx.security.cab` (a Worker route) is the
canonical door and OAuth issuer; since 2026-12-31 the same Worker
also answers at the conventional `mcp` hostname on every zone —
`mcp.security.cab` (route), `mcp.developing.today` and
`mcp.developing-today.com` (Workers custom domains, declared in
`infra/cloudflare/workers.tf` with redirect carve-outs) — so
`https://mcp.<zone>/mcp` is the same endpoint with the same auth.
OAuth discovery/issuer/resource identifiers stay canonicalized to
`mcpx.security.cab` on every hostname.

## Origin lockdown

The mcpx daemon listens on loopback only and is unauthenticated —
it trusts its only caller, the local bridge proxy. This door is the
security boundary: it exposes `/mcp` (and its bare-path twin `/`)
only, behind OAuth/machine-bearer auth (plus unauthenticated `GET /version`,
which reports the `VERSION` var stamped per deploy or `"unknown"` when
unset and returns `405 {"error":"method not allowed"}` on non-GET, and
`/healthz`, which returns `200 {"ok":true,"service":"mcpx"}` for any HTTP
method). Upstream `/mcp` proxying targets
`BRIDGE_BASE` (`https://mcpx-link.security.cab` in `wrangler.toml`)
with `ACCESS_CLIENT_ID` and `ACCESS_CLIENT_SECRET`, failing closed with
`500 {"error":"bridge credentials are not configured"}` when any of the
three is missing. Wrong HTTP methods on `/register`, `/token`, `/revoke`,
`/logout`, `/oauth/bootstrap/mint`, `/oauth/bootstrap/exchange` (non-POST)
or `/authorize` (non-GET/POST) return `405 {"error":"method not allowed"}`;
unknown paths return `404 {"error":"not found"}`. On `/mcp` (and `/`),
non-POST requests without bridge scope return `405 {"error":"method not allowed"}`
with `Allow: POST`, pure-bridge requests without `"mcpx"` or `"fleet:*"`
scope return `403 {"error":"insufficient_scope",...}` (`Cache-Control: no-store`),
and malformed JSON-RPC bodies on hosted-only (non-bridge) tokens return
`400` with JSON-RPC `-32700` `"Parse error"` (`Cache-Control: no-store`).
The daemon's `/v1/*` API is never proxied and has no public path.

Alongside the laptop bridge upstream, `/mcp` also serves direct private
MCP adapters in `src/index.ts` gated by token scope and capabilities
(`#32235`, `#32388`):

- **`src/fleet-mcp.ts`**: proxies `fleet.*` tools to `fleet-hosted`
  `/v1/mcp/*` when `FLEET_HOSTED_BASE` and `FLEET_HOSTED_SERVICE_TOKEN`
  are configured.
- **`src/id-mcp.ts`**: exposes the read-only `id.nav` tool (`neighbors`,
  `backlinks`, `threads-for-object`, `history-for-object`, `path`) via
  the off-AMD executor `/v1/nav`; requires a verified owner grant
  (`id_owner_grant`), exact `id:nav:read` scope, and exact `id.nav`
  capability, failing closed with `503 id_nav_unconfigured` when
  `ID_NAV_BASE` or `ID_NAV_SERVICE_TOKEN` is unset.
- **`src/launchpad-mcp.ts` / `src/managed-mcp.ts`**: scoped Launchpad
  and `PM_MANAGED_AUTHORITY` managed MCP adapters.

## OAuth front door (src/oauth.ts)

Standard MCP authorization shape, so Claude and ChatGPT can connect:

- `GET /.well-known/oauth-protected-resource` (and `.../mcp`) and
  `GET /.well-known/oauth-authorization-server` — public discovery.
- `POST /register` — dynamic client registration (RFC 7591); public
  clients only (`token_endpoint_auth_method: "none"`), redirect URIs
  must be https or loopback http. Clients live in the `OAUTH_KV`
  namespace under `client:<id>`.
- `GET /authorize` — the approval page, and the ONE path still behind
  Cloudflare Access: the "mcpx" Access app is scoped to
  `mcpx.security.cab/authorize` with the owner-email policy only
  (Google SSO identity). The Worker also verifies the Access JWT
  itself (RS256 against the team JWKS, audience, owner email) before
  rendering. Approving issues a single-use code (10 min, PKCE S256
  bound) via the form's POST back to `/authorize`.
- `POST /token` — authorization-code exchange (PKCE verified, code
  consumed on any attempt) issuing an opaque access token (1 h) and
  a rotating refresh token (30 d). Codes and tokens are stored in KV
  under their SHA-256 (`code:<hash>`, `at:<hash>`, `rt:<hash>`),
  never in the clear. Revoke a client by deleting its `at:`/`rt:`
  entries (and its `client:` record) from the namespace.
- `POST /revoke` — RFC 7009 token revocation accepting JSON or
  `application/x-www-form-urlencoded` `token` (and optional
  `token_type_hint`); passing `token` in URL query parameters is
  rejected with `invalid_request`.
- `POST /logout` — revokes a specific `agent_id` token family when
  authenticated with an owner Cloudflare Access JWT, or revokes the
  caller's own token family when authenticated with an OAuth Bearer
  token (static machine bearers cannot be revoked via `/logout` and
  return `invalid_request`).
- `POST /oauth/bootstrap/mint` — requires an owner Cloudflare Access
  assertion (`403 access_denied` otherwise) and mints a single-use
  `mcpx_boot_*` bootstrap token for noninteractive CLI enrollment with
  validated `seat`, `resource`, `scope`, `repos`, `installations`,
  `capabilities`, and optional `agent_id`.
- `POST /oauth/bootstrap/exchange` — exchanges a single-use
  `mcpx_boot_*` `bootstrap_token` in a JSON body (URL query parameters
  are rejected with `invalid_request`), with KV replay protection under
  `boot:<hash>` / `used_boot:<hash>`.
- `/mcp` (and `/`) without a valid Bearer returns 401 with
  `WWW-Authenticate: Bearer resource_metadata="https://mcpx.security.cab/.well-known/oauth-protected-resource"`,
  which is what sends hosted clients into the OAuth flow.

## Filtering (src/filter.ts)

The mcpx upstream offers no per-client hooks (`X-Mcpx-Settings` is
ignored on `/mcp`, and there is no per-session state), so the Worker
enforces exposure itself, on both requests and responses. Enforcement
is a pure function of the request URL selector and the message; nothing
is keyed to `Mcp-Session-Id`.

The client picks a profile with the `ns` query parameter on `/mcp` (or
`/`, identical handling):

| `ns`   | Profile        | Selected set               |
| ------ | -------------- | -------------------------- |
| absent | `conservative` | empty                      |
| `a,b`  | `selected`     | `{a, b}`                   |
| `*`    | `full`         | pass-through, no filtering |

`ns` is consumed by the door and stripped before proxying, and any
caller `codemode` parameter is dropped: only the code-mode surface is
offered in v1.

Enforcement in the conservative and selected profiles:

- `tools/list` responses expose exactly `mcpx_namespaces`,
  `mcpx_catalog`, `mcpx_types`, `mcpx_search`; the selected profile
  adds `mcpx_call` and `mcpx_batch`. `mcpx_exec`,
  `mcpx_tool_invoke` and every other `mcpx_*` extra are never listed.
  Pages are filtered as they arrive with the upstream cursor passed
  through.
- `tools/call` requests are checked before anything reaches upstream; a
  disallowed call returns HTTP 200 with JSON-RPC error `-32602`
  ("not exposed by this door's selector").
  - `mcpx_namespaces` is allowed and its response is filtered to the
    selected set (empty in the conservative profile).
  - `mcpx_catalog` and `mcpx_search` are allowed with unfiltered
    responses (see limitations).
  - `mcpx_types` is allowed only when every requested namespace is in
    the selected set, so the conservative profile rejects it.
  - `mcpx_call` (selected only) resolves `namespace`/`tool` with mcpx's
    own dotted-name rule and allows only in-set namespaces.
  - `mcpx_batch` / `batch_call` (selected only) is allowed only when
    every item resolves in-set and none targets a gateway tool
    (`mcpx_*`, `batch_call`); one violation rejects the whole batch.
  - Everything else, including `mcpx_exec` and `mcpx_tool_invoke`, is
    rejected in both profiles.
- Batched JSON-RPC arrays are checked element by element; rejected
  elements get their own error object while allowed elements proceed.
- `prompts/list` and `resources/list` responses drop entries whose
  `mcpx://<ns>/` URI is out of set; `prompts/get` and `resources/read`
  for such a URI are rejected.
- `initialize`, notifications, `ping` and other methods pass through.

Responses are handled in both framings (JSON and SSE `data:` lines) and
re-emitted unchanged in kind.

v1 limitations: `mcpx_catalog` and `mcpx_search` responses are
metadata and stay unfiltered; the flat code-mode surface is not
offered. These profiles are the door-side stand-in for per-client
capability ceilings — once daemon-side auth lands (#13659, aligned
with #8299) the `ns` selector maps onto a ceiling instead of
Worker-side filtering.

## Secrets — by name only, never values

| Where                                | Name                                                                                                                                                                                                                                                                         |
| ------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| fleet secrets (Bitwarden)            | `cloudflare.access.mcpx-link-client-id` / `-client-secret` — bridge-door token the Worker presents                                                                                                                                                                           |
| fleet secrets (Bitwarden)            | `cloudflare.api-token-mcpx-worker` — scoped deploy token                                                                                                                                                                                                                     |
| fleet secrets (Bitwarden)            | `mcpx.machine-bearer` — the /mcp machine bearer                                                                                                                                                                                                                              |
| fleet secrets (Bitwarden)            | `cloudflare.tunnel.sandbox-link-token` — the sandbox-link tunnel the bridge door rides                                                                                                                                                                                       |
| GitHub environment `mcpx-production` | `MCPX_WORKER_CF_TOKEN` (same deploy token), `BRIDGE_ACCESS_CLIENT_ID`, `BRIDGE_ACCESS_CLIENT_SECRET`, `MACHINE_BEARER`; optional `FLEET_HOSTED_BASE` (var or secret) and `FLEET_HOSTED_SERVICE_TOKEN` (`#32235`, `#32388`)                                                   |
| Worker version secrets               | Required: `ACCESS_CLIENT_ID`, `ACCESS_CLIENT_SECRET`, `MACHINE_BEARER` (uploaded per version by `mcpx-auto-release.yml`); optional: `FLEET_HOSTED_BASE`, `FLEET_HOSTED_SERVICE_TOKEN` (uploaded when set), `ID_NAV_BASE`, `ID_NAV_SERVICE_TOKEN` (`wrangler.toml`, `#32388`) |

## Deploys and rollback

Changes under `pkgs/mcpx/worker/` on `main` trigger
`mcpx-auto-release.yml`. It runs `npm run typecheck` and `npm test`,
uploads the exact merge SHA with the current `mcpx-production`
environment secrets, verifies the candidate retains
`ACCESS_CLIENT_ID`, `ACCESS_CLIENT_SECRET`, `MACHINE_BEARER`, and the
existing `OAUTH_KV` namespace, stages it at 0%, requires the
version-overridden `/version` response to equal the merge SHA, then
promotes and records the deployed commit. The workflow was verified
against production in Actions run [46955901160](https://github.com/developing-today/code/actions/runs/46955901160): live `/version` and
`workers.json.lastDeployedCommit` both report
`1ad8dc675ff2739fe66d944828766a94972cb4f0`.

For rollback, dispatch `mcpx-auto-release.yml` from `main`, choose
`rollback`, provide the full version UUID, and set `confirm_action`.
The workflow validates the selected version's required secrets and KV
namespace before switching traffic, checks `/version` and `/healthz`,
restores the prior version on a failed health gate, and records the
commit that serves afterward. The old separate publish/promote
workflows are retired.

To deploy new values after rotating the environment secrets, dispatch
the same workflow on `main`, choose `deploy`, and set `confirm_action`;
this uses the same exact-SHA gate as a main push.

Tests ([`.github/workflows/mcpx-worker-tests.yml`](../../../.github/workflows/mcpx-worker-tests.yml)) run on pushes to `main`
touching `pkgs/mcpx/worker/**` or the workflow file. [`.github/workflows/mcpx-auto-release.yml`](../../../.github/workflows/mcpx-auto-release.yml)
also triggers on [`.github/scripts/cf-worker-version-release.sh`](../../../.github/scripts/cf-worker-version-release.sh),
[`.github/scripts/record-worker-deploy.sh`](../../../.github/scripts/record-worker-deploy.sh), and itself (plus `workflow_dispatch`),
and runs those checks before uploading.

## Schedule / cron posture

[`wrangler.toml`](wrangler.toml) and [`cloudflare.config.ts`](cloudflare.config.ts) declare no `[triggers]` / `crons`
and [`src/index.ts`](src/index.ts) exports no `scheduled` handler — `mcpx` is strictly a
request-driven OAuth/MCP proxy door. There is no nightly CI schedule for
`pkgs/mcpx/worker/` (the Go `mcpx` daemon's nightly workflows are tracked
separately in [`doc/fleet-schedule-registry.md`](../../../doc/fleet-schedule-registry.md), Surface 4).

## Client setup

- Hosted clients (Claude, ChatGPT): add the custom connector
  `https://mcpx.security.cab/mcp`; the client registers itself and
  sends the owner through the Access sign-in + approval page on
  first connection.
- Header-capable clients (Claude Code, Cursor, other mcpx clients):
  send `Authorization: Bearer <machine bearer>` (fleet secrets:
  `mcpx.machine-bearer`).
