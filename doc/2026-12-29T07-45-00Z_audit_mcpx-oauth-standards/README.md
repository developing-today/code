# mcpx OAuth Standards Audit & Hosted-Approval / Programmatic Enrollment Design

- **Date:** 2026-12-29T07:45:00Z
- **Issues:** `#35075` (hosted-approval enrollment + standards audit), `#35123` (admin-programmatic enrollment)
- **Related:** `#32334` (Pilot B), `#32235` (external-agent OAuth), `#32882` (grant substrate), `#32883` (door tokens), `#32388` (unified private MCP)
- **Target Worker:** `pkgs/mcpx/worker` (`https://mcpx.security.cab`)
- **Baseline commit:** `origin/main` (`1269c632e1`)

## Phase 1: Standard MCP Authorization Coverage Audit

| #   | Standard / Capability                        | Verdict (before PR) | Evidence (live probe or `pkgs/mcpx/worker` source)                                                                                                                                                                                                                                                                                                                                                      | Remediation                                                                                                                                                                                                          |
| --- | -------------------------------------------- | ------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1   | OAuth 2.1 Authorization Code + PKCE S256     | `handled`           | Live `GET /.well-known/oauth-authorization-server` advertises `response_types_supported: ["code"]`, `grant_types_supported: ["authorization_code","refresh_token"]`, `code_challenge_methods_supported: ["S256"]`. `src/oauth.ts` (`authorizeGet`, `authorizePost`, `tokenEndpoint`) enforces S256, single-use codes, replay family-burn, and rotating refresh tokens.                                  | Keep unchanged; add `enrollment_method` metadata field.                                                                                                                                                              |
| 2   | Dynamic Client Registration (RFC 7591)       | `handled`           | Live `registration_endpoint: "https://mcpx.security.cab/register"`. `src/oauth.ts` `registerClient` validates https/loopback `redirect_uris`, restricts `token_endpoint_auth_method` to `"none"`, persists `client:<id>` in `OAUTH_KV`.                                                                                                                                                                 | Keep unchanged.                                                                                                                                                                                                      |
| 3   | Client ID Metadata Documents (CIMD)          | `absent`            | `getClient` in `src/oauth.ts` only checked `OAUTH_KV` (`client:<clientId>`). Discovery metadata did not advertise `client_id_metadata_document_supported`.                                                                                                                                                                                                                                              | Add `resolveClientRecord` in `src/oauth.ts` (KV first, then HTTPS metadata fetch with SSRF guards, no redirects, 16 KiB cap, 4s timeout, 300s KV cache) and advertise `client_id_metadata_document_supported: true`. |
| 4   | Protected Resource Metadata (RFC 9728)       | `handled`           | Live `GET /.well-known/oauth-protected-resource` returns `200` with `resource: "https://mcpx.security.cab/mcp"`, `authorization_servers: ["https://mcpx.security.cab"]`, `bearer_methods_supported: ["header"]`, and all 8 `scopes_supported`. Unauthenticated `/mcp` returns `401` with `WWW-Authenticate: Bearer resource_metadata="https://mcpx.security.cab/.well-known/oauth-protected-resource"`. | Keep unchanged; also serves `/.well-known/oauth-protected-resource/mcp`.                                                                                                                                             |
| 5   | Authorization Server Metadata (RFC 8414)     | `partial`           | Live `GET /.well-known/oauth-authorization-server` returns `200` but lacked `device_authorization_endpoint`, `urn:ietf:params:oauth:grant-type:device_code`, and `client_id_metadata_document_supported`. `/.well-known/openid-configuration` was not aliased.                                                                                                                                          | Update `authorizationServerMetadata(hasManaged)` to advertise device grant + CIMD; mount `/.well-known/openid-configuration` alias in `src/index.ts`.                                                                |
| 6   | Resource Indicators (RFC 8707)               | `handled`           | `validateResource` enforces `ALLOWED_RESOURCES = ["https://mcpx.security.cab/mcp"]`, rejects query/fragment components, and binds/checks `resource` across `authorizeGet`, `tokenEndpoint`, `bootstrapExchangeEndpoint`, and `authenticateAccessToken`.                                                                                                                                                 | Reuse `validateResource` in `device-auth.ts` and `admin-enroll.ts`.                                                                                                                                                  |
| 7   | Token Revocation (RFC 7009)                  | `handled`           | `POST /revoke` (`revokeEndpoint`) revokes access/refresh tokens, burns the token family and marks `agent:<id>` revoked, and returns `200` `no-store` for unknown/already-revoked tokens per RFC 7009 §2.2. `POST /logout` handles owner Access or Bearer self-revocation.                                                                                                                               | Inherited automatically by hosted-approval and admin-programmatic enrollments (same `TokenRecord`/`AgentRecord`/family model).                                                                                       |
| 8   | Device Authorization Grant (RFC 8628)        | `absent`            | Live discovery metadata lacked `device_authorization_endpoint` and `urn:ietf:params:oauth:grant-type:device_code`. No `/oauth/device_authorization` or `/authorize/device` routes existed in `src/index.ts`.                                                                                                                                                                                            | Implement `src/device-auth.ts` with `POST /oauth/device_authorization`, `GET /authorize/device`, `POST /authorize/device`, and `tokenEndpoint` exchange (`deviceTokenExchange`).                                     |
| 9   | Client Credentials Grant (M2M)               | `partial`           | Code exists in `src/managed-mcp.ts` and `tokenEndpoint` (`exchangeManagedClient`) when `env.PM_MANAGED_AUTHORITY` is bound. Live host currently advertises only `["authorization_code","refresh_token"]` because `PM_MANAGED_AUTHORITY` is not yet bound in `wrangler.toml`.                                                                                                                            | Keep `managed-mcp.ts` unchanged; binding `PM_MANAGED_AUTHORITY` remains a separate deployment step.                                                                                                                  |
| 10  | JWT-Bearer / Cross-App Assertions (RFC 7523) | `out-of-scope`      | No partner IdP federation is required for mcpx. Owner identity on `/authorize` and `/authorize/device` is already verified by Cloudflare Access RS256 JWKS (`verifyAccessAssertion`).                                                                                                                                                                                                                   | Document as out-of-scope unless external IdP federation is later requested.                                                                                                                                          |

