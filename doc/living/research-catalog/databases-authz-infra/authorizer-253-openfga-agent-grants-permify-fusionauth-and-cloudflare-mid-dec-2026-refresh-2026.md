# `authorizerdev/authorizer` `v2.4.10`–`v2.5.3` (OpenFGA Time-Limited Agent Grants & `GHSA-2p73-j9cj-wjvm`), Permify/FusionAuth Check, and Cloudflare Mid-Dec 2026 Updates

**Date:** 2027-01-01
**Lane:** Research Library Lane 4 — Databases, AuthZ & Infra (`databases-authz-infra`)
**Refs:** #20785
**Batch:** `research-library-lane4-b233-v1`
**Status:** Producer-complete, statically audited (`compiled_by_producer: false`)

## Scope & Context

This entry resolves two follow-ups queued in `b232` (**`authorizerdev/authorizer`** and the **Permify / FusionAuth** acquisition timeline) and captures a concise mid-Dec 2026 refresh across **Cloudflare Workers / Durable Objects** ([prior Dec 2026 Cloudflare audit](./cloudflare-dec-2026-workerd-s3-durable-objects-clustering-and-inbound-udp-workers-2026.md)) and **Turso / Supabase** ([prior Turso Sync audit](./turso-sync-2026-logical-cdc-push-pull-partial-sync-last-push-wins-cve-2026-85698-and-vs-embedded-replicas-powersync-zero-and-evolu-for-id-launchpad-and-fleet-2026.md)). Cross-links connect back to our year-end AuthZ matrix (`research-library-lane4-b232-v1`, pending merge) and [OpenFGA `1.15`–late-2026 audit](./openfga-115-to-late-2026-querier-ast-cves-modular-models-and-authzen-2026.md).

## 1. `authorizerdev/authorizer` `v2.4.10` – `v2.5.3` (Nov 27 – Dec 18, 2026)

