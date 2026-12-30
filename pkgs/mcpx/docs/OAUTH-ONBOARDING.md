# Fleet MCP OAuth Enrollment & Onboarding Guide (`mcpx.security.cab` + `fleet-hosted`)

**Epics**: [#32235](https://github.com/developing-today/code/issues/32235) (Fleet MCP OAuth enrollment) and [#32234](https://github.com/developing-today/code/issues/32234) (Cloudflare git and PR replication — read-only mirror mode)
**Owner surface**: `pkgs/mcpx/worker/` (OAuth 2.1 terminus & `fleet.*` router), `pkgs/fleet/hosted-worker/` (typed `fleet.*` MCP backend), `pkgs/fleet/crates/fleet-agent/` (CLI enrollment), `pkgs/fleet/crates/fleet/src/mcp/http.rs` (auth headers & health probes)
**Last updated**: 2026-12-26

This guide explains how operators and external agents (ChatGPT, Claude, remote MCP connectors, and noninteractive clean-seat CLIs) enroll against `https://mcpx.security.cab`, invoke scoped `fleet.*` tools backed by `fleet-hosted` without ever receiving personal PATs or GitHub App private keys, handle revocation, diagnose failures without exposing credentials, and distinguish `#32234` read-only mirror mode from live GitHub writes.

> **No raw secrets in URLs, argv, logs, profiles, or artifacts.** All authorization codes, access tokens, refresh tokens, and bootstrap tokens are stored hashed (SHA-256) in `OAUTH_KV`, transmitted only in request bodies or `Authorization: Bearer` headers, and referenced locally by name only.

---

## 1. Architecture Overview

```text
External Agent (ChatGPT / Claude / Clean-Seat CLI)
  │  OAuth 2.1 + PKCE S256 + RFC 8707 resource + RFC 7009 revoke
  │  (or single-use POST /oauth/bootstrap/exchange for noninteractive CLI)
  ▼
mcpx.security.cab  [pkgs/mcpx/worker/]
  ├── authenticateAccessToken() ──► TokenRecord (seat, agent_id, repos, capabilities, family_id)
  ├── authorizeFilterSelector() ──► blocks caller-supplied ?ns=* widening
  ├── fleet.* JSON-RPC tools ─────► fleet-hosted [pkgs/fleet/hosted-worker/]
  │   (service-token auth; caller      ├── GET /v1/mcp/tools, POST /v1/mcp/tools/call
  │    built strictly from             ├── GitHub App rotation (reads, bounded writes,
  │    TokenRecord; secrets scrubbed)  │   expected-SHA merge, allowlisted workflow dispatch)
  │                                    ├── D1 durable idempotency & audit (fleet_mcp_audit)
  │                                    └── Replica freshness reader ──► git.security.cab/api/v1/*
  └── non-fleet namespaces ───────► existing laptop bridge proxy (BRIDGE_BASE)
```

- **Fail-closed routing**: If `fleet-hosted` upstream configuration (`FLEET_HOSTED_SERVICE_TOKEN` plus either `FLEET_HOSTED` service binding or `FLEET_HOSTED_BASE`) is absent, `fleet.*` calls return HTTP `503` / JSON-RPC `-32000` (`fleet_hosted_unconfigured`, `source: "unavailable"`, `stale: true`, `read_only_mode: true`) and **never** fall through to the laptop bridge.
- **Scope separation**: `fleet:*` callers never require laptop bridge Access credentials (`ACCESS_CLIENT_ID` / `ACCESS_CLIENT_SECRET`) for `initialize`, `ping`, `notifications/*`, `tools/list`, or `fleet.*` `tools/call`. Legacy `mcpx` callers keep their existing bridge path unchanged.

---

## 2. OAuth 2.1 Discovery Endpoints (RFC 9728 & RFC 8414)

Both discovery documents are public and served by `pkgs/mcpx/worker/src/oauth.ts`.

### 2.1 Protected Resource Metadata (RFC 9728)

`GET https://mcpx.security.cab/.well-known/oauth-protected-resource`

```json
{
  "resource": "https://mcpx.security.cab/mcp",
  "authorization_servers": ["https://mcpx.security.cab"],
  "bearer_methods_supported": ["header"],
  "scopes_supported": ["mcpx", "fleet:read", "fleet:queue", "fleet:test", "fleet:pr:write", "fleet:pr:merge"]
}
```

Unauthenticated requests to `POST https://mcpx.security.cab/mcp` return `401` with:

```text
www-authenticate: Bearer resource_metadata="https://mcpx.security.cab/.well-known/oauth-protected-resource"
```

### 2.2 Authorization Server Metadata (RFC 8414)

`GET https://mcpx.security.cab/.well-known/oauth-authorization-server`

```json
{
  "issuer": "https://mcpx.security.cab",
  "authorization_endpoint": "https://mcpx.security.cab/authorize",
  "token_endpoint": "https://mcpx.security.cab/token",
  "registration_endpoint": "https://mcpx.security.cab/register",
  "revocation_endpoint": "https://mcpx.security.cab/revoke",
  "revocation_endpoint_auth_methods_supported": ["none"],
  "response_types_supported": ["code"],
  "grant_types_supported": ["authorization_code", "refresh_token"],
  "code_challenge_methods_supported": ["S256"],
  "token_endpoint_auth_methods_supported": ["none"],
  "scopes_supported": ["mcpx", "fleet:read", "fleet:queue", "fleet:test", "fleet:pr:write", "fleet:pr:merge"],
  "resource": "https://mcpx.security.cab/mcp",
  "service_documentation": "https://github.com/developing-today/code/issues/32235"
}
```

### 2.3 RFC 8707 `resource` (Audience) Binding

- Default and only allowed `resource` audience: `https://mcpx.security.cab/mcp` (`ALLOWED_RESOURCES`).
- Query or fragment components on `resource` are rejected.
- `resource` is validated and bound across `/authorize`, `/token` (`authorization_code` and `refresh_token`), `/oauth/bootstrap/mint`, `/oauth/bootstrap/exchange`, and `authenticateAccessToken`. Mismatched or unknown audiences fail closed with `400`/`403` `invalid_target`.

---

## 3. Remote MCP OAuth 2.1 + DCR + PKCE S256 Setup (ChatGPT, Claude, Connectors)

### Step 1 — Point the connector at `https://mcpx.security.cab/mcp`

ChatGPT, Claude, and other RFC 9728-aware remote MCP clients discover the authorization server automatically from `/.well-known/oauth-protected-resource` and `/.well-known/oauth-authorization-server`.

### Step 2 — Dynamic Client Registration (RFC 7591)

`POST https://mcpx.security.cab/register` (`Content-Type: application/json`)

- Public clients only (`token_endpoint_auth_method: "none"`).
- `redirect_uris` must use `https://` or loopback `http://` (`localhost`, `127.0.0.1`, `[::1]`, per RFC 8252).
- Client records are stored under `client:<client_id>` in `OAUTH_KV`.

### Step 3 — Authorization Request (`GET /authorize`)

`/authorize` is the single browser route protected by Cloudflare Access (`ACCESS_TEAM_DOMAIN`, `ACCESS_AUD`, owner email check). The Worker re-verifies the Access RS256 JWT signature, audience, and owner identity before rendering the consent page.

Supported query parameters:

| Parameter               | Required | Validation / Notes                                                                                                                                                                           |
| ----------------------- | -------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `client_id`             | Yes      | Must match a registered client from `/register`.                                                                                                                                             |
| `redirect_uri`          | Yes      | Must exactly match a registered URI for `client_id`.                                                                                                                                         |
| `response_type`         | Yes      | Must be `code`.                                                                                                                                                                              |
| `code_challenge`        | Yes      | PKCE S256 challenge.                                                                                                                                                                         |
| `code_challenge_method` | Yes      | Must be `S256`.                                                                                                                                                                              |
| `resource`              | No       | RFC 8707 audience; defaults to `https://mcpx.security.cab/mcp`.                                                                                                                              |
| `scope`                 | No       | Space-separated subset of `scopes_supported`; defaults to `mcpx`.                                                                                                                            |
| `seat`                  | No       | Seat label shown on consent and recorded in `TokenRecord` (defaults to `client_name` or `"oauth-client"`).                                                                                   |
| `agent_id`              | No       | Optional existing ID matching `^agt_[A-Za-z0-9_-]{6,64}$`; otherwise generated on approval.                                                                                                  |
| `repos`                 | No       | Exact comma/list `owner/repo` entries; wildcards rejected.                                                                                                                                   |
| `installations`         | No       | GitHub App installation IDs (`^[A-Za-z0-9._-]{1,64}$`).                                                                                                                                      |
| `capabilities`          | No       | Exact tool or scoped prefix entries (e.g., `fleet.enrollment.status`, `fleet.repo.*`, `ns:<name>`); bare `*` and `ns:*` are rejected. Legacy `scope=mcpx` defaults to `[]` (discovery only). |
| `ttl_seconds`           | No       | Positive integer; default `3600s` (1h), hard cap `86400s` (24h).                                                                                                                             |
| `state`                 | No       | Opaque CSRF state echoed back on redirect.                                                                                                                                                   |

### Step 4 — Owner Consent Screen

Before approval (`POST /authorize` with single-use `nonce`), the consent page renders all grant fields HTML-escaped under strict headers (`Content-Security-Policy: default-src 'none'; style-src 'unsafe-inline'; form-action 'self'`, `X-Content-Type-Options: nosniff`, `Cache-Control: no-store`):

- **Seat** (`seat`)
- **Agent identity** (`agt_<id>`, or `"new agent identity (generated on approval)"`)
- **Resource audience** (`resource`)
- **Scopes** (`scope`)
- **Capabilities** (`capabilities`, or `"none (discovery only)"`; displays an explicit warning if `mcpx:bridge:*` or `fleet.*` is requested)
- **Repositories** (`repos`, or `"none"`)
- **Installations** (`installations`, or `"none"`)
- **Access token TTL** (default `1h`, max `24h`)
- **Refresh token TTL** (`30d`)

Pending consent records (`pending:<nonce>`) expire in `600s` and are deleted on first POST (approve or deny). Authorization codes (`code:<sha256>`) expire in `600s` and are single-use.

### Step 5 — Token Exchange & Rotation (`POST /token`)

Send `application/x-www-form-urlencoded`:

- `grant_type=authorization_code` with `code`, `redirect_uri`, `client_id`, `code_verifier`, and optional `resource`.
- `grant_type=refresh_token` with `refresh_token`, optional `client_id`, and optional `resource`.

Responses include `Cache-Control: no-store` and return:

```json
{
  "access_token": "<opaque>",
  "token_type": "Bearer",
  "expires_in": 3600,
  "refresh_token": "<opaque>",
  "scope": "fleet:read",
  "resource": "https://mcpx.security.cab/mcp",
  "agent_id": "agt_...",
  "seat": "chatgpt-sandbox-01",
  "repos": ["developing-today/code"],
  "installations": ["5612056"],
  "capabilities": ["fleet.enrollment.status", "fleet.repo.*"]
}
```

### Step 6 — Scoped `TokenRecord` Stored Hashed in `OAUTH_KV`

Both access tokens (`at:<sha256>`) and refresh tokens (`rt:<sha256>`) store only hashed keys with:

`client_id`, `agent_id`, `seat`, `resource`, `scope`, `repos`, `installations`, `capabilities`, `family_id`, `issued_at`, `expires_at`, `token_ttl_s`, and optional `revoked_at`. Active/revoked agent state is tracked under `agent:<agent_id>`.

---

## 4. Noninteractive Clean-Seat CLI Enrollment (Bootstrap Flow)

For headless or clean cloud seats that cannot complete an interactive browser login, use the owner-minted single-use bootstrap exchange.

### 4.1 Owner Mints a Single-Use Bootstrap Token

`POST https://mcpx.security.cab/oauth/bootstrap/mint` (requires owner Cloudflare Access JWT)

Request JSON body:

```json
{
  "seat": "disposable-seat-01",
  "scope": "fleet:read fleet:queue fleet:test",
  "repos": ["developing-today/code"],
  "installations": ["5612056"],
  "capabilities": ["fleet.enrollment.status", "fleet.repo.*", "fleet.queue.*", "fleet.test.*"],
  "resource": "https://mcpx.security.cab/mcp",
  "client_id": "bootstrap-cli",
  "ttl_seconds": 300,
  "token_ttl_seconds": 3600
}
```

- `ttl_seconds` (bootstrap token TTL): default `300s`, max `900s`.
- `token_ttl_seconds` (issued access token TTL): default `3600s`, max `86400s`.
- Optional `agent_id` binds to an existing `agt_*` identity; otherwise a new `agt_<hex>` and `fam_<hex>` are minted.
- The Worker stores **only** the SHA-256 hash under `boot:<sha256>` in `OAUTH_KV` and returns `201` (`Cache-Control: no-store`) with `bootstrap_token` (`mcpx_boot_<hex>`), `expires_at`, `expires_in`, and the bound grant metadata.

### 4.2 Seat Exchanges the Bootstrap Token

`POST https://mcpx.security.cab/oauth/bootstrap/exchange` (`Content-Type: application/json`)

- **Strict query-string refusal**: ANY URL query parameter causes `400 invalid_request` (`"bootstrap credentials must not be passed in URL query parameters"`).
- Body: `{ "bootstrap_token": "<from env/stdin>", "client_id": "...", "resource": "https://mcpx.security.cab/mcp" }`.
- Replay protection: checks `used_boot:<sha256>`, writes the consumed marker (`expirationTtl: BOOTSTRAP_MAX_TTL_S + 3600`), and deletes `boot:<sha256>` before issuing tokens.
- Validates expiration, RFC 8707 `resource` match, and family/agent revocation before returning the standard `issueTokens` JSON payload (`Cache-Control: no-store`).

> Note: Cloudflare Workers KV is eventually consistent; `used_boot:<sha256>` + delete-before-issue stops standard retries and double-spends within a POP, whereas globally strictly serializable single-use locking would require a Durable Object.

### 4.3 `fleet agent enroll` CLI for Non-Binary Seats

`pkgs/fleet/crates/fleet-agent/src/enroll.rs` routes non-`Seat::Binary` kinds (`dot`, `duet`, `http` as `Seat::Http`; `claude`, `chatgpt` as `Seat::Connector`) and any explicit `--mcp-exchange-url` through the MCP OAuth bootstrap exchange. `Seat::Binary` continues using the existing `fleet bridge exchange` path.

```bash
export MCPX_BOOTSTRAP_TOKEN='<single-use-token-from-owner>'

fleet agent enroll \
  --kind claude \
  --name disposable-seat-01 \
  --bootstrap-env MCPX_BOOTSTRAP_TOKEN \
  --mcp-exchange-url https://mcpx.security.cab/oauth/bootstrap/exchange \
  --mcp-resource https://mcpx.security.cab/mcp \
  --mcp-client-id bootstrap-cli \
  --token-store-ref mcpx-oauth-disposable-seat-01
```

Key flags and safety invariants:

- `--bootstrap-env VAR`: reads the bootstrap token from an environment variable (preferred over `--bootstrap TOKEN` so the token never appears in process `argv`).
- `--mcp-exchange-url URL`: requires `https://` (or loopback `http://`); rejects query strings, fragments, userinfo, and token substrings.
- `--token-store-ref REF`: stores only a non-secret reference name in the local profile; raw token prefixes (`mcpx_`, `ghp_`, `eyJ`, `Bearer `, etc.) are refused.
- `RealWorld::mcp_bootstrap_exchange` calls `curl --data-binary @-` over stdin and redacts secrets from error output.
- Saved `Profile.mcp_enrollment` persists **only** non-secret metadata: `agent_id`, `seat`, `resource`, `scope`, `repos`, `capabilities`, `expires_at`, and `token_store_ref`. Returned `access_token` and `refresh_token` are discarded immediately by the profile writer (and enrollment fails closed if any secret is echoed inside metadata).
- `--dry-run` with `--bootstrap` / `--bootstrap-env` is refused.

---

## 5. Scoped `fleet.*` Tool Catalog & Enforcement

`mcpx` (`pkgs/mcpx/worker/src/fleet-mcp.ts`) and `fleet-hosted` (`pkgs/fleet/hosted-worker/src/mcp-tools.ts`) enforce identical allowlists over 15 typed tools.

| Tool                       | Required Scope   | Mutating | Requires Exact `repo` | Purpose                                                                                                                     |
| -------------------------- | ---------------- | -------- | --------------------- | --------------------------------------------------------------------------------------------------------------------------- |
| `fleet.enrollment.status`  | `fleet:read`     | No       | No                    | Agent identity, granted scopes/repos, GitHub rate-limit budget, `#32234` replica freshness, and read-only mirror mode.      |
| `fleet.repo.branches.list` | `fleet:read`     | No       | Yes                   | Paginated branch list (ETag-cached; read-only mirror fallback on GitHub outage).                                            |
| `fleet.repo.pulls.list`    | `fleet:read`     | No       | Yes                   | Paginated PR list (ETag-cached; read-only mirror fallback).                                                                 |
| `fleet.repo.pulls.get`     | `fleet:read`     | No       | Yes                   | Single PR details with head/base/mergeable/draft/labels.                                                                    |
| `fleet.repo.pulls.diff`    | `fleet:read`     | No       | Yes                   | Bounded PR diff summary (capped at `MAX_DIFF_FILES = 100`).                                                                 |
| `fleet.repo.issues.list`   | `fleet:read`     | No       | Yes                   | Paginated issue list.                                                                                                       |
| `fleet.queue.enqueue`      | `fleet:queue`    | **Yes**  | Yes                   | Durable queue enqueue (checks nested `packet.repo` / `packet.payload.repo` against `caller.repos` to block repo smuggling). |
| `fleet.queue.readback`     | `fleet:queue`    | No       | No                    | Read back enqueued queue item receipt.                                                                                      |
| `fleet.test.dispatch`      | `fleet:test`     | **Yes**  | Yes                   | Dispatch an allowlisted GitHub Actions workflow on an explicit safe `ref` (commit SHA or protected branch).                 |
| `fleet.test.status`        | `fleet:test`     | No       | Yes                   | Fetch workflow run status/conclusion receipt.                                                                               |
| `fleet.test.logs`          | `fleet:test`     | No       | Yes                   | Bounded (`MAX_LOG_EXCERPT_BYTES = 4096`) secret-redacted job/failed-step log summary.                                       |
| `fleet.pr.create`          | `fleet:pr:write` | **Yes**  | Yes                   | Create a pull request in an allowlisted repository.                                                                         |
| `fleet.pr.update`          | `fleet:pr:write` | **Yes**  | Yes                   | Update pull request title/body/state in an allowlisted repository.                                                          |
| `fleet.pr.comment`         | `fleet:pr:write` | **Yes**  | Yes                   | Post a pull request comment.                                                                                                |
| `fleet.pr.merge`           | `fleet:pr:merge` | **Yes**  | Yes                   | Normal merge requiring `expected_head_sha`, protected-label checks, and post-write readback.                                |

### 5.1 Allowlisted Test Workflows (`fleet.test.dispatch`)

Only the five workflows in `ALLOWLISTED_WORKFLOWS` (`pkgs/fleet/hosted-worker/src/github.ts`) may be dispatched:

- `fleet-hosted-worker-tests.yml`
- `mcpx-worker-tests.yml`
- `github-backup-tests.yml`
- `github-ci-worker-tests.yml`
- `fleet-command.yml`

Inputs are bounded (`MAX_WORKFLOW_INPUTS = 10`, `MAX_WORKFLOW_INPUT_VALUE_LEN = 256`); secret/command keys and shell metacharacters are rejected before minting any GitHub App token.

### 5.2 Permanently Forbidden Capabilities (`403 forbidden_capability`)

Both `mcpx` and `fleet-hosted` permanently refuse (without touching upstream GitHub or the bridge):

- Unrestricted shell/exec (`shell`, `exec`, `bash`, `sh`, `cmd`, `command`, `eval`, `subprocess`)
- Arbitrary secret/credential/token export (`secret`, `secrets`, `credential`, `credentials`, `creds`, `token_export`, `export_secret`/`token`/`credential`/`key`)
- Label writes and queue-label mutations (`label(s).write/edit/add/remove/set/delete`, `queue_labels`)
- Project board mutations (`project.*`, `project_write/edit/set/add/delete`)
- Cross-repo escalation outside exact `TokenRecord.repos` (no wildcards; nested `packet.repo` / `packet.payload.repo` checked on `fleet.queue.enqueue`)
- Caller-supplied `?ns=*` widening on `POST /mcp` (`authorizeFilterSelector` rejects out-of-set `?ns=` with `403 insufficient_scope`)
- Caller-supplied `args.caller` or untrusted `x-fleet-*` / `x-mcp-*` headers (stripped/refused; `mcpx` builds `caller` strictly from `TokenRecord` and sends fresh headers with `FLEET_HOSTED_SERVICE_TOKEN` only)

### 5.3 Expected-SHA Merge, Protected Labels, Idempotency & Audit

- **Protected labels** (case-insensitive hard refusal on `fleet.pr.merge`): `held`, `user/owned`, `do-not-auto-edit`, `do-not-merge` → `409 protected_label`.
- **Pre-merge live check**: `mergePullRequest` always performs a fresh uncached `getPullRequest`:
  - Closed, draft, or `mergeable === false` → `409 pr_not_mergeable`.
  - `pr.headSha !== expectedHeadSha` → `409 head_sha_mismatch`.
  - Sends `sha: expectedHeadSha` to GitHub.
  - Performs post-write readback on both `200` and ambiguous `5xx`/network outcomes (`readbackConfirmed: true` or `502 github_merge_ambiguous`).
- **Idempotency & durable audit**: All mutating tools require a non-empty `idempotency_key` (passed in body or `Idempotency-Key` header for single non-batch calls). `fleet-hosted` atomically claims the key in D1 table `fleet_mcp_audit` (`affectedRowCount === 1`) with canonical-JSON request hashing:
  - Identical retry returns the cached result with `idempotent_replay: true`.
  - Same key with different payload returns `409 idempotency_conflict`.
  - Audit rows record `agent_id`, `seat`, `repo`, `tool`, `status`, `result_hash`, and timestamp.
- **GitHub API rotation discipline**: On MCP reads and writes (`getCachedThroughRotation`, `mutateMcpThroughRotation`), **only** `429` and rate-limit `403` responses (carrying `Retry-After`, `x-ratelimit-remaining: 0`, `"rate limit"`, or `"secondary rate limit"`) trigger installation cooldown (capped at `MAX_COOLDOWN_MS = 15m`) and rotation/stale-cache fallback. Permission refusals such as `403 "Resource not accessible by integration"`, `401`, marker-less `403`, `404`, and `422` **never** rotate credentials on MCP calls. (Legacy `#12585`/`#8887` paths and `installationToken()` retain `isFailoverRefusal`.)

---

## 6. Revocation, Logout & Replay Protection

All revocation and replay markers use `REVOCATION_TTL_S = 30d + 1h` so they outlive every refresh token in a family.

- **`POST /revoke` (RFC 7009)**: Accepts `application/x-www-form-urlencoded` or `application/json` with `token` and optional `token_type_hint` (`access_token` | `refresh_token`). Query-string `token` is rejected with `400 invalid_request`. Revokes the token hash (`revoked_at:<hash>` or `revoked_rt:<hash>`), deletes the active key, burns `family_id` (`revoked_family:<family_id>`), and marks `agent:<agent_id>.status = "revoked"`. If given a previously rotated refresh token (`used_rt:<hash>`), it still burns the active family. Always responds `200 { "ok": true }` (`Cache-Control: no-store`) for unknown or already-revoked tokens per RFC 7009 §2.2.
- **`POST /logout`**:
  - _Bearer self-revoke_: revokes the caller's access token, entire `family_id`, and `agent_id`. Static `MACHINE_BEARER` tokens cannot be revoked via `/logout` (`400 invalid_request`).
  - _Owner Access JWT revoke_: send `{ "agent_id": "agt_..." }` with a valid owner Cloudflare Access assertion to burn that agent's family immediately.
- **Replay family burn**: Replaying a consumed authorization code (`used_code:<hash>`) or rotated refresh token (`used_rt:<hash>`) immediately burns the entire `family_id` + `agent_id` and returns `400 invalid_grant`.

---

## 7. Read-Only Mirror Mode (`#32234`) vs Live GitHub Writes

Every `fleet.*` tool response uses the IC-3 envelope:

```json
{
  "ok": true,
  "tool": "fleet.repo.pulls.list",
  "source": "github_live",
  "stale": false,
  "generated_at": "2026-12-26T04:00:00Z",
  "read_only_mode": false,
  "rate_limit": { "remaining": 4500, "limit": 5000, "reset_at": "2026-12-26T05:00:00Z" },
  "data": {}
}
```

- `source` values: `"github_live"`, `"github_cache"`, `"rehost_mirror"`, `"unavailable"`.
- **When GitHub API is rate-limited or unreachable**:
  - Read tools (`fleet.enrollment.status`, `fleet.repo.branches.list`, `fleet.repo.pulls.list`, `fleet.repo.pulls.get`) may degrade to the `#32234` replica at `git.security.cab/api/v1/*`, returning `source: "rehost_mirror"`, `stale: <mirror.stale>` (may be `false` for fresh mirrors), and `read_only_mode: true`.
  - **Mutating tools** (`fleet.pr.create`, `fleet.pr.update`, `fleet.pr.comment`, `fleet.pr.merge`, `fleet.test.dispatch`, `fleet.queue.enqueue`) **never** succeed against mirror mode and never claim unconfirmed external writes.
- **Replica outage**: If `git.security.cab` itself is unreachable, `fleet-hosted`'s `HttpRehostClient` (3s timeout) degrades cleanly to `{ available: false, stale: true, read_only: true, offline_mode: true }`.

---

## 8. Credential-Free Health Probes & Auth Headers (`pkgs/fleet/crates/fleet/src/mcp/http.rs`)

### 8.1 Environment / Store-Named Auth Headers

`HttpUpstream::attach_with_auth` and `attach_with_resolver` resolve `Authorization: Bearer <token>` at request time from:

- `AuthSource::EnvVar(name)` — environment variable name only.
- `AuthSource::SecretStoreRef(ref_name)` — secret-store reference name (via injected resolver).

Raw tokens, JWTs, `Bearer ` prefixes, and secret prefixes (`ghp_`, `ghs_`, `gho_`, `github_pat_`, `mcpx_`, `sk-`) are rejected on construction, and `Debug` output prints only the reference label. Endpoint URLs reject embedded userinfo and credential-bearing query parameters (`token=`, `access_token=`, `refresh_token=`, `bootstrap_token=`, `bearer=`, `api_key=`, `authorization=`).

### 8.2 Diagnostic Probe Failure Classes

`classify_probe` / `probe_endpoint` return sanitized, credential-free reports classified into the six `HealthProbeClass` variants:

| Enum Variant                               | Wire String                    | Meaning                                                                                                              |
| ------------------------------------------ | ------------------------------ | -------------------------------------------------------------------------------------------------------------------- |
| `HealthProbeClass::Healthy`                | `"healthy"`                    | Endpoint, auth, mirror/rate budget, and runner legs all answer normally.                                             |
| `HealthProbeClass::MissingConnector`       | `"missing_connector"`          | Remote MCP connector or `mcpx` endpoint is not installed/configured on this seat.                                    |
| `HealthProbeClass::PermissionDenied`       | `"permission_denied"`          | Token expired, revoked, missing scope/capability, wrong repo, or `401`/`403` refusal.                                |
| `HealthProbeClass::BrokerOutage`           | `"broker_outage"`              | `mcpx`, `fleet-hosted`, or queue broker is unreachable or returning `5xx`.                                           |
| `HealthProbeClass::StaleMirrorOrRateLimit` | `"stale_mirror_or_rate_limit"` | GitHub rate limit exhausted (`429`/reset window) or `#32234` replica reports `stale: true` / `read_only_mode: true`. |
| `HealthProbeClass::RunnerFailure`          | `"runner_failure"`             | GitHub Actions workflow dispatch or runner leg failed while auth and broker succeeded.                               |

---

## 9. Current Deployment Status / Operator Checklist

Keep implemented-and-tested code strictly distinct from live production rollout:

### Implemented & Verified on Feature Branches (Hermetic/Unit/Contract/E2E)

- **M4 (`pkgs/mcpx/worker/`, `feat/32235-m4-mcpx-oauth`)**: RFC 8707 resource binding, scoped `TokenRecord`/`AgentRecord`, full consent HTML, server-side `?ns=*` (and duplicate/case-insensitive `?ns=`) block, RFC 7009 `/revoke` & `/logout`, replay family burn, `/oauth/bootstrap/mint` & `/exchange` (75/75 vitest + `tsc --noEmit`).
- **M5 (`pkgs/fleet/hosted-worker/`, `feat/32235-m5-fleet-hosted-tools`)**: GitHub App read/diff/rate-limit/ETag cache, bounded PR writes + expected-SHA merge + protected-label refusal, allowlisted workflow dispatch & redacted logs, `rehost-client.ts`, `/v1/mcp/tools` + `/v1/mcp/tools/call` + D1 `fleet_mcp_audit` (578 tests: 572 pass, 6 skipped, 0 fail + `tsc --noEmit`).
- **M6 (`pkgs/mcpx/worker/`, `feat/32235-m6-mcpx-fleet-route`)**: `fleet.*` JSON-RPC routing to `fleet-hosted`, secret scrubbing (values & keys), fail-closed `503` when unconfigured (92/92 vitest + `tsc --noEmit`).
- **M7 (`pkgs/fleet/crates/`, `feat/32234-32235-m7-fleet-cli`)**: `fleet-agent enroll --bootstrap-env` for non-`Seat::Binary` seats, `mcp::http` `AuthSource` & `HealthProbeClass`, `fleet::rehost_census` (161 distinct unit/proptest tests passing: 122 `fleet-agent`, 29 `mcp::`, 10 `rehost_census`).

### Pending Live Secrets, Bindings & Pilot Verification

1. **Merge & auto-release Workers** (`fleet-hosted-deploy.yml`, `mcpx-auto-release.yml`, `github-ci-worker-deploy.yml`, `fleet-git-rehost-deploy.yml`) and verify live exact-SHA `GET /version` on all four domains.
2. **Provision Cloudflare secrets / vars (names only; never commit values)**:
   - On `mcpx` Worker (`pkgs/mcpx/worker`):
     - `FLEET_HOSTED_BASE` (e.g., `https://fleet-hosted.developing-today.workers.dev`) **or** service binding `FLEET_HOSTED` → `fleet-hosted`
     - `FLEET_HOSTED_SERVICE_TOKEN` (dedicated `mcp-tools`-scoped service token; until set, `fleet.*` calls fail closed with `503 fleet_hosted_unconfigured`)
   - On `fleet-hosted` Worker (`pkgs/fleet/hosted-worker`):
     - `MCP_SERVICE_POLICIES_JSON` (explicit repo/scope/capability ceiling for the `mcpx` service token)
     - `MCP_ALLOWED_REPOS` (optional global repo allowlist override, e.g., `developing-today/code`)
     - `REHOST_BASE_URL` (optional; defaults to `https://git.security.cab`)
     - Confirm existing `GITHUB_APP_ID`, `GITHUB_APP_PRIVATE_KEY_PKCS8`, and `GITHUB_APP_INSTALLATION_IDS` cover target repos.
   - On `github-ci` Worker (`pkgs/github-ci/worker`):
     - `ADMIN_TOKEN` (required for `GET /admin/sync-queue` and `POST /admin/repair`; fails closed with `503` when unset).
3. **Run live disposable-seat & disposable-PR pilot** (not yet executed in sandbox):
   - Enroll a fresh disposable cloud seat with zero personal GitHub creds via `/oauth/bootstrap/mint` + `fleet agent enroll --bootstrap-env`.
   - Call `fleet.enrollment.status`, paginated `fleet.repo.branches.list` / `fleet.repo.pulls.list`, synthetic `fleet.queue.enqueue` + `fleet.queue.readback`, and an allowlisted exact-head `fleet.test.dispatch` with real Actions run receipt.
   - On a dedicated disposable test PR only, verify `fleet.pr.merge` success on matching `expected_head_sha`, refusal on `held` / `do-not-merge`, refusal on changed head SHA, and durable `fleet_mcp_audit` readback.
   - Verify `POST /revoke` immediately invalidates both access and refresh tokens on live `mcpx.security.cab`.
4. **Update owner remote connectors** (ChatGPT / Claude): reconnect to `https://mcpx.security.cab/mcp` to pick up the new `scopes_supported` and `revocation_endpoint`. Pre-M4 access/refresh tokens lacking `family_id` are fail-closed rejected (`401`) on rollout, so existing connectors must re-authenticate.
