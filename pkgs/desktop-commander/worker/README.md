# desktop-commander Worker — self-hosted MCP endpoint (#13404)

The self-hosted replacement for the vendor's metered Remote Desktop
Commander relay. The vendor's hosted plan meters tool calls (free tier
10,000/month, Pro $20/month); this endpoint has no meter and keeps the
whole path inside the fleet's own Cloudflare account and hardware.

## Path of a request

```
AI client
  -> POST https://commander.security.cab/mcp
     Guarded by this Worker's OAuth 2.1 authorization server
     (src/oauth.ts). Hosted clients (Claude, ChatGPT) connect from
     their own servers and cannot pass a Cloudflare Access login, so
     /mcp takes a Bearer access token instead — or the machine bearer
     for the owner's own tooling.
  -> this Worker (src/index.ts): checks the Bearer, then proxies the
     streamable-HTTP MCP request, swapping the caller's credentials
     for its own bridge egress token.
  -> https://commander-link.security.cab/mcp
     Access app "desktop-commander link (bridge)": service-token-only
     policy (the atlas-search pattern). This door did not change.
  -> sandbox-link Cloudflare Tunnel -> http://localhost:8931 on amd
  -> supergateway (systemd user unit desktop-commander-bridge,
     pkgs/supergateway) in streamable-HTTP mode
  -> the packaged Desktop Commander (pkgs/desktop-commander, stdio)
```

`workers_dev` is off; `commander.security.cab` (a Worker route) is
the only public door. Upstream `/mcp` proxying targets `BRIDGE_BASE`
(`https://commander-link.security.cab` in `wrangler.toml`) using
`ACCESS_CLIENT_ID` and `ACCESS_CLIENT_SECRET`, failing closed with
`500 {"error":"bridge credentials are not configured"}` if either
bridge secret is absent. Unauthenticated probes expose `GET /version`
(deploy-stamped `VERSION` var or `"unknown"` when unset/blank, `#15793`;
non-GET returns `405 {"error":"method not allowed"}`) and `/healthz`
(`200 {"ok":true,"service":"desktop-commander"}`, accepts any HTTP
method). The Worker admits requests only when the URL origin
is exactly the HTTPS OAuth issuer (`https://commander.security.cab`);
other hosts, schemes and ports receive a non-redirecting
`421 {"error":"misdirected request"}` before route, KV or upstream
handling. Wrong HTTP methods on `/register` or `/token` (non-POST) or
`/authorize` (non-GET/POST) return `405 {"error":"method not allowed"}`,
and unknown paths return `404 {"error":"not found"}`. Forwarded and Host headers do not select the door.
This is an origin admission guard, not a replacement for disabling
account-side `workers.dev` exposure. See [the origin admission design](origin-admission-design.md)
for the scope and route model.

## OAuth front door (src/oauth.ts)

Standard MCP authorization shape, so Claude and ChatGPT can connect:

- `GET /.well-known/oauth-protected-resource` (and `.../mcp`) and
  `GET /.well-known/oauth-authorization-server` — public discovery.
- `POST /register` — dynamic client registration (RFC 7591); public
  clients only (`token_endpoint_auth_method: "none"`), redirect URIs
  must be https or loopback http. Clients live in the `OAUTH_KV`
  namespace under `client:<id>`. Requests are limited to 8 KiB, eight
  redirect URIs, and bounded metadata strings. The `REGISTRATION_LIMITER` Cloudflare rate-limit
  binding (`namespace_id = "33013"`) allows five registrations per source IP
  per 60 seconds.
- `GET /authorize` — the approval page, and the ONE path still behind
  Cloudflare Access: the "desktop-commander" Access app is scoped to
  `commander.security.cab/authorize` with the owner-email policy only.
  The Worker also verifies the Access JWT itself (RS256 against the
  team JWKS, audience, owner email) before rendering. Approving
  issues a single-use code (10 min, PKCE S256 bound) via the form's
  POST back to `/authorize`.
- `POST /token` — authorization-code exchange (PKCE verified, code
  consumed on any attempt) issuing an opaque access token (1 h) and
  a rotating refresh token (30 d). Codes and tokens are stored in KV
  under their SHA-256 (`code:<hash>`, `at:<hash>`, `rt:<hash>`),
  never in the clear. Revoke a client by deleting its `at:`/`rt:`
  entries (and its `client:` record) from the namespace.
- `/mcp` without a valid Bearer answers 401 with
  `WWW-Authenticate: Bearer resource_metadata="https://commander.security.cab/.well-known/oauth-protected-resource"`,
  which is what sends hosted clients into the OAuth flow.