Sources: [`authorizer/CHANGELOG.md`](https://github.com/authorizerdev/authorizer/blob/main/CHANGELOG.md), [GitHub Releases](https://github.com/authorizerdev/authorizer/releases), and [SourceForge mirror `2.5.3`](https://sourceforge.net/projects/authorizer.mirror/files/2.5.3/).

### Time-Limited OpenFGA Grants for AI Agents (`v2.4.10`, Nov 27, 2026)

- **Conditional Tuple Support (`#945`):** Previously, models could declare OpenFGA `condition` blocks, but tuples could not store them — causing errors on every check. `v2.4.10` adds `{ name, context }` condition support across `_fga_write_tuples`, `AuthorizerAdminService.FgaWriteTuples`, `POST /v1/admin/fga/tuples`, and `_fga_read_tuples`.
- **Server-Clock Enforcement:** On every check, list, and lookup (`list_permissions`, `required_relations`, SAML/org-role lookups), the **server supplies `current_time` (UTC)** from its own clock. Callers cannot override `current_time`, and it cannot be stored on a tuple. Models declaring `current_time` with any type other than `timestamp` are rejected on write.
- **Anti-Self-Escalation Guardrail for AI Agents:** **Delegated tokens can no longer send contextual tuples to `check_permissions`** (returns `PermissionDenied`), stopping an AI agent from granting itself temporary access via forged contextual tuples. Only trusted backends (super-admin credentials) can supply request-time `context`, and stored tuple parameters take precedence.
- **UI & MCP Integration:** Dashboard adds expiring grant creation (`10 minutes` to `30 days`) with `"Expires ..."` / `"Expired ..."` indicators and an AI-agent task-scoped example model. The MCP `check_permissions` tool schema exposes `context` as a plain JSON object.

### Security & Protocol Hardening (`v2.5.3`, Dec 17–18, 2026)

- **`GHSA-2p73-j9cj-wjvm` (High — MFA Bypass):** Fixed TOTP setup accepting the password-only session of a pending MFA login (`#985`).
- **SSO MFA & Revocation Consistency:** Enrolled users (or all users under `--enforce-mfa`) must now complete MFA after OIDC/SAML SSO. Removing an org member, deleting a user, deleting an org, or deleting a SCIM group now **revokes orphaned FGA tuples** atomically-by-retry (if revocation fails, the call errors and retains/disables the entity until retry succeeds).
- **CIBA & MCP CLI Migration:** Opt-in CIBA human-in-the-loop approval via `--enable-ciba` (with `requireApproval` / `checkApprovedAction` helpers in `authorizer-js 4.2.0` and `authorizer-py 0.5.0`); standalone `authorizer mcp` command replaced by `--mcp-enabled` serving `<url>/mcp`.
- **Logout CSRF Fix:** Plain form POSTs to the logout confirmation page are accepted only when `Origin` matches the server's own origin; `GET /logout` with a mismatched `id_token_hint` now prompts confirmation.

## 2. Permify / FusionAuth Lifecycle Note (Resolved from `b232` Queue)

- **Acquisition Date Confirmed:** FusionAuth announced its acquisition of Permify on **Nov 20, 2025** ([FusionAuth announcement](https://fusionauth.io/blog/fusionauth-permify-pr), [CRO commentary](https://fusionauth.io/blog/fusionauth-acquires-permify), [Built In Colorado](https://www.builtincolorado.com/articles/fusionauth-acquires-permify-20251125)), aiming to unify AuthN + AuthZ (RBAC/ABAC/ReBAC) in a single self-hostable platform while continuing community support for open-source Permify.
- **Architectural Implication:** Unlike standalone Apache-2.0 CNCF-incubating OpenFGA (`1.23.1`) or AuthZed SpiceDB (`1.58.x`), Permify's long-term packaging and pricing are tied to FusionAuth's unified CIAM roadmap.

## 3. Cloudflare Mid-Dec 2026 Updates (Dec 16–18, 2026)

From [Cloudflare Developer Docs Changelog](https://developers.cloudflare.com/changelog/2/) and [Edgegap's Dec 18, 2026 analysis](https://edgegap.com/blog/cloudflare-durable-objects-game-servers):

- **Inbound UDP for Workers (Public Beta, Dec 16, 2026):** Workers can act as the origin for a Spectrum UDP application, enabling device telemetry or lightweight multiplayer game lobbies backed by one **Durable Object per room**.
  - **Key Constraint:** UDP sockets **cannot be passed directly to the Durable Object**; the Worker must send replies itself. First lookup places the room (location hint is best-effort), and rooms can restart mid-game (app handles state persistence/reconnect).
  - **Observed Cost Comparison (Edgegap/davebuilds.net report):** 1.2M GB-seconds of awake room duration = **\$12.50** with 4 players/room vs. **\$62.50** with 1 player/room; WebSocket movement = **\$5.40** for 36M requests.
- **Federated Credentials (OIDC) for Workers (Dec 16, 2026):** Allows downstream Workers to call through an OIDC gateway without holding provider tokens or OIDC JWTs themselves.
- **Agent Tracing Migration (Dec 18, 2026):** Replaces `observability.agents` in Wrangler with an explicit `otlp` binding for full-run traces (Pi, AI SDK, Flue v3, custom harnesses). **Privacy gotcha:** prompts, tool arguments/results, and responses are **recorded by default** for session replay — set `content: false` in the harness for metadata-only tracing.
- **Security Releases (Dec 17–18, 2026):** Post-quantum authentication updates for Cloudflare Tunnel (`cloudflared`) and Cloudflare Managed Ruleset emergency WAF rules for **Node.js `CVE-2026-143945`** and PHP `gb18030` SQLi / Apache module UAF.

## 4. Turso / Supabase Late-Dec 2026 Operational Notes

From the Dec 27, 2026 [Supabase vs. Firebase vs. Turso review](https://dev.to/thebitforge/supabase-vs-firebase-vs-turso-which-should-you-pick-in-2027-2e6j):

- **Supabase Acquiring Turso (announced Oct 2, 2026):** Existing Turso databases, APIs, and workflows continue as before while deeper integration is planned.
- **Supabase Breaking Default (Oct 30, 2026):** New tables in the `public` schema are **no longer auto-exposed** to the Data API without explicit `GRANT` statements.
- **Turso Billing & Auth Limits:** Turso bills **rows read (scanned), not rows returned** — an unindexed scan of 100k rows running 1,000x/day equals ~3B row reads/month (exceeding the Developer plan). Turso lacks built-in row-level security (table/action-level scoped tokens only), reinforcing why [`Fleet` / `id`](./zanzibar-rebac-late-2026-spicedb-1571-openfga-1221-permify-176-ory-keto-2620-and-postgres-fdw-for-fleet-and-id-2026.md) keep fine-grained AuthZ in OpenFGA/SpiceDB/Cedar.

## 5. Concrete Relevance & Actionable Ideas

- **AI-Agent AuthZ Pattern for `Fleet` & `id`:** Adopt `authorizer v2.4.10`'s two invariants anywhere our MCP servers or AI agents check OpenFGA/SpiceDB permissions: (1) **server-supplied `current_time`** on expiring grants, and (2) **reject caller-supplied contextual tuples on delegated tokens**.
- **Cloudflare `Launchpad` Privacy Default:** When adopting Cloudflare's new `otlp` agent tracing binding, explicitly set `content: false` in production harnesses unless full prompt/tool payload retention is approved.
- **Cross-Lane Pointer (`ROC Arcade #28437`):** Cloudflare's Inbound UDP public beta + per-room Durable Objects is worth a Lane 1 evaluation strictly for low-frequency lobby/matchmaking rooms (not high-tickrate dedicated action servers).

## 6. Newly Queued Follow-Ups

1. **CIBA (`--enable-ciba`) human-in-the-loop approval flows** in `authorizer v2.5.3` vs. `id` / `Fleet` approval gates for destructive agent tool calls.
2. **Cloudflare Tunnel post-quantum auth bootstrap requirements** (firewall changes & WebPKI transition note from Dec 17, 2026 changelog).
3. **Cross-lane pointer for Lane 1 (`ROC Arcade`):** Evaluate Cloudflare Spectrum UDP + Durable Object room economics for lightweight lobby/turn-based arcade matchmaking.

## 7. Sources

- `authorizerdev/authorizer` CHANGELOG (`v2.4.10` – `v2.5.3`): https://github.com/authorizerdev/authorizer/blob/main/CHANGELOG.md
- `authorizerdev/authorizer` Releases: https://github.com/authorizerdev/authorizer/releases
- FusionAuth Acquires Permify (Nov 20, 2025): https://fusionauth.io/blog/fusionauth-permify-pr
- Cloudflare Developer Docs Changelog (Dec 16–18, 2026): https://developers.cloudflare.com/changelog/2/
- Edgegap — Cloudflare Durable Objects with Game Servers (Dec 18, 2026): https://edgegap.com/blog/cloudflare-durable-objects-game-servers
- Supabase vs. Firebase vs. Turso 2027 Guide (Dec 27, 2026): https://dev.to/thebitforge/supabase-vs-firebase-vs-turso-which-should-you-pick-in-2027-2e6j
- Cross-linked catalog entries:
  - [openfga-115-to-late-2026-querier-ast-cves-modular-models-and-authzen-2026.md](./openfga-115-to-late-2026-querier-ast-cves-modular-models-and-authzen-2026.md)
  - [zanzibar-rebac-late-2026-spicedb-1571-openfga-1221-permify-176-ory-keto-2620-and-postgres-fdw-for-fleet-and-id-2026.md](./zanzibar-rebac-late-2026-spicedb-1571-openfga-1221-permify-176-ory-keto-2620-and-postgres-fdw-for-fleet-and-id-2026.md)
  - [cloudflare-dec-2026-workerd-s3-durable-objects-clustering-and-inbound-udp-workers-2026.md](./cloudflare-dec-2026-workerd-s3-durable-objects-clustering-and-inbound-udp-workers-2026.md)
  - [turso-sync-2026-logical-cdc-push-pull-partial-sync-last-push-wins-cve-2026-85698-and-vs-embedded-replicas-powersync-zero-and-evolu-for-id-launchpad-and-fleet-2026.md](./turso-sync-2026-logical-cdc-push-pull-partial-sync-last-push-wins-cve-2026-85698-and-vs-embedded-replicas-powersync-zero-and-evolu-for-id-launchpad-and-fleet-2026.md)