## Design: Hosted-Approval Enrollment (`#35075`, RFC 8628 Shape)

Module: `pkgs/mcpx/worker/src/device-auth.ts`

1. **`POST /oauth/device_authorization`** (public; JSON or `application/x-www-form-urlencoded`):
   - Validates `resource`, `scope`, `repos`, `capabilities`, `installations`, `seat`, optional `agent_id`, `ttl_seconds` using the shared validators in `src/oauth.ts`.
   - Rejects mismatched Launchpad/ID scope+capability pairs (`hasMismatchedLaunchpadGrant`, `hasMismatchedIdGrant`).
   - Generates high-entropy `device_code` (stored **only** as SHA-256 hash `dev_code:<hash>`) and human-typeable `user_code` (`XXXX-XXXX`, normalized index `dev_user:<code>`), TTL `600s`, poll interval `5s`.
   - Returns `200` (`cache-control: no-store`) with `device_code`, `user_code`, `verification_uri`, `verification_uri_complete`, `expires_in`, `interval`.
2. **`GET /authorize/device`** (Cloudflare Access owner gate via `verifyAccessAssertion`):
   - Returns `403` HTML if Access assertion is missing/invalid.
   - Displays plain-language summary of `seat`, `agent_id`, `resource`, `scope`, `capabilities`, `repos`, `installations`, and `ttl_seconds`.
   - Strict CSP (`default-src 'none'; style-src 'unsafe-inline'; form-action 'self'`) and `cache-control: no-store`.
   - Mints single-use CSRF nonce `dev_nonce:<nonce>` (TTL `600s`) with explicit **Approve** and **Deny** buttons.
3. **`POST /authorize/device`** (Cloudflare Access owner gate):
   - Consumes `dev_nonce:<nonce>` immediately (single-use).
   - On `deny`: marks `dev_code:<hash>` as `denied`, deletes `dev_user:<code>`, mints nothing.
   - On `approve`: mints the token family immediately via `mintTokenFamily(..., { enrollment_method: "hosted-approval" })`, stores the single-use pickup payload in `dev_pickup:<hash>` (TTL `300s`), sets `dev_code:<hash>` status to `approved` with `pickup_expires_at`, deletes `dev_user:<code>`, and writes `enroll_audit:<agent_id>`.
4. **`POST /token` (`grant_type=urn:ietf:params:oauth:grant-type:device_code`)**:
   - Missing or unknown → `expired_token`.
   - `denied` → `access_denied`.
   - `picked_up` → `invalid_grant` (replay rejected).
   - `pending`: expired → `expired_token`; polled within `DEVICE_POLL_INTERVAL_S` → `slow_down`; otherwise → `authorization_pending`.
   - `approved`: verifies `pickup_expires_at > now`, reads & deletes `dev_pickup:<hash>` immediately, marks `dev_code:<hash>` `picked_up` (TTL `REVOCATION_TTL_S`), returns `200` `no-store` grant JSON identical in shape to authorization-code exchange.

## Design: Programmatic Admin Enrollment (`#35123`)

Module: `pkgs/mcpx/worker/src/admin-enroll.ts`