The public Access service token that used to guard the whole hostname
is retired at this door (the token still exists; nothing accepts it
here anymore). The bridge door's service token is unchanged.

## Secrets — by name only, never values

| Where                                             | Name                                                                                                                                                     |
| ------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------- |
| fleet secrets (Bitwarden)                         | `cloudflare.access.desktop-commander-link-client-id` / `-client-secret` — bridge-door token the Worker presents                                          |
| fleet secrets (Bitwarden)                         | `cloudflare.access.desktop-commander-client-id` / `-client-secret` — the retired public-door token (kept, unused here)                                   |
| fleet secrets (Bitwarden)                         | `cloudflare.api-token-desktop-commander-worker` — scoped deploy token                                                                                    |
| fleet secrets (Bitwarden)                         | `desktop-commander.machine-bearer` — the /mcp machine bearer                                                                                             |
| GitHub environment `desktop-commander-production` | `DESKTOP_COMMANDER_WORKER_CF_TOKEN` (same deploy token), `BRIDGE_ACCESS_CLIENT_ID`, `BRIDGE_ACCESS_CLIENT_SECRET`, `MACHINE_BEARER`                      |
| Worker version secrets                            | `ACCESS_CLIENT_ID`, `ACCESS_CLIENT_SECRET`, `MACHINE_BEARER` — uploaded per version by `desktop-commander-auto-release.yml` from the environment secrets |

## Deploys and rollback

Changes under `pkgs/desktop-commander/worker/` on `main` trigger
`desktop-commander-auto-release.yml`. It runs typecheck and Worker
tests, uploads the exact merge SHA with the existing
`desktop-commander-production` environment secrets, verifies the
candidate retains `ACCESS_CLIENT_ID`, `ACCESS_CLIENT_SECRET`,
`MACHINE_BEARER`, and the existing `OAUTH_KV` namespace, stages at 0%,
requires the version-overridden `/version` response to equal the merge
SHA, then promotes and records the deployed commit. Production run
[46966200566](https://github.com/developing-today/code/actions/runs/46966200566)
deployed `45b22063b942ecfb5e00a58c23e3a48f39f3102f`; live `/version`,
`/healthz`, and `workers.json.lastDeployedCommit` agree.

For rollback, dispatch `desktop-commander-auto-release.yml` from
`main`, choose `rollback`, provide the full version UUID, and confirm
the action. The workflow validates the selected version's secrets and
KV namespace before switching traffic, checks `/version` and
`/healthz`, restores the prior version if the health gate fails, and
records the commit that serves afterward. The old separate
publish/promote workflows are retired.

To deploy new values after rotating the environment secrets, dispatch
the same workflow from `main`, choose `deploy`, and set
`confirm_action`; this uses the same exact-SHA gate as a main push.

`desktop-commander-worker-tests.yml` runs the Worker tests on main
pushes, and the automatic release workflow repeats typecheck and tests
before upload.

## Laptop side

- `desktop-commander-bridge.service` (user unit; defined in
  `home/common/default.nix`): supergateway wrapping the packaged Desktop
  Commander on `127.0.0.1:8931`, path `/mcp`, stateful sessions,
  `/healthz` for gateway health.
- The vendor device agent (`desktop-commander-remote.service`) has been
  stood down (#13404 step 2); the bridge is the only Desktop Commander
  unit.

## Client setup

- Hosted clients (Claude, ChatGPT): add the custom connector
  `https://commander.security.cab/mcp`; the client registers itself
  and sends the owner through the Access sign-in + approval page on
  first connection.
- Header-capable clients (Claude Code, Cursor, mcpx): send
  `Authorization: Bearer <machine bearer>` (fleet secrets:
  `desktop-commander.machine-bearer`).

## Schedule & CI registry alignment

Cross-reference with `doc/fleet-schedule-registry.md` (Surface 7, #15793, #13404):

- **Worker cron triggers:** none (`wrangler.toml` and `cloudflare.config.ts` declare no cron triggers). The Worker is polled every 5 minutes (`*/5 * * * *` UTC) by `pm-console-edge` via the `DESKTOP_COMMANDER` service binding (`pm-stack/console/edge/wrangler.jsonc`). Note: `wrangler.toml` explicitly sets `workers_dev = false`, while `cloudflare.config.ts` does not yet set `workersDev: false`.
- **CI & release workflows (not scheduled):** `.github/workflows/desktop-commander-worker-tests.yml` runs on pushes to `main` touching `pkgs/desktop-commander/worker/**` (no `schedule` or `workflow_dispatch` trigger), and `.github/workflows/desktop-commander-auto-release.yml` runs on pushes to `main` and `workflow_dispatch`.
