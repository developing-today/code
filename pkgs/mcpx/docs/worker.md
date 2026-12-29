# The door Worker at mcpx.security.cab

mcpx normally lives on one machine: the daemon listens on loopback and a
unix socket, and every local client reaches it there. The door Worker is
the one public way in. It is a Cloudflare Worker, served only at
`mcpx.security.cab`, that stands in front of the laptop's mcpx daemon,
checks who is calling, decides how much of mcpx that caller may see —
that decision is the `ns` selector, below — and proxies what survives
to the bridge on the laptop. It is the self-hosted replacement for a
vendor's metered remote relay, built for
[#13657](https://github.com/developing-today/code/issues/13657) on the
shape of the Desktop Commander door
([#13404](https://github.com/developing-today/code/issues/13404)).

The Worker is not part of the Go module. Its source is
`pkgs/mcpx/worker/`:

| File                 | What it is                                                                                                                             |
| -------------------- | -------------------------------------------------------------------------------------------------------------------------------------- |
| `src/index.ts`       | the router, the `/mcp` bearer check and the proxy to the bridge door                                                                   |
| `src/oauth.ts`       | the OAuth 2.1 authorization server: discovery, registration, `/authorize`, `/token`                                                    |
| `src/filter.ts`      | the `ns` selector: request gating and response filtering at the JSON-RPC layer                                                         |
| `wrangler.toml`      | the Worker definition: name `mcpx`, compatibility date `2025-09-15`, `workers_dev` off, the plain variables and the `OAUTH_KV` binding |
| `worker-config.json` | the `cf` tool's view of the same deployment: worker `mcpx`, the single route `mcpx.security.cab`, `workersDev: false`                  |
| `test/`              | vitest suites for the filter, the OAuth server, the proxy and the promote step                                                         |
| `README.md`          | the Worker's own operational readme; this chapter is its book form                                                                     |

## The door chain

```text
AI client
  -> https://mcpx.security.cab/mcp        (the bare / is the same door)
     this Worker: OAuth bearer or machine bearer checked here;
     the ns selector is computed here, once, and nowhere else
  -> https://mcpx-link.security.cab/mcp   (the bridge door, BRIDGE_BASE)
     a Cloudflare Access application with a service-token-only policy;
     the Worker presents its Access service token on this leg
  -> the sandbox-link Cloudflare Tunnel
  -> http://localhost:8932 on the laptop
  -> the mcpx bridge proxy on 127.0.0.1:8932
  -> the mcpx daemon's /mcp endpoint, found through the daemon's
     state descriptor
```

Three boundaries, three different credentials, and no credential crosses
a boundary it was not issued for:

- The caller's bearer — an OAuth access token this Worker issued, or the
  machine bearer — is checked at the public door and then _removed_.
  The bridge leg carries the Worker's own Access service token
  (`CF-Access-Client-Id` / `CF-Access-Client-Secret`) instead, and any
  Access headers the caller sent are stripped.
- The daemon itself is loopback-only and, as the door reaches it,
  unauthenticated; it trusts its only caller, the local bridge proxy.
  Daemon-side keys and ceilings have landed
  ([#13659](https://github.com/developing-today/code/issues/13659),
  [daemon authentication](daemon-auth.md)), but the bridge does not
  present a daemon key yet. This door is therefore still the daemon's
  security boundary, which is why the filtering below lives here. How
  the selector maps onto daemon ceilings once the bridge carries keys
  is [below](#how-the-selector-maps-onto-daemon-ceilings).
- Only `/mcp` (and its bare-path twin `/`) is proxied. The daemon's
  `/v1/*` API is never proxied and has no public path.

One gap in the chain as recorded: the Worker's own readme and source
describe the bridge proxy on `127.0.0.1:8932` and the `mcpx-link` tunnel
ingress, but no unit or ingress rule defining either exists in this
repository's home configuration — the only bridge defined there is the
Desktop Commander bridge on `127.0.0.1:8931`. Treat the laptop half of
the chain as asserted by the Worker, not yet as described by the
deployment configuration.

## Routes

Every route the router in `src/index.ts` serves, and nothing else —
any other path is a 404 with a JSON `not found` body:

| Route                                       | Method                       | What answers                                                                                                                                                                              |
| ------------------------------------------- | ---------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `/healthz`                                  | any                          | `{"ok": true, "service": "mcpx"}`, no authentication                                                                                                                                      |
| `/version`                                  | GET (405 otherwise)          | `{ "ok": true, "service": "mcpx", "version": "<deployed commit>" }`, no authentication; the deploy-stamped `VERSION` variable, or `"unknown"` when unstamped (#15793)                     |
| `/.well-known/oauth-protected-resource`     | any                          | the RFC 9728 protected-resource document: resource `https://mcpx.security.cab/mcp`, this Worker as its authorization server, scope `mcpx`                                                 |
| `/.well-known/oauth-protected-resource/mcp` | any                          | the same document                                                                                                                                                                         |
| `/.well-known/oauth-authorization-server`   | any                          | the RFC 8414 authorization-server document: the `/authorize`, `/token` and `/register` endpoints, `code` response type, `authorization_code` and `refresh_token` grants, PKCE `S256` only |
| `/register`                                 | POST (405 otherwise)         | dynamic client registration, RFC 7591                                                                                                                                                     |
| `/authorize`                                | GET and POST (405 otherwise) | the approval page and the approval decision; the one path behind Cloudflare Access                                                                                                        |
| `/token`                                    | POST (405 otherwise)         | authorization-code exchange and refresh-token rotation                                                                                                                                    |
| `/mcp`                                      | any                          | the gated, filtered proxy described below                                                                                                                                                 |
| `/`                                         | any                          | exactly `/mcp`: same gate, same proxying; the upstream path is always `/mcp`                                                                                                              |

## Who may call: the authentication model

Hosted MCP clients — Claude, ChatGPT — connect from their own servers
and cannot pass a Cloudflare Access login at `/mcp`. So `/mcp` itself
takes a bearer token, and Access guards only the human leg of the
OAuth flow:

- **OAuth access tokens.** A client registers itself at `/register`
  (public clients only: `token_endpoint_auth_method` must be `none`,
  and every redirect URI must be https, or http on a loopback host).
  It sends its user to `/authorize` with a PKCE `S256` challenge.
  `/authorize` sits behind a Cloudflare Access application scoped to
  `mcpx.security.cab/authorize` whose policy admits the owner's Google
  identity only — and the Worker does not take Access's word for it:
  before rendering the approval page it verifies the Access JWT itself
  (RS256 against the team JWKS from `ACCESS_TEAM_DOMAIN`, the audience
  `ACCESS_AUD`, the issuer, the expiry, and the owner email held in the
  `OWNER_EMAIL` constant in `src/oauth.ts`). Approving mints a
  single-use authorization code, good for 10 minutes; `/token`
  exchanges it — code verifier checked, code consumed on _any_ attempt,
  successful or not — for an opaque access token good for 1 hour and a
  refresh token good for 30 days. Refreshing rotates: the presented
  refresh token dies whatever happens next, and a fresh pair is issued.
- **The machine bearer.** The owner's own tooling skips OAuth and sends
  a static bearer instead (fleet secret `mcpx.machine-bearer`, staged
  into the Worker as the `MACHINE_BEARER` secret). The comparison is
  constant-time (`timingSafeEqual` in `src/oauth.ts`).
- **State.** Everything OAuth lives in the `OAUTH_KV` namespace.
  Clients are stored in the clear under `client:<id>` (they hold
  no secret); pending approvals under `pending:<nonce>` for 10
  minutes; codes and tokens are stored only under the SHA-256 of the
  presented value — `code:<hash>`, `at:<hash>`,
  `rt:<hash>` — never in the clear. Revoking a client is an
  operation on that namespace: delete its `at:` and `rt:` entries, and
  its `client:` record.
- **Refusal.** `/mcp` without a valid bearer is a 401 whose
  `WWW-Authenticate` header points at the protected-resource document —
  that header is what sends a hosted client into the OAuth flow. The
  single scope is `mcpx`; there are no per-client scopes, which is
  exactly the gap the `ns` selector fills, next.

## The `ns` selector

The upstream daemon offers this door no per-client hooks, so the Worker
polices exposure itself, on requests _and_ responses. Enforcement is a
pure function of the request's selector and the message: nothing is
keyed to `Mcp-Session-Id`, and a client cannot widen its own exposure
mid-session except by choosing a wider selector on the next request.

The client picks the selector with the `ns` query parameter on `/mcp`
(or `/`). The router computes it exactly once, in
`resolveFilterSelector` (`src/filter.ts`), strips `ns` before
proxying — the bridge and the daemon never see it — and hands the
selector to the gate and the filter. Any caller `codemode` parameter is
dropped the same way: only the code-mode surface is offered.

| `ns`                  | Profile        | Selected set | What it means                                                                                    |
| --------------------- | -------------- | ------------ | ------------------------------------------------------------------------------------------------ |
| absent                | `conservative` | empty        | discovery only: see the catalogue, call nothing                                                  |
| `a,b`                 | `selected`     | `{a, b}`     | discovery, plus calls into exactly namespaces `a` and `b`                                        |
| `*`                   | `full`         | —            | no filtering at all: the whole daemon, as a local client would see it                            |
| empty, or only commas | `selected`     | empty        | still enforced as an empty set; an empty selector never silently widens to the discovery profile |

### What each profile may do

The discovery tools are `mcpx_namespaces`, `mcpx_catalog`,
`mcpx_types` and `mcpx_search`. The selected profile adds exactly two
dispatch tools, `mcpx_call` and `mcpx_batch`. `mcpx_exec`,
`mcpx_tool_invoke` and every other `mcpx_*` extra are never exposed by
the conservative or selected profiles — not in listings, and not by
calling them directly.

- **`tools/list`** responses are filtered to the profile's tool set.
- **`tools/call`** requests are gated _before_ anything reaches the
  bridge; a refused call never touches the daemon:
  - `mcpx_namespaces`, `mcpx_catalog` and `mcpx_search` are allowed in
    both profiles. The `mcpx_namespaces` _response_ is filtered to the
    selected set (empty under conservative); `mcpx_catalog` and
    `mcpx_search` responses are metadata and pass unfiltered — a known
    v1 limitation, below.
  - `mcpx_types` is allowed only when the caller names a namespace
    list and every entry is in the selected set. With no list the
    upstream would list every namespace's types, so the call is
    refused — which means the conservative profile, whose set is
    empty, refuses `mcpx_types` even though it lists it.
  - `mcpx_call` (selected only) resolves its `namespace` / `tool`
    arguments with mcpx's own dotted-name rule — a dotted name splits
    on the first dot, from either argument — and is allowed only when
    the resolved namespace is in the set.
  - `mcpx_batch` and its alias `batch_call` (selected only) are
    all-or-nothing _as a tool call_: every item must resolve to a
    namespace in the set, and no item may target a gateway tool (any
    `mcpx_*` name, or `batch_call`). One bad item refuses the whole
    batch call.
  - Everything else is refused, in both profiles.
- **JSON-RPC batches** — an array body, as distinct from the
  `mcpx_batch` tool — are gated element by element. Allowed elements
  go upstream; each refused element gets its own error object, and the
  two halves are merged back into one response (as appended SSE events
  when the upstream answer is a stream). If _every_ element is refused,
  the door answers itself and nothing is called upstream at all.
- **Prompts and resources.** `prompts/list` and `resources/list`
  responses drop entries whose `mcpx://<ns>/…` URI is outside
  the selected set, and `prompts/get` / `resources/read` for such a URI
  are refused. URIs that are not `mcpx://` URIs pass.
- **Everything else passes**: `initialize`, `ping`, notifications and
  any other method are proxied untouched; list-shaped answers are
  filtered on the way back instead.
- **Responses** are filtered in whichever framing the upstream used —
  plain JSON or SSE `data:` lines — and re-emitted in the same framing.
  The full profile is the exception: its response streams through
  untouched.

### Refusal shape

A refused call is not an HTTP error. The door answers HTTP 200 with a
JSON-RPC error object:

```json
{ "jsonrpc": "2.0", "id": 1, "error": { "code": -32602, "message": "not exposed by this door's selector" } }
```

(`-32602` and that message are the `NOT_EXPOSED_ERROR` constant in
`src/filter.ts`; the `id` is the refused message's own id.) A body that
is not JSON-RPC the gate can police — unparseable, or carrying no
`method` at all — is forwarded untouched; the gate fails open on shape
and closed on meaning.

### How the selector maps onto daemon ceilings

The daemon now authenticates HTTP callers with per-user keys and
resolves each key to a named capability ceiling
([daemon authentication](daemon-auth.md), section 2.3). A keyed caller
can call only the tools its ceiling allows, and the daemon's namespace,
tool and search listings drop everything else (section 2.7.3). The
design record fixes how this door's selector maps onto those ceilings
(section 2.6):

- **One daemon key per door credential.** The machine bearer maps to a
  key with user `door` and label `door-machine`. Each registered OAuth
  client maps to its own key, user `door` and label
  `door-client-<client_id>`, provisioned by the bridge when the client
  registers. The caller's own bearer is still removed at the door; the
  daemon key is issued only for the bridge-to-daemon leg.
- **The selector narrows the ceiling.** Effective exposure is the key's
  ceiling intersected with the selector. An absent `ns` still means
  discovery only, and a list still means exactly those namespaces.
  `*` means no narrowing, so it exposes the key's ceiling and nothing
  wider: under a key with the `discovery` ceiling, `ns=*` is still
  discovery only. A client can narrow its exposure, or ask up to its
  ceiling, but never widen it.
- **The door keeps filtering.** Door-side request gating and response
  filtering stay as defense in depth when the mapping lands. Retiring
  them is a later decision made on measurements, and `/v1` stays
  unproxied.

| `ns`   | Exposure without daemon keys (today) | Exposure with daemon keys                  |
| ------ | ------------------------------------ | ------------------------------------------ |
| absent | discovery, enforced by this door     | discovery, by the door and the key ceiling |
| `a,b`  | namespaces `a` and `b`, by this door | the key's ceiling narrowed to `a` and `b`  |
| `*`    | the whole daemon                     | the key's ceiling, never wider             |

Status: the key store, the `auth.mode` gate, keyed tool-call ceilings
and ceiling-filtered listings are on main. The bridge presenting keys,
and with it the `*` cap in the last row, is slice 7 of the design
record, still open on #13659 together with client migration (slice 6)
and gateway-tool mapping and quotas. Until slice 7 lands, leave
`auth.mode` at `off` on the host behind this door: `required` refuses
every HTTP caller without a valid key, and the bridge presents none.

## Configuration and secret reference

Every load-bearing name below is spelled as it appears in
`wrangler.toml`, `src/index.ts` or `src/oauth.ts`. Secret _values_
appear nowhere in the repository; only their names do.

Plain variables (`[vars]` in `wrangler.toml`):

| Name                 | Value in the repository                | What it is                                                                                                    |
| -------------------- | -------------------------------------- | ------------------------------------------------------------------------------------------------------------- |
| `BRIDGE_BASE`        | `https://mcpx-link.security.cab`       | the bridge door; the proxy's upstream, always at path `/mcp`                                                  |
| `ACCESS_TEAM_DOMAIN` | `snowy-sun-58a9.cloudflareaccess.com`  | the Access team domain hosting the JWKS the Worker verifies `/authorize` assertions against                   |
| `ACCESS_AUD`         | the audience string in `wrangler.toml` | the audience of the Access application scoped to `/authorize`; an assertion for any other audience is refused |

Bindings and secrets:

| Name                   | Kind                                         | What it is                                                                                                |
| ---------------------- | -------------------------------------------- | --------------------------------------------------------------------------------------------------------- |
| `OAUTH_KV`             | KV namespace binding (id in `wrangler.toml`) | all OAuth state: clients, pending approvals, hashed codes and tokens                                      |
| `ACCESS_CLIENT_ID`     | per-version Worker secret                    | the Access service token's client id for the bridge door                                                  |
| `ACCESS_CLIENT_SECRET` | per-version Worker secret                    | its secret; with the id, presented as `CF-Access-Client-Id` / `CF-Access-Client-Secret` on the bridge leg |
| `MACHINE_BEARER`       | per-version Worker secret                    | the static bearer the owner's machine clients present at `/mcp`                                           |

Where the values live, by name only:

| Store                                | Names                                                                                                                                                                                                                                                                        |
| ------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| fleet secrets                        | `cloudflare.access.mcpx-link-client-id`, `cloudflare.access.mcpx-link-client-secret` (the bridge-door token), `mcpx.machine-bearer`, `cloudflare.api-token-mcpx-worker` (the scoped deploy token), `cloudflare.tunnel.sandbox-link-token` (the tunnel the bridge door rides) |
| GitHub environment `mcpx-production` | `MCPX_WORKER_CF_TOKEN`, `BRIDGE_ACCESS_CLIENT_ID`, `BRIDGE_ACCESS_CLIENT_SECRET`, `MACHINE_BEARER`                                                                                                                                                                           |
| Worker version secrets               | `ACCESS_CLIENT_ID`, `ACCESS_CLIENT_SECRET`, `MACHINE_BEARER` — uploaded per version by `mcpx-auto-release.yml` from the environment secrets                                                                                                                                  |

Fixed in code, not configuration: the issuer and resource
(`https://mcpx.security.cab` and `…/mcp`), the scope `mcpx`, the owner
email (`OWNER_EMAIL`), and the lifetimes — code and pending approval
600 seconds, access token 3600 seconds, refresh token 30 days.

## Failure shapes

| Symptom                                                                    | Where it comes from                 | Meaning                                                                                                                                                                                                                                                                                                                            |
| -------------------------------------------------------------------------- | ----------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 401 `{"error": "unauthorized"}` with a `WWW-Authenticate` resource pointer | `/mcp` gate                         | no bearer, or neither an unexpired OAuth token nor the machine bearer                                                                                                                                                                                                                                                              |
| 404 `{"error": "not found"}`                                               | the router                          | the path is not one of the routes above                                                                                                                                                                                                                                                                                            |
| 405 `{"error": "method not allowed"}`                                      | `/register`, `/authorize`, `/token` | wrong method for the endpoint                                                                                                                                                                                                                                                                                                      |
| 500 `{"error": "bridge credentials are not configured"}`                   | `/mcp`, after the bearer check      | the deployed version carries no `ACCESS_CLIENT_ID` / `ACCESS_CLIENT_SECRET`; the door refuses rather than proxying unauthenticated to the bridge                                                                                                                                                                                   |
| HTTP 200 with JSON-RPC `-32602`                                            | the filter gate                     | the selector does not expose that call; nothing reached the daemon                                                                                                                                                                                                                                                                 |
| OAuth `invalid_grant` from `/token`                                        | the token endpoint                  | unknown, expired or already-consumed code; a code whose client, redirect URI or PKCE verifier does not match; an unknown, expired or rotated-out refresh token. Codes and refresh tokens are consumed on the attempt, so a failed exchange cannot be retried with the same material                                                |
| OAuth `invalid_client_metadata` / `invalid_redirect_uri` from `/register`  | registration                        | a non-JSON body, a client asking for a token-endpoint auth method other than `none`, or redirect URIs that are not https / loopback http                                                                                                                                                                                           |
| OAuth `unsupported_grant_type` from `/token`                               | the token endpoint                  | a grant other than `authorization_code` or `refresh_token`                                                                                                                                                                                                                                                                         |
| an HTML error page from `/authorize` (403, or 400)                         | the authorization endpoint          | 403: no verifiable Access assertion for the owner — the request did not come through the Access application as the owner. 400: unknown client, unregistered redirect URI, a response type other than `code`, a missing or non-`S256` PKCE challenge, or a scope outside `mcpx`; on POST, an expired or already-used approval nonce |
| a redirect to the client with `error=access_denied`                        | `/authorize` POST                   | the owner pressed Deny — a completed flow, not a failure                                                                                                                                                                                                                                                                           |
| the upstream's own status and body                                         | the proxy                           | once a request passes the gate, upstream answers — including its errors, its `Mcp-Session-Id` header and its SSE streams — pass back untouched, subject to response filtering                                                                                                                                                      |

## Operations

**Tests.** The Worker has its own suite, independent of the Go module:
`npm test` (vitest) and `npm run typecheck` in `pkgs/mcpx/worker/`. The
`mcpx-worker-tests.yml` workflow runs them on pushes to `main` touching
`pkgs/mcpx/worker/**` or `.github/workflows/mcpx-worker-tests.yml` (no
`pull_request` trigger; see `.github/ci-policy.md`).

Main pushes under `pkgs/mcpx/worker/` use
`mcpx-auto-release.yml`. The workflow typechecks and tests the Worker,
uploads the merge SHA with the existing `mcpx-production` environment
secrets, verifies the candidate retains its three required secrets and
the configured `OAUTH_KV` namespace, stages at 0%, requires the
version-overridden `/version` answer to equal the merge SHA, then
promotes and records it. Production run
[46955901160](https://github.com/developing-today/code/actions/runs/46955901160)
deployed `1ad8dc675ff2739fe66d944828766a94972cb4f0`; live `/version`
and the platform registry report the same SHA. The first-deploy and
publish-workflow issues #13770 and #13754 are resolved.

To roll back, dispatch `mcpx-auto-release.yml` from `main`, choose
`rollback`, enter the full version UUID, and confirm the action. The
workflow verifies the version bindings before deployment, checks
`/version` and `/healthz`, restores the prior version if the check
fails, and records the commit serving after rollback. To deploy rotated
Worker secret values, dispatch the workflow with `deploy` and
confirmation; it uses the same exact-SHA gate as a main push.

**Revocation and rotation.** Revoke an OAuth client by deleting its
`at:` / `rt:` entries (and its `client:` record) from `OAUTH_KV`.
Rotate the machine bearer or the bridge service token in fleet
secrets, update the `mcpx-production` environment from them, and
dispatch the confirmed `deploy` operation. Worker-side values are
per-version secrets, so rotation is a deployment, not an edit.

**Client setup.** Hosted clients add the custom connector
`https://mcpx.security.cab/mcp` and are walked through registration,
the Access sign-in and the approval page on first connection.
Header-capable clients (Claude Code, Cursor, other mcpx clients) send
`Authorization: Bearer <machine bearer>` and choose their
exposure with `?ns=` on the URL.

## The related work, in order

The door's own items, in the order they should be worked — the same
shape as the programme's issue map, narrowed to this Worker:

| Order | Issue                                                                                                                                                      | What it is                                                                                                                                                                                                 | Depends on                                                                                                |
| ----- | ---------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------- |
| 1     | [#13770](https://github.com/developing-today/code/issues/13770) — mcpx Worker does not exist on the Cloudflare account                                     | Resolved: the first production release is live and the registry records its exact SHA (run #46955901160).                                                                                                  | —                                                                                                         |
| 2     | [#13754](https://github.com/developing-today/code/issues/13754) — main CI failure: mcpx worker publish workflow                                            | Resolved: `mcpx-auto-release.yml` runs on main pushes, verifies the exact candidate SHA, promotes, and records it.                                                                                         | —                                                                                                         |
| 3     | [#13657](https://github.com/developing-today/code/issues/13657) — public endpoint at mcpx.security.cab with OAuth/Google-SSO front door and machine bearer | The live endpoint and automatic exact-SHA release are available; the issue remains open for its OAuth, Access, and client-setup acceptance checks.                                                         | The implementation (#13697, closed) is live; interactive connector setup remains a separate hands action. |
| 4     | [#13659](https://github.com/developing-today/code/issues/13659) — per-user/per-key authentication in the daemon                                            | moves authentication into the Go daemon and resolves each identity to a CapabilityCeiling / PolicySession; the `ns` selector then _maps onto_ a ceiling instead of being enforced by Worker-side filtering | #13657's door as the interim boundary; its own design record first. Does not block the door               |
| —     | [#13697](https://github.com/developing-today/code/issues/13697) — public front-door Worker with OAuth and selector enforcement                             | the implementation of #13657, including this Worker's source and tests — **closed**                                                                                                                        | —                                                                                                         |
| —     | [#13404](https://github.com/developing-today/code/issues/13404) — self-hosted Desktop Commander MCP endpoint                                               | the proven pattern this door mirrors: Worker front door, Access gate, laptop bridge (covered in the fleet book)                                                                                            | —                                                                                                         |

Dependency map, in words: #13404 proved the shape; #13697 built the
mcpx door from it for #13657; U6 verified the automatic release and
live version record, resolving #13770 and #13754. Issue #13659 is the
follow-on that retires this chapter's central assumption — that
exposure policy lives in the proxy — once the daemon can hold it
itself.

## Disagreement rulings (register #13965, items M2–M6)

Where the Worker's wording and the code disagreed, the code won.
Each ruling below cites the evidence it rests on; M1 needed no ruling
(it was settled: manifest registration,
`pkgs/mcpx/docs/compendium.manifest.json:1197`).

- **M2 — the laptop half of the door chain is asserted, not
  configured. Ruling: the chapter says so, and keeps saying so.**
  `pkgs/mcpx/worker/README.md:24-25` and `src/index.ts:18` describe a
  bridge proxy on `127.0.0.1:8932` reached through the `sandbox-link`
  tunnel — but no unit, service or ingress rule defining either exists
  in `home/`, `pkgs/mcpx/modules/` or `pkgs/mcpx/daemon/` (grep for
  `8932` across those trees is empty). The only bridge this
  repository's home configuration defines is the Desktop Commander
  bridge on `127.0.0.1:8931`
  (`home/common/default.nix`, `desktop-commander-bridge`). The
  chapter's door-chain section records the laptop legs as asserted by
  the Worker, not as described by the deployment configuration, and
  the Operations section treats every live statement as code behaviour
  verified by the test suite, not a probed endpoint.
- **M3 — "transparent" is a property of the full profile only.
  Ruling: the chapter now says exactly that.** `src/index.ts:26` and
  `:140` call the `/mcp` proxy "transparent", but in the conservative
  and selected profiles the door gates request bodies
  (`gatewayCallAllowed`, `src/filter.ts:122`) and filters responses
  (`filterMcpResponse`); only the full profile short-circuits both
  (`selector.mode === "full"` returns at `filter.ts:127`, and the
  response streams through untouched). The chapter's `ns` selector
  section names the full profile as the exception whose response
  "streams through untouched". The source comments keep the word in
  its narrow sense — the proxy adds no framing of its own — and the
  code wins where the two could be read apart.
- **M4 — the #8299 cite stands. Ruling: #8299 is related, and the
  alignment target is #13659's own choice.** `README.md:127` says
  daemon-side auth lands "aligned with #8299". #8299's scope is role
  definitions as first-class world configuration whose definition
  shape includes the capability ceiling — the same `CapabilityCeiling`
  / `PolicySession` model the id book records as shipped
  (`pkgs/id/book/concepts/capabilities.md:51`, `id_caps::mcp_policy`).
  And #13659's own scope text names "#8299 and neighbors" as the work
  the daemon auth aligns with. There is no mis-citation to repair; the
  chapter keeps pointing at #13659, and the question of what #8299
  delivers belongs to #13659's design record, not to this chapter.
- **M5 — the door route lives in `worker-config.json`, not
  `wrangler.toml`. Ruling: recorded in the source table.** The
  `mcpx.security.cab` route exists only in
  `pkgs/mcpx/worker/worker-config.json:1` (whose `routes` array names the
  door); `wrangler.toml` defines no route — grep for `route` in that
  file is empty. The chapter's source table describes
  `worker-config.json` as "the `cf` tool's view of the same deployment" and
  `wrangler.toml` without any route claim, which matches the code.
- **M6 — `mcpx_types` is listed but uncallable under the conservative
  profile. Ruling: recorded as intended behaviour, with the one
  genuinely open question named.** `mcpx_types` is in
  `DISCOVERY_TOOLS` (`src/filter.ts:30`) so every non-full profile
  lists it, but the call path refuses it unless the caller is
  `selected` _and_ names an in-set namespace list (`src/filter.ts:134`;
  the "leaks out-of-set names" comment at `:137-139` states the
  reason). Listing-without-calling under conservative is therefore
  deliberate, not an oversight — the same shape as catalog/search
  metadata being visible but uncallable — and the chapter's selector
  section already records the consequence ("the conservative profile
  ... refuses `mcpx_types` even though it lists it"). The open
  decision, stated here and not smuggled in: whether the conservative
  `tools/list` _should_ advertise a tool that profile can never call
  is undecided — no commit message, test name or review comment in the
  Worker's history (`020967e2131` is the sole authoring commit)
  records the intent. If that ever matters, file it as its own issue;
  this chapter will not guess.

## Limitations, stated once

- `mcpx_catalog` and `mcpx_search` responses are unfiltered metadata:
  under the conservative and selected profiles a caller can learn that
  namespaces outside its set exist, though it cannot call into them.
- The flat (non-code-mode) surface is not offered; a caller's
  `codemode` parameter is dropped.
- The selector is chosen by the caller, not assigned to the caller:
  any holder of a valid bearer can ask for `?ns=*`. The selector is an
  exposure control for well-behaved clients, not an authorization
  boundary between callers. That boundary is #13659's work: the
  daemon side has landed, and the bridge presenting per-client keys is
  still open (see
  [How the selector maps onto daemon ceilings](#how-the-selector-maps-onto-daemon-ceilings)).
- The daemon behind the bridge is unauthenticated by design; the door
  is the boundary, and nothing else may be given a path to the bridge.