- **`POST /admin/enroll`**:
  - **Auth:** owner Cloudflare Access JWT (`verifyAccessAssertion`, `authorized_by: "access:<email>"`) OR timing-safe `Authorization: Bearer <MACHINE_BEARER>` (`authorized_by: "admin:machine_bearer"`). Fails closed (`503` if neither configured/presented cleanly, `401` on invalid bearer).
  - **Input validation:** requires non-empty `seat`, non-empty explicit `owner/repo` `repos` (no wildcards), mandatory positive `ttl_seconds` (`1..MAX_ACCESS_TOKEN_TTL_S`), valid `scope`, `capabilities`, `installations`, and RFC 8707 `resource`.
  - **Minting & audit:** uses the same `mintTokenFamily(..., { enrollment_method: "admin-programmatic" })` helper and writes `enroll_audit:<agent_id>` with `method: "admin-programmatic"`, `authorized_by`, `authorized_at`, and full grant scope.
  - **Credential delivery:** writes the minted grant JSON to the Fleet Secrets Door (`POST ${FLEET_HOSTED_BASE}/v1/secrets/sync`) authenticated with `FLEET_SECRETS_DOOR_TOKEN || FLEET_HOSTED_SERVICE_TOKEN`, under `mcpx.enrollment.<seat>.<agent_id>` (or validated `delivery_name`). On missing Secrets Door configuration (`503`) or non-2xx upstream response (`502`), burns the minted token family (`burnFamily`) and fails closed.
  - **Response:** `201` `no-store` metadata + `secret_name` only — **never** returns raw access or refresh tokens in the HTTP response body.

## Verification Plan

- `pkgs/mcpx/worker/test/device-auth.test.ts`: full RFC 8628 flow, `/mcp`, `/revoke` + post-revoke `401`, wrong `device_code`, replay after pickup, expired pickup, `authorization_pending`, `slow_down`, denied approval, unauth `/authorize/device` `403`, wildcard repo/capability rejection, CIMD resolution + SSRF/3xx/mismatch rejection, RFC 8414/9728 metadata fields.
- `pkgs/mcpx/worker/test/admin-enroll.test.ts`: `MACHINE_BEARER` + Access JWT auth, Secrets Door `POST /v1/secrets/sync` payload check, zero raw tokens in response body, `enroll_audit` `method: "admin-programmatic"`, `/mcp` auth & `/revoke`, negatives (missing/wrong auth, wildcard repo, missing TTL, ungranted scope, Secrets Door `502`/`503` family burn).
- Existing suites: `npm run typecheck && npm test` in `pkgs/mcpx/worker` and `python3 scripts/tests/test_mcpx_auto_release.py`.

## Post-Remediation Status (2026-12-31)

| # | Standard / Capability | Final Status | Landed Evidence |
|---|------------------------|--------------|-----------------|
| 1 | OAuth 2.1 Auth Code + PKCE S256 | `handled` | `src/oauth.ts`, live `/authorize` & `/token` |
| 2 | Dynamic Client Registration (RFC 7591) | `handled` | `src/oauth.ts` `registerClient`, live `/register` |
| 3 | Client ID Metadata Documents (CIMD) | `handled` | PR `#35183` (`resolveClientRecord` + SSRF/3xx/size guards + KV cache) |
| 4 | Protected Resource Metadata (RFC 9728) | `handled` | Live `/.well-known/oauth-protected-resource` + `401` `WWW-Authenticate` |
| 5 | Authorization Server Metadata (RFC 8414) | `handled` | PR `#35183` (device endpoint, device grant, CIMD flag, `/.well-known/openid-configuration` alias) |
| 6 | Resource Indicators (RFC 8707) | `handled` | `validateResource` enforced across all enrollment and token routes |
| 7 | Token Revocation (RFC 7009) | `handled` | `POST /revoke` + `POST /logout` burn family & `agent:<id>` |
| 8 | Device Authorization Grant (RFC 8628) | `handled` | PR `#35183` (`src/device-auth.ts`: `/oauth/device_authorization`, `/authorize/device`, `/token` device exchange) |
| 9 | Client Credentials Grant (M2M) | `handled` | PR `#35733` (`pm-service` `main = "src/mcpx-private-entrypoint.ts"`, `PM_MCPX_AUTHORITY = "enabled"`) + this PR (`PM_MANAGED_AUTHORITY` service binding on `mcpx`) |
| 10 | JWT-Bearer / Cross-App Assertions (RFC 7523) | `out-of-scope` | No external IdP federation required; Cloudflare Access RS256 JWKS verifies owner sessions |

Additional related fixes:
- **PR `#35193`**: Aligned `admin-enroll.ts` `/v1/secrets/sync` payload to `{ entries: [{ name, value }] }` and tightened `DELIVERY_NAME_PATTERN`.
- **PR `#35217`**: Granted `mcpx-auto-release.yml` OIDC read access to `fleet.hosted-secrets-token` (unblocking live `POST /admin/enroll`).
- **PR `#35730`**: Unified `Server.buildCallContext(r)` across `/v1/call` and `/v1/call/{server}/{tool}` with `TestCallPathParityContextAndPolicy` (resolving the `#35075` audit addendum), and added `workflow_dispatch` to `.github/workflows/mcpx-worker-tests.yml`.
- **Pilot B (`#32334`) & `#35123`**: Completed end-to-end via programmatic admin enrollment and closed as completed.
